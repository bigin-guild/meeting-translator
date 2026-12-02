"""Estimated cost of the calls counted by mt.usage, from each provider's published prices.

The prices below were read from the providers' pricing pages on PRICES_DATE. They change: the user
can override any of them in prices.json next to the settings (written by write_template(), same
shape as DEFAULTS; a model listed there replaces the default entry, a model not listed keeps it).

Token models (USD per 1M tokens): in, out, cache_read, cache_write (missing: in x 0.1 / in x 1.25),
optionally long = [threshold input tokens, input multiplier, output multiplier] for the price of a
long prompt, and peak = {"utc": [[from_hour, to_hour], ...], "offpeak": factor} for DeepSeek's
cheaper off-peak hours (Monday to Friday; weekends are off-peak).

Soniox (meetings) bills tokens too, but of audio:
  stt: audio_hour (USD per hour of audio sent, ~30,000 audio tokens) + out (USD per 1M text tokens
       returned: the transcript and the translation)
  tts: audio_hour (USD per hour of speech made) + in (USD per 1M text tokens sent, ~4 characters each)
"""
from __future__ import annotations

import json
import os
from datetime import datetime, timezone
from pathlib import Path

PRICES_DATE = "2026-11-19"
USD_VND = 26000  # shown next to the USD estimate; editable in prices.json ("usd_vnd")

DEFAULTS: dict = {
    "anthropic": {  # platform.claude.com pricing
        "claude-opus-5-5": {"in": 4.00, "out": 20.00, "cache_read": 0.20},
        "claude-sonnet-5-5": {"in": 2.00, "out": 10.00, "cache_read": 0.10},
        "claude-haiku-5-5": {"in": 0.10, "out": 0.50, "cache_read": 0.01, "long": [100_000, 5, 5]},
        "claude-fable-5-2": {"in": 8.00, "out": 40.00, "cache_read": 0.20},
        "claude-opus-5": {"in": 5.00, "out": 25.00},
        "claude-sonnet-5": {"in": 2.00, "out": 10.00},
        "claude-haiku-4-5": {"in": 1.00, "out": 5.00},
    },
    "openai": {  # developers.openai.com model pages
        "gpt-5": {"in": 1.25, "out": 10.00, "cache_read": 0.125},
        "gpt-5.6-luna": {"in": 0.20, "out": 1.20, "cache_read": 0.02, "long": [272_000, 2, 1.5]},
        "gpt-5.6-terra": {"in": 2.00, "out": 12.00, "cache_read": 0.20, "long": [272_000, 2, 1.5]},
    },
    "gemini": {  # aistudio.google.com/docs/pricing, paid tier
        "gemini-2.5-pro": {"in": 1.25, "out": 10.00, "cache_read": 0.125, "long": [200_000, 2, 1.5]},
        "gemini-3.5-flash-lite": {"in": 0.30, "out": 2.50, "cache_read": 0.03},
    },
    "deepseek": {  # api-docs.deepseek.com/quick_start/pricing: peak prices, off-peak is half
        "deepseek-flash": {"in": 0.30, "out": 1.20, "cache_read": 0.006,
                           "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}},
        "deepseek-v4-flash": {"in": 0.30, "out": 1.20, "cache_read": 0.006,
                              "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}},
        "deepseek-v4-pro": {"in": 1.32, "out": 3.96, "cache_read": 0.044,
                            "peak": {"utc": [[1, 4], [6, 10]], "offpeak": 0.5}},
    },
    # OpenRouter reports the real cost of each call (used as is); otherwise "vendor/model" is priced
    # as that vendor's model (OpenRouter passes the vendor's price through).
    "openrouter": {},
    "soniox": {  # soniox.com/pricing: real-time STT $2/1M audio tokens (~$0.06/h) + $4/1M text tokens
        "stt-rt-v6": {"audio_hour": 0.06, "out": 4.00},
        "tts-rt-v2": {"audio_hour": 0.70, "in": 4.00},
    },
}


def path() -> Path:
    if os.environ.get("MT_PRICES_PATH"):
        return Path(os.environ["MT_PRICES_PATH"])
    from . import settings
    return settings.path().parent / "prices.json"


class Prices:
    def __init__(self, table: dict | None = None, usd_vnd: float = USD_VND):
        self.table = {p: dict(models) for p, models in (table or DEFAULTS).items()}
        self.usd_vnd = usd_vnd

    @classmethod
    def load(cls, p: Path | None = None) -> "Prices":
        """The defaults with prices.json on top (a broken file is ignored: the defaults stay)."""
        prices = cls()
        try:
            data = json.loads(Path(p or path()).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return prices
        if isinstance(data, dict):
            overrides = data.get("prices")
            for provider, models in (overrides if isinstance(overrides, dict) else {}).items():
                if isinstance(models, dict):
                    prices.table.setdefault(provider, {}).update(
                        {m: v for m, v in models.items() if _valid(v)})
            if isinstance(data.get("usd_vnd"), (int, float)) and data["usd_vnd"] > 0:
                prices.usd_vnd = float(data["usd_vnd"])
        return prices

    def find(self, provider: str, model: str) -> dict | None:
        models = self.table.get(provider) or {}
        if model in models:
            return models[model]
        # a dated or suffixed id ("claude-haiku-5-5-20261001", "gemini-3.5-flash-lite-preview")
        best = max((m for m in models if model.startswith(m)), key=len, default=None)
        if best:
            return models[best]
        if provider == "openrouter" and "/" in model:  # "anthropic/claude-haiku-5.5"
            vendor, name = model.split("/", 1)
            vendor = {"google": "gemini"}.get(vendor, vendor)
            if vendor != "openrouter":
                return self.find(vendor, name) or self.find(vendor, name.replace(".", "-"))
        return None

    def cost(self, e: dict) -> float | None:
        """USD for one counted call; None when its model has no price (or the call cost nothing
        that can be priced, e.g. it failed before any token)."""
        if isinstance(e.get("cost_usd"), (int, float)):
            return float(e["cost_usd"])  # reported by the provider (OpenRouter)
        p = self.find(str(e.get("provider", "")), str(e.get("model", "")))
        if p is None:
            used = any(e.get(k) for k in ("input", "output", "audio_s", "audio_out_s"))
            return None if used else 0.0
        if "audio_hour" in p:  # Soniox
            secs = float(e.get("audio_s") or 0) + float(e.get("audio_out_s") or 0)
            return (secs / 3600 * p["audio_hour"] + int(e.get("output") or 0) * p.get("out", 0) / 1e6
                    + int(e.get("input") or 0) * p.get("in", 0) / 1e6)
        inp, out = int(e.get("input") or 0), int(e.get("output") or 0)
        read, write = int(e.get("cache_read") or 0), int(e.get("cache_write") or 0)
        k_in = k_out = 1.0
        if p.get("long") and inp > p["long"][0]:
            k_in, k_out = p["long"][1], p["long"][2]
        rate = 1.0 if not p.get("peak") or _peak(e.get("time", ""), p["peak"]["utc"]) else p["peak"]["offpeak"]
        usd = (max(0, inp - read - write) * p["in"] * k_in
               + read * p.get("cache_read", p["in"] * 0.1) * k_in
               + write * p.get("cache_write", p["in"] * 1.25) * k_in
               + out * p["out"] * k_out) / 1e6
        return usd * rate

    def vnd(self, usd: float) -> float:
        return usd * self.usd_vnd


def _num(x) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool) and x >= 0


def _valid(p) -> bool:
    """Whether a price entry from prices.json can be used by cost(): a broken one keeps the default
    (a hand-edited file missing "in" or "out" would otherwise break the whole usage window)."""
    if not isinstance(p, dict):
        return False
    if "audio_hour" in p:  # Soniox
        return _num(p["audio_hour"]) and all(_num(p[k]) for k in ("in", "out") if k in p)
    if not (_num(p.get("in")) and _num(p.get("out"))):
        return False
    if any(k in p and not _num(p[k]) for k in ("cache_read", "cache_write")):
        return False
    long = p.get("long")
    if long is not None and not (isinstance(long, list) and len(long) == 3 and all(_num(x) for x in long)):
        return False
    peak = p.get("peak")
    if peak is not None:
        if (not isinstance(peak, dict) or not _num(peak.get("offpeak"))
                or not isinstance(peak.get("utc"), list)
                or not all(isinstance(h, list) and len(h) == 2 and all(_num(hour) for hour in h)
                           for h in peak["utc"])):
            return False
    return True


def _peak(iso: str, hours: list) -> bool:
    """Whether a local-time ISO timestamp falls in the provider's peak hours (UTC, Mon-Fri)."""
    try:
        t = datetime.fromisoformat(iso).astimezone(timezone.utc)  # naive = local time
    except (TypeError, ValueError):
        return True  # unknown time: the higher price
    return t.weekday() < 5 and any(a <= t.hour < b for a, b in hours)


def write_template(p: Path | None = None) -> Path:
    """prices.json with the current table, for the user to edit; kept if it exists."""
    p = Path(p or path())
    if not p.exists():
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(json.dumps({
            "_note": f"Giá USD cho 1 triệu token (Soniox: audio_hour = USD mỗi giờ âm thanh), lấy ngày "
                     f"{PRICES_DATE}. Sửa số ở đây nếu nhà cung cấp đổi giá; xoá file để về giá mặc định.",
            "usd_vnd": USD_VND, "prices": DEFAULTS}, ensure_ascii=False, indent=2), encoding="utf-8")
    return p


def fmt_usd(usd: float | None) -> str:
    if usd is None:
        return "?"
    if usd == 0:
        return "$0"
    if usd < 0.01:
        return f"${usd:.4f}"
    return f"${usd:,.2f}" if usd < 1000 else f"${usd:,.0f}"


def fmt_vnd(vnd: float) -> str:
    return f"{round(vnd):,}".replace(",", ".") + " đ"

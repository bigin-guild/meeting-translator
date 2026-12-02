"""Token usage of every AI call, kept on this machine so the costly features can be found.

One JSON line per call in usage.jsonl next to the settings (MT_USAGE_PATH overrides it): time,
feature, provider, model, tokens, how long it took, whether it failed, whether it was a retry.
No text is kept, only numbers.

The feature is set where the user's action starts (app.py) with `with feature("summary"):`, and read
where the call is made (mt.llm, and the Anthropic helper in summary), so no
signature in between has to carry it. A context variable is per thread, so set it inside the worker.

Token counts are made comparable across providers:
  input       all input tokens, cached ones included
  output      all billed output tokens, reasoning included
  cache_read  part of input read from the provider's prompt cache
  cache_write part of input written to it (Anthropic only)
  reasoning   part of output spent thinking
Meetings (Soniox, billed by audio) add:
  audio_s     seconds of audio sent to be recognised and translated (silence included: it is billed)
  audio_out_s seconds of translated speech made (text to speech)
  chars       characters sent to be spoken
and their `output` is the text tokens Soniox returned (transcript and translation).
cost_usd is kept when the provider reports the call's cost itself (OpenRouter); mt.pricing estimates
the others.
"""
from __future__ import annotations

import json
import os
import threading
import time
from contextlib import contextmanager
from contextvars import ContextVar
from datetime import datetime
from pathlib import Path

FEATURE_LABELS = {
    "summary": "Tóm tắt biên bản",
    "meeting_listen": "Họp: Nghe (phụ đề/giọng dịch)",
    "meeting_speak": "Họp: Nói (giọng dịch vào cuộc họp)",
    "mishear": "Họp: dịch lại câu bị nghe nhầm ngôn ngữ",
    "line_replay": "Họp: đọc lại câu transcript",
    "other": "Khác",
}

_feature: ContextVar[str] = ContextVar("usage_feature", default="other")
_retry: ContextVar[bool] = ContextVar("usage_retry", default=False)
_lock = threading.Lock()
listeners: list = []  # called (from the worker thread) after a call is recorded or the data cleared


def path() -> Path:
    if os.environ.get("MT_USAGE_PATH"):
        return Path(os.environ["MT_USAGE_PATH"])
    from . import settings
    return settings.path().parent / "usage.jsonl"


@contextmanager
def feature(name: str):
    """Calls made inside are counted for this feature."""
    token = _feature.set(name)
    try:
        yield
    finally:
        _feature.reset(token)


def set_feature(name: str):
    """Count the calls of the current asyncio task (and the tasks it starts) for this feature."""
    _feature.set(name)


@contextmanager
def retry():
    """Calls made inside are a second try (e.g. the reply came back in the wrong language)."""
    token = _retry.set(True)
    try:
        yield
    finally:
        _retry.reset(token)


def _int(v) -> int:
    try:
        return int(v or 0)
    except (TypeError, ValueError):
        return 0


def from_anthropic(u) -> dict:
    """An Anthropic SDK Usage object (or its dict form)."""
    get = (lambda k: u.get(k)) if isinstance(u, dict) else (lambda k: getattr(u, k, None))
    read, write = _int(get("cache_read_input_tokens")), _int(get("cache_creation_input_tokens"))
    return {"input": _int(get("input_tokens")) + read + write, "output": _int(get("output_tokens")),
            "cache_read": read, "cache_write": write}


def from_openai(u: dict) -> dict:
    """The "usage" of an OpenAI-format chat completion (OpenAI, DeepSeek, OpenRouter)."""
    if not isinstance(u, dict):
        return {}
    cached = _int((u.get("prompt_tokens_details") or {}).get("cached_tokens")) or _int(u.get("prompt_cache_hit_tokens"))
    out = {"input": _int(u.get("prompt_tokens")), "output": _int(u.get("completion_tokens")), "cache_read": cached,
           "reasoning": _int((u.get("completion_tokens_details") or {}).get("reasoning_tokens"))}
    if isinstance(u.get("cost"), (int, float)) and not isinstance(u.get("cost"), bool):
        out["cost_usd"] = float(u["cost"])  # OpenRouter: what the call really cost
    return out


def from_gemini(u: dict) -> dict:
    """The "usageMetadata" of a Gemini response (thinking is billed as output but counted apart)."""
    if not isinstance(u, dict):
        return {}
    thoughts = _int(u.get("thoughtsTokenCount"))
    return {"input": _int(u.get("promptTokenCount")), "output": _int(u.get("candidatesTokenCount")) + thoughts,
            "cache_read": _int(u.get("cachedContentTokenCount")), "reasoning": thoughts}


class Call:
    """One metered API call: `with usage.Call(provider, model) as c: ...; c.tokens(...)`.
    Recorded on exit, also when the call failed (then usually without tokens)."""

    def __init__(self, provider: str, model: str):
        self.provider, self.model, self.counts = provider, model, {}

    def tokens(self, counts: dict | None, model: str | None = None):
        self.counts = dict(counts or {})
        if model:
            self.model = model  # the model that answered (a fallback may differ from the one asked for)

    def __enter__(self):
        self.t0 = time.perf_counter()
        return self

    def __exit__(self, exc_type, exc, tb):
        record(self.provider, self.model, self.counts, round((time.perf_counter() - self.t0) * 1000),
               error=None if exc_type is None else (str(exc) or exc_type.__name__))
        return False


class Meter:
    """The counts of a long-lived call (a meeting's connection to Soniox): added as they come,
    recorded every every_s seconds (so a meeting cut short by a crash is still counted) and at flush().
    The feature is the one current where the counts are added."""

    def __init__(self, provider: str, model: str, every_s: float = 300):
        self.provider, self.model, self.every_s = provider, model, every_s
        self.counts: dict = {}
        self.t0 = time.perf_counter()

    def add(self, **counts):
        for k, v in counts.items():
            self.counts[k] = self.counts.get(k, 0) + v
        if time.perf_counter() - self.t0 >= self.every_s:
            self.flush()

    def flush(self, error: str | None = None):
        if any(self.counts.values()) or error:
            record(self.provider, self.model, self.counts, round((time.perf_counter() - self.t0) * 1000), error)
        self.counts, self.t0 = {}, time.perf_counter()


def record(provider: str, model: str, counts: dict, ms: int, error: str | None = None):
    entry = {"time": datetime.now().isoformat(timespec="seconds"), "feature": _feature.get(),
             "provider": provider, "model": model, "ms": ms, "retry": _retry.get(),
             **{k: _int(counts.get(k)) for k in ("input", "output", "cache_read", "cache_write", "reasoning")}}
    for k in ("audio_s", "audio_out_s", "chars", "cost_usd"):  # only where there is one
        if counts.get(k):
            entry[k] = round(float(counts[k]), 6 if k == "cost_usd" else 1)
    if error:
        entry["error"] = error[:200]
    try:
        p = path()
        with _lock:
            p.parent.mkdir(parents=True, exist_ok=True)
            with open(p, "a", encoding="utf-8") as f:
                f.write(json.dumps(entry, ensure_ascii=False) + "\n")
    except OSError as e:  # counting is a convenience: never fail a translation over it
        print(f"[usage] {e}")
    _changed()


def _changed():
    for fn in list(listeners):
        try:
            fn()
        except Exception:  # a closed window must not break counting
            pass


def clear():
    """Forget every call counted so far."""
    with _lock:
        try:
            path().unlink()
        except FileNotFoundError:
            pass
    _changed()


def load(p: Path | None = None, since: datetime | None = None) -> list[dict]:
    out = []
    try:
        with open(p or path(), encoding="utf-8") as f:
            for line in f:
                try:
                    e = json.loads(line)
                except ValueError:
                    continue  # a line cut by a crash
                if not isinstance(e, dict) or "feature" not in e:
                    continue
                if since and str(e.get("time", "")) < since.isoformat(timespec="seconds"):
                    continue
                out.append(e)
    except OSError:
        pass
    return out


def _pct(values: list[int], q: float) -> int:
    if not values:
        return 0
    s = sorted(values)
    return s[min(len(s) - 1, int(q * (len(s) - 1) + 0.5))]


def summarize(entries: list[dict], by: tuple[str, ...] = ("feature",), prices=None) -> list[dict]:
    """One row per group, the costliest first: calls, errors, retries, token totals and averages,
    tokens and cost spent on retries, audio minutes, latency p50/p95, the estimated cost (USD, from
    mt.pricing; cost_unknown counts calls whose model has no price) and the group's share of the cost
    (of the tokens when nothing could be priced)."""
    from . import pricing
    prices = prices or pricing.Prices.load()
    groups: dict[tuple, list[dict]] = {}
    for e in entries:
        groups.setdefault(tuple(e.get(k, "") for k in by), []).append(e)
    costs = {id(e): prices.cost(e) for e in entries}
    grand_cost = sum(c for c in costs.values() if c)
    grand_tokens = sum(_int(e.get("input")) + _int(e.get("output")) for e in entries) or 1
    rows = []
    for key, es in groups.items():
        ok = [e for e in es if not e.get("error")]
        tot = {k: sum(_int(e.get(k)) for e in es) for k in ("input", "output", "cache_read", "cache_write", "reasoning")}
        cost = sum(costs[id(e)] or 0.0 for e in es)
        n_ok = len(ok) or 1
        rows.append({
            **dict(zip(by, key)), "calls": len(es), "errors": len(es) - len(ok),
            "retries": sum(1 for e in es if e.get("retry")),
            "retry_tokens": sum(_int(e.get("input")) + _int(e.get("output")) for e in es if e.get("retry")),
            "retry_cost": sum(costs[id(e)] or 0.0 for e in es if e.get("retry")),
            **tot, "total": tot["input"] + tot["output"],
            "audio_s": sum(float(e.get("audio_s") or 0) for e in es),
            "audio_out_s": sum(float(e.get("audio_out_s") or 0) for e in es),
            "avg_input": round(sum(_int(e.get("input")) for e in ok) / n_ok),
            "avg_output": round(sum(_int(e.get("output")) for e in ok) / n_ok),
            "p50_ms": _pct([_int(e.get("ms")) for e in ok], 0.5), "p95_ms": _pct([_int(e.get("ms")) for e in ok], 0.95),
            "cost": cost, "cost_unknown": sum(1 for e in es if costs[id(e)] is None),
            "share": cost / grand_cost if grand_cost else (tot["input"] + tot["output"]) / grand_tokens,
        })
    rows.sort(key=lambda r: (r["cost"], r["total"]), reverse=True)
    return rows

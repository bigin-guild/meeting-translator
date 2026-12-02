"""The AI providers used for meeting summaries and for the meeting's short translations (a sentence
misheard as the target language, a transcript line read again), and plain-HTTPS calls for the
non-Anthropic ones (no extra dependency). Anthropic is called with its SDK: in summary.py, and
anthropic_chat() below.

DeepSeek and OpenRouter speak the OpenAI chat-completions format, so they share its code path.
"""
from __future__ import annotations

import http.client
import json
import os
import urllib.error
import urllib.request
from dataclasses import dataclass, field

from . import usage


@dataclass(frozen=True)
class Provider:
    name: str             # shown in the app
    env: str              # API key environment variable (also the Credential Manager name)
    summary_model: str    # default model for meeting summaries: the best one
    kind: str             # "anthropic" | "openai" (chat completions) | "gemini"
    base_env: str = ""    # environment variable overriding the base URL (tests, proxies)
    base_url: str = ""
    # extra request fields that turn reasoning off, for the short translations (the meeting goes on)
    no_think: dict = field(default_factory=dict)


PROVIDERS = {
    "anthropic": Provider("Anthropic (Claude)", "ANTHROPIC_API_KEY", "claude-opus-5-5", "anthropic"),
    "openai": Provider("OpenAI (GPT)", "OPENAI_API_KEY", "gpt-5", "openai",
                       "OPENAI_BASE_URL", "https://api.openai.com/v1"),
    "gemini": Provider("Google (Gemini)", "GEMINI_API_KEY", "gemini-2.5-pro", "gemini",
                       "GEMINI_BASE_URL", "https://generativelanguage.googleapis.com/v1beta"),
    # deepseek-flash thinks by default; non-thinking mode answers a short translation much sooner
    "deepseek": Provider("DeepSeek", "DEEPSEEK_API_KEY", "deepseek-v4-pro", "openai",
                         "DEEPSEEK_BASE_URL", "https://api.deepseek.com",
                         no_think={"thinking": {"type": "disabled"}}),
    # one key for many vendors' models ("vendor/model"); reasoning off where the model allows it
    "openrouter": Provider("OpenRouter", "OPENROUTER_API_KEY", "anthropic/claude-opus-5.5", "openai",
                           "OPENROUTER_BASE_URL", "https://openrouter.ai/api/v1",
                           no_think={"reasoning": {"enabled": False}}),
}


def get(provider: str) -> Provider:
    if provider not in PROVIDERS:
        raise RuntimeError(f"Nhà cung cấp không hỗ trợ: {provider}")
    return PROVIDERS[provider]


def api_key(provider: str) -> str:
    return os.environ.get(get(provider).env, "")


class _BadRequest(Exception):
    pass


def chat(provider: str, system: str, user: str, key: str, model: str, timeout: float = 300,
         fast: bool = False) -> str:
    """One system + user turn, the reply's text. fast=True turns reasoning off where the provider
    supports it (a model that cannot run without it rejects that with a 400: then it is asked again
    with its default). Raises RuntimeError with a user-facing message."""
    p = _http_provider(provider)
    return _retry(p, fast, lambda extra: _metered(provider, model, lambda: _call(p, system, user, key, model,
                                                                               timeout, extra)))


def _metered(provider: str, model: str, call) -> str:
    """call() -> (text, token counts); the counts go to mt.usage, the text is returned."""
    with usage.Call(provider, model) as c:
        text, counts = call()
        c.tokens(counts)
    return text


def _usage_of(p: Provider, data: dict) -> dict | None:
    """The token counts in a response, if it has them."""
    if p.kind == "openai":
        return usage.from_openai(data["usage"]) if isinstance(data.get("usage"), dict) else None
    return usage.from_gemini(data["usageMetadata"]) if isinstance(data.get("usageMetadata"), dict) else None


def _http_provider(provider: str) -> Provider:
    p = get(provider)
    if p.kind == "anthropic":
        raise ValueError("Anthropic goes through the SDK (summary.py, anthropic_chat)")
    return p


def _retry(p: Provider, fast: bool, call):
    extra = p.no_think if fast else {}
    try:
        return call(extra)
    except _BadRequest as e:
        if not extra:
            raise RuntimeError(str(e)) from None
        try:
            return call({})  # the model must reason: ask again with its default
        except _BadRequest as e2:
            raise RuntimeError(str(e2)) from None


def _request(p: Provider, system: str, user: str, key: str, model: str, extra: dict) -> urllib.request.Request:
    base = os.environ.get(p.base_env, p.base_url).rstrip("/")
    if p.kind == "openai":
        url, headers = f"{base}/chat/completions", {"Authorization": f"Bearer {key}"}
        payload = {"model": model, "messages": [{"role": "system", "content": system},
                                                {"role": "user", "content": user}], **extra}
    else:
        url, headers = f"{base}/models/{model}:generateContent", {"x-goog-api-key": key}
        payload = {"system_instruction": {"parts": [{"text": system}]},
                   "contents": [{"role": "user", "parts": [{"text": user}]}], **extra}
    return urllib.request.Request(url, json.dumps(payload).encode("utf-8"),
                                  {"Content-Type": "application/json", **headers})


def _open(p: Provider, req: urllib.request.Request, model: str, timeout: float):
    """The open response; HTTP errors become RuntimeError in the user's words (_BadRequest for a 400)."""
    try:
        return urllib.request.urlopen(req, timeout=timeout)  # noqa: S310 - fixed https endpoints (or a test server)
    except urllib.error.HTTPError as e:
        try:
            err = json.loads(e.read().decode("utf-8")).get("error", {})
            detail = err.get("message", "") if isinstance(err, dict) else str(err)
        except (ValueError, AttributeError):
            detail = ""
        if e.code in (401, 403):
            raise RuntimeError(f"Khoá {p.name} không hợp lệ (tab Cài đặt).") from None
        if e.code == 402:
            raise RuntimeError(f"Tài khoản {p.name} đã hết tiền/credit.") from None
        if e.code == 429:
            raise RuntimeError(f"{p.name} đang giới hạn tần suất, thử lại sau ít phút.") from None
        if e.code == 404:
            raise RuntimeError(f"{p.name}: không tìm thấy model “{model}”, hoặc model không nhận loại yêu cầu "
                               "này (đổi ở tab Cài đặt).") from None
        msg = f"{p.name} lỗi {e.code}: {detail}".rstrip(": ")
        if e.code == 400:
            raise _BadRequest(msg) from None
        raise RuntimeError(msg) from None
    except (urllib.error.URLError, TimeoutError, OSError, http.client.HTTPException):
        raise RuntimeError(f"Không kết nối được {p.name} (kiểm tra mạng).") from None


def _text_of(p: Provider, data: dict) -> str:
    """The text in one response."""
    if isinstance(data.get("error"), dict):  # OpenRouter reports some upstream errors with a 200
        raise RuntimeError(f"{p.name} lỗi: {data['error'].get('message', '')}".rstrip(": "))
    try:
        if p.kind == "openai":
            choice = (data.get("choices") or [{}])[0]
            return (choice.get("message") or {}).get("content") or ""
        parts = ((data.get("candidates") or [{}])[0].get("content") or {}).get("parts") or []
        return "".join(part.get("text", "") for part in parts if not part.get("thought"))
    except (AttributeError, IndexError, TypeError):
        return ""


def _call(p: Provider, system: str, user: str, key: str, model: str, timeout: float,
          extra: dict) -> tuple[str, dict | None]:
    with _open(p, _request(p, system, user, key, model, extra), model, timeout) as r:
        try:
            data = json.loads(r.read().decode("utf-8"))
        except ValueError:
            data = {}
        except (TimeoutError, OSError, http.client.HTTPException):
            raise RuntimeError(f"Không kết nối được {p.name} (kiểm tra mạng).") from None
    data = data if isinstance(data, dict) else {}
    text = _text_of(p, data).strip()
    if not text:
        raise RuntimeError(f"{p.name} không trả về nội dung.")
    return text, _usage_of(p, data)


def glossary(terms: list[dict] | None) -> str:
    """The user's translation terms, to append to a system prompt ('' when there are none)."""
    if not terms:
        return ""
    lines = "\n".join(f"- {t['source']} → {t['target']}" if t["target"] != t["source"]
                      else f"- {t['source']} (keep as is)" for t in terms)
    return f"\n\nGlossary (use these translations):\n{lines}"


def anthropic_error(e: Exception) -> RuntimeError:
    """An Anthropic SDK error in the user's words."""
    import anthropic
    if isinstance(e, anthropic.AuthenticationError):
        return RuntimeError("Khoá Anthropic API không hợp lệ (tab Cài đặt).")
    if isinstance(e, anthropic.RateLimitError):
        return RuntimeError("Anthropic API đang giới hạn tần suất, thử lại sau ít phút.")
    if isinstance(e, anthropic.APITimeoutError):
        return RuntimeError("Anthropic API trả lời quá lâu, thử lại.")
    if isinstance(e, anthropic.APIStatusError):
        return RuntimeError(f"Anthropic API lỗi {e.status_code}: {e.message}")
    if isinstance(e, anthropic.APIConnectionError):
        return RuntimeError("Không kết nối được Anthropic API (kiểm tra mạng).")
    return RuntimeError(f"Anthropic API lỗi: {e}")


def anthropic_chat(system: str, user: str, api_key: str | None, model: str, timeout: float = 30.0) -> str:
    """A short translation by Claude, reasoning off (the meeting goes on). Raises RuntimeError with a
    user-facing message."""
    import anthropic  # only loaded when Anthropic is the provider
    opts = {"timeout": timeout, "max_retries": 1}
    client = anthropic.Anthropic(api_key=api_key, **opts) if api_key else anthropic.Anthropic(**opts)
    try:
        with usage.Call("anthropic", model) as meter:
            msg = client.messages.create(
                model=model,
                max_tokens=4096,
                system=system,
                thinking={"type": "disabled"},   # a translation needs no reasoning: answer as fast as possible
                output_config={"effort": "low"},
                messages=[{"role": "user", "content": user}],
            )
            meter.tokens(usage.from_anthropic(msg.usage), getattr(msg, "model", None))
    except anthropic.APIError as e:
        raise anthropic_error(e) from None
    if msg.stop_reason == "refusal":
        raise RuntimeError("Claude từ chối dịch đoạn này.")
    out = "".join(b.text for b in msg.content if b.type == "text").strip()
    if msg.stop_reason == "max_tokens":
        raise RuntimeError("Bản dịch bị cắt vì quá dài: chọn đoạn ngắn hơn.")
    return out

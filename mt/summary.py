"""Meeting minutes from a transcript, written by Claude (Anthropic API) or another provider (mt.llm)."""
from __future__ import annotations

import anthropic

from . import llm, usage

MODEL = llm.PROVIDERS["anthropic"].summary_model

# provider id -> (name shown, API key env var, default model). The model is editable in Settings.
PROVIDERS = {k: (p.name, p.env, p.summary_model) for k, p in llm.PROVIDERS.items()}

SYSTEM = """You write meeting minutes from a machine-translated meeting transcript.
Each entry has the original speech and its translation; "Tôi" is the user. The other participants are \
"Người 1", "Người 2"... (told apart by voice, which can be wrong; the numbers may start over when the \
transcript was restarted) or "Người khác" when unknown. Once their voice is measured a participant is \
labelled "Nam N" (a man) or "Nữ N" (a woman) instead: "Người 2", "Nam 2" and "Nữ 2" with the same number are \
ONE person (the label can change mid-meeting), so never count or list them as different people. When the \
transcript names a participant (a greeting, "Tung, do you have..."), you may use that name for the matching \
speaker number, but say when it is a guess.
Machine translation and speech recognition make mistakes: when an entry looks garbled, rely on the \
original-language line, and never invent facts, names, numbers or dates that are not in the transcript.

Write the minutes in Vietnamese, in Markdown, with these sections:
## Tóm tắt (3–6 bullet points)
## Quyết định (only decisions that were clearly made; write "Không có" if none)
## Việc cần làm (a table: Việc | Người phụ trách | Hạn; use "?" when the transcript does not say)
## Câu hỏi còn mở
## Điểm cần kiểm tra lại (places where the translation may be wrong and the meaning matters)
Keep it short and factual."""


def summarize(transcript: str, api_key: str | None = None, provider: str = "anthropic", model: str = "") -> str:
    """Returns the minutes as Markdown. Raises RuntimeError with a user-facing message."""
    if not transcript.strip():
        raise RuntimeError("Biên bản trống: chưa có câu nào được dịch.")
    if provider not in PROVIDERS:
        raise RuntimeError(f"Nhà cung cấp không hỗ trợ: {provider}")
    if provider == "anthropic":
        return _anthropic(transcript, api_key, model or MODEL)
    return llm.chat(provider, SYSTEM, f"<transcript>\n{transcript}\n</transcript>",
                    api_key or llm.api_key(provider), model or llm.PROVIDERS[provider].summary_model)


def _anthropic(transcript: str, api_key: str | None, model: str) -> str:
    client = anthropic.Anthropic(api_key=api_key) if api_key else anthropic.Anthropic()
    try:
        with usage.Call("anthropic", model) as meter, client.beta.messages.stream(
            model=model,
            max_tokens=16000,
            system=SYSTEM,
            output_config={"effort": "medium"},
            betas=["server-side-fallback-2026-07-01"],
            fallbacks="default",
            messages=[{"role": "user", "content": f"<transcript>\n{transcript}\n</transcript>"}],
        ) as stream:
            msg = stream.get_final_message()
            meter.tokens(usage.from_anthropic(msg.usage), getattr(msg, "model", None))
    except anthropic.AuthenticationError:
        raise RuntimeError("Khoá Anthropic API không hợp lệ (tab Cài đặt).") from None
    except anthropic.RateLimitError:
        raise RuntimeError("Anthropic API đang giới hạn tần suất, thử lại sau ít phút.") from None
    except anthropic.APIStatusError as e:
        raise RuntimeError(f"Anthropic API lỗi {e.status_code}: {e.message}") from None
    except anthropic.APIConnectionError:
        raise RuntimeError("Không kết nối được Anthropic API (kiểm tra mạng).") from None
    if msg.stop_reason == "refusal":
        raise RuntimeError("Claude từ chối tóm tắt nội dung này.")
    text = "".join(b.text for b in msg.content if b.type == "text").strip()
    if not text:
        raise RuntimeError("Claude không trả về nội dung.")
    if msg.stop_reason == "max_tokens":
        text += "\n\n_(Bản tóm tắt bị cắt vì quá dài.)_"
    return text


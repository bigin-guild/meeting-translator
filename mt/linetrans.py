"""One transcript line, translated into one of the speak direction's languages, to be read into the
meeting again (the live transcript window's language buttons, mt/transcriptwin.py).

A line that already holds the wanted language (its translation, or an original already said in it)
is used as it is: no AI call. Otherwise the AI translates the ORIGINAL (no second-hand translation of
a translation), with the line's existing translation given as a reference only: speech recognition
may have misheard a word of the original, and a sentence whose start was misheard was repaired in the
translation only (mt/mishear.py).

Model (REPLAY_ORDER): Claude Haiku 5.5 first, measured 2026-11-28 through OpenRouter on 10 meeting-like
sentences (ko/vi/en/zh): median 1.32 s (max 1.47), $0.000028 a sentence, all 10 right; gpt-5.6-luna
1.52 s, $0.000044; deepseek-v4.1-flash 1.10 s but put a glossary term into a sentence without it;
gemini-3.5-flash-lite 1.89 s, same mistake. (mt/mishear.py keeps gpt-5.6-luna for its harder task.)
Whatever the model replies is the translation (the app asks for nothing else): a reply on several lines
(a long paragraph) is read as one. An earlier check that took several lines for an explanation sent a
real meeting's paragraph to a second model (7.8 s instead of ~1.4 s).
Only the translation terms that occur in the line are sent: the whole list made models add a term the
sentence does not have.
"""
from __future__ import annotations

import os

from . import llm, mishear, usage

TIMEOUT_S = 8.0

REPLAY_ORDER = (
    ("anthropic", "claude-haiku-5-5"),
    ("openrouter", "anthropic/claude-haiku-5.5"),
    *mishear.FAST_ORDER,
)

SYSTEM = """You translate what one speaker said in a live meeting (a sentence or a paragraph) into {dst}. It was written down by \
speech recognition, so it may lack punctuation or have a misheard word: translate what the speaker \
most likely meant. Translate the ORIGINAL. A REFERENCE translation into another language may follow, \
made from the same speech: where the ORIGINAL makes no sense (words written in the wrong language, \
e.g. Vietnamese-looking syllables in a Korean sentence, because speech recognition took them for \
another language), follow the REFERENCE's meaning for that part; elsewhere the ORIGINAL decides. \
Reply with the {dst} translation only, on one line: never explain, no notes, no quotes, no original \
text."""

def ready_text(entry: dict, lang: str) -> str | None:
    """The line's text already in `lang` (its translation, or an original said in it), else None."""
    src, dst = entry.get("src") or "", entry.get("dst") or ""
    src_lang, dst_lang = entry.get("src_lang") or "", entry.get("dst_lang") or ""
    if dst and dst_lang == lang:
        return dst  # a "same" piece (already in the target language) is kept in dst too
    if src and src_lang == lang:
        return src
    return None


def source_text(entry: dict) -> str:
    """What to translate: the original as said, else the translation (an entry may hold only that).
    A line whose start was misheard (entry["repaired"], mt.mishear): its translation, which the AI made
    again from the whole sentence; the original's start is wrong words (tried 2026-11-28: given the
    repaired translation as a reference only, Haiku still translated the misheard words)."""
    src, dst = (entry.get("src") or "").strip(), (entry.get("dst") or "").strip()
    if entry.get("repaired") and dst:
        return dst
    return src or dst


def reference(entry: dict) -> tuple[str, str] | None:
    """The line's own translation (language code, text), when the original is what gets translated."""
    src, dst = (entry.get("src") or "").strip(), (entry.get("dst") or "").strip()
    lang = entry.get("dst_lang") or ""
    if src and dst and dst != src and lang not in ("", "orig") and not entry.get("repaired"):
        return lang, dst
    return None


def terms_in(text: str, terms: list[dict] | None) -> list[dict]:
    """The translation terms whose source occurs in the text (case does not matter)."""
    low = text.casefold()
    return [t for t in terms or [] if (t.get("source") or "").strip() and t["source"].strip().casefold() in low]


def pick(order=REPLAY_ORDER) -> tuple[str, str] | None:
    """(provider, model): the first in `order` with an API key."""
    for provider, model in order:
        if os.environ.get(llm.get(provider).env):
            return provider, model
    return None


def _call(provider: str, model: str, system: str, user: str, timeout: float) -> str:
    key = os.environ.get(llm.get(provider).env, "")
    if not key:
        raise RuntimeError(f"Chưa có khoá {llm.get(provider).name}.")
    if provider == "anthropic":
        return llm.anthropic_chat(system, user, key, model, timeout=timeout)
    return llm.chat(provider, system, user, key, model, timeout=timeout, fast=True)


def translate_line(text: str, dst: str, terms: list[dict] | None = None,
                   chosen: tuple[str, str] | None = None, timeout: float = TIMEOUT_S,
                   ref: tuple[str, str] | None = None) -> str:
    """text (the original) translated into dst (a language code). ref: (language, text) of the line's
    existing translation, as a reference. Blocking: call it off the Tk thread.
    Raises RuntimeError with a user-facing message (no key, network, empty reply)."""
    first = chosen or pick()
    if not first:
        raise RuntimeError("Chưa có khoá AI nào (OpenAI, OpenRouter, Gemini, Anthropic hoặc DeepSeek) để dịch "
                           "lại câu: nhập ở tab Cài đặt.")
    system = SYSTEM.format(dst=mishear.LANG_EN.get(dst, dst)) + llm.glossary(terms_in(text, terms))
    user = f"ORIGINAL: {text.strip()}"
    if ref and ref[1].strip() and ref[0] != dst:
        user += f"\nREFERENCE ({mishear.LANG_EN.get(ref[0], ref[0])}): {ref[1].strip()}"
    with usage.feature("line_replay"):
        out = _call(*first, system, user, timeout)
    out = " ".join(out.split()).strip().strip('"“”')  # several lines (a paragraph): read as one
    if not out:
        raise RuntimeError("AI không trả về bản dịch.")
    return out

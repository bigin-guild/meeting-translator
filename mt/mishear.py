"""Speech misheard as the target language: the AI translates the whole sentence again.

Soniox can take a sentence's first few words for the target language when the speaker turns to
another one mid-conversation (Korean right after Vietnamese: 아침에 메일 heard as "À, chị mê mấy"):
speech in the target language is not translated, so those words are lost, and only the rest of the
sentence is translated. mt.soniox notices it (a short run of target-language words directly
followed by the same speaker's words in another language, in one utterance) and asks `fix` for a
translation of the whole sentence, the misheard start rebuilt from how it sounds.

The provider is the fastest one with an API key (FAST_ORDER, measured on the misheard sentences of
a real meeting): the rest's translation is held until it comes (soniox.MISHEAR_TIMEOUT_S at most).
"""
from __future__ import annotations

import os

from . import llm, usage

TIMEOUT_S = 2.5  # the HTTP request's: mt.soniox stops waiting at MISHEAR_TIMEOUT_S (2 s), this ends the call soon after

# (provider, model): the first with a key is used. Measured through OpenRouter on 6 misheard
# sentences (2026-11-28): gpt-5.6-luna median 1.7 s and the best rebuilds (아침에 메일 -> "Sáng nay tôi
# đã gửi email"), gemini-3.5-flash-lite 1.8 s, claude-haiku-5.5 2.0 s (and it explained instead of
# only translating). The providers themselves were not measured: ranked like their models.
FAST_ORDER = (
    ("openai", "gpt-5.6-luna"),
    ("openrouter", "openai/gpt-5.6-luna"),
    ("gemini", "gemini-3.5-flash-lite"),
    ("anthropic", "claude-haiku-5-5"),
    ("deepseek", "deepseek-flash"),
)

LANG_EN = {"vi": "Vietnamese", "en": "English", "ja": "Japanese", "ko": "Korean", "zh": "Chinese",
           "fr": "French", "de": "German", "es": "Spanish", "th": "Thai", "id": "Indonesian"}

SYSTEM = """You translate live meeting speech. Speech recognition wrote down one utterance in two \
parts. The START was taken for {dst} by mistake: it was really said in {langs}, so it is written in \
{dst} spelling that only sounds like what was said (e.g. Korean 아침에 메일 written as "À, chị mê mấy"). \
The REST was recognized correctly, and so was the BEFORE that comes first, when there is one.

Rebuild what the speaker most likely said from how the START sounds and what the REST says, then \
translate the whole utterance into {dst}. If the START really is {dst} words that make sense \
before the REST, keep their meaning. Reply with the {dst} translation only, on one line: never \
explain, no notes, no quotes, no original text."""


def pick() -> tuple[str, str] | None:
    """(provider, model) of the fastest provider with an API key, None when there is none."""
    for provider, model in FAST_ORDER:
        if os.environ.get(llm.get(provider).env):
            return provider, model
    return None


def prompt(before: str, head: str, rest: str, langs: list[str], dst: str) -> tuple[str, str]:
    names = [LANG_EN.get(c, c) for c in langs if c and c != dst] or ["another language"]
    system = SYSTEM.format(dst=LANG_EN.get(dst, dst), langs=" or ".join(dict.fromkeys(names)))
    user = f"START: {head.strip()}\nREST: {rest.strip()}"
    return system, (f"BEFORE: {before.strip()}\n" if before.strip() else "") + user


def fix(before: str, head: str, rest: str, langs: list[str], dst: str, provider: str, model: str,
        timeout: float = TIMEOUT_S) -> str:
    """The translation of the whole utterance (soniox.Repair, with the provider chosen).
    Raises RuntimeError (no key, network, empty reply)."""
    system, user = prompt(before, head, rest, langs, dst)
    key = os.environ.get(llm.get(provider).env, "")
    if not key:
        raise RuntimeError(f"Chưa có khoá {llm.get(provider).name}.")
    with usage.feature("mishear"):
        if provider == "anthropic":
            out = llm.anthropic_chat(system, user, key, model, timeout=timeout)
        else:
            out = llm.chat(provider, system, user, key, model, timeout=timeout, fast=True)
    out = " ".join(out.split()).strip().strip('"“”')
    if not out:
        raise RuntimeError("AI không trả về bản dịch.")
    return out

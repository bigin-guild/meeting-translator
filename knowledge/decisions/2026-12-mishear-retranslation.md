---
type: decision
title: AI retranslation of misheard-language sentences
description: When meeting sentences go to an LLM to fix Soniox's wrong-language hearing, and the limits.
tags: [llm, privacy, engine]
updated: 2026-12-03
---

# Mishear retranslation

Status: accepted.

## Context
Soniox sometimes hears the start of a sentence as the target language, and the translation comes out wrong.

## Decision
`mt/mishear.py` sends such sentences to an AI for retranslation. A sentence is held for at most 2 s (`MISHEAR_TIMEOUT_S`); on timeout or error, Soniox's translation is used. A settings toggle turns it off.

## Alternatives considered
Accepting Soniox's translation as is: simpler, but wrong-language sentences get read into the meeting.

## Consequences
- Besides line replay and the summary, this is the only point where meeting text goes to an LLM. With the toggle off, no meeting sentence goes to an AI.
- **New AI features that send meeting text need their own toggle and a docs note.**
- Meeting text is written to disk (`logs\mishear.log`) only when Raw log or Save audio is on.

Sources: docs/user-guide.md, mt/mishear.py.

## Related
- [2026-12-credential-storage.md](2026-12-credential-storage.md)

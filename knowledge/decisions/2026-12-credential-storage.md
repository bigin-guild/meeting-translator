---
type: decision
title: API keys live in Windows Credential Manager; .env is an override
description: Where API keys are stored, how they're loaded, and what must never contain them.
tags: [security, keys, sensitive]
updated: 2026-12-03
---

# API keys live in Windows Credential Manager

Status: accepted.

## Context
Users paste keys (Soniox, plus optional OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter) into a packaged app that has no config-file workflow.

## Decision
- Keys are stored by `mt/keystore.py` in Credential Manager under the prefix `MeetingTranslator/`, never in settings.json.
- At start-up they are loaded into `os.environ` only when the variable is missing, so a `.env` file wins (for development and the CLI).
- All providers read keys from `os.environ` (mt/llm.py, mt/mishear.py, mt/linetrans.py).

## Alternatives considered
Keys in settings.json, or a `.env` beside the exe: plain-text secrets in files users share or back up.

## Consequences
- Keys survive uninstall.
- Settings, logs and notes in `%APPDATA%\MeetingTranslator` hold meeting content but never keys.
- **Never log or serialise `os.environ`. Never add keys to settings.json, profiles, raw `.jsonl` logs or tests.**
- `.env` is git-ignored; `.env.example` holds placeholders only. main.py and app.py each parse `.env` on their own.
- Meeting audio and text go to third-party services; users should check their NDA (README Limitations).

Sources: mt/keystore.py, app.py (key loading), README, docs/user-guide.md.

## Related
- [../conventions/error-handling-and-logging.md](../conventions/error-handling-and-logging.md)

---
type: decision
title: API keys live in Windows Credential Manager; .env is an override
description: Where API keys are stored, how they're loaded, and what must never contain them.
tags: [security, keys, sensitive]
updated: 2026-12-10
---

# API keys live in Windows Credential Manager

Status: accepted.

## Context
Users paste keys (Soniox, plus optional OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter) into a packaged app that has no config-file workflow.

## Decision
- Keys are stored by `mt/keystore.py` in Credential Manager under the prefix `MeetingTranslator/`, never in settings.json.
- At start-up they are loaded into `os.environ` only when the variable is missing, so a `.env` file wins (for development and the CLI).
- All providers read keys from `os.environ` (mt/llm.py, mt/mishear.py, mt/linetrans.py).
- The Rust port reads and writes the same entries: `mt_platform::WinKeyStore` (`crates/mt-platform/src/win/keys.rs`) calls the Credential Manager API directly with Python's fields (target `MeetingTranslator/<NAME>`, generic, local-machine persistence, user name `<NAME>`, UTF-8 blob), so either app reads keys the other saved. `mt_platform::load_into_env` fills only variables that are missing or empty and refuses a stored value with NUL. Not `keyring`: its Windows defaults (UTF-16 blob, `user.service` target, enterprise persistence) differ from Python's entry.
- The desktop app (`apps/desktop/src-tauri/src/keys.rs`) loads at start-up in `main`, before any thread: the `.env` beside the exe, the `.env` beside settings.json (`mt_core::dotenv`, the parser `mt-cli` shares), then the store for each key still missing or empty, a store error told by the key's name only. It loops over the store itself rather than through `load_into_env` (kept for its callers), because one unreadable entry must not stop the keys after it. A key must be visible ASCII, since it travels in an HTTP header. The keys this run uses live in a `KeyRing` (the Soniox session and the AI calls read it), so saving a key never calls `set_var` on a running app. A key is saved only after its service accepted it (`mt_engine::key_check`: a list call, the key in a header; Gemini's 400 counts as a refusal only when it says `API_KEY_INVALID`); the window gets back only whether a key is there.
- Credential Manager can lose an entry written while another thread of the same process writes or deletes one (seen about 1 run in 3 with 8 threads), so `WinKeyStore` takes a process-wide lock around every call. Two processes (the Python and Rust apps) saving at the same moment are not covered.
- Rust tests touch only fake entries `MeetingTranslator/MT_RUST_TEST_DELETE_ME*` and delete them, even on failure.

## Alternatives considered
Keys in settings.json, or a `.env` beside the exe: plain-text secrets in files users share or back up.

## Consequences
- Keys survive uninstall.
- Settings, logs and notes in `%APPDATA%\MeetingTranslator` hold meeting content but never keys.
- **Never log or serialise `os.environ`. Never add keys to settings.json, profiles, raw `.jsonl` logs or tests.**
- `.env` is git-ignored; `.env.example` holds placeholders only. main.py and app.py each parse `.env` on their own.
- Meeting audio and text go to third-party services; users should check their NDA (README Limitations).

Sources: mt/keystore.py, crates/mt-platform/src/keys.rs, apps/desktop/src-tauri/src/keys.rs, crates/mt-platform/src/win/keys.rs, app.py (key loading), README, docs/user-guide.md.

## Related
- [../conventions/error-handling-and-logging.md](../conventions/error-handling-and-logging.md)

---
type: decision
title: Soniox is the desktop engine; OpenAI realtime is CLI-only and excluded from the build
description: Why the app uses the Soniox cascade, and why mt.openai_rt never ships.
tags: [engine, soniox, openai, packaging]
updated: 2026-12-03
---

# Soniox is the desktop engine; OpenAI realtime is CLI-only

Status: accepted (recorded from the docs at setup; rationale for the build exclusion is inferred).

## Context
There are two engines. `mt/soniox.py` does STT and translation over one WebSocket, then separate TTS. `mt/openai_rt.py` is a single speech-to-speech model. For 10 minutes of speech, OpenAI cost about $0.34 and Soniox STT plus translation about $0.03 (TTS extra).

## Decision
The desktop app (app.py → mt/session.py) uses Soniox only. OpenAI is reachable only through `python main.py … --engine openai`, for comparison. PyInstaller excludes `mt.openai_rt` (build.bat `--exclude-module`, and `excludes` in MeetingTranslator.spec).

## Why Soniox
- Only final text is read, sentence by sentence, so the app can filter fillers, run the echo guard and mishear retranslation, and pick a voice per speaker before playback.
- Glossary support (context.terms / translation_terms); OpenAI has none.
- Selectable and cloned voices; OpenAI follows the speaker's voice.
- Diarization and per-token timestamps, which feed pitch, the echo guard and the transcript.
- Mixed Vietnamese/English is handled with language_hints; OpenAI may stutter or stay silent on the English parts.

## Alternatives considered
OpenAI gpt-realtime-translate as the desktop engine: lower lag, but costs about 10× more and can't do any of the pre-playback steps above.

## Consequences
- The voice lags a few seconds (it waits for a sentence end, plus TTS).
- No auto-reconnect; a Soniox stream is limited to 300 minutes.
- Any new pre-playback feature works only on the Soniox path.
- The GUI must never import `mt.openai_rt` (the packaged build would break). Check with `grep -n openai_rt app.py mt/session.py`, which must print nothing. Change the exclusion in build.bat and the spec together.

Sources: README, docs/user-guide.md ("Comparing the engines", "Engine details"), docs/soniox-pipeline.md, build.bat, MeetingTranslator.spec.

## Related
- [../gotchas/soniox-limits-and-latency.md](../gotchas/soniox-limits-and-latency.md)
- [../gotchas/pyinstaller-packaging.md](../gotchas/pyinstaller-packaging.md)

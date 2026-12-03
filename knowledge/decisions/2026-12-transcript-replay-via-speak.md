---
type: decision
title: Live transcript replays a line through the speak direction
description: How any transcript line is translated by AI and read into the meeting, and its constraints.
tags: [transcript, tts, llm]
updated: 2026-12-03
---

# Transcript replay through the speak direction

Status: accepted.

## Context
Users want to translate any line in the live transcript and read it into the meeting.

## Decision
The live transcript replays a line through the SPEAK direction's TTS and main voice, using an AI line translator (`mt/linetrans.py`: Haiku first, then the `FAST_ORDER` fallback). It opens no extra TTS connection or audio device.

## Alternatives considered
A separate TTS connection or device for replays: more connections, more latency, and more device routing.

## Consequences
- The speak target language must be restored after a replay.
- The minutes `.md` format changes only by an added "Replayed XX: …" note.
- `linetrans.translate_line` sends the source, the existing translation as a reference, and only the glossary terms that occur in the sentence. It reuses `dst` when the language already matches.

Sources: docs/goals/transcript-live.md, docs/user-guide.md ("Live transcript").

## Related
- [../gotchas/soniox-limits-and-latency.md](../gotchas/soniox-limits-and-latency.md)

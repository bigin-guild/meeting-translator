---
type: decision
title: Capture meeting audio per process, not whole-device loopback
description: Why the app records the meeting app's own audio, and its fallbacks.
tags: [audio, capture, windows]
updated: 2026-12-03
---

# Capture meeting audio per process

Status: accepted.

## Context
Whole-device loopback also records the app's own translated voice, which would then be translated again.

## Decision
- `mt/proc_capture.py` (ctypes, WASAPI process loopback) records the meeting app's already-mixed audio. The default is "all system audio except our own voice". Plain loopback is offered only on Windows without per-process capture.
- Fallbacks:
  - New Teams call audio is silent under per-process capture. The app detects this after a few seconds and switches to the default speakers.
  - On the fallback path, `mt/echo.py` subtracts the app's own just-played audio (`Player.echo_ref`).
  - Cable mode ("Through a virtual cable") routes apps to the cable via `mt/approute.py`. A restore file (`route_restore.json`) is written BEFORE each change and replayed on the next launch after a crash.

## Alternatives considered
Whole-device loopback only: simpler, but it hears the app's own voice.

## Consequences
- Needs Windows 10 build 20348 or later.
- The capture is one mixed channel, so overlapping voices can't be separated (docs/soniox-pipeline.md, section 2).
- Volume and route changes must always be restorable after a crash, and restored on stop, pause, quit and source change.

Sources: README, docs/user-guide.md, docs/soniox-pipeline.md, mt/proc_capture.py, mt/approute.py, mt/echo.py, mt/volume.py.

## Related
- [../gotchas/process-loopback-silence-fallback.md](../gotchas/process-loopback-silence-fallback.md)
- [../gotchas/echo-and-feedback-loops.md](../gotchas/echo-and-feedback-loops.md)

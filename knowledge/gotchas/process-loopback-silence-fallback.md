---
type: gotcha
title: Silent per-process capture and the loopback fallback
description: Why per-process capture can hear nothing (new Teams), and how the tuned fallback threshold works.
tags: [audio, capture, windows]
updated: 2026-12-03
---

# Silent per-process capture and the loopback fallback

## Symptom
- No meeting audio is translated, although the Volume Mixer shows the app playing.
- Or the app wrongly falls back to the speakers and hears its own voice.

## Cause
WASAPI process loopback (Windows 10 build 20348+, ctypes, `mt/proc_capture.py`) returns silence for some streams, such as new Teams call audio. `with_fallback` in mt/session.py switches to the speaker loopback after `need` = 3 consecutive 1 s silent checks. On that path the echo subtraction covers the app's own voice.

## Fix
- `CAPTURE_SILENT` was 0.003 on the raw capture. With "Giọng gốc" (original voice) at 25%, a quiet YouTube stretch measured about 0.001 raw (logs of 2026-11-29) and was mistaken for a hidden stream. It is now 0.001, judged after undoing the app's own gain. `APP_AUDIBLE` = 0.03.
- Change these thresholds only with new measurements from real logs.
- WASAPI loopback emits nothing while the system is silent, so `capture()` fills the gaps with silence (mt/audio.py). Both capture APIs must look like a continuous stream.

## How to detect early
`python tools/probe_app_audio.py <seconds> <exe>` shows what the app hears from a process.

## Related
- [../decisions/2026-12-audio-capture-per-process.md](../decisions/2026-12-audio-capture-per-process.md)
- [echo-and-feedback-loops.md](echo-and-feedback-loops.md)

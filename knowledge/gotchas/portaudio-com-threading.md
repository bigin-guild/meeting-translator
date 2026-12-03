---
type: gotcha
title: PortAudio init and COM apartments across threads
description: Why audio can crash or fail when PyAudio or WASAPI is touched from the wrong thread.
tags: [audio, threading, windows]
updated: 2026-12-03
---

# PortAudio init and COM apartments across threads

## Symptom
- The whole app crashes with an access violation inside `PyAudio()`.
- A device opened from one thread fails on another with "Unanticipated host error" (-9999).
- Tk `askdirectory` never shows and the app hangs.

## Cause
`Pa_Initialize` and `Pa_Terminate` are not thread-safe, and Start opens several devices at once from worker threads. Mixed COM apartment modes (STA on the Tk thread, MTA on workers) also break device reuse.

## Fix
- Create PyAudio only through `_new_pa()` and end it only through `_end_pa()`; both take `_PA_LOCK` (mt/audio.py, near the top).
- Call `com_init()` on any new thread that touches WASAPI.
- Open audio streams on worker threads only. The Tk main thread stays STA; workers join MTA. Never switch the Tk thread to MTA.

## How to detect early
`test_portaudio_threads` in tests/app_test.py. It skips on a machine without a mic or output device, and earlier notes record it failing on one audio setup (docs/goals/transcript-live.progress.md).

## Related
- [../conventions/threading-and-async.md](../conventions/threading-and-async.md)

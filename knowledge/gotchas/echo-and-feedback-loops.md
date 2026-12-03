---
type: gotcha
title: Echo and feedback loops
description: How the translated voice or meeting audio loops back into capture, and the three guards against it.
tags: [audio, echo]
updated: 2026-12-03
---

# Echo and feedback loops

## Symptom
- The app's own translated voice gets translated again.
- The speak direction transcribes the meeting heard through the mic.
- "Tôi" lines duplicate meeting text.

## Cause
The voice plays on a device the capture listens to, and the mic hears the speakers.

## Fix: three separate guards, keep all of them
- **Audio level:** `mt/echo.py` `Reference` + `cancel_echo` subtracts exactly what the Player played. `Player.echo_ref` is set in mt/audio.py and wired in mt/session.py. If you change mixing, tempo or tracks, `echo_ref` must still receive exactly the audio that was played.
- **Text level:** `mt/echoguard.py` (`EchoGate`, `EchoGuard`) drops speak-direction phrases that the listen direction heard at the same time. The test is overlapping speaking time, not text similarity alone. Dropped phrases emit an "echo" event that is neither spoken nor written.
- **Self-echo:** mt/session.py tags phrases the app itself just read (`SELF_ECHO_KEEP_S` = 15 s) as `same_echo` (raw log only).
- Speak ("Me") lines wait about 2 s for the echo check before they are written (`ECHO_WAIT_S` in mt/transcript.py). Don't bypass it.

## How to detect early
`echo_ref` receiving the mixed two-voice audio (overlap voices) is verified only in tests, not on real speakers (docs/goals/overlap-voices.progress.md). Treat that path as unverified.

## Related
- [../decisions/2026-12-echo-guard.md](../decisions/2026-12-echo-guard.md)
- [process-loopback-silence-fallback.md](process-loopback-silence-fallback.md)

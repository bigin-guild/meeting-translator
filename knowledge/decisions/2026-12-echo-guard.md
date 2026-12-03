---
type: decision
title: Echo guard drops mic sentences that repeat meeting speech
description: How the speak direction avoids reading meeting audio back into the meeting.
tags: [audio, echo]
updated: 2026-12-03
---

# Echo guard

Status: accepted.

## Context
Without a headset, the mic picks up meeting audio from the speakers, which would be translated and read back into the meeting.

## Decision
`mt/echoguard.py` compares words AND speaking time (Soniox audio timestamps). A mic sentence is dropped only when its words match and it was spoken while the meeting side was speaking. There is no audio echo cancellation on the mic path.

## Alternatives considered
Audio echo cancellation on the mic: heavier, and the speaker-side reference isn't always available.

## Consequences
- Own sentences and speak captions are delayed about 1–2 s; live transcript "Me" lines about 2 s (`ECHO_WAIT_S` in mt/transcript.py). Don't bypass the wait.
- An answer that repeats a question's words is kept, because the timing doesn't overlap.
- Badly misrecognised echo can still pass (measured: 88 → 20 "Me" entries).
- The user is warned once per session.

Sources: docs/user-guide.md, mt/echoguard.py, mt/transcript.py.

## Related
- [../gotchas/echo-and-feedback-loops.md](../gotchas/echo-and-feedback-loops.md)

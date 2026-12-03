---
type: decision
title: Overlap voices are limited to two and off by default
description: Why overlapping translated voices exist, their limits, and why they're off by default.
tags: [engine, tts, overlap]
updated: 2026-12-03
---

# Overlap voices: two voices, off by default

Status: accepted (2026-12-01, per docs/goals/overlap-voices.progress.md).

## Context
When the speaker changes, the next person's translation waits behind the previous voice. Measured: 36% of speaker changes save at least 1 s with overlap (30% with the 2-sentence guard). The worst-case sensitivity was 24%, close to the 20% threshold. Two voices overlap only about 1.7% of voiced time.

## Decision
- At most 2 simultaneous voices (`MAX_VOICES=2`), only for speakers with at least 2 sentences read (`MIN_SENTENCES=2`).
- Left/right pan; the older voice is ducked to 60% (`DUCK=0.6`).
- The switch is off by default until real-meeting criteria pass.

## Alternatives considered
Three voices: measured to add nothing.

## Consequences
- **With the switch off, behaviour must stay identical to before.**
- Soniox can split one person into two speakers, which then sound like two voices.
- `echo_ref` must receive the mixed two-voice audio; verified in tests only.

Sources: docs/goals/overlap-voices.md, docs/goals/overlap-voices.report.md.

## Related
- [../gotchas/soniox-limits-and-latency.md](../gotchas/soniox-limits-and-latency.md)
- [../gotchas/echo-and-feedback-loops.md](../gotchas/echo-and-feedback-loops.md)

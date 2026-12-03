---
type: gotcha
title: Soniox limits and latency pitfalls
description: API limits, measured latencies and traps in the Soniox and AI translation paths.
tags: [engine, soniox, latency, llm]
updated: 2026-12-03
---

# Soniox limits and latency pitfalls

## Symptom
Translation stops in a long meeting, the first sentence is slow, one person sounds like two voices, or an AI line translation adds words.

## Cause and fix
- A Soniox stream lasts at most 300 minutes, and there is no automatic reconnect after a network drop. A long meeting needs a manual restart.
- `ENDPOINT_DELAY_MS` defaults to 1500 (valid 500..3000; the API default is 2000). Override it with env `SONIOX_ENDPOINT_DELAY_MS`.
- A new TTS connection costs 1.4–1.9 s on its first sentence, against 0.5–0.7 s afterwards. Keep the warm connections: `_Tracks.warm` pre-opens track 1, and `Session.replay_tts` keeps one warm.
- Soniox sometimes splits one person into two speakers, so overlap voices can sound like two people. Overlap stays off by default until it passes the real-meeting criteria.
- Overlap voices: a voice holds a slot only while that same person still has sentences queued (counted per person, not per busy slot). Bump the connection generation counter when the language changes.
- AI line translation: Haiku comes first in `linetrans.REPLAY_ORDER`. DeepSeek and Gemini inserted glossary terms that weren't in the sentence, so only terms that occur in the sentence are sent.
- With source "auto", Soniox returns `translation_status: "none"` for speech already in the target language. The speak direction with TTS needs text in the target language, so handle that case.

## How to detect early
`python tests/mock_test.py` for the message flow. Latency figures come from real-meeting logs (docs/goals/*.progress.md).

## Related
- [../decisions/2026-12-engine-soniox-vs-openai.md](../decisions/2026-12-engine-soniox-vs-openai.md)
- [../decisions/2026-12-overlap-voices-default-off.md](../decisions/2026-12-overlap-voices-default-off.md)

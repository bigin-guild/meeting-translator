---
paths:
  - "mt/soniox.py"
  - "mt/openai_rt.py"
  - "mt/text.py"
  - "mt/fillers.py"
  - "mt/pitch.py"
  - "mt/pace.py"
---

# Engine rules

- Soniox is the only engine the GUI uses; `mt/openai_rt.py` is CLI-only and excluded from the build. Never import it from app code — why: [engine decision](../../knowledge/decisions/2026-12-engine-soniox-vs-openai.md)
- Speak only FINAL translated text; partials are for captions only — [docs/soniox-pipeline.md](../../docs/soniox-pipeline.md)
- Token order is source, its translation, next source. `speaker` is per token and stable only within one connection.
- Event names (`src`, `dst`, `*_partial`, `same`, `same_partial`, `pause`, `endpoint`, `fin`, `speaker`, `dst_speaker`) are read by app.py, captions, transcript and the raw log: renaming or adding one means updating every consumer, and `docs/parity/events.md` with `mt_core::events` (`python tests/golden_test.py` fails on a kind the table lacks).
- Flush timings, `ENDPOINT_DELAY_MS` (1500) and `PAUSE_BREAK_MS` (600, not yet validated) were tuned from logs: re-measure before changing — [Soniox limits](../../knowledge/gotchas/soniox-limits-and-latency.md)
- `_Relay` reconnects on a language change and adds `base_ms` to token times; voice and speaker state reset per connection.
- With overlap voices off, behaviour must stay identical to before — [overlap decision](../../knowledge/decisions/2026-12-overlap-voices-default-off.md)
- Keep warm TTS connections (`_Tracks.warm`, `Session.replay_tts`): a cold one costs about 1.5 s.
- Engines never import tkinter or app — [module layering](../../knowledge/conventions/module-layering.md)
- Run `python tests/mock_test.py` after any change here.

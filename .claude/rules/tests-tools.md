---
paths:
  - "tests/**"
  - "tools/**"
---

# Tests and tools rules

- Tests are plain scripts with bare asserts and a hand-rolled runner; add `def test_x():` to tests/app_test.py and it runs automatically — why: [test style](../../knowledge/conventions/testing.md)
- Verify runs `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`; lint adds `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- `tests/smoke_test.py` calls the real Soniox API (~$0.01) with a real key: never run it in verify or without the user's go-ahead.
- Raise `Skip` when the machine lacks hardware (VB-Cable, mic, display); never turn a skip into a pass.
- Use fake websocket servers, not mocks; copy `test_speak_switch_language`, `test_speak_replay_line` or `test_voice_per_speaker`.
- Real-meeting logs and WAVs hold meeting content: never commit tool output from them or put meeting text in reports.
- `tools/measure_overlap.py calibrate` spends real money (~$0.015); ask first.
- `tests/golden_test.py` checks the parity goldens in `tests/golden/` against the Python modules; `--write <module> <baseline>` regenerates one module's file (`text`, `fillers`, `events`, `pace`, `stretch`, `resample`, `levels`, `player`, `captions`, `transcript`, `soniox`, `soniox_client`, `soniox_tts`, `soniox_speak`, `soniox_relay`, `voices`, `cli`, `echoguard`, `pitch`, `echo`, `devices`, `hotkeys`, `openai_rt`, `display`, `device_list`, `settings`, `usage`, `volume`, `llm`; tier 2, event replay: [docs/parity/replay.md](../../docs/parity/replay.md); tier 3, protocol against a fake server on 127.0.0.1: [docs/parity/protocol.md](../../docs/parity/protocol.md)); under the recorded label it may only add cases, and a new label is given only when the parity baseline moves by a recorded decision, never to make a Rust test pass.
- Tier-4 (audio) goldens keep raw little-endian sample files (int16, or float32/float64 for float outputs) in `tests/golden/audio/<module>/` under a size budget and the tolerance as a constant in the Rust test: [tier 4](../../docs/parity/audio.md).
- Known failures and skips on this machine are listed in `.sdlc/baseline.md`.

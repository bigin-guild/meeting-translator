---
type: convention
title: Test style
description: How tests are written and run (plain scripts, bare asserts, no pytest).
tags: [tests]
updated: 2026-12-03
---

# Test style

- Tests are scripts run directly: `python tests/mock_test.py`, `tests/pace_test.py`, `tests/app_test.py`. `tests/smoke_test.py` calls real paid APIs (~$0.01) and is not part of verify.
- The Rust workspace (`crates/`, `apps/`) is tested with `cargo test --workspace`, after the Python scripts; lint runs `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- Bootstrap: `sys.path.insert(0, str(ROOT))` (and tests/); the imports after it carry `# noqa: E402`.
- Isolation: app_test sets `os.environ["MT_USAGE_PATH"]` to a temp file before importing mt, and writes files under `tempfile.mkdtemp()`.
- Assertions: bare `assert` with a message that shows the value (`assert x == [...], x`). Floats compare with `abs(a-b) < eps`. Inline comments explain each case.
- Functions are `test_<thing>()` with no arguments. **To add a test, write `def test_x():` in tests/app_test.py.** All three scripts end in `sys.exit(run(globals()))` from `tests/runner.py`: it runs the `test_*` functions in file order, prints `ok` / `skip` / `FAILED name`, keeps going after a failure, ends with a pytest-style summary (`1 failed, 114 passed, 4 skipped in 52.10s`) and exits 1 if anything failed. Keep that format: sdlc's `ship.py --waive-baseline` reads it to match failures to `.sdlc/baseline.md`.
- `Skip` (from `tests/runner.py`) is raised when the machine lacks something ("not Windows", "VB-Cable not installed", "no display", "no mic or output device"). Skips are reported, never counted as passes.
- Fakes, not mocks: `FakeStream` (pace_test), and fake Soniox websocket servers (mock_test, app_test). Patterns to copy: `test_speak_switch_language`, `test_speak_replay_line`, `test_voice_per_speaker`.
- GUI tests create real Tk windows briefly (`test_gui_smoke`) and skip without a display. Window-geometry tests depend on the display's size and font scaling: place a window so the asserted geometry fits on any screen (e.g. relative to `winfo_screenheight()`), not at fixed coordinates.

## Related
- [../gotchas/portaudio-com-threading.md](../gotchas/portaudio-com-threading.md)

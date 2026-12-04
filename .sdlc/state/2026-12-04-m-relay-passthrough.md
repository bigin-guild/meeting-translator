# 2026-12-04-m-relay-passthrough
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-relay-passthrough.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: ea85363
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: ea85363 tree a44b957475e14c4565f35841e21e8ac47ae1311f
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, because one platform module pair and its tests fit one session

## Handoff
- Python source: mt/audio.py:384-455 (Passthrough) and 458-666 (Relay) at tag python-baseline-2026-12-03; unchanged on main
- Level stages: mt_dsp::{Gate (returns f64), VoiceGate, AutoLevel, OwnVoice} (C12); FloatStream made public for per-channel float32 resampling
- Runner threads: one input thread (InputStream::read, empty after ~50 ms) and one output thread (OutputStream::write blocks); core under one Mutex; closed/level/own read outside the lock
- FakeAudio outputs sleep frames/rate per write so the output thread does not spin; fake inputs fail once their fed blocks run out (the input thread then ends)
- This machine has no mic and no VB-Cable: relay_wasapi skips; its red was recorded with a temporary todo!() in Wasapi::devices

## Tasks
1. **InputStream and AudioCapture::input for Wasapi, FakeAudio, NotSupported; FakeAudio input feed, default override, outputs log, paced writes** — AC-004 AC-006 AC-007 AC-008
   - Files: `crates/mt-platform/src/audio.rs`, `crates/mt-platform/src/win.rs`, `crates/mt-platform/src/fake.rs`, `crates/mt-platform/src/fake/audio.rs`, `crates/mt-platform/src/unsupported.rs`
2. **PassthroughCore and Passthrough** — AC-001 AC-002 AC-003 AC-004 AC-008
   - Files: `crates/mt-platform/src/passthrough.rs`, `crates/mt-platform/tests/passthrough.rs`
3. **RelayCore, Relay, follow_default** — AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-platform/src/relay.rs`, `crates/mt-platform/tests/relay.rs`, `crates/mt-platform/tests/relay_wasapi.rs`
4. **Exports and FloatStream visibility** — AC-001 AC-005
   - Files: `crates/mt-platform/src/lib.rs`, `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/src/resample.rs`
5. **Parity map rows** — AC-005
   - Files: `docs/parity/python-tests.md`

## Public Surface
- export `mt_platform::{InputStream, AudioCapture::input}` — AC-004
- export `mt_platform::{Passthrough, PassthroughCore, Closed}` — AC-001
- export `mt_platform::{Relay, RelayCore, Followed, Level, RaiseOwn}` — AC-005
- export `mt_dsp::FloatStream` — AC-005
- export `mt_platform::fake::FakeAudio::{set_input_format, feed_input, set_default_output, outputs}` — AC-007

## Test lock
- `crates/mt-platform/tests/passthrough.rs` sha256:0c299a02e1f887934ef5e9c292cc9b02171a3f789d368cf16d9691bc1b67f951
- `crates/mt-platform/tests/relay.rs` sha256:450b5a0407f8253835cc176c7408e150b1f7311d5401822174038f4ea57c3941
- `crates/mt-platform/tests/relay_wasapi.rs` sha256:3bcdba845c42a5480fe030e791e01a783ad8789ffbf56dae2e0a4aef992ee3d4

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 AC-008 red recorded with a temporary todo!() in Wasapi::devices for the run (no VB-Cable here, so the test skips), then win.rs restored from a copy
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — round 1: F2 high (hardware test plays mic into cable), F1 medium bug (latency), F5, F10 low bugs
- 2026-12-04 F1 and F10 red: tests/pipes_review.rs live_output_keeps_a_short_device_buffer (210 ms of 300 ahead: 100 ms buffer) and an_output_under_100_hz_still_plays (nothing written in 5 s) failed before the fixes
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — round 2 PASS (no high); R2-3, R2-4 low bugs fixed now, test first, closed by verify
- 2026-12-04 R2-3 red: tests/pipes_review.rs a_pipe_hears_what_is_fed_after_it_opened timed out before the fix (fake input ended the reader thread). R2-4 fixed without a test: no device below 100 Hz to open
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-platform/tests/relay_wasapi.rs What: the passthrough half runs closed at gain 0 and the relay at level 0; skips when the default output or default mic is the cable. Why: review F2 (high), the test sent the real mic into the cable and the cable's sound to the speakers, breaking a must-never-break line; F5, a cable default failed instead of skipping. Effect: same AC-008, silent
- 2026-12-04 crates/mt-platform/tests/pipes_review.rs and AudioOutput::live_output What: new test file for review fixes F1 and F10; AudioOutput gains live_output (default: output; Wasapi: 20 ms device buffer) used by both pipes. Why: review F1, C24's 100 ms buffer made the pipes ~100 ms late against Python's low-latency PortAudio streams. Effect: Public Surface adds AudioOutput::live_output; Player's output unchanged

## Open questions
-

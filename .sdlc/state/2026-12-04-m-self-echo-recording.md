# 2026-12-04-m-self-echo-recording
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-self-echo-recording.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 7 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: b5e9215
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: b5e9215 tree b06950a19b8d0e4f40c173b32e2683d9b82ac893
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/session.py:23-76 (self echo), 164-261 (Recorder, VoiceRecorder, recorded); app.py:3062-3072 (_raw_write) at tag python-baseline-2026-12-03
- WAV written by hand as CPython 3.12 wave.Wave_write: header at first write sized from that chunk, patched at close
- C33's pipe/Out in session/sources.rs become pub(super) for recorded

## Tasks
1. **Self-echo filter** — AC-001 AC-002 AC-003
   - Files: `crates/mt-engine/src/session/self_echo.rs`, `crates/mt-engine/src/session.rs`, `crates/mt-engine/tests/session_self_echo.rs`
2. **Recordings and raw log** — AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/session/record.rs`, `crates/mt-engine/src/session/sources.rs`, `crates/mt-engine/tests/session_record.rs`

## Public Surface
- export `mt_engine::session::{self_echo, SelfEchoFilter, SELF_ECHO_TAIL_S, SELF_ECHO_KEEP_S, SELF_ECHO_SHORT, SELF_ECHO_SHARE}` — AC-001
- export `mt_engine::session::{Recorder, recorded, OnError}` — AC-004
- export `mt_engine::session::VoiceRecorder` — AC-006
- export `mt_engine::session::RawLog` — AC-007

## Test lock
- `crates/mt-engine/src/session/record.rs` sha256:2db0f1d147bf7a5506bb870a2d5bfe71916659f23f2afdfdc1889c941befe113
- `crates/mt-engine/tests/session_record.rs` sha256:cee979b39acee82c77f108587af29ba7eff77edd74f59bc34cad1368a8596ae7
- `crates/mt-engine/tests/session_self_echo.rs` sha256:aa99a86db8496f0fdfa322a5dfb8001f27d0a53ce515e0782c913070cf4b2746

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/tests/session_record.rs What: the helper samples() compared header bytes 0..36 with an empty file's header, which includes the RIFF size; now compares bytes 8..36 (format fields only); the full header is still compared against the data length right after. Why: the test was wrong (the RIFF size depends on the data), not weakened.
- 2026-12-04 test-change crates/mt-engine/tests/session_self_echo.rs What: cargo fmt rewrapped lines; no assertion changed. Why: the project's lint requires rustfmt.
- 2026-12-04 test-change crates/mt-engine/src/session/record.rs What: AC-005's unit test lives in the module it tests (it needs the private Wav writer); the file changed because the code under the test was written (todo!() bodies filled) and cargo fmt ran; the test module itself is unchanged. Why: the red run used stubs; this is the implementation, not a test change.
- 2026-12-04 test-change crates/mt-engine/tests/session_record.rs What: AC-005's test moved from a unit test inside src/session/record.rs into tests/session_record.rs (write_failure_stops_the_recording), through the new public Recorder::with_writer; the AC row's test and Run changed with it. Why: red --at Base copies the test's file, and with the test inside record.rs that file is the implementation, so the red check could not prove anything.
- 2026-12-04 crates/mt-engine/src/session/record.rs What: public Recorder::with_writer added. Why: the seam for AC-005's integration test (a failing disk). Effect: one more export, listed in Decisions.
- 2026-12-04 test-change crates/mt-engine/tests/session_record.rs What: samples() reads the WAV data with as_chunks::<2>() instead of chunks_exact(2). Why: clippy's chunks_exact_to_as_chunks fails the lint; same values.
- 2026-12-04 crates/mt-engine/tests/session_record_review.rs What: new test file for review round 1 (F1 regression, F2 header position, F3 lazy open and close at error); crates/mt-engine/src/session/sources.rs reverted (recorded no longer uses pipe). Why: review fixes, test first. Effect: Decisions row for recorded updated, Must never break says C33's code is unchanged.
- 2026-12-04 crates/mt-engine/tests/session_record_review.rs What: review round 2 R2-1 test a_stopped_recording_keeps_a_header_that_matches_its_audio added (seen failing first); record.rs stop now closes (patches) the file, sizes clamp at u32::MAX - 36, private doc comments turned into // comments. Why: round 2 medium/low bugs fixed without another round.

## Open questions
-

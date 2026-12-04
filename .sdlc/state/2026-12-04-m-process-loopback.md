# 2026-12-04-m-process-loopback
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-process-loopback.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 150b629
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 150b629 tree c2ba89c1e91f6c1938c022c625ee403b0be19f7b
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python reference: git show python-baseline-2026-12-03:mt/proc_capture.py (capture 270, root_pid 254, running_apps 247, ProcessCapture 166); tests/app_test.py 1707-1808
- wasapi 0.28 AudioClient::new_application_loopback_client(pid, include_tree): true = INCLUDE tree; PollingShared{autoconvert:true} sets LOOPBACK|AUTOCONVERTPCM|SRC_DEFAULT_QUALITY as Python; probe on this machine: rate 0 Initialize fails 0x80070057, 16 kHz reads 29 760 bytes/s
- This machine: Windows build 26300 (process loopback), no VB-Cable, so process_capture (AC-009) skips

## Tasks
1. **Process rules and the polling reader** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `crates/mt-platform/src/process.rs`, `crates/mt-platform/src/process/tests.rs`, `crates/mt-platform/tests/processes.rs`, `crates/mt-platform/src/lib.rs`
2. **Wasapi System and App capture, running_apps, build check** — AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-platform/src/win.rs`, `crates/mt-platform/tests/process_capture.rs`, `crates/mt-platform/tests/wasapi.rs`, `crates/mt-platform/Cargo.toml`, `Cargo.lock`

## Public Surface
- export `mt_platform::process (MIN_BUILD, MEETING_APPS, Process, supported_build, running_apps, root_pid)` — AC-001
- dependency `windows 0.62.2 (Windows only; ToolHelp, RtlGetVersion features)` — AC-008

## Test lock
- `crates/mt-platform/src/process/tests.rs` sha256:832f55ea609f01208585f9e59ab178ad398451b0f4f60a2c7ee512a2fd17684d
- `crates/mt-platform/tests/process_capture.rs` sha256:afa035c8af00037480939a17a53cc681f1ea7adff1d55701b1910853d3accda4
- `crates/mt-platform/tests/processes.rs` sha256:6b497dd5881c9c0a48036186c08085a39cc278a33ca86ea5fabbee91d57a5c20

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 AC-003 red re-recorded after its test change by putting todo!() back in process::spawn for the run, then restoring process.rs from a copy (red --at Base cannot see a test in a module Base lacks: 0 tests ran)
- 2026-12-04 AC-003..AC-009 red re-recorded after the clippy test change with todo!() put back in process::spawn and Wasapi::supports(System/App) for the run, then both files restored from copies
- 2026-12-04 verify run 2: cargo test stopped at mt-dsp golden_echo without a message (untouched; same flake as C24); 3 direct runs passed; run 3 passed
- 2026-12-04 review: ran code-review (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: fail — review r1: F3, F6 bugs to fix
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — review r2 PASS; fixing R2-1, R2-2, R2-5 before Ship
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-platform/src/process/tests.rs What: keeps_up checks that the reader polls at least every 10 ms (median) and passes on every sample the source kept, instead of Python's delivered > 90% of the wall clock. Why: on this machine a 5 ms sleep sometimes takes 50-90 ms; Python's own test_process_capture_keeps_up failed 1 run in 5 here (88%), and the Rust port 2 in 8 (86-88%). The new checks cover what the reader controls and do not flake. Effect: same AC-003, deterministic.
- 2026-12-04 test-change crates/mt-platform/src/process/tests.rs crates/mt-platform/tests/process_capture.rs What: chunks_exact(2) replaced by as_chunks::<2>() (clippy chunks_exact_to_as_chunks) and cargo fmt rewraps. Why: lint runs clippy -D warnings; no assertion changed.
- 2026-12-04 crates/mt-platform/tests/process_reader.rs (was crates/mt-platform/src/process/tests.rs) What: the reader tests moved from a unit-test module to an integration test; process::{Drain, Pumped, spawn, OPEN_LIMIT} became public; AC-003..AC-005 Run commands and the Decisions row updated. Why: the test lock needs red --at Base, and a unit test of a module Base lacks runs 0 tests there (passes). Effect: Public Surface adds process::{Drain, Pumped, spawn, OPEN_LIMIT}; same assertions.
- 2026-12-04 test-change crates/mt-platform/tests/process_capture.rs What: as_chunks::<2>() for chunks_exact(2) (clippy) and cargo fmt rewraps. Why: lint runs clippy -D warnings; no assertion changed.
- 2026-12-04 test-change crates/mt-platform/tests/process_reader.rs What: silence_and_pieces adds the 4 Hz case (empty batches are not audio, review F3); failures_and_drop reads until the stopped reader's error comes, within 2 s (review F6, timing). Why: F3 is a bug fixed test first; F6 made the assertion depend on the reader ending within 250 ms.
- 2026-12-04 test-change crates/mt-platform/tests/process_reader.rs What: failures_and_drop waits for the stopped reader to drop its source, then reads once (review R2-5, no retried read); adds a stuck source whose drop must return after about 1 s (review R2-2). Why: R2-5 removed a retried assertion; R2-2 is a bug fixed test first. Also win.rs reads GetBuffer itself (R2-1, windows feature Win32_Media_Audio), no test: needs a null buffer from Windows.

## Open questions
-

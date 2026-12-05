# 2026-12-05-m-cli-devices-live
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-cli-devices-live.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 16 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: f34f490
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f34f490 tree 8ad8704df05c941c56f53f7dfdae71752e915a5c
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Device messages: crates/mt-platform/src/device.rs:84,91 keep 'Run: python main.py devices' (golden devices.json); mt-cli rewrites the hint
- Capture as session/sources.rs captured(): opened on a thread at first poll; Player glue as session/run.rs Device sink
- main.py order: Sink (Player) before need(key); capture lazily inside the engine after connect

## Tasks
1. **Device listing golden from audio.list_devices** — AC-001
   - Files: `tests/golden/device_list_golden.py`, `tests/golden/device_list_cases.json`, `tests/golden/device_list.json`, `tests/golden_test.py`
2. **Wasapi endpoint table** — AC-002
   - Files: `crates/mt-platform/src/win.rs`
3. **devices command and listing** — AC-001 AC-002
   - Files: `apps/cli/src/devices.rs`, `apps/cli/src/main.rs`, `apps/cli/Cargo.toml`
4. **Live capture and Player output, device messages, key order** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `apps/cli/src/main.rs`, `apps/cli/src/sink.rs`, `apps/cli/src/voice.rs`, `apps/cli/src/live.rs`
5. **Tests** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `apps/cli/tests/devices.rs`, `apps/cli/tests/live_runs.rs`, `apps/cli/tests/pacing.rs`, `apps/cli/tests/args.rs`
6. **Docs** — AC-001
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`, `Cargo.lock`

## Public Surface
- command `devices` — AC-002
- command `listen/speak --device --mic --out` — AC-006
- export `Wasapi::table` — AC-002
- dependency `mt-platform (apps/cli)` — AC-002

## Test lock
- `apps/cli/tests/devices.rs` sha256:5da9210371727bb03d6506a4a43054bdacf12498954ea43921b5ab74b4d533b5
- `apps/cli/tests/live_runs.rs` sha256:901a3ba26500dc830bd8d9ec318844fe5b4d29ab3128542d56cc3c85389a260a
- `apps/cli/tests/pacing.rs` sha256:dafe04a98df168078b05512ae61bc59cf306e1318ec8c65eeeb944b903dcc732

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-05 Stage 3: fail — review r1: F1 low bug
- 2026-12-05 F1 fixed: every audio error (open, read, thread spawn) kept in Failed; test live::tests::a_read_that_fails_is_kept_for_the_run_to_report red then green
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass — review r2 PASS; fixing R2-1, R2-2 test first
- 2026-12-05 R2-1 fixed: a live stream that ends without an error is a failure (live::tests::a_capture_that_stops_is_a_failure red then green); R2-2 fixed: Ctrl-C wins over the audio error (tests::ctrl_c_wins_over_an_audio_error_and_an_audio_error_over_the_rest red then green)
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change apps/cli/tests/devices.rs What: cargo fmt layout only. Why: lint's cargo fmt --check. Effect: none on what it asserts
- 2026-12-05 test-change apps/cli/tests/live_runs.rs What: cargo fmt layout only. Why: lint's cargo fmt --check. Effect: none on what it asserts
- 2026-12-05 AC-007 row: manual, not a test command. What: speak_captures_the_default_mic skips on this machine (no mic). Why: verify red refuses a test that passes by skipping. Effect: the test stays in live_runs.rs and runs in the full suite where a mic exists
- 2026-12-05 apps/cli/src/main.rs What: a device error is printed even when the engine ended cleanly. Why: Python's SystemExit gets through asyncio, while mt-engine (as mt.soniox) loses an audio error once the server answers the close. Effect: AC-004 as main.py

## Open questions
-

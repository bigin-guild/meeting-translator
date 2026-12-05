# 2026-12-05-s-flaky-tests
Status: done
Process: 3
Track: S   (footprint: 6 files)
Risk: low
Top model: opus
Base: 6f80dfe
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 6f80dfe tree d51c7739e8d9590a869a74ca343e97a4bd58f1ed
Current: Stage 4 – Ship

## Tasks
1. **Python timed tests on a clock the test owns, and the stalling-machine test** — AC-001 AC-006
   - Files: `tests/app_test.py`
2. **Reader waits through Drain::wait; its test on the stream's clock** — AC-002 AC-006
   - Files: `crates/mt-platform/src/process.rs`, `crates/mt-platform/tests/process_reader.rs`
3. **Keep-warm test waits for the open** — AC-003
   - Files: `crates/mt-engine/tests/soniox_tts.rs`
4. **Skip when Windows refuses the microphone** — AC-004
   - Files: `tests/app_test.py`, `crates/mt-platform/tests/wasapi.rs`, `apps/cli/tests/live_runs.rs`
5. **Measure 10 idle and 10 loaded runs** — AC-005
   - Files: `docs/sdlc/changes/2026-12-05-s-flaky-tests.md`

## Public Surface
- export `mt_platform::process::Drain::wait` — AC-002

## Gate log
- 2026-12-05 Stage 1: pass
- 2026-12-05 Stage 2: pass — code review, 2 rounds: r1 FAIL fixed, r2 PASS; two later test-only fixes not reviewed

## Deviations
- 2026-12-05 docs/parity/python-tests.md What: one row for test_timed_tests_ignore_the_machine (class drop-tool). Why: golden_test's test_python_test_map_matches_the_tests wants a row per Python test. Effect: none on behaviour.
- 2026-12-05 crates/mt-platform/tests/common/mod.rs, crates/mt-platform/tests/relay_wasapi.rs What: mic_blocked moved to a module the two mt-platform device tests share; relay_wasapi's passthrough half skips when the open is refused on a Deny machine. Why: review F2 and F5 (every test that opens the real microphone; skip only when the open was refused). Effect: tests only.
- 2026-12-05 crates/mt-platform/tests/process_reader.rs What: new test pauses_between_reads; keeps_up asserts n == kept. Why: review F3 (the default Drain::wait had no test) and a mutant that lost 5% of every batch passed the old three-batch slack. Effect: tests only, stricter.
- 2026-12-05 crates/mt-engine/tests/soniox_overlap.rs What: dropping_speak_while_voices_are_synthesized_closes_everything_at_once waits until a voice is being synthesized (20 s limit) after its 400 ms sleep, in place of asserting it right after the sleep. Why: red once in the first loaded run of the fixed tree (open == 0 after 400 ms on the busy machine); a test that went red in measurement is in the request's list. Effect: test only; found after review round 2, so no reviewer has read it.
- 2026-12-05 tests/app_test.py What: test_mixer_peaks listens until the child it started is heard or has exited, in place of 25 polls (2.5 s) from the moment it was started. Why: red once in loaded run 8 of the fixed tree (best == 0.0: on the busy machine the child had not started playing within 2.5 s). Effect: test only, the assertion best > 0.05 is unchanged; found after review round 2, so no reviewer has read it.

## Open questions
-

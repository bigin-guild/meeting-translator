# 2026-12-05-m-soxr-thread-safety
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-soxr-thread-safety.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 4 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: f0aae22
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f0aae22 tree 104dc860e7d4e28390063344adcbcdb55e35dd9c
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- libsoxr's FFT table grows only in soxr_create (cr.c:184-228 via soxr.c:527); soxr_process only reads it; ccrw2 is a no-op without OpenMP (ccrw2.h:63-73)
- soxr_delete touches only the handle (cr.c:549-576)
- Session::new warm_soxr: crates/mt-engine/src/session/run.rs:157,277-287

## Tasks
1. **Process-wide RwLock around libsoxr calls in Soxr** — AC-001 AC-002
   - Files: `crates/mt-dsp/src/resample.rs`
2. **Reproducing test** — AC-001
   - Files: `crates/mt-dsp/tests/resample_threads.rs`
3. **Remove warm_soxr from Session::new** — AC-002
   - Files: `crates/mt-engine/src/session/run.rs`
4. **Recurring defect line** — AC-002
   - Files: `docs/sdlc/recurring-defects.md`

## Public Surface
- none

## Test lock
- `crates/mt-dsp/tests/resample_threads.rs` sha256:fe727b03b6277c122077acb4017c405d6cbc325f67fad517d99c86b7af5d3730

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (failure modes name concurrent use), not asked: low risk
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 knowledge/decisions/2026-12-resample-libsoxr.md What: one Consequences line on libsoxr's unlocked FFT table and the lock in Soxr. Why: Learn; later changes that call libsoxr must go through Soxr. Effect: docs only.
- 2026-12-05 test-change crates/mt-dsp/tests/resample_threads.rs What: the test name is one const, and each child's stdout must report 1 passed. Why: review CR-1, a child matching no test exited 0 having raced nothing. Effect: stricter; checked by renaming the const, which failed with 'ran no race'.
- 2026-12-05 test-change crates/mt-dsp/tests/resample_threads.rs What: 50 child processes instead of 20. Why: at Base the 20-process test was red in 27 of 30 runs (one red --at run passed); with 50 it was red in 30 of 30. Effect: the test catches the race reliably; about 6 s instead of 2.4 s.
- 2026-12-05 test-change crates/mt-dsp/tests/resample_threads.rs What: each child prints a digest of its raced samples; the parent compares it with the same conversions run one at a time in the parent, where nothing races; the ran-a-test check matches libtest's 'test result: ok. 1 passed;'. Why: review R2-1 (a table left wrong for good made the in-child reference wrong alike) and R2-3. Effect: stricter; a flipped digest bit fails with 'samples differ'.

## Open questions
-

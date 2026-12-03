# 2026-12-04-m-tier4-stretch
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-tier4-stretch.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 8fb2c8b
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 8fb2c8b tree e422fd8488b2a2b7e273df9ac8d9fa87dcce7384
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- mt/pace.py stretch is unchanged since tag python-baseline-2026-12-03; correlation of int-valued float64 frames is exact in f64, so only the window's cos and the frame summation order can move bits
- math.cos and np.cos agree on every Hann window of the corpus (checked on rates 8k-48k), Rust's f64::cos calls the same CRT on windows-msvc
- size budget 512 KiB for tests/golden/audio/stretch plus stretch.json; measured before writing: about 483 KB of samples in 39 files

## Tasks
1. **Tier-4 golden for stretch: corpus, script, files, Python checks** — AC-002 AC-003 AC-004 AC-005 AC-006
   - Files: `tests/golden/stretch_cases.json`, `tests/golden/stretch_golden.py`, `tests/golden/stretch.json`, `tests/golden/audio/stretch/`, `tests/golden_test.py`, `.gitattributes`
2. **mt_dsp::stretch and its Rust golden test** — AC-001 AC-005
   - Files: `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/src/wsola.rs`, `crates/mt-dsp/tests/golden_stretch.rs`, `crates/mt-dsp/tests/smoke.rs`, `crates/mt-dsp/Cargo.toml`, `Cargo.lock`
3. **Docs: tier-4 suite and measurements, test rule** — AC-001
   - Files: `docs/parity/audio.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-tier4-stretch.md`

## Public Surface
- export `mt_dsp::stretch` — AC-001
- dependency `serde_json (dev, mt-dsp)` — AC-001

## Test lock
- `crates/mt-dsp/tests/golden_stretch.rs` sha256:f876dc1576c8f08eca076c3a5b9aa6db857b09433249313ea9167e4bdee092b4
- `tests/golden_test.py` sha256:7f027b089594c3efe10e2821884d8762bfbb1757ddab0e30c6d6d51fd458ad63

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 verify: first full run failed only on the known flaky tests/app_test.py test_passthrough; rerun passed
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — code review r1: fix F1-F9
- 2026-12-04 verify after r1 fixes: one run failed only on flaky test_passthrough, rerun passed
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — code review r2: no high; fixing low bugs without another round
- 2026-12-04 verify after r2 fixes: one run failed only on flaky test_passthrough, rerun passed
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 crates/mt-dsp/src/wsola.rs What: returns the input unchanged when the output hop is 0 (rate below 67 Hz). Why: Python's while loop never ends there, so no output exists to match; a hang in the player is worse. Effect: no corpus case (rates 16000-48000) reaches it; ticket for the product lead (Q8).
- 2026-12-04 tests/golden/audio/stretch/ files 00b5da43bb0f9db6.i16 08879cdd8e1d0af6.i16 0bc0bfb006cb1c91.i16 18ee8e8b32f5d8b7.i16 20334d4916c2d26c.i16 26086a34da0fd760.i16 2c555dae53918151.i16 32384bbdab232829.i16 363034ab9ba9e40e.i16 49554043bccc5bba.i16 4cc6342b751cc064.i16 56e7c8ae27d480c6.i16 5af3f3413b2c31da.i16 5c9b6a49376389fb.i16 699070b000c279a4.i16 6ff7550470d26c0d.i16 707ca0dd6d5c0318.i16 7cd743b74e09b52e.i16 7e6a8d024ff0de5e.i16 802935c5bdfb103d.i16 90381ba3ffc00be7.i16 92d4d384220fe32e.i16 98fec14b44e34d10.i16 992cf199277f8e79.i16 99e02893d0b91507.i16 9bd7179de153b9bd.i16 9d18a4a4a12851d3.i16 a2e725d1160b0f76.i16 b175c458fa0e5b52.i16 bdb657b9ddfefa7f.i16 c65f1c56ab8d3ff1.i16 c953a7aed5ee5545.i16 cbed9cfaf5da64b0.i16 e9a15a094703faae.i16 e9e85b75fd7c6c25.i16 efa81b64200c85b3.i16 f1524717bc41f398.i16 f2e93d7cd0c48403.i16 f4fce74c08f57061.i16 What: the audio files of task 1 named one by one. Why: the plan named their folder, the drift check matches files. Effect: none, they are task 1's golden samples.
- 2026-12-04 tests/golden/audio/stretch/00b5da43bb0f9db6.i16 tests/golden/audio/stretch/08879cdd8e1d0af6.i16 tests/golden/audio/stretch/0bc0bfb006cb1c91.i16 tests/golden/audio/stretch/18ee8e8b32f5d8b7.i16 tests/golden/audio/stretch/20334d4916c2d26c.i16 tests/golden/audio/stretch/26086a34da0fd760.i16 tests/golden/audio/stretch/2c555dae53918151.i16 tests/golden/audio/stretch/32384bbdab232829.i16 tests/golden/audio/stretch/363034ab9ba9e40e.i16 tests/golden/audio/stretch/49554043bccc5bba.i16 tests/golden/audio/stretch/4cc6342b751cc064.i16 tests/golden/audio/stretch/56e7c8ae27d480c6.i16 tests/golden/audio/stretch/5af3f3413b2c31da.i16 tests/golden/audio/stretch/5c9b6a49376389fb.i16 tests/golden/audio/stretch/699070b000c279a4.i16 tests/golden/audio/stretch/6ff7550470d26c0d.i16 tests/golden/audio/stretch/707ca0dd6d5c0318.i16 tests/golden/audio/stretch/7cd743b74e09b52e.i16 tests/golden/audio/stretch/7e6a8d024ff0de5e.i16 tests/golden/audio/stretch/802935c5bdfb103d.i16 tests/golden/audio/stretch/90381ba3ffc00be7.i16 tests/golden/audio/stretch/92d4d384220fe32e.i16 tests/golden/audio/stretch/98fec14b44e34d10.i16 tests/golden/audio/stretch/992cf199277f8e79.i16 tests/golden/audio/stretch/99e02893d0b91507.i16 tests/golden/audio/stretch/9bd7179de153b9bd.i16 tests/golden/audio/stretch/9d18a4a4a12851d3.i16 tests/golden/audio/stretch/a2e725d1160b0f76.i16 tests/golden/audio/stretch/b175c458fa0e5b52.i16 tests/golden/audio/stretch/bdb657b9ddfefa7f.i16 tests/golden/audio/stretch/c65f1c56ab8d3ff1.i16 tests/golden/audio/stretch/c953a7aed5ee5545.i16 tests/golden/audio/stretch/cbed9cfaf5da64b0.i16 tests/golden/audio/stretch/e9a15a094703faae.i16 tests/golden/audio/stretch/e9e85b75fd7c6c25.i16 tests/golden/audio/stretch/efa81b64200c85b3.i16 tests/golden/audio/stretch/f1524717bc41f398.i16 tests/golden/audio/stretch/f2e93d7cd0c48403.i16 tests/golden/audio/stretch/f4fce74c08f57061.i16 What: task 1's audio files by full path. Why: the plan named their folder and the drift check matches whole paths. Effect: none, they are task 1's golden samples.
- 2026-12-04 test-change crates/mt-dsp/tests/golden_stretch.rs What: rustfmt layout and as_chunks instead of chunks_exact when reading samples. Why: cargo fmt --check and clippy (chunks_exact_to_as_chunks) in lint. Effect: none on what the tests assert.
- 2026-12-04 test-change tests/golden_test.py What: review r1 F2 F3 F4 F9: refusals and audio-file checks split into their own tests, new tests for clipped gaps, the write budget and the empty-output and no-search corpus cases. Why: round-1 code review findings. Effect: same assertions plus more; none weakened.
- 2026-12-04 test-change crates/mt-dsp/tests/golden_stretch.rs What: pitch check takes the case's recorded rate; private-item comments as // comments. Why: review r1 F6 F7 F8. Effect: none weakened.
- 2026-12-04 tests/golden/audio/stretch/00b5da43bb0f9db6.i16 tests/golden/audio/stretch/08879cdd8e1d0af6.i16 tests/golden/audio/stretch/0bc0bfb006cb1c91.i16 tests/golden/audio/stretch/1171666c3e0af069.i16 tests/golden/audio/stretch/18ee8e8b32f5d8b7.i16 tests/golden/audio/stretch/20334d4916c2d26c.i16 tests/golden/audio/stretch/26086a34da0fd760.i16 tests/golden/audio/stretch/2c555dae53918151.i16 tests/golden/audio/stretch/32384bbdab232829.i16 tests/golden/audio/stretch/363034ab9ba9e40e.i16 tests/golden/audio/stretch/3be31a34df7a4cef.i16 tests/golden/audio/stretch/49554043bccc5bba.i16 tests/golden/audio/stretch/4cc6342b751cc064.i16 tests/golden/audio/stretch/56e7c8ae27d480c6.i16 tests/golden/audio/stretch/5af3f3413b2c31da.i16 tests/golden/audio/stretch/5c9b6a49376389fb.i16 tests/golden/audio/stretch/699070b000c279a4.i16 tests/golden/audio/stretch/6ff7550470d26c0d.i16 tests/golden/audio/stretch/707ca0dd6d5c0318.i16 tests/golden/audio/stretch/7cd743b74e09b52e.i16 tests/golden/audio/stretch/7e6a8d024ff0de5e.i16 tests/golden/audio/stretch/802935c5bdfb103d.i16 tests/golden/audio/stretch/90381ba3ffc00be7.i16 tests/golden/audio/stretch/92d4d384220fe32e.i16 tests/golden/audio/stretch/98fec14b44e34d10.i16 tests/golden/audio/stretch/992cf199277f8e79.i16 tests/golden/audio/stretch/99e02893d0b91507.i16 tests/golden/audio/stretch/9bd7179de153b9bd.i16 tests/golden/audio/stretch/9d18a4a4a12851d3.i16 tests/golden/audio/stretch/a2e725d1160b0f76.i16 tests/golden/audio/stretch/b175c458fa0e5b52.i16 tests/golden/audio/stretch/bdb657b9ddfefa7f.i16 tests/golden/audio/stretch/c65f1c56ab8d3ff1.i16 tests/golden/audio/stretch/c953a7aed5ee5545.i16 tests/golden/audio/stretch/cbed9cfaf5da64b0.i16 tests/golden/audio/stretch/e3b0c44298fc1c14.i16 tests/golden/audio/stretch/e9a15a094703faae.i16 tests/golden/audio/stretch/e9e85b75fd7c6c25.i16 tests/golden/audio/stretch/efa81b64200c85b3.i16 tests/golden/audio/stretch/f1524717bc41f398.i16 tests/golden/audio/stretch/f2e93d7cd0c48403.i16 tests/golden/audio/stretch/f4fce74c08f57061.i16 What: task 1's audio files by full path after review r1 added the empty-output and rate-80 cases. Why: the drift check matches whole paths. Effect: none, they are task 1's golden samples.
- 2026-12-04 docs/sdlc/changes/2026-12-04-m-tier4-stretch.md What: AC-005 split into AC-005 (Python check of the recorded output) and AC-007 (Rust check of the Rust output), same tests. Why: the test lock records one file per AC, so an AC with tests in two files cannot be re-recorded after both change. Effect: same tests, one AC per test file.
- 2026-12-04 docs/sdlc/changes/2026-12-04-m-tier4-stretch.md What: the earlier AC-005/AC-007 split is undone; AC-005 is the Rust check alone and the Python check of test_stretch's recorded output moves into AC-004 (same file golden_test.py). Why: the test lock records one file per AC, and a new AC-007 had no red run. Effect: same tests, each AC's tests in one file.
- 2026-12-04 test-change tests/golden_test.py What: the pitch check of test_stretch's recorded output asserts the case's rate is pace_test.RATE. Why: review r2 finding 5 (dominant_hz measures at a fixed rate). Effect: one more assertion, none weakened.

## Open questions
-

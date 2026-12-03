# 2026-12-04-m-resample-levels
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-resample-levels.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 20 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 0962bf7
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 0962bf7 tree 51bbe4bf676248ebfc6a97c65a5a4ec7cc2ae74c
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python soxr 1.2.0 wheel bundles dofuuz/soxr@88eeb1a: deterministic int16 dither (seed from rates in soxr_create, salted per interleave call with n and F64_BITS(src[n/2]) in rint-clip.h), engine cr32s+PFFFT; soxr-sys 0.1.3 builds upstream 0.1.3 scalar cr32+fft4g
- python-soxr ResampleStream.process: req_len = soxr_delay + ilen/io_ratio + 2; output buffer persists and only grows; loop soxr_process while the buffer fills (later calls with in_len 0, non-null in); last: soxr_process(NULL) loop the same; every soxr_process makes one interleave call that advances the dither seed even for 0 samples
- numpy 2.5.5: np.mean(float32) is a float32 pairwise sum (<8 sequential, <=128 eight accumulators, else split at n/2 rounded down to 8) divided by float32(n); VoiceGate ramps in float32, Gate in float64; np.percentile linear: (n-1)*0.8, lerp with t>=0.5 from the top
- comparison scratch (rubato vs soxr-sys) was run outside the repo; numbers are in the change file Decisions

## Tasks
1. **Tier-4 goldens for resample and levels: corpora, scripts, files, Python checks** — AC-009 AC-010 AC-011 AC-012
   - Files: `tests/golden/tier4.py`, `tests/golden/resample_golden.py`, `tests/golden/resample_cases.json`, `tests/golden/resample.json`, `tests/golden/levels_golden.py`, `tests/golden/levels_cases.json`, `tests/golden/levels.json`, `tests/golden/audio/resample/`, `tests/golden/audio/levels/`, `tests/golden_test.py`
2. **mt_dsp::Resampler over soxr-sys with Python's dither** — AC-001 AC-002
   - Files: `crates/mt-dsp/src/resample.rs`, `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/Cargo.toml`, `Cargo.lock`, `crates/mt-dsp/tests/golden_resample.rs`
3. **Gate, VoiceGate, AutoLevel, OwnVoice, amplify, own_voice_off** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-dsp/src/levels.rs`, `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/tests/golden_levels.rs`, `crates/mt-dsp/tests/levels.rs`
4. **Docs: tier-4 measurements, test rule, resample decision** — AC-001
   - Files: `docs/parity/audio.md`, `.claude/rules/tests-tools.md`, `knowledge/decisions/2026-12-resample-libsoxr.md`, `knowledge/index.md`, `docs/sdlc/changes/2026-12-04-m-resample-levels.md`

## Public Surface
- export `mt_dsp::Resampler, mt_dsp::ResampleError` — AC-001
- export `mt_dsp::Gate, VoiceGate, VoiceGateParams, AutoLevel, OwnVoice, amplify, own_voice_off, Translating, TRANSLATE_WAIT_S` — AC-003
- dependency `soxr-sys 0.1.3 (mt-dsp; builds libsoxr C with cc)` — AC-001

## Test lock
- `crates/mt-dsp/tests/golden_levels.rs` sha256:3915f82290e92858cd190e72fdbff773002869aa7a90c18a8154b0e277a0d502
- `crates/mt-dsp/tests/golden_resample.rs` sha256:f7bc64d06e2fac8540bfd66d75b0980e3ad6d8884bc77ab16fc1ef56dfd73306
- `crates/mt-dsp/tests/levels.rs` sha256:d96b7b87d8081a13a4999f069ece71791d790c4647916459d66d99c559fe8c3b
- `tests/golden_test.py` sha256:f8ab83722d92953d883192e3cb52203a1023baf956bcba04364c30cc8746fc48

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: fail
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — review round 2 passed (no bugs); applying its low findings and re-verifying
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-dsp/tests/golden_levels.rs What: layout only, as cargo fmt rewrote it (line breaks of long expressions); no assertion, constant or case changed. Why: the lint command runs cargo fmt --all --check, which failed on the file as first written.
- 2026-12-04 test-change crates/mt-dsp/tests/golden_resample.rs What: layout only, as cargo fmt rewrote it (line breaks of long expressions); no assertion, constant or case changed. Why: the lint command runs cargo fmt --all --check, which failed on the file as first written.
- 2026-12-04 test-change crates/mt-dsp/tests/levels.rs What: layout only, as cargo fmt rewrote it (line breaks of long expressions); no assertion, constant or case changed. Why: the lint command runs cargo fmt --all --check, which failed on the file as first written.
- 2026-12-04 golden audio files: tests/golden/audio/levels/0025f4a9f9a0c006.f32 tests/golden/audio/levels/0992fb9e50c1639b.i16 tests/golden/audio/levels/09b50cc0cc629300.i16 tests/golden/audio/levels/0d5b83d14f97f2e9.i16 tests/golden/audio/levels/0e03cdc9719f96b8.f32 tests/golden/audio/levels/102a6a89962291a4.i16 tests/golden/audio/levels/124211fcae3d71dc.i16 tests/golden/audio/levels/1ad5c38e6bd0cfbe.f32 tests/golden/audio/levels/20e0d7345fe4fa19.f32 tests/golden/audio/levels/26ef840d13ea7bcc.i16 tests/golden/audio/levels/2c8b8820eaf58ea1.f32 tests/golden/audio/levels/2ea10266f84ad04e.i16 tests/golden/audio/levels/3ced647e2ee80e05.f32 tests/golden/audio/levels/3e986b5b23e65ad8.f32 tests/golden/audio/levels/4313124d6eea2377.i16 tests/golden/audio/levels/47bacdb82f06f096.i16 tests/golden/audio/levels/50ca7d10f72bb655.f32 tests/golden/audio/levels/56a43ef88ddfcd0f.f32 tests/golden/audio/levels/579a99e0ef81a556.i16 tests/golden/audio/levels/58a75239582170a9.i16 tests/golden/audio/levels/5a312281df4bd8df.i16 tests/golden/audio/levels/5b568d90c0d6b0d2.f64 tests/golden/audio/levels/61ab82863175db25.f32 tests/golden/audio/levels/6d86d6d433aaca86.f64 tests/golden/audio/levels/70c2fe1c37596c5c.f64 tests/golden/audio/levels/76c87566c3b93c45.f32 tests/golden/audio/levels/7b8ebd94ca661801.i16 tests/golden/audio/levels/80a097612d4d4d01.f64 tests/golden/audio/levels/8801ff73b2ee9e4e.f32 tests/golden/audio/levels/8d148910800fffb4.f64 tests/golden/audio/levels/90078d63bde1fa78.i16 tests/golden/audio/levels/939f0db878e5ca4f.f32 tests/golden/audio/levels/993249ea56a63998.i16 tests/golden/audio/levels/9b241136ab8e56d4.f32 tests/golden/audio/levels/9e786341883d3ec8.i16 tests/golden/audio/levels/9ff860585b5d04c2.i16 tests/golden/audio/levels/ac4a4fc447a7e536.i16 tests/golden/audio/levels/b6dfa6990186bfbd.f32 tests/golden/audio/levels/bbaa38dce41962b1.f32 tests/golden/audio/levels/c34bfd8d2fac2d96.i16 tests/golden/audio/levels/ca12daa549e7c64a.i16 tests/golden/audio/levels/cba9191fed4e9038.i16 tests/golden/audio/levels/d776d316644c618b.f32 tests/golden/audio/levels/e3271e0f5591c7fb.f32 tests/golden/audio/levels/f7abceb3c712724a.i16 tests/golden/audio/levels/fa4a027b837e0685.i16 tests/golden/audio/resample/09c8530463defa38.i16 tests/golden/audio/resample/0b1b7af8161ce46b.i16 tests/golden/audio/resample/1254d1ce77c698b8.i16 tests/golden/audio/resample/139597bdc09b9f73.i16 tests/golden/audio/resample/1922256f49dd3787.i16 tests/golden/audio/resample/1a39aaab0a073d6b.i16 tests/golden/audio/resample/227fbf8c7d873615.i16 tests/golden/audio/resample/24ddaa4710480313.i16 tests/golden/audio/resample/3c380e0ad395542e.i16 tests/golden/audio/resample/3cd78e29555cd7b3.i16 tests/golden/audio/resample/41829d8c5700845e.i16 tests/golden/audio/resample/43cb308e9ce0873d.i16 tests/golden/audio/resample/4928d8e6ab9e188c.i16 tests/golden/audio/resample/4a9134234ed16c73.i16 tests/golden/audio/resample/4aaecca72fc9d8c8.i16 tests/golden/audio/resample/59567210596794e4.i16 tests/golden/audio/resample/5de3d65e3af12803.i16 tests/golden/audio/resample/670096ad07f13798.i16 tests/golden/audio/resample/693d0c6486321f69.i16 tests/golden/audio/resample/69da0c254ddf7b83.i16 tests/golden/audio/resample/7024114c5a97eab5.i16 tests/golden/audio/resample/77ddf8723a7ed37d.i16 tests/golden/audio/resample/7911a8cd7ae6f812.i16 tests/golden/audio/resample/7a92f3a7dc4783bf.i16 tests/golden/audio/resample/7f1af98a9767b54c.i16 tests/golden/audio/resample/91c3fb49713a9f87.i16 tests/golden/audio/resample/a1bf823d59b8d09a.i16 tests/golden/audio/resample/a458f98dc62cf620.i16 tests/golden/audio/resample/a80b9118abaaea59.i16 tests/golden/audio/resample/bc434caf43d6ad1c.i16 tests/golden/audio/resample/cb5c4bec6bcda313.i16 tests/golden/audio/resample/d11717afd22cc2ef.i16 tests/golden/audio/resample/dcaeca6ccd471c56.i16 tests/golden/audio/resample/df4af3de9b814165.i16 tests/golden/audio/resample/e38316e0acc6cd4b.i16 tests/golden/audio/resample/e97846e4aeb27663.i16 tests/golden/audio/resample/efdd0f0274b7bd7c.i16 tests/golden/audio/resample/feb6c8e90bde5db3.i16  What: the generated tier-4 sample files of the resample and levels corpora, one per distinct signal named by its SHA-256 prefix. Why: task 1 names their folders tests/golden/audio/resample/ and tests/golden/audio/levels/, not each file. Effect: none beyond task 1; written by --write under python-baseline-2026-12-03 and checked by tests/golden_test.py.
- 2026-12-04 golden audio files after the review's silent cases: tests/golden/audio/resample/09c8530463defa38.i16 tests/golden/audio/resample/0b1b7af8161ce46b.i16 tests/golden/audio/resample/0df512f64e6b7339.i16 tests/golden/audio/resample/1254d1ce77c698b8.i16 tests/golden/audio/resample/139597bdc09b9f73.i16 tests/golden/audio/resample/1922256f49dd3787.i16 tests/golden/audio/resample/1a39aaab0a073d6b.i16 tests/golden/audio/resample/227fbf8c7d873615.i16 tests/golden/audio/resample/24ddaa4710480313.i16 tests/golden/audio/resample/3c380e0ad395542e.i16 tests/golden/audio/resample/3cd78e29555cd7b3.i16 tests/golden/audio/resample/41829d8c5700845e.i16 tests/golden/audio/resample/43cb308e9ce0873d.i16 tests/golden/audio/resample/4928d8e6ab9e188c.i16 tests/golden/audio/resample/4a9134234ed16c73.i16 tests/golden/audio/resample/4aaecca72fc9d8c8.i16 tests/golden/audio/resample/56a43ef88ddfcd0f.i16 tests/golden/audio/resample/59567210596794e4.i16 tests/golden/audio/resample/5de3d65e3af12803.i16 tests/golden/audio/resample/670096ad07f13798.i16 tests/golden/audio/resample/693d0c6486321f69.i16 tests/golden/audio/resample/69da0c254ddf7b83.i16 tests/golden/audio/resample/7024114c5a97eab5.i16 tests/golden/audio/resample/77ddf8723a7ed37d.i16 tests/golden/audio/resample/7911a8cd7ae6f812.i16 tests/golden/audio/resample/7a92f3a7dc4783bf.i16 tests/golden/audio/resample/7f1af98a9767b54c.i16 tests/golden/audio/resample/91c3fb49713a9f87.i16 tests/golden/audio/resample/91f47b7578ef3167.i16 tests/golden/audio/resample/a1bf823d59b8d09a.i16 tests/golden/audio/resample/a458f98dc62cf620.i16 tests/golden/audio/resample/a80b9118abaaea59.i16 tests/golden/audio/resample/bc434caf43d6ad1c.i16 tests/golden/audio/resample/cb5c4bec6bcda313.i16 tests/golden/audio/resample/d11717afd22cc2ef.i16 tests/golden/audio/resample/dcaeca6ccd471c56.i16 tests/golden/audio/resample/df4af3de9b814165.i16 tests/golden/audio/resample/e38316e0acc6cd4b.i16 tests/golden/audio/resample/e3aba0c14d30c155.i16 tests/golden/audio/resample/e97846e4aeb27663.i16 tests/golden/audio/resample/e9a15a094703faae.i16 tests/golden/audio/resample/efdd0f0274b7bd7c.i16 tests/golden/audio/resample/feb6c8e90bde5db3.i16  What: the resample corpus's sample files, the three silent cases added in review round 1 included. Why: task 1 names the folder tests/golden/audio/resample/, not each file. Effect: none beyond task 1; added by --write under python-baseline-2026-12-03, only new cases.
- 2026-12-04 test-change crates/mt-dsp/tests/golden_resample.rs What: silent-input cases must now match exactly (SILENCE_MAX_ABS_DIFF 0); MAX_ABS_DIFF stays 2 for the rest. Why: review round 1 (C1) showed the tolerance of 2 could not tell a wrong dither from a right one; silent input gives equal floats in both engines, so there the dither must match.

## Open questions
-

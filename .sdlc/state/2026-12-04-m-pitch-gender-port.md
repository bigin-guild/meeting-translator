# 2026-12-04-m-pitch-gender-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-pitch-gender-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 18 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: f25798b
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f25798b tree 9ce00bb37d05f19feb028f856ab57f1e144c1d31
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: one session

## Handoff
- Python reference: mt/pitch.py and mt/soniox.py speak() at tag python-baseline-2026-12-03 (unchanged); pitch wiring at mt/soniox.py:932-1021
- GenderSource seam: crates/mt-engine/src/soniox/speak.rs (trait), used by Tap::heard/event, Worker::pick, the audio pump in speak(), switched()
- numpy: frame mean and np.mean(fr*fr) use pairwise summation (see crates/mt-dsp/src/levels.rs pairwise for f32); autocorrelation r[lo-1:hi+2] via FFT in Python, direct sums in Rust
- tier-4 budget 512 KiB per module (manifest + audio); helpers in tests/golden/tier4.py; golden_test.py check_tier4_* helpers

## Tasks
1. **mt_dsp::pitch: f0_frames, sentence_gender, Tape, Genders** — AC-001 AC-002 AC-003 AC-004
   - Files: `crates/mt-dsp/src/pitch.rs`, `crates/mt-dsp/src/lib.rs`, `crates/mt-dsp/tests/pitch.rs`, `crates/mt-dsp/tests/golden_pitch.rs`
2. **Golden script, corpus and recorded files** — AC-001 AC-002 AC-003 AC-009 AC-010
   - Files: `tests/golden/pitch_golden.py`, `tests/golden/pitch_cases.json`, `tests/golden/pitch.json`, `tests/golden/audio/pitch`, `tests/golden_test.py`
3. **PitchSource behind GenderSource (&self, audio), speak wiring off the shared mutex, mishear pcm, CLI uses it; fakes to &self** — AC-005 AC-006 AC-007 AC-008
   - Files: `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`, `crates/mt-engine/tests/soniox_pitch.rs`, `crates/mt-engine/tests/soniox_speak.rs`, `crates/mt-engine/tests/soniox_relay.rs`, `crates/mt-engine/tests/soniox_overlap.rs`, `apps/cli/src/main.rs`
4. **Parity docs and the golden module list** — AC-009
   - Files: `docs/parity/audio.md`, `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`

## Public Surface
- export `mt_dsp::pitch (f0_frames, sentence_gender, Tape, Genders, Stretch, PitchStats, SentencePitch, constants)` — AC-001
- export `mt_engine::soniox::speak::PitchSource` — AC-005
- export `mt_engine::soniox::speak::GenderSource (methods take &self, Send + Sync, new audio method)` — AC-008
- dependency `mt-engine -> mt-dsp (workspace crate)` — AC-005

## Test lock
- `crates/mt-dsp/tests/golden_pitch.rs` sha256:0db4be7ca1b196049702f6ad664f2a45d1145b90cf594c6d461c27059b20feca
- `crates/mt-dsp/tests/pitch.rs` sha256:6b18646f9979302e96a4c03070a68dcbf1fecfbd0a17f7aa645c88f7549b0336
- `crates/mt-engine/tests/soniox_pitch.rs` sha256:f92914878aa787b9e5ece1364c6cb054535d758256f63db4b40b46afeb8fc5db
- `tests/golden_test.py` sha256:6c4a6fe678b41610a91a8d674b61e81addd8d05a20608607f33191f5949205ca

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: fail — review r1: F1 bug and F4 fixed, F5 applied
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-dsp/tests/pitch.rs What: the rumbling noise of test_pitch_gender is read from the golden corpus (from-test-pitch-gender-rumble) instead of a Rust-drawn random walk. Why: whether such noise shows a stray period depends on the draw (8 of 20 numpy seeds do in Python; the Rust draw gave one 302 Hz frame); only numpy's default_rng(1) signal is the Python test's. Effect: same assertion on Python's exact signal.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_pitch.rs What: tokio::test runs on the current-thread runtime (was multi_thread) and cargo fmt rewrapped lines. Why: mt-engine's dev tokio has no rt-multi-thread, so cargo test -p mt-engine did not compile (the workspace build unified features). Effect: none on the assertions.
- 2026-12-04 tests (fmt) What: cargo fmt rewrapped the new test files and the edited fakes. Why: lint. Effect: none.
- 2026-12-04 docs/sdlc/changes/2026-12-04-m-pitch-gender-port.md What: the must-never-break line on the audio pump now says what the code guarantees: writing the audio never waits for a measurement, a sentence is measured with no lock held, a speaker's stretch under the genders' lock only. Why: the first wording ('the audio pump never waits') overstated it: an STT word arriving while the worker measures a stretch waits for it, as on Python's single loop. Effect: none on code or tests.
- 2026-12-04 golden audio files: tests/golden/audio/pitch/00036a9318306753.i16 tests/golden/audio/pitch/0128a4fd5ec19b7b.i16 tests/golden/audio/pitch/05937952eae88657.f64 tests/golden/audio/pitch/05b5db56789ce4cb.f64 tests/golden/audio/pitch/0c92bddb4e96f3ea.i16 tests/golden/audio/pitch/11d939c8124c0a7c.f64 tests/golden/audio/pitch/1cb42db71dba11ff.i16 tests/golden/audio/pitch/22aeebd1a6fb285e.f64 tests/golden/audio/pitch/2998bc2f78485234.i16 tests/golden/audio/pitch/2a8727dae1b98096.i16 tests/golden/audio/pitch/2ed95ee412a537c9.f64 tests/golden/audio/pitch/38f3a4239f09f266.i16 tests/golden/audio/pitch/3e87e4664c9ffbe4.f64 tests/golden/audio/pitch/425671a2a5e938c8.f64 tests/golden/audio/pitch/481e0b7eb5d4aea5.f64 tests/golden/audio/pitch/4c345983ebd01e8e.f64 tests/golden/audio/pitch/4ed1ed67ae15a27d.i16 tests/golden/audio/pitch/505c424ad7195a71.i16 tests/golden/audio/pitch/5523e172d17982e4.f64 tests/golden/audio/pitch/555539909584059f.f64 tests/golden/audio/pitch/5afca6f46a16705e.i16 tests/golden/audio/pitch/67cedbdccdfad3fc.f64 tests/golden/audio/pitch/6b9b490d74cb41df.f64 tests/golden/audio/pitch/6f0f2d124ce24e4c.f64 tests/golden/audio/pitch/7303d14ef04f761e.i16 tests/golden/audio/pitch/7bc70da355d27c46.i16 tests/golden/audio/pitch/816472cf8e4524fc.f64 tests/golden/audio/pitch/85436cc705c28226.f64 tests/golden/audio/pitch/898604c1bcf8cafe.i16 tests/golden/audio/pitch/8ab04e493a461782.i16 tests/golden/audio/pitch/966910433cdf8900.i16 tests/golden/audio/pitch/98e9e0b71b611719.i16 tests/golden/audio/pitch/9a45d686ec89f202.i16 tests/golden/audio/pitch/9f530a96a133cf74.i16 tests/golden/audio/pitch/a21085d2b38aafd4.i16 tests/golden/audio/pitch/a3f0f1d6e9c126c8.i16 tests/golden/audio/pitch/b6cdcc02fea77d86.f64 tests/golden/audio/pitch/b995b7cdba6d685e.i16 tests/golden/audio/pitch/c3f79641c45900e1.i16 tests/golden/audio/pitch/c58ec332280d3b9e.f64 tests/golden/audio/pitch/c8c0da38790bc631.i16 tests/golden/audio/pitch/d11a55caebf59cfc.f64 tests/golden/audio/pitch/d1faf8e0bebe49cf.f64 tests/golden/audio/pitch/d3e8add028ef6201.f64 tests/golden/audio/pitch/dbb9fe5c13d0f95b.f64 tests/golden/audio/pitch/dd4bbe5ec942c3c7.i16 tests/golden/audio/pitch/e31f4cc05af975d7.f64 tests/golden/audio/pitch/e3b0c44298fc1c14.f64 tests/golden/audio/pitch/e3b0c44298fc1c14.i16 tests/golden/audio/pitch/e702063d9ae25397.f64 tests/golden/audio/pitch/f2a0a35c15c504f0.i16 tests/golden/audio/pitch/f9404c041c5f9824.i16 tests/golden/audio/pitch/f9a5b153aee47ae0.i16 tests/golden/audio/pitch/fbe2be9d4801a435.i16  What: the generated tier-4 sample files of the pitch corpus, one per distinct signal or frame output, named by SHA-256 prefix. Why: task 2 names their folder tests/golden/audio/pitch, not each file; the drift check matches whole paths. Effect: none beyond task 2; written by --write under python-baseline-2026-12-03 and checked by tests/golden_test.py.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_pitch.rs What: writing_audio_does_not_wait_for_a_measurement asserts structurally: one-sample writes for 50 ms while a 30 s sentence is measured on another thread must all return before that measurement ends, instead of comparing wall-clock write times with a fraction of a measurement. Why: review r1 F4 (the timing ratio could fail under CI load). Effect: same behaviour checked; shown to fail against a version holding the tape lock while measuring.
- 2026-12-04 docs/sdlc/changes/2026-12-04-m-pitch-gender-port.md What: the must-never-break line says a speaker's stretch is measured under the shared and genders' locks. Why: review r1 F1: flush or speech and its report now run under the shared lock, so restart on a new connection cannot fall between them. Effect: none on tests; the lock order stays shared, genders, tape.

## Open questions
-

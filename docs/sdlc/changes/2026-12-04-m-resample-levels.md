# C12 · Resample, `Gate`, `VoiceGate`, `AutoLevel` in mt-dsp, with tier-4 goldens

## Why

**Request (verbatim):** Port phần xử lý tín hiệu của mt/audio.py sang crates/mt-dsp với kiểm mẫu âm thanh: `Resampler`, `Gate`, `VoiceGate`, `AutoLevel`, tham số `OwnVoice`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C12 và mục "Quy tắc chung"; architecture/kien-truc-dich.md bảng thư viện (dòng Resample); mã F-14.
Phạm vi: bốn lớp trên, xử lý theo khối như bản Python (trạng thái giữ giữa các khối, `flush`).
Quyết định cần số đo: bản Python resample bằng `soxr`. So `rubato` và binding `libsoxr` với đầu ra của Python trên cùng mẫu (16 kHz ↔ 24 kHz ↔ 48 kHz), báo sai lệch và độ trễ nhóm, rồi đề xuất một cái.
Bằng chứng: tầng 4 trong ngưỡng đã chốt ở C05 cho từng lớp, có ca khối rất ngắn, im lặng, tín hiệu chạm biên. Các ca `test_auto_level`, `test_voice_gate`, `test_own_voice_gate`, `test_capture_compensation` có mặt.
Chọn thư viện theo Quyết định trước Q4, ngưỡng theo Q3; số đo của cả hai thư viện ghi vào Decisions.
Ngoài phạm vi: mở thiết bị, `Player`, `Relay`, `Passthrough`.

The signal processing between the devices and the engines (capture to 16 kHz, your own voice through the gates and the level, the meeting capture's gain) moves to the Rust core, proven sample by sample against the Python module at tag `python-baseline-2026-12-03` (`meeting-translator-spec@5e57783:handoff/loi-rust.md`, C12; F-14). `Player` (C13), `Passthrough` and `Relay` (C30) build on it.

**The user's words:** None asked (unattended run; handoff "Quyết định trước" Q3, Q4, Q5, Q8 apply).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Resample through libsoxr, bound by `soxr-sys` 0.1.3 (raw FFI, builds libsoxr's C with `cc` and the MSVC compiler Rust already needs) | `rubato` 5.1 (pure Rust); `soxr`/`libsoxr` crates (need pkg-config and an installed libsoxr); `media-soxr-sys` (needs CMake and libclang) | Q4: the smaller deviation from Python's `soxr` wins, and it must build here with no extra toolchain. Measured on 40 generated cases (tone, harmonics, LCG noise, int16 extremes, silence; 0.5 s; 16k↔24k↔48k, 44.1k↔48k; 10 ms chunks): libsoxr binding, largest difference 2 (about 40 % of samples off by 1 or 2), lengths and output per call equal, no lag; `rubato` `Fft`: largest difference 11 on tones, 1 063–35 830 on noise and square waves, one sample longer at 44.1k→48k; `rubato` sinc (256 taps, cubic): 233–1 066 on tones, up to 48 364, lag of one sample. Delay: libsoxr's streaming output is time-aligned with its input (it holds 14–32 ms of input before the first output, as Python does); `rubato` `Fft` adds 5 ms (`output_delay` 80–240 frames) and its sinc 2.6–8 ms, to trim |
| Python's `soxr` wheel uses a fork of libsoxr (dofuuz/soxr at 88eeb1a) whose int16 output is dithered with a deterministic seed (from the rates, salted per call with the call's length and middle sample); the port asks soxr-sys for float output at int16 scale and applies that dither and libsoxr's x64 rounding (`x·65536 + 32738`, round to even, `>> 16`, clip on overflow) itself | Plain soxr-sys int16 output (dithered with a seed from the clock, so not reproducible); no dither (largest difference 1 on the comparison corpus) | Keeps Python's behaviour (rule 5: nothing "improved"); sample-exact wherever the float results agree, as on most silent input. Not exact elsewhere: the wheel builds libsoxr's SIMD engine (`cr32s`, PFFFT), soxr-sys only the scalar one (`cr32`, fft4g), so a few float results differ in their last bits, which moves some roundings and, through the salt, the dither of that call |
| Tier-4 tolerance for `Resampler`: largest difference 2, output per call and length exact, no lag. **Ngưỡng tạm, chờ duyệt** (Q3): the largest difference measured on the golden corpus (28 cases, 88 419 samples: largest 2, 19 528 samples differ, all lengths per call equal, lag 0; the 4 silent cases match exactly and are held to 0; `levels`: 29 cases, 90 960 samples, 0 differ) | Sample-exact | Not reachable without building the wheel's SIMD engine (a vendored fork of libsoxr, outside Q5) |
| `Gate`, `VoiceGate`, `AutoLevel` and `amplify` match bit for bit (tolerance 0), by doing numpy's arithmetic in its types: float32 blocks, `np.mean` as numpy's pairwise float32 sum, float64 state, Python floats cast to float32 where numpy 2 casts them, the Gate's float64 ramp, `np.percentile`'s linear rule | A float64 port | Rule 5 and Q3's target |
| Clock and key as arguments: `Gate::apply(x, closed, now)`, `own_voice_off(held, playing, translating, wait_s, now)` | Reading a clock inside | Rule 7; the golden script fixes `time.monotonic` from outside the module |
| `amplified` (mt/session.py) ports as `amplify(samples, gain)` on one chunk, and `own_voice_gate` as `own_voice_off`; the session's async plumbing (`FINALIZE`, the source) stays for C33/C36 | Leaving them out | docs/parity/python-tests.md maps `test_capture_compensation` and `test_own_voice_gate` to C12 in mt-dsp |
| Goldens in two new tier-4 modules, `resample` and `levels`, each under its own 512 KiB budget (as `stretch`); float outputs stored as float32/float64 files; `test_voice_gate`'s and `test_auto_level`'s long scenarios run at 1000 Hz with 10 ms blocks; the Rust tests of those Python tests rebuild the signals at the tests' own rates | One file per sample type per module at the original rates (over 1 MiB) | Keeps the repo small; the algorithms only see block lengths and sample values |
| `Resampler::flush` consumes the resampler | A flag checked at run time | Python allows one flush at the end; after it soxr refuses input |
| An empty block while the `Gate` fades returns nothing and leaves the gain as it was | Python's `IndexError` | No output exists to match; ticket for the product lead (Q8) |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/resample.json` and its audio files, when `cargo test` runs, then for every case `mt_dsp::Resampler` returns, call by call, as many samples as Python's `Resampler` did, the output does not lag Python's, and each sample differs by at most 2 (provisional), by none on silent input; the test prints per case and in total the largest difference, the differing samples, both lengths, the lag and the first differing sample.
- **AC-002** `Resampler::new` refuses a rate of 0 and an input/output ratio outside 4e-6–1e9 with an error, as Python's soxr does, and accepts equal rates (no resampling) even at 0.
- **AC-003** Given `tests/golden/levels.json` and its audio files, when `cargo test` runs, then every `Gate`, `VoiceGate`, `AutoLevel` (alone or after the `VoiceGate`, learning only while it is open) and `amplify` case gives Python's output bit for bit, the same open/shut decision per block, and the same final AutoLevel gain.
- **AC-004** `test_auto_level`'s case on the port: a -35 dBFS voice ends between -23 and -16 dBFS; a -12 dBFS voice keeps its level within 0.5 dB with a gain under 1.05; -60 dBFS room noise leaves the gain at 1.0; clicks never pass the 0.9 limit.
- **AC-005** `test_voice_gate`'s case on the port: in the pause after you stop, the room is more than 18 dB lower with the gate than without; while you talk, the level moves less than 0.5 dB; the room alone never opens the gate nor raises the gain; after a knock, a cough or speaking 6 dB softer, the gate is open for every block from 0.3 s after it on.
- **AC-006** `test_own_voice_gate`'s case on the port, with the clock as an argument: off while the key is held, while the translation is pending and while the translated voice plays; back on when all is done, and after `wait_s` when a translation is stuck; `OwnVoice` defaults to full volume with both helpers on.
- **AC-007** `test_capture_compensation`'s case on the port: 100 × (1 / 0.2) is 500; a gain within 1 % leaves the samples as they were.
- **AC-008** The `Gate` part of `test_passthrough` on the port with a scripted clock: untouched when open, a fade out (not a cut) when the key goes down, silence while held and during `hold_s` after release, a fade back in, then untouched; an empty block while fading returns nothing.
- **AC-009** Given the corpora, when `python tests/golden_test.py` runs, then `resample.json`, `levels.json` and every audio file they name match what `mt/audio.py` and `mt/session.py` produce now, and their audio folders hold no file that no case names.
- **AC-010** A changed output sample, a missing or altered audio file, a stray file, or a case missing on either side is reported by its case id; regenerating under the recorded label only adds cases; a corpus case or signal with an unknown name, a bad rate, chunk, block, stage list, parameter, gain or flag, or a repeated id is refused.
- **AC-011** The resample corpus has every pair of 16, 24 and 48 kHz, 44.1→48 kHz, equal rates, two channels (a chunk splitting a frame included), silence, noise, both int16 extremes, one-sample, empty and whole-input chunks, an input shorter than the filter; the levels corpus has every stage list, empty and one-sample blocks, a fade longer than a block, no fade, a voice gate that never opens and one that relaxes after 5 s, AutoLevel learning on some blocks and hitting its limiter, `amplify` within 1 % and clipping, and the cases of `test_passthrough`, `test_auto_level`, `test_voice_gate` and `test_capture_compensation`.
- **AC-012** Each of the two goldens stays within 512 KiB; writing one past its budget fails with the size and writes nothing.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-dsp/tests/golden_resample.rs › resample_matches_python_golden | `cargo test -p mt-dsp --test golden_resample resample_matches_python_golden` |
| AC-002 | crates/mt-dsp/tests/golden_resample.rs › resampler_refuses_zero_rates_and_ratios_out_of_range | `cargo test -p mt-dsp --test golden_resample resampler_refuses_zero_rates_and_ratios_out_of_range` |
| AC-003 | crates/mt-dsp/tests/golden_levels.rs › levels_match_python_golden | `cargo test -p mt-dsp --test golden_levels levels_match_python_golden` |
| AC-004 | crates/mt-dsp/tests/levels.rs › test_auto_level_raises_a_quiet_mic_leaves_a_loud_one_and_never_clips | `cargo test -p mt-dsp --test levels test_auto_level_raises_a_quiet_mic_leaves_a_loud_one_and_never_clips` |
| AC-005 | crates/mt-dsp/tests/levels.rs › test_voice_gate_turns_the_room_down_in_pauses_and_keeps_your_speech | `cargo test -p mt-dsp --test levels test_voice_gate_turns_the_room_down_in_pauses_and_keeps_your_speech` |
| AC-006 | crates/mt-dsp/tests/levels.rs › test_own_voice_gate_keeps_you_off_until_the_translation_played | `cargo test -p mt-dsp --test levels test_own_voice_gate_keeps_you_off_until_the_translation_played` |
| AC-006 | crates/mt-dsp/tests/levels.rs › own_voice_defaults_are_full_volume_with_both_helpers_on | `cargo test -p mt-dsp --test levels own_voice_defaults_are_full_volume_with_both_helpers_on` |
| AC-007 | crates/mt-dsp/tests/levels.rs › test_capture_compensation_scales_the_capture | `cargo test -p mt-dsp --test levels test_capture_compensation_scales_the_capture` |
| AC-008 | crates/mt-dsp/tests/levels.rs › test_passthrough_gate_fades_out_holds_and_fades_back | `cargo test -p mt-dsp --test levels test_passthrough_gate_fades_out_holds_and_fades_back` |
| AC-008 | crates/mt-dsp/tests/levels.rs › gate_returns_nothing_for_an_empty_block_while_fading | `cargo test -p mt-dsp --test levels gate_returns_nothing_for_an_empty_block_while_fading` |
| AC-009 | tests/golden_test.py › test_resample_golden_matches_python | `python tests/golden_test.py` |
| AC-009 | tests/golden_test.py › test_levels_golden_matches_python | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_resample_drift_and_files_are_reported | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_resample_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_resample_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_levels_drift_and_files_are_reported | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_levels_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-010 | tests/golden_test.py › test_levels_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-011 | tests/golden_test.py › test_resample_corpus_covers_rates_chunks_and_edges | `python tests/golden_test.py` |
| AC-011 | tests/golden_test.py › test_levels_corpus_covers_the_python_tests_and_edges | `python tests/golden_test.py` |
| AC-012 | tests/golden_test.py › test_resample_stays_small_and_write_keeps_the_budget | `python tests/golden_test.py` |
| AC-012 | tests/golden_test.py › test_levels_stays_small_and_write_keeps_the_budget | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the shipping Python app is unchanged; the Rust crate has no user yet (parity notes in docs/parity/audio.md)
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat packages the Python app, untouched; `soxr-sys` is a Rust dependency only and builds with `cargo test --workspace` in verify
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent; local signal processing only

## Must never break

- The Python app, `mt/**` and the recorded outputs of the goldens already merged stay unchanged; the new goldens are generated from the Python modules at the baseline, never to make a Rust test pass.
- `cargo test` never runs Python; the Rust tests read only files in the repo.
- A Resampler never loses or duplicates output across calls: per call and in total, it hands out what Python's does.

## Failure modes

- Very short, empty and frame-splitting chunks; silence; input at both int16 extremes → AC-001, AC-003, AC-011.
- Rates soxr cannot handle → AC-002.
- A golden that grows past its budget → AC-012.

## Out of scope

- Opening devices, `Player` (C13), `Relay` and `Passthrough` (C30), the session's capture wrappers (C33).
- The stretch golden and `mt_dsp::stretch` (C05).
- Building libsoxr's SIMD engine to close the last ±2 of the resampler (would need a vendored libsoxr fork, outside Q5).

## Review

Code review (built-in `code-review high --max-findings all`), 2 rounds; reports in `.sdlc/.work/findings/2026-12-04-m-resample-levels/`.

**Round 1** (failed: 4 bugs, all fixed)
- C1 (medium, bug): the tolerance of 2 could not tell a wrong dither from a right one. Fixed: three silent cases added to the resample corpus (only new cases, same label); they exposed C2 and a salt difference (the plain engine returns -0.0 on silence where the wheel's SIMD engine returns +0.0, so a zero is now salted as +0.0). All four silent cases now match exactly, and `golden_resample.rs` holds silent input to 0 (test-change deviation, red re-recorded at Base).
- C2 (medium, bug): no extra random pair was drawn when a call's output is a non-zero multiple of 16, unlike the fork's rint-clip.h. Fixed.
- C5 (low, bug): AutoLevel's peak skipped NaN where `np.max` propagates it. Fixed.
- C6 (low, bug): a Gate case with an empty block crashed the golden script instead of being refused. Fixed.
- C7 (low): the tests rule still said tier-4 files are int16 only. Fixed.
- C3 (low): a chunk splitting a stereo frame drops the partial frame, as Python does. Kept for parity: ticket.
- C4 (low): the Rust levels golden checks only the open flags and the final gain, not the other recorded state. Ticket.

**Round 2** (passed: no bugs). The reviewer also replayed the Rust dither and rounding on the floats of the installed Python wheel and got its int16 output exactly (0 of 37 679 samples differ): the remaining ±2 is the engine, not the port.
- C3 (low): `closed`/`learn` flags accepted JSON booleans. Fixed.
- C5 (low): docs named rubato 1.0 where 5.1 was measured. Fixed.
- C7 (low): an empty input slice was passed to libsoxr as a dangling pointer after the first call. Fixed.
- C1, C2 (low): three coverage checks in `tests/golden_test.py` are looser than their names (the corpus does hold the cases they name). Ticket.
- C4 (low): as round 1 C4. Ticket.
- C6 (low): libsoxr (LGPL-2.1) is linked statically; recorded in the decision that the Rust app's packaging must allow relinking or link it dynamically. Ticket.

**Tickets**
1. Q8: an empty block while the `Gate` fades raises `IndexError` in Python; the port returns nothing and keeps the gain. Product lead to confirm.
2. Resample tolerance 2 (0 on silence) is provisional: ngưỡng tạm, chờ duyệt. Closing it needs libsoxr's SIMD engine (a vendored build, outside Q5).
3. LGPL-2.1 obligations of the statically linked libsoxr, for the packaging change.
4. `golden_levels.rs`: compare the recorded Gate `g`, VoiceGate `voice_g`/`voice` and AutoLevel `level` (needs read-only getters).
5. `tests/golden_test.py`: tighten the "fade longer than a block", "no fade" and "amplify clips" coverage checks.
6. Stereo chunks that split a frame drop the partial frame (Python behaviour); revisit when the Rust capture path is written (C30/C33).
7. `amplify` with a NaN gain: Rust casts NaN to 0, numpy's cast is platform-defined.

**Manual checks:** none needed beyond the automated ones (no device, UI or network in this change); listening to the resampled audio on a real device: chưa làm.

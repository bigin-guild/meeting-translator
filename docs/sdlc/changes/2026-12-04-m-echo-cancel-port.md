# C22 · Port the echo subtraction `mt/echo.py` to `mt_dsp::echo`

## Why

**Request (verbatim):** Port mt/echo.py sang crates/mt-dsp. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C22 và mục "Quy tắc chung"; knowledge/gotchas/echo-and-feedback-loops.md; mã F-05.
Phạm vi: `Reference` (add, get), `_lag` (tương quan chéo), `cancel_echo` (lọc FIR bình phương tối thiểu), resample dùng lớp của C12.
Bằng chứng: tầng 4: tín hiệu "cuộc họp" hư cấu trộn với bản trễ và lọc của "giọng dịch" → phần còn lại sau khi trừ so với bản Python trong ngưỡng, và mức giảm tiếng vọng không kém hơn bản Python. Ca `test_echo_cancel` có mặt.
Lưu ý: bình phương tối thiểu của numpy và của thư viện Rust cho hệ số khác nhau ở mức số thực; so đầu ra, không so hệ số. Thư viện đại số tuyến tính là dependency mới: nêu trong plan.
Ngoài phạm vi: nối vào phiên (C35).

F-05 (`meeting-translator-spec@5e57783:product/feature-inventory.md`) removes the app's own translated voice from a speaker-loopback capture, so the meeting heard on the same device keeps being translated while the voice plays. This change ports `mt/echo.py` at tag `python-baseline-2026-12-03` (unchanged since) to `crates/mt-dsp`: the `Reference` timeline the player feeds, the cross-correlation `_lag`, and `cancel_echo`'s least-squares FIR subtraction. Evidence is parity tier 4 (`meeting-translator-spec@5e57783:architecture/parity.md`; rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; the audio-level guard of `knowledge/gotchas/echo-and-feedback-loops.md`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| No linear-algebra crate. The 17×17 normal equations are solved by Gaussian elimination with partial pivoting (LAPACK `gesv`'s algorithm, first maximum as pivot), the cross-correlation by a radix-2 complex FFT written in the module | `nalgebra` (allowed by Q5) and an FFT crate (not in Q5) | Constitution V: a dependency needs a current requirement, and one 17×17 solve and one correlation per chunk do not need one. Neither numpy's LAPACK nor its pocketfft can be matched bit for bit by any crate, so a crate would buy no closer parity; the handoff says to compare outputs, not coefficients |
| `Reference` resamples with C12's libsoxr layer: `resample.rs` gains a float32 stream (`soxr.ResampleStream(rate, 16000, 1, dtype="float32")`: float in and out, HQ, python-soxr's call pattern) beside the int16 `Resampler`, sharing the same libsoxr handle code | `rubato`; reusing the int16 `Resampler` | Python's reference is float32, never rounded to int16; C12 chose libsoxr (`knowledge/decisions/2026-12-resample-libsoxr.md`) |
| The Rust API is synchronous and takes the clock as an argument (rule 7): `Reference::add(x, rate, t)`, `Reference::get(start, n)`, `CancelEcho::process(chunk, &reference, now)` per capture chunk of int16 samples; `CancelEcho::stats()` gives Python's `stats` dict (`offset`, `strength`, each absent until set) | An async stream wrapper | Wiring into the session's async source (and turning its bytes into samples) is C35. `Reference` keeps its lock (`&self`, `Send + Sync`) because the player thread adds while the capture reads |
| Python quirks kept (rule 1, Q8): an empty chunk passes through; a chunk while our voice plays but is not located yet comes back as silence of the same length; a new run's write position is `max(end, int(t × 16000))`; `get` maps a negative timeline index onto the ring as Python's `%` does. An odd byte count, which Python's `np.frombuffer` refuses, cannot reach the sample API and is C35's to handle | | Port as is |
| Golden `tests/golden/echo_golden.py` over `echo_cases.json` (kinds `reference`, `cancel`), files in `tests/golden/audio/echo/`. `reference` scripts: adds of slices of a generated signal at given rates and times, every get's samples into one float32 file, each add's `run_id`. `cancel` scenarios: a fictional "translated voice" (syllable-shaped noise as in `test_echo_cancel`) at the device rate, delayed by a fractional amount and scaled into a "capture" with fictional "meeting" speech and noise, playback that starts late or pauses, chunk sizes and parameters varied; the manifest holds every add and feed with its time, and per feed the output length and the `stats` after it; the files hold the voice, the capture, the capture without the echo (`clean`) and the output. Time is fixed from outside (`time.monotonic` patched in the script) | Recording numpy's coefficients | The handoff: compare outputs, not coefficients. Inputs are files so Rust needs no numpy generator |
| Thresholds: target sample-exact. Where the two libsoxr builds (C12) and the float sums differ, Q3 applies: the largest difference measured on the corpus becomes the Rust test's constant, marked "ngưỡng tạm, chờ duyệt" in `docs/parity/audio.md`; the echo removed (dB over the second half, against `clean`) must be at least Python's minus a measured margin (target 0) | | Q3 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given the recorded `reference` scripts, `mt_dsp::echo::Reference` gives every `get` within `MAX_ABS_DIFF_REF` of Python's samples (target 0) and every `add` the same `run_id`: contiguous adds at 16, 24 and 48 kHz, a gap over 0.1 s starting a new run, a rate change starting one, a gap under 0.1 s keeping the run, a new run whose time is before the end, a chunk longer than the ring, an empty chunk, gets across the ring's wrap, before the kept window, past the end, of zero length and at a negative index, and a rate of 0 refused with the state unchanged.
- **AC-002** Given the recorded `cancel` scenarios, `CancelEcho::process` returns per chunk as many samples as Python, the same `offset` after each chunk and a `strength` within `MAX_STRENGTH_DIFF` (target 0), and the whole output within `MAX_ABS_DIFF` of Python's (target 0): the scenario of `test_echo_cancel` (48 kHz device, 0.1503 s delay, gain 0.8) in 100 ms and 20 ms chunks and with other parameters, a 16 kHz device whose playback starts late (the capture passes through untouched) and pauses for longer than 0.1 s with another delay after it (relocated), and chunks shorter than four filter lengths (muted until located).
- **AC-003** On every `cancel` scenario that records `clean`, the echo the Rust output removes over its second half is no less than Python's (in dB, minus `MAX_REMOVED_SHORTFALL_DB`, target 0).
- **AC-004** `test_echo_cancel` ported (`crates/mt-dsp/tests/echo.rs`): a voice written at 48 kHz, heard 0.1503 s later at 0.8 of its level with meeting speech and noise in 100 ms chunks on a fixed clock, is removed by more than 25 dB over the second half, and the output stays within 1 dB of the meeting's level.
- **AC-005** While the reference holds nothing loud over the window searched, a chunk comes back unchanged; while our voice plays but is not located, it comes back as silence of its length; an empty chunk comes back empty.
- **AC-006** Given the corpus, `python tests/golden_test.py` finds `tests/golden/echo.json` and its audio files equal to what `mt/echo.py` produces now.
- **AC-007** A drifted output file or op is reported by its case id (and step), a stray or changed audio file is reported, regenerating under the recorded label only adds cases, a malformed corpus is refused, the golden stays within its 512 KiB budget, and the corpus has the case of `test_echo_cancel` and each situation of AC-001, AC-002 and AC-005.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-dsp/tests/golden_echo.rs › reference_scripts_match_python_golden | `cargo test -p mt-dsp --test golden_echo reference_scripts_match_python_golden` |
| AC-002 | crates/mt-dsp/tests/golden_echo.rs › cancel_matches_python_golden | `cargo test -p mt-dsp --test golden_echo cancel_matches_python_golden` |
| AC-003 | crates/mt-dsp/tests/golden_echo.rs › echo_removed_is_not_less_than_python | `cargo test -p mt-dsp --test golden_echo echo_removed_is_not_less_than_python` |
| AC-004 | crates/mt-dsp/tests/echo.rs › test_echo_cancel | `cargo test -p mt-dsp --test echo test_echo_cancel` |
| AC-005 | crates/mt-dsp/tests/echo.rs › quiet_reference_passes_and_unlocated_voice_is_muted | `cargo test -p mt-dsp --test echo quiet_reference_passes_and_unlocated_voice_is_muted` |
| AC-006 | tests/golden_test.py › test_echo_golden_matches_python | `python tests/golden_test.py` |
| AC-007 | tests/golden_test.py › test_echo_drift_and_files_are_reported, test_echo_drifted_op_names_the_case_and_step, test_echo_regenerating_only_adds_cases, test_echo_bad_corpus_is_refused, test_echo_stays_small_and_write_keeps_the_budget, test_echo_corpus_covers_the_python_test_and_situations | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/echo.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1); every constant and default (`RATE`, 12 s, 0.1 s run gap, `window_s` 0.5, `max_delay_s` 0.9, `taps` 8, `memory` 0.97, `recheck_chunks` 10, strength 0.05, the silence level `1e3` per sample, the ridge `1e-6`/`1e-9`) is copied unchanged (rule 5).
- The recorded outputs of every existing golden file in `tests/golden/` do not change; the int16 `Resampler`'s golden (`resample`, `player`) still passes after `resample.rs` is shared with the float stream.
- No new external crate; every corpus signal is generated (no recorded speech, no meeting content).

## Failure modes

- Concurrent use: the player thread calls `add` while the capture side calls `get` and `run_id`; `Reference` takes its lock in each call, as Python's.

## Out of scope

- Wiring `Reference` to `Player::set_echo_ref` and `CancelEcho` into the listen session's source (C35), including the bytes-to-samples step.
- Changing any constant or the algorithm (rule 5, Q8).

## Review

- **What fired and ran:** code review (the change exports `mt_dsp::echo`), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database).
- **Round 1: PASS** (`.sdlc/.work/findings/2026-12-04-m-echo-cancel-port/code-reviewer-r1.md`), seven findings, none high, none a bug in behaviour; the port of `Reference`, `_lag`, `cancel_echo` and the `Soxr` split was found to match `mt/echo.py` and keep the int16 dither sequence.
  - F1 (low): `Soxr::process<T>` was a safe generic over any sample type; fixed in passing: the handle records its input sample size and `process` asserts it.
  - F7 (low): the golden script's `delay2` switch assumed sorted pauses; fixed in passing: pauses must be sorted and disjoint.
  - Tickets: F2 `CancelParams` unchecked (Python checks nothing either; `window_s` under one sample keeps all history, as numpy's `[-0:]`); F3 the silence gate is a float32 dot in numpy and an f64 sum here (documented in `docs/parity/audio.md`; add a golden case near the gate); F4 `MAX_REMOVED_SHORTFALL_DB = 0` compares an in-order dB with numpy's pairwise mean, exact today, may need an epsilon when the corpus grows; F5 a stray golden file is reported once per kind; F6 the wrap coverage predicate also accepts a zero-length get at a boundary.
- **Verify:** passing after the fixes (full `test` and `lint`).
- **Drift:** deviations in the state file (thresholds set to the measured differences, the coverage test's from-test scenario shortened to the budget, `voice_kind` for the muted case, fmt and clippy, the golden audio files named one by one), each locked-test change with a fresh red at Base.
- **Manual checks:** none for this change (no hardware, no window); hearing the subtraction on a real speaker loopback belongs to C35.
- **Golden:** `tests/golden/echo.json` and `tests/golden/audio/echo/` are new (label `python-baseline-2026-12-03`; 4 reference scripts, 2 960 samples, difference 0; 5 cancel scenarios, 65 600 samples, largest difference 1 on 864 samples, all in the 48 kHz scenario; every offset and run id equal; echo removed 24.9641 and 30.4469 dB in both; 506 524 bytes of the 512 KiB budget); no other golden file changed.
- **Provisional thresholds (ngưỡng tạm, chờ duyệt):** output `MAX_ABS_DIFF = 1` (int16), `MAX_STRENGTH_DIFF = 1.76e-7`; reference samples and echo removed held to 0.
- **Lessons filed:** None.

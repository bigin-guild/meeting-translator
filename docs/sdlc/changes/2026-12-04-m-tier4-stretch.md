# C05 · Parity tier 4 (audio samples) and `mt_dsp::stretch`

## Why

**Request (verbatim):** Dựng bộ parity tầng 4 (so mẫu âm thanh) và chứng minh bằng module đầu tiên: `stretch` (WSOLA) của mt/pace.py sang crates/mt-dsp. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C05 và mục "Quy tắc chung"; architecture/parity.md tầng 4; câu hỏi mở T10; mã F-25.
Phạm vi:
- Script Python tạo tín hiệu hư cấu (âm đơn, tổng hài, nhiễu, khoảng lặng, đoạn ngắn hơn 0,1 giây, biên int16), chạy `mt.pace.stretch` ở vài tốc độ và ghi đầu vào, đầu ra vào repo. Giữ tổng dung lượng nhỏ và nêu con số trong plan.
- `mt_dsp::stretch` và test Rust đọc cùng đầu vào, so với đầu ra của Python.
- Đo và báo: sai lệch tuyệt đối lớn nhất, số mẫu lệch, độ dài đầu ra. Đề xuất ngưỡng sai số cho tầng 4 từ số đo này.
Lưu ý: `np.round` làm tròn về số chẵn; `np.correlate(..., "valid")` rồi `argmax` lấy vị trí đầu tiên khi hòa; `int()` cắt về 0. Mục tiêu là khớp từng mẫu; nếu không đạt thì nêu mẫu lệch đầu tiên và nguyên nhân.
Bằng chứng: test Rust khớp từng mẫu hoặc qua trong ngưỡng tạm; các ca của `test_stretch` (tần số trội giữ nguyên, độ dài theo tốc độ) có mặt.
Ngưỡng: theo Quyết định trước Q3.
Dừng và hỏi: dung lượng file âm thanh nếu vượt con số đã nêu.
Ngoài phạm vi: các phần xử lý tín hiệu khác.

`stretch` is how the player speeds a sentence up without changing the voice's pitch (F-25, `meeting-translator-spec@5e57783:product/feature-inventory.md`); the Rust `Player` (C13) needs it. Tier 4 of `meeting-translator-spec@5e57783:architecture/parity.md` compares audio samples within a tolerance that T10 (`meeting-translator-spec@5e57783:decisions/open-questions.md`) leaves open; handoff Q3 says aim for sample-exact and, failing that, set a provisional threshold from the measurements. This change builds that suite once, for the later tier-4 modules (C12, C13, C21, C22) to reuse.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Samples are stored as raw little-endian int16 files in `tests/golden/audio/`, named by the first 16 hex digits of their SHA-256; `tests/golden/stretch.json` maps each case to its input and output file, rate, tempo (repr plus 64 bits) and lengths. `.gitattributes` marks the folder binary | WAV (needs `hound` or a parser in Rust); samples as JSON numbers or hex (3–6× larger) | Smallest on disk, read in Rust with `std` alone; content names share one file between cases (an identity output is its input) |
| The tolerance is a constant in the Rust test (`MAX_ABS_DIFF`), not a field the golden script writes | A tolerance in `stretch.json` | Regenerating the golden must never loosen the check; the threshold is a decision (Q3, T10), not a recorded output |
| Size budget: `tests/golden/audio/` plus `stretch.json` at most 512 KiB, checked by `golden_test.py` | No budget | The request asks for a small, stated number; going past it is the request's "Dừng và hỏi" |
| `pub fn stretch(x: &[i16], tempo: f64, rate: u32) -> Vec<i16>`, re-exported as `mt_dsp::stretch` from module `wsola`; the identity path returns a copy | `Cow` to mirror Python returning `x` itself | No caller needs the alias; the Player (C13) owns the audio it plays |
| The arithmetic follows numpy step for step: the Hann window as `0.5 + 0.5*cos(pi*n/(M-1))` over `n = 1-M, 3-M, …`; correlation summed in f64 (exact here: products of int16 values over at most a frame stay below 2^53); first index of the maximum; frames added into `out` and `norm` in frame order; `round_ties_even`, clip, cast | Re-deriving the window as `0.5 - 0.5*cos(2πk/(M-1))` | The same operations in the same order give the same bits; the other form of the window differs in the last bits |
| `crates/mt-dsp` gets `serde_json` as a dev-dependency (Q5), only to read `stretch.json` in the test | A hand parser | Same crate and version mt-core already uses |
| Remove `crates/mt-dsp/tests/smoke.rs` (handoff rule 12) | Keep it | mt-dsp gets its first real test |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/stretch.json` and its audio files, when `cargo test` runs, then for every case `mt_dsp::stretch` returns as many samples as Python did and each sample differs from Python's by at most the tier-4 tolerance of `stretch` (the target is 0); the test prints, per case and in total, the largest absolute difference, the number of differing samples, both lengths, and the first differing sample.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `stretch.json` and every audio file it names match what `mt/pace.py` produces now, and `tests/golden/audio/` holds no file that no case names.
- **AC-003** A changed output sample, a missing audio file or a case missing on either side is reported by its case id; regenerating under the recorded label only adds cases; a corpus case with an unknown signal, a non-number tempo or rate, or a repeated id is refused.
- **AC-004** The corpus holds a pure tone, a sum of harmonics, seeded noise, silence, a signal with silent gaps, a signal reaching both -32768 and 32767, inputs shorter than 0.1 s, exactly `rate // 10` samples and one sample fewer, tempos below 1, at 1.0, within 0.01 of 1.0 and above 1, at least three sample rates including one with an odd frame length, and `test_stretch`'s case (a 2.0 s 220 Hz tone at 24000 Hz, tempos 1.25 and 1.0, as `tests/pace_test.py` builds it), whose recorded output keeps its dominant frequency within 3 Hz of 220 and its length within 2 samples of the input's divided by 1.25.
- **AC-005** The Rust output of `test_stretch`'s case has a length within 2 samples of the input's divided by 1.25 and a zero-crossing frequency within 3 Hz of 220.
- **AC-006** `tests/golden/audio/` plus `stretch.json` stay within 512 KiB; a larger total fails `golden_test.py` with the size.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-dsp/tests/golden_stretch.rs › stretch_matches_python_golden | `cargo test -p mt-dsp --test golden_stretch stretch_matches_python_golden` |
| AC-002 | tests/golden_test.py › test_stretch_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_stretch_drifted_golden_names_the_case | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_stretch_missing_changed_and_stray_audio_files_are_reported | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_stretch_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_stretch_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_stretch_gaps_past_int16_are_clipped | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_stretch_corpus_covers_edges_and_test_stretch | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_stretch_test_case_keeps_pitch_and_length | `python tests/golden_test.py` |
| AC-005 | crates/mt-dsp/tests/golden_stretch.rs › test_stretch_case_keeps_pitch_and_length | `cargo test -p mt-dsp --test golden_stretch test_stretch_case_keeps_pitch_and_length` |
| AC-006 | tests/golden_test.py › test_stretch_golden_stays_small | `python tests/golden_test.py` |
| AC-006 | tests/golden_test.py › test_stretch_write_refuses_past_the_budget_and_writes_nothing | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes (serde_json is a dev-dependency of mt-dsp)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/pace.py`, `tests/pace_test.py` and every other file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of `text.json`, `fillers.json`, `events.json` and `pace.json` do not change.
- No crate outside Q5; mt-dsp gains only the dev-dependency `serde_json`.
- The audio in the repo is generated (tones, noise from a fixed seed, silence), never recorded speech (rule 3).

## Out of scope

- Resampling, gates, levels, echo removal, pitch, mixing (C12, C21, C22, C13) and the `Player` (C13).

## Review

- **What fired and ran:** code review (the change exports `mt_dsp::stretch` and adds a dev-dependency), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low, no path in `areas.sensitive` or `areas.ui`).
- **Round 1:** FAIL on bugs, no high (`.sdlc/.work/findings/2026-12-04-m-tier4-stretch/code-reviewer-r1.md`). F1 (medium, bug) a NaN tempo gave an empty output and a zero or tiny tempo overflowed: now `assert!(tempo > 0.0)` after Python's identity check, with unit tests. F2 (low, bug) the `gaps` signal was not clipped and `on`/`off` unchecked: fixed, test added. F3 (low, bug) `write()` wrote the manifest before the audio and checked the budget only in a later test: it now runs once, refuses past the budget before writing anything, writes audio then manifest, removes strays last; test added. F4 (low, bug) no case reached an empty output, a splice search range of 0 or the hop-0 return: corpus cases `tone-empty-output` and `rate-80-1.3`, Rust unit test. F8 (low, bug) the Rust pitch check used a fixed rate: reads the case's rate. F5, F6, F7, F9 (low, style): dead `hanning` arms removed, private doc comments made `//`, comments that named the handoff reworded, the bundled Python tests split.
- **Round 2 (closing check):** PASS, no high (`code-reviewer-r2.md`). Every round-1 finding gone except as below. Low bugs fixed without another round: R2-F1 the hop-0 return ran before the tempo assert and ignored an empty output (now identity check, assert, then hop 0 returns nothing when `n_out` is 0, as Python does); R2-F3 a checked output length with a panic message; R2-F5 the Python pitch check asserts the case's rate; R2-F8 `.gitattributes` keeps `stretch.json` LF so the on-disk size matches what `write()` checked, and only files are removed as strays. R2-F2, F6, F7 fixed in wording, comments and the Acceptance tests table.
- **Measurements (Q3):** 32 cases, 198 762 samples, largest difference 0, differing samples 0, every length equal. `stretch` is sample-exact; tolerance `MAX_ABS_DIFF = 0`; no provisional threshold. Golden size 491 515 bytes of the 512 KiB budget. Detail and mutants in `docs/parity/audio.md`: rounding half away from zero moves 1 sample, the last instead of the first correlation maximum moves 5 750, normalising above 0 instead of 0.1 moves 1 777; the textbook Hann form changes window bits but no output sample on this corpus.
- **Tickets:**
  - Q8, for the product lead: Python's `stretch` loops forever at a rate below 67 Hz (output hop 0) when there is output; the port returns the input there instead.
  - A negative tempo: Python returns zeros or raises depending on length; the port panics. A positive tempo near 1e-6 makes both try to allocate tens of GB (Python `MemoryError`, Rust aborts). The Player only passes `decide`'s results (at least 1.0).
  - R2-F4: several stretch tests in `tests/golden_test.py` still check more than one behaviour (tests rule); split them when the file is next touched.
- **Drift:** recorded in the state file's Deviations: the audio files named one by one; the hop-0 return; the test-lock changes after each review round; AC-005's Python check moved into AC-004 (the test lock keeps one file per AC).
- **Manual checks:** none for this change (no hardware, no window).
- **Test runs:** the known flaky `tests/app_test.py › test_passthrough` failed in three full verify runs and passed on each rerun; no other failure.

# C14 · Port the voice choice of `mt/soniox.py` to `mt_core::voices`, with goldens

## Why

**Request (verbatim):** Port phần chọn giọng của mt/soniox.py sang crates/mt-core (module `voices`) với golden. Track đề xuất: S.
Spec: meeting-translator-spec handoff/loi-rust.md, change C14 và mục "Quy tắc chung"; mã F-21 (phần nhận dạng tên giọng), F-22.
Phạm vi: `Voices` (`_pick`, `get`, `other_kind`), `voice_list`, phần không dùng mạng của `check_voice` (tên có sẵn, giọng clone dạng UUID), các bảng `SPEAKER_VOICES`, `BUILTIN_VOICES`, `VOICE_GENDER`, `GENDER_VOICES`.
Bằng chứng (golden): chuỗi người nói và giới tính hư cấu → giọng được gán giống bản Python, gồm: nhiều người hơn số giọng, đổi giới tính sau khi đã gán, giọng của người dùng trùng giọng trong bảng, kết nối mới đặt lại trạng thái. Các ca `test_voice_per_speaker`, `test_speaker_names_by_gender` (phần gán) có mặt.
Ngoài phạm vi: đo cao độ (C21), gọi TTS (C15).

Mỗi người nói trong cuộc họp được đọc bằng một giọng riêng, theo giới tính khi đã biết (F-22), và tên giọng người dùng gõ được nhận ra (F-21), `meeting-translator-spec@5e57783:product/feature-inventory.md`. `speak()` của bản Rust (C16) và màn thiết lập cần đúng các lựa chọn của `mt/soniox.py` tại tag `python-baseline-2026-12-03` (không đổi tới `main`). Bằng chứng ở tầng 1 (`meeting-translator-spec@5e57783:architecture/parity.md`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `Gender { M, F }` enum; `get(speaker: Option<&str>, gender: Option<Gender>)`, `other_kind(speaker: Option<&str>, gender: Gender)` | Strings `"m"`/`"f"` | Python only knows those two (`GENDER_VOICES[gender]` raises otherwise); the golden script refuses any other value |
| `of` and `alt` are `Vec<(String, String)>` in insertion order, read through `of()`, `alt()` and `voice_of(speaker)` | `HashMap` | Rule 7: Python's dicts keep insertion order; the golden records both maps after every op |
| `other_kind`'s key is `"{speaker}:{gender}"` with `None` written `None`, as Python's f-string does | A tuple key | Keeps Python's collision of speaker `None` with a speaker named `"None"` (case `other-kind`); Q8 if it matters |
| Case-insensitive comparison uses `mt_core::fillers`' Python `str.lower` (made `pub(crate)`) | `str::to_lowercase` | Final sigma and Unicode 15.0 (gotcha `python-rust-text-parity`); cases `final-sigma-dedupe`, `kelvin-sign-*`, `dotted-capital-i-*` |
| `voice_list` splits on `,`/`;` and strips with `text::strip` (Python whitespace) | `trim()` | U+001C–U+001F; case `py-space` |
| The UUID check is written by hand (36 chars, hyphens at 8/13/18/23, ASCII hex either case) | `regex` with `(?i)` and `^…$` | Python's `fullmatch` is anchored to the very end (no final `\n`); hand code says it plainly; cases `uuid-*` |
| `VOICE_GENDER` is a const array of pairs in Python's dict order, with `voice_gender()` for lookup (exact case, as Python's dict) | A map | Lookup order is observable in the golden table; a voice typed `maya` has no gender in Python either (case `user-voices-other-case-in-pool`) |
| No new crate | | `serde_json` (already a dev need of mt-core) reads the golden |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/voices.json`, when `cargo test` runs, then the four tables, `voice_list`, `check_voice` and every `Voices` script (result, `of` and `alt` after each op, `order`, `main`) equal Python's.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/voices.json` matches what `mt/soniox.py` produces now, case by case.
- **AC-003** A drifted case (a step's voice, a table entry) or a case missing from the corpus is reported by its id and step.
- **AC-004** Regenerating under the recorded baseline only adds cases; a moved output needs a new label.
- **AC-005** A script with no ops, an unknown op, a wrong argument count, a non-string speaker, a gender other than `"m"`/`"f"` (or none for `other_kind`), a non-string `voices` or a bad pool is refused, and so is a `voice_list`/`check_voice` case without text.
- **AC-006** The corpus holds the `Voices`, `voice_list` and `check_voice` calls of `test_voice_per_speaker` (and its speak run's assignment), the assignment part of `test_speaker_names_by_gender`, and cases with more speakers than voices (overall and of one gender), a voice changed once gender is known, the user's voice also in the pool (same and other case), a new connection (reset) then a speaker heard again, `other_kind` out of free voices, a cloned voice kept for either gender and an empty pool.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_voices.rs › voices_match_python_golden | `cargo test -p mt-core --test golden_voices` |
| AC-002 | tests/golden_test.py › test_voices_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_voices_drifted_golden_names_the_case | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_voices_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_voices_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-006 | tests/golden_test.py › test_voices_corpus_covers_the_python_tests_and_edges | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/**`, `app.py`, `main.py` and the Python tests stay as they are (handoff rule 1).
- The recorded outputs of every other golden file do not change.
- `mt_core::fillers` behaves as before (only a visibility change).

## Out of scope

- Pitch and gender measurement (C21), TTS calls and the network check of a voice name (C15), `speak()`'s `pick` and `voice_pick` event (C16).

## Review

- **What fired and ran:** code review (the change exports `mt_core::voices`), built-in `code-review` at `high --max-findings all`, round 1. Security and UI did not fire (risk low, no path in `areas.sensitive` or `areas.ui`).
- **Verdict:** round 1 PASS: four findings, all low, none a bug in the port (`.sdlc/.work/findings/2026-12-04-s-voices-port/code-reviewer-r1.md`).
- **Fixed:** F2–F4, the coverage guards of `test_voices_corpus_covers_the_python_tests_and_edges` now check what their labels say (distinct speakers of one gender against that case's list size; the same speaker heard before and after a reset; an unknown-gender voice kept by the same speaker; a voice first given without gender then moved). Each guard was checked to fail when its case is dropped from the corpus.
- **Tickets:**
  - Q8 (F1), cần Danh xem: a user voice typed in another case than the built-in name (`nina`) has no gender (`VOICE_GENDER` matches exact case) and does not count as taken against `Nina` from `GENDER_VOICES`, so two speakers can be read by the same TTS voice. Ported as is; case `user-voices-other-case-in-pool` records it. `app.py` saves names through `check_voice`, which avoids it; the Rust settings (C06) and session should do the same.
  - Q8: `other_kind`'s key writes speaker `None` as `"None"`, so it shares a slot with a speaker named `"None"` (Soniox speakers are digits, so harmless); ported as is.
- **Manual checks:** none for this change (no hardware, no window).
- **Test runs:** see the PR body (full `test` and `lint` after the final commit).

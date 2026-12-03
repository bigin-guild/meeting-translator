# C02 · Port `mt/fillers.py` to `mt_core::fillers`, with goldens

## Why

**Request (verbatim):** Port mt/fillers.py sang crates/mt-core (module `fillers`) với golden, trên bộ parity tầng 1 đã có. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C02 và mục "Quy tắc chung"; mã F-44.
Phạm vi: `clean`, `live`, `backchannel`, `Repeats.again` và các hàm chúng gọi. Thêm tests/golden/fillers_golden.py, fillers_cases.json, fillers.json theo đúng mẫu của text (nhãn baseline, chỉ thêm case, báo case lệch theo id); tests/golden_test.py kiểm cả hai module.
Corpus hư cấu phải có: từ đệm tiếng Anh và tiếng Việt (um, uh, ờ, ừm), nói lắp lặp cụm, "kiểu như" giữa câu, từ đệm đứng đầu câu và sát dấu câu, chữ hoa chữ thường có dấu, tiếng Việt dạng tách dấu, câu chỉ toàn từ đệm, câu không có gì để bỏ.
Lưu ý: module có 13 chỗ dùng regex, một chỗ lookahead (`_KIEU_NHU_MID`) và `re.IGNORECASE`; mỗi khác biệt Python và Rust tìm ra thì thêm case golden và một dòng vào knowledge/gotchas/python-rust-text-parity.md.
Bằng chứng: test Rust so từng ký tự với golden cho mọi hàm công khai; hai đột biến của bản port mỗi cái làm ít nhất một case fail.
Ngoài phạm vi: nơi gọi fillers (transcript, phụ đề, giọng đọc).

Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (the file is not yet committed there; read from the working tree) (change C02, "Quy tắc chung", "Quyết định trước"), feature F-44. The transcript (C08) and the voice (C16) depend on this module; it is the second module on the tier-1 harness that the `text` change built.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Python's `\w` is written `[\p{L}\p{N}_]` in the Rust patterns | Rust's `\w` | Checked over every code point of Python 3.12 (Unicode 15.0): Python's `\w` is exactly letters, numbers and `_`. Rust's `\w` adds combining marks and drops `No` (`½`, `²`), so decomposed Vietnamese and fractions tokenize differently |
| `str.isdigit` is `\p{Nd}` plus the 128 `No` digits (superscripts, circled digits; 20 ranges listed in the code) | `char::is_numeric`, `is_ascii_digit` | `is_numeric` also takes `½` and Roman numerals, `is_ascii_digit` misses `²` and Arabic-Indic digits |
| `kiểu như` under `re.IGNORECASE` is spelled as explicit classes (`[kK\x{212A}][iIİı]…`), no `(?i)` | `(?i)` in the `regex` crate | Python's ignore-case lets `i` match `İ` and `ı`; Unicode simple case folding (the crate's) does not. The classes list exactly what Python matches, checked over every code point |
| The `_KIEU_NHU_MID` lookahead `(?=\s*\S)` is a check on the rest of the text after each match | `fancy-regex` | It only asks "is anything but whitespace left", which a plain check states; no new dependency. A rejected match cannot hide another one inside it (it ends at the text's last comma) |
| `Repeats` keeps what it read in a `Vec` in insertion order, like the Python `dict` | `HashMap` | Same order as Python for free; only membership is read |
| `serde_json` (dev) gets its `float_roundtrip` feature | default float parsing | Repeats' window test `now - t <= window` is compared at the exact boundary; the default parser may be one ULP off |
| The golden helpers shared by both modules (`by_id`, `diff`, `regenerate`, `write`) move to `tests/golden/common.py`; `text_golden.py` keeps its names and outputs | Copying them into `fillers_golden.py` | One rule for "only add cases under the recorded label" across modules |
| Real meeting sentences in `test_fillers` are rewritten as fictional ones with the same shape in the corpus | Copying them | Rule 3 (fictional data), the handoff note from C01 |

## Acceptance criteria

- **AC-001** Given the committed `tests/golden/fillers.json`, when `python tests/golden_test.py` runs on an unchanged `mt/fillers.py`, then the fillers check passes because every regenerated `clean`, `live`, `backchannel` and `Repeats.again` output is equal; the text check still passes and `tests/golden/text.json` is unchanged.
- **AC-002** Given a fillers golden file whose recorded output differs, misses or repeats a case, the check fails naming the case id (and the step, for a `Repeats` script); regenerating under the recorded baseline label may only add cases.
- **AC-003** The fillers corpus covers, each tagged: English and Vietnamese fillers (um, uh, ờ, ừm), a repeated phrase, a repeated word after a comma, "kiểu như" mid-sentence, at the start and at the end, fillers at a sentence start and next to punctuation, upper and lower case with diacritics, decomposed Vietnamese, a text of fillers only, a text with nothing to drop, backchannel answers, cut-off repeats, and one case for each Python–Rust difference found (`\w` and combining marks, `isdigit`, ignore-case `i`, `str.isspace`); the cases of `test_fillers`, `test_live_caption_fillers` and `test_cut_off_repeats_read_once` are present in fictional form.
- **AC-004** For every golden case, `mt_core::fillers::clean` returns the same string as Python's `clean`.
- **AC-005** For every golden case, `mt_core::fillers::live` returns the same string as Python's `live`.
- **AC-006** For every golden case, `mt_core::fillers::backchannel` returns the same answer as Python's `backchannel`.
- **AC-007** For every golden script, `mt_core::fillers::Repeats::again` returns the same answer at each step as Python's, with the default and with a given window and word limit.
- **AC-008** Two mutations of the port (a Python–Rust class difference undone, the lookahead check dropped) each make at least one golden case fail.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/golden_test.py › test_fillers_golden_matches_python | `python tests/golden_test.py` |
| AC-002 | tests/golden_test.py › test_fillers_drifted_golden_names_the_case, test_fillers_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_fillers_corpus_covers_hard_cases | `python tests/golden_test.py` |
| AC-004 | crates/mt-core/tests/golden_fillers.rs › clean_matches_python_golden | `cargo test -p mt-core --test golden_fillers clean_matches_python_golden` |
| AC-005 | crates/mt-core/tests/golden_fillers.rs › live_matches_python_golden | `cargo test -p mt-core --test golden_fillers live_matches_python_golden` |
| AC-006 | crates/mt-core/tests/golden_fillers.rs › backchannel_matches_python_golden | `cargo test -p mt-core --test golden_fillers backchannel_matches_python_golden` |
| AC-007 | crates/mt-core/tests/golden_fillers.rs › repeats_match_python_golden | `cargo test -p mt-core --test golden_fillers repeats_match_python_golden` |
| AC-008 | manual | mutation testing: each mutant is applied to `fillers.rs` by hand, the golden tests run, and the result is recorded in `## Review` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes; README's Tests section already names the golden check
- [x] Screenshots of every window a UI change touches — n/a: no window changed
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset the build packages changed; the Rust changes are not packaged
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- The Python app is the shipping app: `app.py`, `main.py`, `mt/**` do not change.
- `tests/golden/text.json` keeps every recorded output byte for byte.
- Golden inputs are fictional: no real meeting text or names.
- The golden file is never regenerated to make a failing Rust test pass.

## Out of scope

- Callers of fillers (transcript C08, captions C07, the voice C16).
- Removing `crates/mt-core/tests/smoke.rs` (rule 12; left from the `text` change, ticket).

## Review

- **Fired and chosen:** code, because `## Public Surface` is not none (new `mt_core::fillers` exports, a dev-dependency feature); run without asking (low risk). Security and UI did not fire: no sensitive or UI path, no untrusted input reaching a shell, path or database.
- **Round 1** (built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-03-m-fillers-port/code-reviewer-r1.md`): FAIL — F1, F2, F3.
  - **F1** (medium, bug): Python 3.12 has Unicode 15.0 tables, Rust's `std` and `regex` newer ones, so characters assigned or re-cased since (e.g. `ɤ` gained an uppercase, the Garay letters) were letters, digits or cased in Rust only. Fixed for the whole class: every code point was compared under Python 3.12 and Rust 1.100 / `regex` 1.13.2; `newer!` (43 ranges) is taken out of the word and digit classes and keeps its case, `RECASED` (9 letters) keeps its case, and lower-casing goes through `lower()`. Golden cases tagged `py-unicode-15` failed before the fix.
  - **F2** (medium, bug): `--write <label>` relabelled both golden files, so a new label for fillers would have switched off the text file's only-add-cases guard. Now `--write <module> <label>`, one module per call (`test_write_takes_one_module_and_its_label`).
  - **F3** (low, bug): a refused fillers write left `text.json` already rewritten. Gone with one module per call.
- **Round 2** (closing check → `code-reviewer-r2.md`): PASS. R2-F1 (medium, bug): F1 was still open for final sigma, because `str::to_lowercase` decides it with the newer Cased and Case_Ignorable tables (43 new marks; U+1171E and U+0295 changed). Fixed after the round, test first (`sigma-*` repeats scripts failed first): `lower()` maps character by character and applies Python's final-sigma rule with Cased and Case_Ignorable corrected to Unicode 15.0. Checked over every code point in four sigma contexts (0 mismatches) and by 40,000 random inputs through both implementations after the last fix (0 mismatches). R2-F2 (stale `--write` usage in both Rust tests' missing-file message) and R2-F3 (U+0295 noted in the comment and the gotcha) were fixed in passing; the golden generator now refuses to run on a Python whose Unicode is not 15.0.
- **Decision added in review:** parity is checked against Python 3.12's Unicode 15.0. The exception lists in `fillers.rs` are for Rust 1.100 and `regex` 1.13.2; see the gotcha.
- **Tickets:**
  - R2-F4: nothing in `cargo test` notices when a toolchain or `regex` update brings newer Unicode tables than the lists were made for; add a sentinel test or pin `regex`.
  - R2-F5: `newer()` and `is()` run a regex per character, and `core()` is recomputed inside the repeat loops. Slow on long turns, but the output is correct. Use a range table or compute `core()` once per token.
  - Q8: `mt/fillers.py` turns "Mm-hmm, sure. Uh-huh." into "Sure.." (two full stops, case `en-hyphen-fillers`); the port keeps it.
  - Rule 12: `crates/mt-core/tests/smoke.rs` is still there.
- **Mutations (AC-008, checked by hand):** each mutant was applied to `fillers.rs` and the golden tests were run. Rust's own `\w` failed `vi-nfd-stutter` (and, after F1, `py-unicode15-new-letter-word`). Dropping the lookahead check failed `kieu-nhu-twice-at-end`. `(?i)` instead of the spelled-out classes failed `py-ignorecase-dotless-i`. `\p{N}` for `isdigit` failed `py-isdigit-fraction`. Rust whitespace in `split` failed `py-space-unit-sep`. `<` for `<=` in the window failed `window-edge` step 1.
- **Drift and manual checks:** six deviations are in the state file. Each test change was proven failing again at Base (`verify.py red --at`): `golden_fillers.rs` (rustfmt, message), `golden_test.py` (`--write` per module, the `py-unicode-15` tag), `golden_text.rs` (message only). The docs changed are `knowledge/index.md` and `.claude/rules/tests-tools.md`. `tests/golden/text.json` is unchanged. The real-meeting sentences of `test_fillers` are in the corpus only as fictional rewrites. The only manual AC is AC-008, done above.
- **Lessons filed:** [knowledge/gotchas/python-rust-text-parity.md](../../../knowledge/gotchas/python-rust-text-parity.md) (`\w`, `isdigit`, ignore-case, `split()`, lookahead, Unicode version, final sigma).

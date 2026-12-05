# C06 · Port `mt/settings.py` to `mt_core::settings`, with goldens

## Why

**Request (verbatim):** Port mt/settings.py sang crates/mt-core (module `settings`) với golden. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C06 và mục "Quy tắc chung"; mã F-50, F-51; constitution mục VI.
Phạm vi: `Direction`, `Overlay`, `Settings`, `load`, `_fill` (chuyển đổi file của bản cũ), `save`, `snapshot`, `apply_profile`, `APP_WIDE`, `path`, `notes_path`, `transcript_dir`.
Bằng chứng (golden): một bộ file settings.json hư cấu của các bản cũ (thiếu trường, trường đã đổi tên, có profile, giá trị sai kiểu, file rỗng, file hỏng) → kết quả `load` giống bản Python từng trường; file do bản Rust `save` giống từng byte file bản Python ghi cho cùng dữ liệu; file bản Rust ghi được bản Python đọc lại không mất gì. Các ca của `test_settings_roundtrip`, `test_profiles`, `test_transcript_settings`, `test_notes_settings` có mặt.
Lưu ý: thứ tự khóa và cách thụt lề của `json.dumps`; đường dẫn lấy từ APPDATA; trường lạ trong file phải được xử lý như bản Python.
Không bao giờ: ghi API key vào settings hay profile.
Dependency dự kiến: serde, serde_json.
Ngoài phạm vi: giao diện thiết lập; thêm hay đổi tên bất kỳ trường nào.

Settings and profiles (F-50, F-51, `meeting-translator-spec@5e57783:product/feature-inventory.md`) are what users keep across updates; constitution VI says a `settings.json` from any earlier version must still load. While both apps exist they read and write the same `%APPDATA%\MeetingTranslator\settings.json`, so the Rust core must read every file the Python app reads into the same values, and write the same bytes. Behaviour is `mt/settings.py` at tag `python-baseline-2026-12-03` (unchanged since). Evidence is parity tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| A small JSON reader and writer that behaves like Python's `json` (`mt_core::pyjson`): keeps key order, a repeated key keeps its first place and its last value, accepts `NaN`/`Infinity`/`-Infinity`, keeps integers past `i64` as their digits, refuses more than 4300 digits (Python's `ValueError`), and writes `json.dumps(…, ensure_ascii=False, indent=2)` with Python's float `repr` (`events::py_float_repr`) | `serde_json::Value` | `serde_json` without `preserve_order` sorts keys, with it pulls `indexmap` (not in Q5); it refuses `NaN`, which Python writes for a NaN opacity and reads back; profiles are arbitrary JSON that must come back in the same order and spelling |
| `load` returns `Result<Settings, PyError>`: `Ok(defaults)` where Python catches `OSError`/`ValueError` (missing file, bad UTF-8, broken JSON, an int field holding NaN), `Err` naming the exception where Python's `load` raises (a top-level value that is not an object: `TypeError` or `AttributeError` as Python picks; an int field holding ±Infinity: `OverflowError`; an overlay with `font_size` 0 and an old `h`: `ZeroDivisionError`; an integer too big for a float in a float field: `OverflowError`) | Returning defaults for those | Q8: port the Python behaviour as is and file a ticket; the golden records the exception name |
| `apply_profile` returns `Result` too and propagates every error, `ValueError` included, as Python's does | | Same reason |
| Field conversion as `_fill`: a bool goes into an int or float field as 0/1; a float into an int field is cut toward zero; a nested object is filled from the class defaults (`Direction()`, `Overlay()`), not the per-direction defaults of `Settings()` | | That is what `_fill(type(cur), val)` does; golden cases `listen-empty-object`, `speak-empty-object` pin it |
| Integers past `i64` in an int field are saturated to `i64` | Big integers | No settings file can hold one from the app; clamped fields give Python's result; the unclamped ones (`x`, `y`, `w`, `h`, `font_size`, `compact_x`, `compact_y`) differ from Python, which keeps the big integer. Not in the corpus; ticket |
| `path`, `notes_path` and `transcript_dir` take the environment through a lookup (`path_in`, `notes_path_in`, `transcript_dir_in`) and the plain functions read the process environment; home is Python's `ntpath.expanduser` rule (`USERPROFILE`, else `HOMEDRIVE` + `HOMEPATH`); `None` where Python raises "Could not determine home directory" | `std::env::home_dir` | Same answer as Python on every environment the golden lists, and testable without changing the process environment |
| `save` writes `<name>.tmp` then renames over the file, with `\r\n` line ends on Windows | `\n` only | Python's `write_text` is text mode: on Windows every `\n` becomes `\r\n`; the request asks for the same bytes |
| The golden records, per case, the text `json.dumps(asdict(s), ensure_ascii=False, indent=2)` of the loaded settings, so one comparison checks every field and the save format; the Rust test also saves each to a file and compares bytes, and loads each recorded text back to the same text | Per-field JSON | Field-by-field equality and byte-identical writing in one record; a mismatch is reported at its first differing line |
| "Python reads the Rust file back without loss" is checked on the Python side: every recorded text (which the Rust test proves Rust writes byte for byte) is loaded and saved by `mt/settings.py` and must come out identical | Running Python from `cargo test` | Rule 2: `cargo test` does not call Python |
| Cases that start from `Settings()` and change fields (`set`, dotted paths) mirror the four Python tests; the Rust side checks their recorded text through load and save | A Rust setter by path | No API beyond the Python one |

| A Python string may hold a lone surrogate (`json.loads('"\udc80"')`); `pyjson` keeps one inside a Rust `String` as U+FDD0 followed by U+E000 + its offset from U+D800, and a real U+FDD0 as two of it, so every Python string has one spelling (`pyjson::LONE`) | Refusing the file (the round-1 code: `load` gave the defaults and the next save wiped the user's settings); U+FFFD (loses the value, and a save would write it); a `PyStr` type for every string field (a much larger API for a string no app writes) | Added in the extra round Danh allowed (dot-a2 D2): `load` must fall back to the defaults only where Python does. U+FDD0 is a noncharacter, set aside for internal use; only strings that hold a lone surrogate or a U+FDD0 are spelled differently |
| `save` refuses settings holding a lone surrogate (`io::ErrorKind::InvalidData`, "UnicodeEncodeError") and leaves the file as it was; `dumps` and the golden write the surrogate as its `\udXXX` escape, and the golden marks the case `save_raises` | Writing the escape to the file | Python's `save` raises `UnicodeEncodeError` there and the old file stays; the escape is only how the golden can hold the text. Python leaves an empty `settings.tmp` behind; Rust does not create one |
| The paths are spelled as `str(pathlib.Path(...))` spells them: backslashes, no trailing or doubled separator, no `.` part (`py_path`); the test compares strings | Comparing `PathBuf`s by components (round 2, F4) | A caller that shows or stores the path gets Python's string |

**Inputs Python's `json.loads` reads (F1, by class).** Every input below is a load case in `tests/golden/settings_cases.json` tagged `json-class` and `json:<row>`; `test_settings_corpus_covers_json_class` keeps the rows and the cases together.

| Row (`json:`) | Input | Python | Rust before this round |
|---|---|---|---|
| `lone-low`, `lone-high` | `"Ada\udc80"`, `"x\ud800"` in a string field | kept; `save` raises | defaults (data loss) |
| `high-then-escape`, `reversed-pair` | `"\ud800A"`, `"\udc00\ud800\ud800"` | kept as lone surrogates | defaults |
| `pair` | `"😀"` (upper-case hex) | one char | same |
| `lone-dropped`, `lone-in-key-dropped` | a lone surrogate in an unknown key's value or name | dropped, the rest kept, `save` works | defaults (data loss) |
| `lone-replaced`, `lone-wrong-type` | in `mode` (replaced by `always`), in a field of the wrong type | dropped | defaults |
| `lone-in-profile`, `lone-in-profile-key`, `lone-in-list` | in a profile's value or name, in `quick_langs` | kept; `save` raises | defaults |
| `escaped-key`, `escaped-duplicate` | `"terms"`, and one that repeats `terms` | the unescaped key; last value | same |
| `noncharacter`, `noncharacter-and-lone` | raw and escaped U+FDD0, U+FDD0 + U+E000, U+FDD0 + `\udc80` | kept as written | same, now kept distinct from a lone surrogate |
| `nan-spellings` | `-NaN`, `infinity` | `ValueError`: defaults | same |
| `big-float` | `1e400`, `-1e400`, `1e-400` | `inf`, `-inf`, `0.0` | same |
| `big-int` | a 30-digit integer in a clamped int field | clamped | same (an unclamped one: ticket F3) |
| `duplicate` | a repeated key, the last of another type | last value wins | same |
| `bom` | BOM after a space, BOM inside a string (a leading BOM: `utf8-bom`) | `ValueError`: defaults; kept | same |
| `whitespace` | form feed, vertical tab, NBSP, U+3000, U+2028 between tokens; U+2028, U+2029, U+0085 inside a string | `ValueError`: defaults; kept | same |
| `number-spellings` | `1٣` (a non-ASCII digit) | `ValueError`: defaults | same |
| `trailing` | a NUL after the document | `ValueError`: defaults | same |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/settings.json`, when `cargo test` runs, then for every load case `mt_core::settings::load` gives settings whose saved text equals Python's character for character, or the same exception name where Python raises.
- **AC-002** For every text recorded in the golden that Python's `save` writes, the file `mt_core::settings::save` writes is byte for byte the text Python writes (with `\r\n` on Windows), and loading it in Rust and saving again gives the same text.
- **AC-003** For every profile case, `snapshot` and `apply_profile` give the text Python gives, app-wide fields kept from the base settings, or the same exception name.
- **AC-004** For every path case, `path_in`, `notes_path_in` and `transcript_dir_in` give Python's path, spelled as Python spells it (or none where Python cannot find a home folder).
- **AC-005** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/settings.json` matches what `mt/settings.py` produces now, case by case.
- **AC-006** `mt/settings.py` loads every recorded text and saves it again to exactly that text, and its saved file is that text with the platform's line ends.
- **AC-007** A drifted or missing case is reported by its id; regenerating under the recorded label only adds cases; a case with an unknown kind of input or a repeated id is refused.
- **AC-008** The corpus has cases for: missing fields, every renamed or split field `_fill` migrates (`ptt`, `alt_dst`, `lines`, `layout`/`rows`, voice and speed splits, `tray_hint_shown`), profiles, wrong types, unknown keys, an empty file, a broken file, a missing file, a non-object file, and the cases of `test_settings_roundtrip`, `test_profiles`, `test_transcript_settings` and `test_notes_settings`; and one case for each row of the table of inputs Python's `json.loads` reads (Decisions).
- **AC-009** For every load case, loading the file in Rust and saving over it leaves the bytes Python's `save` writes; where Python's `save` raises, Rust's `save` returns an error and the file is unchanged. So `load` falls back to the defaults only where Python does, and no field Python keeps is lost.
- **AC-010** For every case the golden marks `save_raises`, `mt/settings.py` raises that exception on saving over the file and leaves it unchanged.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_settings.rs › load_matches_python_golden | `cargo test -p mt-core --test golden_settings load_matches_python_golden` |
| AC-002 | crates/mt-core/tests/golden_settings.rs › save_writes_python_bytes | `cargo test -p mt-core --test golden_settings save_writes_python_bytes` |
| AC-003 | crates/mt-core/tests/golden_settings.rs › profiles_match_python_golden | `cargo test -p mt-core --test golden_settings profiles_match_python_golden` |
| AC-004 | crates/mt-core/tests/golden_settings.rs › paths_match_python_golden | `cargo test -p mt-core --test golden_settings paths_match_python_golden` |
| AC-005 | tests/golden_test.py › test_settings_golden_matches_python | `python tests/golden_test.py` |
| AC-006 | tests/golden_test.py › test_settings_recorded_text_reads_back_in_python | `python tests/golden_test.py` |
| AC-007 | tests/golden_test.py › test_settings_drift_and_regenerating | `python tests/golden_test.py` |
| AC-008 | tests/golden_test.py › test_settings_corpus_covers_hard_cases, test_settings_corpus_covers_json_class | `python tests/golden_test.py` |
| AC-009 | crates/mt-core/tests/settings_load_save.rs › load_then_save_keeps_what_python_keeps | `cargo test -p mt-core --test settings_load_save` |
| AC-010 | tests/golden_test.py › test_settings_save_refusal_leaves_the_file | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: a Rust core module the app does not use yet; no user-visible change
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset changed
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/settings.py`, `tests/app_test.py` and every other file under `mt/` stay as they are (handoff rule 1).
- No field is added, renamed or dropped: the Rust settings have exactly Python's fields in Python's order (the defaults case pins it). No field holds an API key.
- The recorded outputs of `text.json`, `fillers.json`, `events.json`, `pace.json` and `stretch.json` do not change.
- No new crate.

## Failure modes

- Persisted data: a file from any earlier version, a hand-edited or broken file — the corpus covers each shape `_fill` handles.
- A crash mid-write: `save` writes a temporary file and renames it over the old one, as Python does, so a kill leaves the old or the new file.

## Out of scope

- The settings window and where settings are read and written in the app (UI changes, sessions).
- Integers past `i64` in unclamped int fields: Python keeps them, Rust saturates them; no app writes them (ticket F3).

## Review

**What fired:** Code review (`## Public Surface` is not `- none`); low risk, so run without asking. No security, UI or advisor row fired.

**Rounds.** Three, the third allowed by the product lead past the cap of two (dot-a2 D2: one more fix round and one more review). Reports: `.sdlc/.work/findings/2026-12-04-m-settings-port/code-reviewer-r1.md`, `-r2.md`, `-r3.md`.

| Round | Verdict | Highs and bugs, and what fixed them |
|---|---|---|
| r1 (`sdlc:code-reviewer`) | FAIL: F1, F4–F7 | F1 depth 512 → Python's 2997 and `RecursionError` passed through; F4 `~` home raises; F5 environment as `OsString`; F6, F7 golden generator checks |
| r2 (`sdlc:code-reviewer`) | FAIL: F1 | F1 (high, data loss): a lone surrogate escape made `load` return the defaults, and the next save wiped the user's settings. Fixed by class in the extra round: the table of inputs Python's `json.loads` reads (Decisions), one golden case per row (31 cases), `pyjson::LONE` keeps lone surrogates, `save` refuses where Python's raises and leaves the file, AC-009 checks load-then-save in place for every load case. F4 (paths compared by components) → string comparison and `py_path`; F6 (case by index) → by id. F7 (doc comments on private items) fixed in passing |
| r3 (built-in `code-review high --max-findings all`, rated here) | PASS | R3-4 (low bug): `py_path` kept a leading `.`; three path cases added (red on `dot-parts`), fixed. R3-5 comment on saturation corrected |

**r3 findings and ratings:** R3-1 medium, integers past `i64` saturate (round 2's F3) — ticket, kept by the product lead; R3-2 medium, recursion in `write`/`Clone`/`Drop` at ~2990 levels (round 2's F2) — ticket; R3-3 medium, `Settings` strings are in the `LONE` spelling, so text a Rust caller sets with U+FDD0 + U+E000..U+E7FF reads as a lone surrogate — ticket (a `PyStr` type or an encoder, when the UI writes settings), no AC or data affected; R3-4 low bug — fixed; R3-5 low — fixed; R3-6 low, test scratch folders left in `%TEMP%` — ticket.

**Tickets:** F2 (recursion depth on clone, drop, write), F3 (integers past `i64`), F5 (`MAX_DEPTH` depends on Python's C stack: approximate), R3-3 (the `LONE` spelling at the API), R3-6 (scratch folders).

**Drift and deviations:** listed in the state file's `## Deviations`: the merge of `main` and the new Base, the test changes with their re-red, the re-recorded red runs, the amended ACs (AC-002, AC-004, AC-008) and the new AC-009, AC-010.

**Manual checks:** none.

**Lessons filed:** the F1 class is in `docs/sdlc/recurring-defects.md`.

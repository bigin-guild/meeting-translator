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

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/settings.json`, when `cargo test` runs, then for every load case `mt_core::settings::load` gives settings whose saved text equals Python's character for character, or the same exception name where Python raises.
- **AC-002** For every text recorded in the golden, the file `mt_core::settings::save` writes is byte for byte the text Python writes (with `\r\n` on Windows), and loading it in Rust and saving again gives the same text.
- **AC-003** For every profile case, `snapshot` and `apply_profile` give the text Python gives, app-wide fields kept from the base settings, or the same exception name.
- **AC-004** For every path case, `path_in`, `notes_path_in` and `transcript_dir_in` give Python's path (or none where Python cannot find a home folder).
- **AC-005** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/settings.json` matches what `mt/settings.py` produces now, case by case.
- **AC-006** `mt/settings.py` loads every recorded text and saves it again to exactly that text, and its saved file is that text with the platform's line ends.
- **AC-007** A drifted or missing case is reported by its id; regenerating under the recorded label only adds cases; a case with an unknown kind of input or a repeated id is refused.
- **AC-008** The corpus has cases for: missing fields, every renamed or split field `_fill` migrates (`ptt`, `alt_dst`, `lines`, `layout`/`rows`, voice and speed splits, `tray_hint_shown`), profiles, wrong types, unknown keys, an empty file, a broken file, a missing file, a non-object file, and the cases of `test_settings_roundtrip`, `test_profiles`, `test_transcript_settings` and `test_notes_settings`.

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
| AC-008 | tests/golden_test.py › test_settings_corpus_covers_hard_cases | `python tests/golden_test.py` |

## Definition of Done

- [ ] README or docs/user-guide.md updated where user-visible behaviour changed
- [ ] Screenshots of every window a UI change touches
- [ ] build.bat still builds when dependencies, imports or assets change
- [ ] User guide notes any new meeting data sent to a third party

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
- Integers past `i64` in unclamped int fields and lone surrogate escapes (`\ud800`) in strings: Python keeps them, Rust cannot hold them; no app writes them (tickets).

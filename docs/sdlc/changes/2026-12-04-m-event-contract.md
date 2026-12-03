# C03 · Event and command contract of the core, with the JSONL log line

## Why

**Request (verbatim):** Định nghĩa hợp đồng sự kiện và lệnh của lõi bằng kiểu Rust trong crates/mt-core, cùng cách đọc và ghi log JSONL, đối chiếu với bản Python. Track đề xuất: M. Quyết định trước Q2 áp dụng.
Spec: meeting-translator-spec handoff/loi-rust.md, change C03 và mục "Quy tắc chung"; architecture/kien-truc-dich.md mục "Hợp đồng lệnh và sự kiện".
Phạm vi:
- Liệt kê sự kiện từ code tại tag, không từ trí nhớ: mọi chỗ phát sự kiện trong mt/soniox.py, mt/session.py, mt/openai_rt.py, và mọi chỗ đọc trong app.py, mt/captions.py, mt/transcript.py, main.py (`Sink`). Danh sách trong spec là điểm xuất phát và còn thiếu (ví dụ `same`, `same_echo`, `played`, `connect`, `audio_start`). Với mỗi sự kiện: tên, chiều, kiểu payload, ai phát, ai đọc, có vào log hay không.
- Kiểu Rust cho sự kiện và cho lệnh (bắt đầu, dừng, tạm dừng từng chiều; đổi thiết lập khi đang chạy; đọc lại câu; đổi ngôn ngữ đích).
- Đọc và ghi một dòng log JSONL giống hệt bản Python (dạng của `Sink._write_log` trong main.py và log thô của app.py).
- Bảng sự kiện ghi vào docs của repo này.
Bằng chứng: script golden sinh các dòng log từ một chuỗi sự kiện hư cấu bằng đúng cách bản Python ghi; test Rust đọc rồi ghi lại ra đúng từng ký tự, có tiếng Việt có dấu và payload không phải chuỗi.
Dependency dự kiến: serde, serde_json (runtime).
Ngoài phạm vi: sinh kiểu TypeScript (thuộc change dựng vỏ Tauri); phát sự kiện thật; sự kiện `audio` không nằm trong phần gửi sang giao diện.
Dừng và hỏi: sự kiện có payload không ổn định giữa các nơi phát; mọi ý muốn đổi tên hay gộp sự kiện.

Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (read from the working tree; change C03, "Quy tắc chung", Q2) and `meeting-translator-spec@5e57783:architecture/kien-truc-dich.md` ("Hợp đồng lệnh và sự kiện"). Every later port that emits or reads an event (captions C07, Soniox tokens C10, echo guard C20, platform C23, the session C35–C37) builds on these types, and the log line is how a fake engine will replay a recorded run into the new interface. Behaviour comes from the code at tag `python-baseline-2026-12-03`; `app.py`, `main.py` and `mt/**` are unchanged since the tag except one line of `mt/approute.py`, which emits nothing.

**The user's words:** none asked (unattended run). Q2 settles names and payloads: as in Python, no renames, no merges.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| 34 event kinds, found by reading every emit and every reader at the tag, listed in `docs/parity/events.md`; a Python check keeps the table equal to the kinds the code emits and reads | The spec's list of 21 | It misses `same`, `same_echo`, `played`, `connect`, `finalize`, `speaking`, `span`, `started`, `stopped`, `warning`, `config`, `audio_start` and more; the check catches a kind added in Python later |
| No payload is unstable between emitters, so Q2's "park" does not apply. `tts_start`, `tts_end` and `audio` are bare on track 0 and `(track, payload)` on an overlap track (`soniox._on_track`): one rule, decided by the track, which the session unwraps before anything reaches the app or a log. The Rust variants carry `track` (0 = bare) | Parking the change on them | Every emitter of every kind gives the same shape; the track tag is a deterministic encoding, not a disagreement between emitters, and it never crosses into the UI or the log |
| `replayed` is one of two shapes, `{token, text, lang}` or `{token, error}`, as every emitter writes it; Rust: an enum of those two | One struct with optional fields | Each emitter writes exactly one of the two; optional fields would allow a third shape Python never writes |
| A number Python writes as an int in one path and a float in another (`pause`; `mishear`'s `start_ms`/`end_ms`, plus the speak direction's tape offset) is a `Num` that keeps int or float, so the line is written back as read | `f64` | `600` and `600.0` are different bytes in the log; the kind (a number) is stable, only its Python type follows the path |
| The line is written by our own JSON formatter over `serde_json`: `", "` and `": "` separators, Python's float `repr`, `ensure_ascii=False` escaping; payload structs keep Python's dict key order | `serde_json`'s compact writer, `serde_json::Value` | Python's `json.dumps` defaults differ in separators and floats (`1e-05` vs `1e-5`, `1e+16` vs `1e16`); `Value` sorts keys without `preserve_order`, which pulls in `indexmap` (not in Q5) |
| Runtime dependencies: `serde` (derive) and `serde_json` (`float_roundtrip`, `raw_value`) | Hand-written parser | Q5 lists both; the request names them. `float_roundtrip` reads Python's shortest float text back to the same bits; `raw_value` lets the payload be typed after the kind is known |
| `t` written by Rust is Python's `round(elapsed, 3)`: formatted to 3 decimals (correctly rounded, ties to even) and parsed back | Multiply, round, divide | Python's `round` works on the exact decimal value; golden cases with ties (`x.0625`) and near-ties check it |
| Commands are plain Rust types (not logged, no serde), one per Python entry point: `Session.start/stop/replay/set_catch_up/set_voice_gain`, the `Live` fields changed while running, `Live.langs`, and the app's pause (it stops the directions and starts them again) | Inventing a command set | The commands mirror what the app can already ask of the session |
| The golden lines come from the real writers: `main.Sink._write_log` and `app.App._raw_write`, run with `time.monotonic` fixed from outside | Re-implementing the format in the script | "bằng đúng cách bản Python ghi"; both writers' lines are recorded and checked |

**Proposals not asked for:** none.

## Acceptance criteria

- **AC-001** `docs/parity/events.md` has one row per event kind with its name, direction, payload type, emitters, readers and whether it is logged; the kinds in the table are exactly the kinds the Python code at the tag emits (`mt/soniox.py`, `mt/session.py`, `mt/openai_rt.py`, the log writers of `main.py` and `app.py`) or reads (`App.on_event`, `mt/captions.py`, `mt/transcript.py`, `mt/text.py`, `main.Sink`), and the check names a kind missing from the table and a stale row.
- **AC-002** Given the committed `tests/golden/events.json`, the events check passes because every line `main.Sink._write_log` and `app.App._raw_write` write now for the fictional event sequence, and every Python float `repr` in it, equals the recorded one; a drifted line is reported by case id, and regenerating under the recorded baseline label may only add cases. `text.json` and `fillers.json` are unchanged.
- **AC-003** The event corpus is fictional and covers, each tagged: every kind the table marks as logged, Vietnamese with diacritics (precomposed and decomposed), quotes, backslash, newline, tab and other control characters, non-string payloads (int, float, list, object, null, bool), both `replayed` shapes, `mishear` with and without its audio file, `pause` as int and as float, and elapsed times that round up, down and on a tie.
- **AC-004** For every golden line (CLI and app), `mt_core::events::LogRecord::parse` reads it into a typed event of that kind and `to_line` writes it back byte for byte.
- **AC-005** For every golden line, `LogRecord::at(elapsed, event)` writes the same line Python wrote at that elapsed time (Python's `round(…, 3)`).
- **AC-006** For every golden float, the Rust writer gives Python's `repr`.
- **AC-007** A line with an unknown kind or a payload of the wrong type, or with an extra or missing key, is refused with an error naming the kind; a line that is not one JSON object of `t`, `kind` and `text` (trailing text, an extra or missing top-level key, not JSON) is refused; `audio`, `tts_start` and `tts_end` are refused by the writer with an error naming the kind (Python never logs them).
- **AC-008** Every event kind in `docs/parity/events.md` is an `Event` variant whose `kind()` is that name and the other way round; every command in the table's command section is a `Command` variant (`name()`) and the other way round.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/golden_test.py › test_event_table_matches_the_code, test_event_table_names_missing_and_stale_rows | `python tests/golden_test.py` |
| AC-002 | tests/golden_test.py › test_events_golden_matches_python, test_events_drifted_golden_names_the_case, test_events_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_events_corpus_covers_hard_cases | `python tests/golden_test.py` |
| AC-004 | crates/mt-core/tests/golden_events.rs › log_lines_round_trip_python_golden | `cargo test -p mt-core --test golden_events log_lines_round_trip_python_golden` |
| AC-005 | crates/mt-core/tests/golden_events.rs › lines_written_at_elapsed_match_python_golden | `cargo test -p mt-core --test golden_events lines_written_at_elapsed_match_python_golden` |
| AC-006 | crates/mt-core/tests/golden_events.rs › floats_match_python_repr | `cargo test -p mt-core --test golden_events floats_match_python_repr` |
| AC-007 | crates/mt-core/tests/golden_events.rs › bad_lines_are_refused | `cargo test -p mt-core --test golden_events bad_lines_are_refused` |
| AC-008 | crates/mt-core/tests/golden_events.rs › table_names_every_event_and_command | `cargo test -p mt-core --test golden_events table_names_every_event_and_command` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes; README's Tests section already names the golden check and `cargo test`
- [x] Screenshots of every window a UI change touches — n/a: no window changed
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset changed; the Rust crates are not packaged
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- The Python app is the shipping app: `app.py`, `main.py`, `mt/**` do not change.
- `tests/golden/text.json` and `tests/golden/fillers.json` keep every recorded output byte for byte.
- Golden inputs are fictional: no real meeting text, names or logs.
- The golden file is never regenerated to make a failing Rust test pass.
- Event names and payload shapes are Python's (Q2): no rename, no merge.

## Failure modes

- Untrusted input: a log line from disk may be malformed, of an unknown kind or the wrong type → AC-007 (an error, never a panic or a silently different line).
- Non-finite floats: Python writes `NaN`/`Infinity`, which JSON readers (serde_json too) refuse; none of the logged payloads can carry one (times, tempos and spans are finite by construction). Left as is, noted in the table.

## Out of scope

- TypeScript types (the Tauri shell change); emitting real events (C10 onward); which events the CLI writer skips (`dst_partial`, empty payloads) and the app skips (`level`) is documented in the table, the filter itself moves with the CLI (C19, C39) and the session (C35).
- `audio` PCM to the interface; the `mishear` `pcm` bytes in a log (the app drops them before logging).
- Removing `crates/mt-core/tests/smoke.rs` (rule 12, ticket from C02).

## Review

- **Fired and chosen:** code, because `## Public Surface` is not none (new `mt_core::events` exports, `serde` and `serde_json` as runtime dependencies); run without asking (low risk). Security and UI did not fire: no sensitive or UI path; a log line is parsed into typed values only, never reaching a shell, path or database.
- **Round 1** (built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-04-m-event-contract/code-reviewer-r1.md`): PASS. The reviewer also compared `py_float_repr` and `LogRecord::at` with Python over 800,000 random values (ties included) and parsed Python-written lines covering every non-surrogate code point: 0 mismatches.
  - **F1** (low, not a bug): the writer and reader take `level`, which the app never logs. Like Python's `_write_log`/`_raw_write`, the writer writes any event with a JSON payload; which kinds reach a log is the caller's filter (the table's Logged column). `to_line`'s doc says so.
  - **F2** (low, not a bug): the golden's `cli` column is `Sink._write_log`'s line for each event, not what a `main.py --log` run contains (`Sink.emit` filters). The script's docstring and `docs/parity/events.md` say so; the filter moves with the CLI (C19).
- **Fixed:** none needed (no high finding, no bug).
- **Found while building:** of two shortest spellings of a float, Rust's `{:e}` may give either and Python the nearest (`-659309805582788.2`); `py_float_repr` takes the correctly rounded one at that length when it reads back. Golden case `py-nearest-of-two-shortest`; also checked over 600,000 floats before the corpus was cut back to 3,000.
- **Q2:** no kind has a payload that differs between its emitters, so the change is not parked; the overlap-track pair of `tts_start`/`tts_end`/`audio` is one rule decided by the track (see Decisions).
- **Tickets:**
  - Non-finite floats: Python writes `NaN`/`Infinity`, serde_json writes `null` inside a payload; no logged payload can carry one today. Refuse them in `to_line` if a later payload can.
  - The CLI's and the app's log filters (`Sink.emit`, `App.on_event`) are ported with the CLI (C19, C39) and the session (C35).
  - Rule 12: `crates/mt-core/tests/smoke.rs` is still there (from C02).
- **Dependencies:** `serde` 1.0.229 (`derive`) and `serde_json` 1.0.154 (`float_roundtrip`, `raw_value`), both in Q5; `serde_derive` and its proc-macro crates were already in `Cargo.lock`, which only gains the two edges `mt-core → serde` and `serde → serde_derive`.
- **Drift and manual checks:** two deviations in the state file: the knowledge line on JSON floats (`knowledge/gotchas/python-rust-text-parity.md`, `knowledge/index.md`), and rustfmt's layout of `golden_events.rs`, proven failing again at Base (`verify.py red --at c1ce88a`). No manual AC. `tests/golden/text.json` and `tests/golden/fillers.json` are unchanged.
- **Lessons filed:** [knowledge/gotchas/python-rust-text-parity.md](../../../knowledge/gotchas/python-rust-text-parity.md) (floats in JSON, `round(x, 3)`).

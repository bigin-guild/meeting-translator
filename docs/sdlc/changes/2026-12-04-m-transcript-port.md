# C08 · Port the meeting transcript `mt/transcript.py` to `mt_core::transcript`, with goldens

## Why

**Request (verbatim):** Port mt/transcript.py sang crates/mt-core (module `transcript`) với golden, gồm file biên bản Markdown. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C08 và mục "Quy tắc chung"; mã F-40, F-43; constitution mục VI (định dạng biên bản chỉ được thêm dòng).
Phạm vi: `Transcript` (feed, tick, giữ dòng "Tôi" trong `ECHO_WAIT_S`, ghi nối vào file, `note`, `aside`, listeners, đặt ngôn ngữ và giới tính), `_Direction`, `ends_sentence`, cắt theo ranh giới segment, `MAX_BLOCK`, bỏ từ đệm qua `fillers`.
Bằng chứng (golden): kịch bản sự kiện hư cấu có mốc thời gian → file .md giống từng byte và chuỗi entry gửi cho listeners giống hệt. Phải có: hai chiều xen nhau, dòng bị giữ rồi thả, dòng bị echo guard loại, tạm dừng tạo đoạn mới, người nói dài quá `MAX_BLOCK`, ghi chú và dòng "đọc lại", `Transcript(None)` không ghi file. Các ca `test_transcript*` có mặt.
Lưu ý: 11 chỗ đọc đồng hồ; id entry là một bộ đếm cho cả lần chạy; file phải ghi ngay từng entry để không mất gì khi crash.
Ngoài phạm vi: cửa sổ transcript, tóm tắt AI (C32).

The transcript turns both directions' engine events into the meeting minutes (a Markdown file appended as things are said) and the entries the live transcript window shows (F-40, F-43, `meeting-translator-spec@5e57783:product/feature-inventory.md`). The Rust core must write the same minutes, byte for byte, and tell its listeners the same entries as `mt/transcript.py` at tag `python-baseline-2026-12-03` (unchanged since). Evidence is parity tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The clock is a `Clock` trait the caller gives `Transcript::new`: `time()` (wall), `monotonic()`, and `local(t)` (Python's `time.localtime`, as year to second). All 11 reads in `mt/transcript.py` go through it: two `strftime` at creation, `_tell_live`'s `time.time`, `_mark_start`'s two, `_write`'s and `_release_held`'s `monotonic`, `_append`'s `localtime`, `note`'s and `aside`'s `time.time`, and the `strftime` that formats it | A `now` argument on every method; a system clock inside mt-core | Rule 7. Local time needs the OS's time zone, which a platform-free crate with no time crate (Q5) cannot read: the app's platform layer implements the trait. The golden fixes `mt.transcript.time` from outside the module, with `localtime` as UTC |
| Entry ids come from an `EntryIds` counter (a shared `Arc<AtomicU64>`, first id 1) passed to `Transcript::new`; the app keeps one for its run and hands a clone to each meeting's transcript | A process-wide static (Python's module-level `itertools.count`) | Same behaviour for the app (ids unique across meetings), and tests running in parallel threads stay deterministic. Golden scripts restart the transcript with the same counter |
| Listeners are `Box<dyn FnMut(&Item) -> Result<(), String> + Send>`; an `Err` is printed as `[transcript] listener: <e>` and the others still run. The echo check is `Box<dyn FnMut(&str, f64, f64, Option<(f64, f64)>) -> bool + Send>` with Python's `(original, now, since, span)` | Catching panics | Python catches the window's exception; in Rust a gone window shows up as an error (a closed channel), not a panic |
| `Item` is `Entry`, `Live` or `Note`, serialized to the dict Python passes (`direction, who, speaker, time, src, dst, src_lang, dst_lang, repaired, id`; `live, who, src, dst, time`; `note, time`) | Free-form maps | The Tauri window gets typed data; serde gives the golden comparison |
| File writes reopen the file in append mode for every entry and note, as Python does, so a crash loses nothing written; text goes through Python's text-mode newline (`\n` becomes `\r\n` on Windows) and `text()` reads it back with universal newlines | One open handle; writing `\n` everywhere | Byte parity with the minutes the Python app writes on the same machine (constitution VI) |
| `feed`, `tick`, `note`, `aside` and `close` return `io::Result<()>`, failing where Python raises `OSError` (the append) and leaving the state Python leaves; `new` fails where Python's constructor does (`mkdir`, the header) | Swallowing I/O errors | The app decides (it falls back to `Transcript(None)` at start) |
| Lengths and whitespace follow Python: `MAX_BLOCK` counts code points, `strip` and `ends_sentence` use `text::strip` (U+001C–U+001F are whitespace) | Byte lengths, `trim()` | `knowledge/gotchas/python-rust-text-parity.md`; cases `max-block-multibyte`, `py-space` |
| Golden: fictional scripts fed to one transcript per script (with or without a folder, with or without an echo check that names the originals it drops), each event as its C03 log line; the clock moves 0.25 s per step and `wait` adds more. After every step: the items listeners got, the echo check's calls, what the step appended to the file, `lines` and `echo_dropped`; at the end the file names, every file's text and `text()`. The file text is recorded with `\n` line ends (Python's bytes with `os.linesep` turned back); the Rust test rebuilds the platform's bytes from it and compares the raw file | Snapshots of the whole file per step | Per-step deltas catch a divergence where it starts and keep the golden small |
| `test_transcript_pairs_by_segment` uses a real meeting's lines: its script is a fictional rewrite with the same shape (word-by-word originals, a translation cut at a comma, "projects.Rent" joined segments), and the coverage check asserts none of the real lines is in the corpus. `test_echo_gate_and_transcript_audio_times` feeds events from a variable and patches `ECHO_WAIT_S` to 0: its script has the same `span`/`same` shape with the real 2 s wait | Copying the real lines; patching the constant in Rust | Rule 3 (`docs/parity/python-tests.md`); rule 5 keeps constants |
| No new crate | | `serde`, `serde_json` and `regex` are already dependencies of mt-core |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/transcript.json`, when `cargo test` runs the recorded scripts through `mt_core::transcript::Transcript` with the recorded clock, then after every step the listeners got the same items, the echo check was called with the same arguments, the file grew by the same text, and `lines` and `echo_dropped` agree; at the end the folder holds the same files with the same bytes (platform line ends) and `text()` agrees.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/transcript.json` matches what `mt/transcript.py` produces now, script by script.
- **AC-003** A drifted golden step is reported by its script id and step; a script missing from the corpus by its id.
- **AC-004** Regenerating under the recorded baseline label only adds scripts; a moved output needs a new label; a script with no ops, an unknown op, a payload of the wrong type, a bad direction or a repeated id is refused.
- **AC-005** The corpus has two directions interleaved, an entry held then released (by a later event and by `tick`), an entry the echo check drops, a pause that starts a new paragraph, a speaker past `MAX_BLOCK` (in the target language and translated, with multibyte text), a note, an aside while an entry is held and a "read again" line, a transcript with no folder, a restart with ids that go on, Python-only whitespace, and every event of `test_transcript`, `test_transcript_keeps_order_behind_held_entry`, `test_transcript_fillers`, `test_transcript_speakers_and_echo`, `test_transcript_listeners`, `test_transcript_pause_paragraphs`, `test_transcript_live_line` and the transcript part of `test_speaker_names_by_gender`; `test_transcript_pairs_by_segment` and `test_echo_gate_and_transcript_audio_times` have their shape in tagged scripts, and no real-meeting line of the first is in the corpus.
- **AC-006** `Transcript::new` returns the I/O error when the folder cannot be made, and a listener that fails does not stop the other listeners or the transcript.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_transcript.rs › transcript_matches_python_golden | `cargo test -p mt-core --test golden_transcript transcript_matches_python_golden` |
| AC-002 | tests/golden_test.py › test_transcript_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_transcript_drifted_golden_names_the_script_and_step | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_transcript_regenerating_only_adds_scripts, test_transcript_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_transcript_corpus_covers_hard_cases_and_the_python_tests | `python tests/golden_test.py` |
| AC-006 | crates/mt-core/tests/transcript_io.rs › a_folder_that_cannot_be_made_is_an_error, a_failing_listener_stops_nothing | `cargo test -p mt-core --test transcript_io` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes (the transcript window is out of scope)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; verify ran `build.bat` anyway and it passed
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/transcript.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of `text.json`, `fillers.json`, `events.json`, `pace.json`, `stretch.json` and `captions.json` do not change.
- The minutes format is Python's exactly (constitution VI: it only ever gains lines); each entry reaches the file before the call that wrote it returns.
- No new crate; corpus text is fictional (no real names or meeting content).

## Out of scope

- The live transcript window, its line limit and replay buttons; the AI summary (C32); which folder and title the app passes, and its fallback to no file (C35).
- The echo guard itself (C20): the golden uses a fictional check that names the originals it drops.

## Review

- **What fired and ran:** code review (the change exports `mt_core::transcript`), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; the minutes folder comes from the caller, as in Python).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-transcript-port/code-reviewer-r1.md`), six findings, none high:
  - F2 (medium, bug): the `py-space` aside held `\r`, which Python's text mode writes differently per platform, so the recorded `text()` held on Windows only. Fixed for the class: the golden script refuses a carriage return in every text that reaches the file as is (notes, asides, the title, speakers, language codes; originals and translations go through `fillers::clean`), and the aside now has `\n` only. `test_transcript_bad_corpus_is_refused` failed first.
  - F6 (low, style): `///` on private items became `//`.
  - F1 (low): the golden file was untracked in the review diff; staged with the change.
  - F3, F4, F5 (low, not bugs): tickets below.
- **Round 2: PASS** (`code-reviewer-r2.md`): F2 and F6 gone, no new bug in the port; six low findings, four of them Python behaviour kept under Q8, all tickets.
- **Tickets:**
  - Q8, for the product lead (Python behaviour kept, golden `restart-same-second` records the first): a transcript started in the same second as the previous one truncates its minutes; an I/O error while releasing a held entry loses that entry and the event being fed; when the append fails the window does not get the entry either; `close()` stops at the first direction's I/O error, skipping the other direction, the held entries and `note()`'s note.
  - Listener errors go to stderr (project convention, `knowledge/conventions/error-handling-and-logging.md`) where Python's `_tell` prints to stdout: the app's log capture (C35) should read stderr.
  - A panicking listener unwinds through the transcript (listeners report failure with `Err`): document it or `catch_unwind` when the Tauri window's listener is written.
  - The AC-005 reader only compares `feed` calls with three constants: the MAX_BLOCK loop over a name and the `mishear` dict payloads are in the corpus but not checked by it (same class as C07's R2-F1).
  - `chars().count()` of the block on each `same`/`fin`/`pause` is O(n) where Python's `len` is O(1): a running count if a long block without sentence ends shows up in profiles.
  - Handoff note: "11 chỗ đọc đồng hồ" holds (listed in Decisions); the run-wide id is `EntryIds`, which the app must share across meetings.
- **Drift:** four deviations in the state file (two locked Rust tests reformatted by `cargo fmt`, `tests/golden_test.py` stricter for F2; each with a fresh red at Base).
- **Manual checks:** none for this change (no hardware, no window).
- **Golden:** `tests/golden/transcript.json` is new (label `python-baseline-2026-12-03`, 20 scripts, about 290 KB); no other golden file changed.
- **Lessons filed:** [knowledge/gotchas/python-rust-text-parity.md](../../../knowledge/gotchas/python-rust-text-parity.md) (files in Python's text mode).

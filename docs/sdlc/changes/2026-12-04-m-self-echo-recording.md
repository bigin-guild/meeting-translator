# C34 · Self-echo filter, recordings and the raw log in `mt-engine`

## Why

**Request (verbatim):** Port `SelfEchoFilter`, `self_echo`, `Recorder`, `VoiceRecorder` và `recorded` của mt/session.py sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C34 và mục "Quy tắc chung"; constitution mục III; mã F-57.
Phạm vi: nhận ra cụm từ là giọng dịch của chính app vọng lại (`SELF_ECHO_*`, sự kiện `same_echo` chỉ vào log thô); ghi WAV 16 kHz mono của âm gửi đi và của giọng dịch đã phát, tắt theo mặc định, lỗi ghi thì đóng file và báo.
Bằng chứng: `test_self_echo_keeps_the_meeting`, `test_self_echo_filter_judges_phrases`, `test_recorded_wav`, `test_voice_recording`, `test_raw_log_write_failure_closes_handle` chuyển thành test Rust.
Không bao giờ: ghi nội dung cuộc họp ra đĩa khi người dùng chưa bật.

The Listen session (C35) needs the pieces of `mt/session.py` (lines 23–76, 164–261 at tag `python-baseline-2026-12-03`, unchanged on `main`) that keep the app's own translated voice, heard back through the capture, out of the captions, and that save what Soniox heard and what the voice played as 16 kHz mono WAV files for offline measurement (F-57). `test_raw_log_write_failure_closes_handle` belongs to `app.py`'s `_raw_write`, the JSONL raw event log that `same_echo` goes to; with no `app.py` in the Rust app, its writer is ported here beside the recordings. Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): the five Python tests become Rust tests with fake clocks, writers in memory and files in a temporary folder only. No manual check belongs to this change.

**The user's words:** None asked (unattended run; "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Two new files in `mt_engine::session`: `session/self_echo.rs` (`self_echo`, `SelfEchoFilter`, `SELF_ECHO_*`) and `session/record.rs` (`Recorder`, `VoiceRecorder`, `recorded`, `RawLog`) | One file; a new top-level module | Same layout as C33's `sources.rs`/`cable.rs`; C35 wires them into the session |
| `SelfEchoFilter` works on `mt_core::events::Event` (`feed(event, hearing) -> Vec<Event>`, `same_echo` is `Event::SameEcho`); words come from `mt_core::echoguard::words`, the function Python imports; the time a sentence was read comes from a `Clock` given to `new` | String kinds and `Instant::now()` | The session's events are `Event`s; rule 7 (clock as a parameter) |
| The WAV file is written by hand as Python's `wave` module writes it: 44-byte header written at the first write (sized from that chunk) or at close, raw bytes appended, sizes patched at close when they differ | The `hound` crate | `hound` writes samples, not raw bytes (Python writes odd-length chunks as they are), and `mt-engine` then needs no new dependency |
| `Recorder::with_writer(out, on_error)` records into any seekable writer (`Recorder::new` uses it with the file it creates) | A unit test inside `record.rs` | A failing disk cannot be made on demand in a test; the writer is the seam, as `RawLog` takes its file |
| `Recorder::new(path, on_error)` opens the file at once (like `wave.open(path, "wb")`); an open error reports "Không lưu được file âm thanh: <error>", a write error drops (closes) the file and reports "Ngừng lưu file âm thanh: <error>" once; the recording ends at `close()` or when the `Recorder` is dropped | Returning `Result` | Python's contract: a recording error stops the recording, never the translation. `<error>` is Rust's `io::Error` text, not Python's `[Errno n] …` |
| `recorded(source, path, on_error) -> Audio` opens the file when the stream is first polled (as Python's generator), writes every `Chunk::Audio` (empty chunks and `Chunk::Finalize` are not audio) and passes every item on unchanged; the source's end or error closes the file at once and an error ends the stream, as Python's `finally`; dropping the stream closes it too | Opening at the call | Review round 1 (F3): a stream built and never run must leave no file |
| `VoiceRecorder` takes `&[i16]` (the type of `mt_dsp::Player`'s recorder hook), keeps its state behind a `Mutex` (`write`/`close` take `&self`, from the player's thread and the session's); the resampler is made before the file, and `new` returns the resampler's error | Bytes in; Python's order (file first) | The player hands over `&[i16]`; a rate the resampler refuses then leaves no empty file behind (that error cannot happen with a real device rate) |
| A resampler error while recording the voice stops the recording like a write error ("Ngừng lưu file âm thanh: …") | Panicking | Python would raise in the player's thread; the contract "an error stops the recording only" wins (Q8 would keep the crash, but Rust has no exception to keep) |
| `RawLog::new(file, direction, clock, on_error)` writes `mt_core::events::LogRecord` lines (`{"t": …, "kind": …, "text": …}`, `t` seconds since the log was made, rounded to ms) and flushes each; a write error closes the file and reports "Không ghi được log thô cho Nghe; đã dừng ghi log." (Nói for Speak) once; later writes do nothing. Events without a log form (`audio`, `tts_start`, `tts_end`) are skipped without closing | Opening the file, the `debug_log` switch and the `level` filter here | Opening (`logs/<direction>-<stamp>.jsonl` when the user turned the debug log on) and which events go to the log are the app's choice, ported with the session (C35). The audio events never reach `app.on_event` in Python (`session._run` plays them) |
| No crate added; `mt-engine` already depends on `mt-core`, `mt-dsp`, `serde_json`, `tokio`, `futures-util` | | Q5 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (`test_self_echo_keeps_the_meeting`) `self_echo` says a phrase of at most 2 words ("Vâng.", "Dạ vâng", "") is our voice, and a longer phrase is our voice only when at least 60 % of its words are words of the sentences our voice read ("ra mắt sản phẩm vào tháng sau", "báo cáo đã sẵn sàng rồi" after those sentences); a participant's other sentence, or any longer phrase when nothing was read, is kept.
- **AC-002** (`test_self_echo_filter_judges_phrases`) `SelfEchoFilter` holds `same` words while our voice is heard (and while a phrase is held) and judges the whole phrase at the next boundary (`src`, `dst`, `endpoint`, `fin`, `pause`, `speaker`, `target`): a participant's sentence comes out as one `same`, our own words as one `same_echo`, before the boundary event; other events pass without flushing; `same` with nothing held and our voice not heard passes at once; `same_partial` while heard is judged on its own.
- **AC-003** A sentence our voice read more than 15 s (`SELF_ECHO_KEEP_S`) ago no longer makes a phrase our voice, on the clock given to the filter.
- **AC-004** (`test_recorded_wav`) `recorded` passes every item of the stream unchanged (one `Finalize` stays one `Finalize`) and the WAV file is mono, 16-bit, 16 000 Hz, holding exactly the audio chunks one after the other, with Python `wave`'s 44-byte header; an unwritable path reports "Không lưu được file âm thanh: …" and every item still passes.
- **AC-005** A write that fails stops the recording: the file is closed, "Ngừng lưu file âm thanh: …" is reported once, and later chunks are not written.
- **AC-006** (`test_voice_recording`, its recorder part) `VoiceRecorder` at 24 000 Hz on a fake clock records two 0.5 s sentences back to back as 1 s of voice, the pause before a sentence said 3 s into the run as silence, that sentence at 3 s, and silence until `close` at 4 s (length 4 s within 10 ms); a write after `close` is ignored and a second `close` does nothing.
- **AC-007** (`test_raw_log_write_failure_closes_handle`) `RawLog` writes each event as Python's raw log line followed by a newline, `t` rounded to the millisecond since the log was made; when a write fails the file is closed (dropped), "Không ghi được log thô cho Nghe; đã dừng ghi log." is reported once, and a later write neither writes nor reports.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_self_echo.rs › self_echo_keeps_the_meeting | `cargo test -p mt-engine --test session_self_echo self_echo_keeps_the_meeting` |
| AC-002 | crates/mt-engine/tests/session_self_echo.rs › self_echo_filter_judges_phrases | `cargo test -p mt-engine --test session_self_echo self_echo_filter_judges_phrases` |
| AC-003 | crates/mt-engine/tests/session_self_echo.rs › old_sentences_no_longer_count | `cargo test -p mt-engine --test session_self_echo old_sentences_no_longer_count` |
| AC-004 | crates/mt-engine/tests/session_record.rs › recorded_wav_holds_what_soniox_hears | `cargo test -p mt-engine --test session_record recorded_wav_holds_what_soniox_hears` |
| AC-005 | crates/mt-engine/tests/session_record.rs › write_failure_stops_the_recording | `cargo test -p mt-engine --test session_record write_failure_stops_the_recording` |
| AC-006 | crates/mt-engine/tests/session_record.rs › voice_recording_runs_on_the_run_clock | `cargo test -p mt-engine --test session_record voice_recording_runs_on_the_run_clock` |
| AC-007 | crates/mt-engine/tests/session_record.rs › raw_log_write_failure_closes_handle | `cargo test -p mt-engine --test session_record raw_log_write_failure_closes_handle` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate; verify's build step passed anyway
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere; recordings stay local and off unless a path is given

## Must never break

- Meeting content is written to disk only when the caller asks for it: `Plan::new` keeps `record_path` and `voice_record_path` at `None`, nothing in this change creates a file except at a path the caller passes, and the tests write only into a temporary folder they remove (constitution III).
- A recording or raw-log error never ends the translation: `recorded` keeps passing audio, the player's hook keeps returning.
- `mt/**`, `app.py`, `main.py` stay as they are; no golden file changes; C33's code is unchanged.

## Failure modes

- I/O errors (unwritable folder, a write failing mid-run) → AC-004, AC-005, AC-007.
- Concurrent use: the player's thread writes the voice while the session closes it → `VoiceRecorder` behind one lock, AC-006 (write after close ignored).

## Out of scope

- Wiring into `Session` (which plan fields start a recording, the voice recorder handed to the player, `hearing_self`, routing `same_echo` to the raw log only, opening `logs/<direction>-<stamp>.jsonl` under the debug-log switch): C35/C36.
- `test_voice_recording`'s player part (C13 already ported the player's recorder hook) and session part (C35).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (new exports in `mt_engine::session`); chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; file paths come from the caller's settings, not untrusted input). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-04-m-self-echo-recording/code-reviewer-r1.md` → FAIL — F1, F2, F3, F4 (round 1, bugs fixed); `code-reviewer-r2.md` → PASS (round 2 closing check: F1–F4 gone in every instance; R2-1 medium and R2-2 low bugs fixed without another round, test first).
- **Fixed:** No high finding. Bugs fixed, each with a test seen failing first in `crates/mt-engine/tests/session_record_review.rs`: F1 the voice recorder reported "Ngừng lưu file âm thanh" again for every chunk after a resampler error, or with no file open (`stop` reports only when a file was open, the resampler is dropped; `an_unwritable_voice_recording_is_reported_once`, a regression check, since a libsoxr error cannot be caused in a test); F2 `with_writer` patched the sizes at fixed offsets (header position remembered; `a_writer_not_at_its_start_keeps_what_comes_before`); F3 `recorded` created the file before the stream ran and finished it only when dropped (opens on the first poll, closes at the source's end or error and ends the stream; `recorded_opens_the_file_only_when_polled`, `recorded_finishes_the_file_when_the_source_fails`); F4 sizes wrapped past 4 GiB (clamped, no test: needs a 4 GiB file); R2-1 a stopped recording kept its first chunk's size in the header (stop now patches it, as Python's `wave` does on close; `a_stopped_recording_keeps_a_header_that_matches_its_audio`); R2-2 the two size fields disagreed past 4 GiB (data size clamped at `u32::MAX - 36`); R2-4 doc comments on private items turned into `//` comments. R2-1 was rated medium, not high: the audio stays on disk and the path needs a libsoxr or disk failure.
- **Tickets:** R2-3 `recorded`'s first poll opens the file with a blocking `File::create` on the runtime thread (Python opens it on the event loop too); move it to a blocking thread if a slow record path is ever seen. Error texts carry Rust's `io::Error` wording instead of Python's `[Errno n] …` (Decisions).
- **Drift and manual checks:** Deviations: the `samples()` helper compared the RIFF size of an empty header (test was wrong, now compares the format fields only; red re-run at Base); `cargo fmt` rewrapped the self-echo tests; AC-005's test moved from a unit test in `record.rs` to `tests/session_record.rs` through the new `Recorder::with_writer` (red at Base could not prove a test living in the implementation file); `samples()` uses `as_chunks` for clippy; review fixes added `session_record_review.rs` and reverted the `pipe` visibility change in `sources.rs`. No manual AC.
- **Lessons filed:** None.

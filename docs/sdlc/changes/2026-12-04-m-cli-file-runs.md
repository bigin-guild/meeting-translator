# C19 · `mt-cli listen` and `speak` from a WAV file

## Why

**Request (verbatim):** Thêm vào apps/cli hai lệnh `listen` và `speak` cho đường chạy từ file: `--file`, `--src`, `--dst`, `--terms`, `--log`, và với speak thêm `--voice`, `--tts-speed`, `--save-wav`, `--max-speed`, `--max-lag`, `--out none`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C19 và mục "Quy tắc chung"; .claude/rules/cli.md; mã F-58 (một phần).
Phạm vi: đọc WAV 16-bit PCM và phát theo thời gian thật như `wav_source`; `Sink` phần log JSONL và ghi WAV; nạp `.env` theo đúng cách của main.py; in phụ đề dạng dòng đơn giản.
Bằng chứng: các lượt chạy Soniox của tests/mock_test.py lặp lại với `mt-cli` trên server giả viết bằng Rust của C11, trong `cargo test`, cho ra log JSONL cùng chuỗi `kind` và `text` với bản ghi từ bản Python, và WAV cùng độ dài trong ngưỡng. Không đổi lệnh `test` trong .sdlc/config.json.
Ngoài phạm vi: thiết bị thật, `devices`, `Display` vẽ lại trên console, engine OpenAI (C38, C39).
Dừng và hỏi: mọi lần chạy với key Soniox thật.

The CLI (F-58, `meeting-translator-spec@5e57783:product/feature-inventory.md`) is the first runnable front end of the Rust core: milestone M1 runs `mt-cli speak --file` beside `python main.py speak --file` on the same WAV to compare latency and voice. Behaviour comes from `main.py` and `mt/audio.py`'s `wav_source` at tag `python-baseline-2026-12-03` (both unchanged since), under the handoff's "Quy tắc chung". The C03 ticket "the CLI's log filter is ported with C19" is closed here (`Sink.emit`'s filter).

**The user's words:** None asked (unattended run). Where the key is read (rule 10) is settled by the request itself ("nạp `.env` theo đúng cách của main.py") and decided below; no real key is used anywhere.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The key is `SONIOX_API_KEY` from the environment, filled from a `.env` **beside the executable** exactly as `main.load_env` fills it from the `.env` beside `main.py` (`Path(__file__).with_name(".env")`): `KEY=value` lines, `#` lines skipped, whitespace and quotes stripped, never overriding a variable already set (even an empty one). Missing → `Missing SONIOX_API_KEY. Put it in .env (see .env.example).`, exit 1 | The working directory's `.env`; the repo root's; the Credential Manager (C26, wave B) | `__file__`'s folder is the program's own folder; for a binary that is the executable's. The working directory would also pick up the repo's real `.env` whenever a test or a developer runs from the repo, and send a real key to a URL the environment names. **Cần Danh xem** (rule 10): this is the one place C19 maps a Python location to a Rust one; M1 copies `.env` beside `target\debug\mt-cli.exe` |
| A `.env` line whose name the environment cannot hold (empty, or a NUL in it or in the value) is an error naming the file and line, never the value; a file that is not UTF-8 is an error | Skipping such a line; Rust's `set_var` panic | Python raises (`ValueError`, `UnicodeDecodeError`) and the run stops; a panic message could carry the value |
| Captions are `Display`'s permanent lines only, byte for byte (`\x1b[2mEN \| …\x1b[0m` for the original, `VI \| …`, `\x1b[31m!! …\x1b[0m` for an error), with the same `SentenceBuffer` cuts (`mt_core::text`); the live line redrawn in place is left out | Plain lines without the colour codes | "in phụ đề dạng dòng đơn giản": the redraw is C39's, the lines are the same ones Python prints, so the golden compares them exactly |
| The log is `Sink._write_log`'s line through `mt_core::events::LogRecord` (C03), with `Sink.emit`'s filter: `tts_start`/`tts_end` and `audio` never logged, an `audio_start` line when audio comes after more than 0.5 s without, `dst_partial` never, any other kind when its payload is true in Python's sense or it is `endpoint` | A filter by kind list | The filter is Python's truth test on the payload (a `pause` of 800 is logged, an empty `src` is not) |
| The WAV is opened and checked (16-bit integer PCM, else `WAV must be 16-bit PCM (ffmpeg …)`, exit 1) after the key check and before connecting; streaming then follows `wav_source`: chunks of `rate * 100 // 1000` frames, downmixed and resampled (C12's `Resampler`), each due at `t0 + n * 0.1 s`, then 20 chunks of 100 ms silence 0.1 s apart | Opening it lazily inside the stream as Python's generator does | C11 kept Python's rule that a failing audio source's error is lost once the server answers the close: a lazily refused WAV would end with exit 0. Same message and exit code, just before the connection rather than after |
| The run ends as `main.main`: the sink closes after the engine (captions flushed, WAV finalized, log closed); Ctrl-C stops the engine and closes the sink, exit 0. An engine error is `mt-cli: <message>` on stderr, exit 1 (Python prints a traceback) | Exit codes and messages per error as `main.py` | Error messages and exit codes are C39's ("mã thoát và thông báo lỗi như main.py") |
| `--out` takes only `none`; its default (`CABLE Input`) and any device, a missing `--file`, and `devices` are refused (exit 2, naming `--out none` / `--file`). `--max-speed` and `--max-lag` are parsed and checked as numbers but unused, as in Python with `--out none` (they reach only the Player) | Ports of the device paths | Real devices are out of scope (C24, C39). `--engine` is not taken: only Soniox exists (C38) |
| No usage meter: the Rust CLI does not count Soniox usage, where `main.py` adds it to `usage.jsonl` (`mt/usage.py`) | Writing `usage.jsonl` | `usage` is C09, which waits on C06 (parked). Ticket below |
| Evidence: a new golden module `cli` (`tests/golden/cli_golden.py`, `cli_cases.json`, `cli.json`) runs `main.py` as a process, as `tests/mock_test.py` does, against fake Soniox servers on 127.0.0.1 playing fictional scripts: mock_test's two Soniox runs verbatim plus one with every speak flag, a pause, a language change and `same`. `apps/cli/tests/file_runs.rs` replays them with fake servers written in Rust and compares the STT configuration and Authorization header, the TTS requests, the caption lines, the log's `[kind, text]` list (each line also read back by `LogRecord::parse`, i.e. byte-exact), the count of `audio_start` lines, the WAV's format and length, the bytes of audio sent, and that the run took real time | Copying mock_test's asserts only | "cùng chuỗi `kind` và `text` với bản ghi từ bản Python": a recording is needed. `audio_start` lines are counted, not placed: where they fall among the STT events depends on timing in Python too |
| Tolerances: audio bytes sent 0, WAV frames 0 (both exact, measured: Python sends 110 976 and 128 000 bytes; both resample with libsoxr) | A window as mock_test's 108 000–112 000 | The same library gives the same count; a window would hide a pacing or tail bug |
| New crates for `mt-cli`: `clap` (argument parsing, argparse's exit 2 on bad arguments), `hound` (reading the WAV and writing `--save-wav`), `tokio` (runtime, Ctrl-C), `futures-util` (the audio stream), `serde_json` (the payload's truth test); dev: `tokio-tungstenite`, `base64` (fake servers). All in Q5 | | Q5 |
| `apps/cli/tests/smoke.rs` (it checked the placeholder) is removed (rule 12); `args.rs` now checks the refusals above | | Rule 12 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/cli_cases.json`, when `python tests/golden_test.py` runs, then `tests/golden/cli.json` matches what `main.py listen|speak --file` gives now against the fake servers, session by session.
- **AC-002** The corpus holds mock_test's two Soniox runs verbatim (script, 1.5 s 48 kHz stereo input, `--terms "BigIn, corBase"`) and a run with flags, a pause, a language change, `same` and two utterances; a drifted recording names its session, regenerating under the recorded label only adds sessions, and a malformed corpus is refused.
- **AC-003** Given each `listen` session of `cli.json`, when `mt-cli listen --file … --log …` runs against the Rust fake STT server, then it exits 0 and the Authorization header, STT configuration, audio bytes sent, caption lines and the log's `[kind, text]` list equal Python's, every log line is exactly as Python's writer writes it, and the run takes at least the file's length plus the 2 s tail.
- **AC-004** Given each `speak` session, when `mt-cli speak --file … --out none --save-wav … --log …` runs (with `--voice`, `--tts-speed`, `--max-speed`, `--max-lag`, `--src`, `--dst`, `--terms` where the case gives them), then additionally the TTS requests (configuration and text, in order), the number of `audio_start` lines and the saved WAV (mono, 16-bit, 24 kHz, same frame count) equal Python's.
- **AC-005** Without `SONIOX_API_KEY` (and no `.env` beside the program), `mt-cli listen --file` exits 1 with `Missing SONIOX_API_KEY. Put it in .env (see .env.example).` and connects nowhere.
- **AC-006** A `.env` beside the executable supplies a key the environment lacks, and does not override a variable the environment has; its lines are read as `main.load_env` reads them (comments, lines without `=`, whitespace, quotes, every `str.splitlines` line break); a name the environment cannot hold is an error naming the line, not the value; a file that is not UTF-8 is an error; no file is nothing.
- **AC-007** A WAV that is not 16-bit PCM is refused with `main.py`'s message and exit 1.
- **AC-008** `listen` without `--file`, and `speak` with the default or a device `--out`, exit 2 naming `--file` / `--out none`; a speak-only flag on `listen`, a non-number `--tts-speed`, a flag without its value and no command exit 2.
- **AC-009** (manual) Ctrl-C during `mt-cli speak --file … --save-wav x.wav` leaves a playable WAV and a complete log, exit 0.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/golden_test.py › test_cli_golden_matches_python | `python tests/golden_test.py` |
| AC-002 | tests/golden_test.py › test_cli_corpus_replays_the_mock_test_soniox_runs, test_cli_drift_names_the_case_and_regenerating_only_adds, test_cli_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-003 | apps/cli/tests/file_runs.rs › listen_runs_match_python_golden | `cargo test -p mt-cli --test file_runs listen_runs_match_python_golden` |
| AC-004 | apps/cli/tests/file_runs.rs › speak_runs_match_python_golden | `cargo test -p mt-cli --test file_runs speak_runs_match_python_golden` |
| AC-005 | apps/cli/tests/file_runs.rs › missing_key_fails_with_mains_message | `cargo test -p mt-cli --test file_runs missing_key_fails_with_mains_message` |
| AC-006 | apps/cli/tests/file_runs.rs › dotenv_beside_the_binary_fills_only_what_is_missing; apps/cli/src/env.rs › tests | `cargo test -p mt-cli env` |
| AC-007 | apps/cli/tests/file_runs.rs › a_wav_that_is_not_16_bit_is_refused | `cargo test -p mt-cli --test file_runs a_wav_that_is_not_16_bit_is_refused` |
| AC-008 | apps/cli/tests/args.rs › live_audio_and_output_devices_are_refused_until_ported, arguments_are_checked_as_argparse_does | `cargo test -p mt-cli --test args` |
| AC-009 | manual | Windows does not let a test send Ctrl-C to one child process without the whole console group; checked by hand in wave B (chưa làm) |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and `mt-cli` is a developer tool not shipped; its parity is documented in `docs/parity/protocol.md`
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — verify ran `./build.bat` and it passed (no dependency, import or asset of the Python app changes)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; every test reaches only 127.0.0.1

## Must never break

- `main.py`, `app.py`, `mt/**`, `.sdlc/config.json`, `.sdlc/baseline.md` stay as they are; `tests/mock_test.py` is untouched (handoff rule 1).
- No test reaches anything but 127.0.0.1: no Soniox, no paid API. The API key is never printed, logged, put in an error, golden or event; the repo's own `.env` is never read by a test.
- Recorded outputs of every merged golden module stay as they are; `cli` is a new module.
- Event names and payloads stay C03's; log lines are byte-for-byte Python's writer.
- No crate outside Q5.

## Failure modes

- Untrusted input: a `.env` with odd lines or bytes → AC-006; a WAV of another format → AC-007; arguments → AC-008.
- I/O errors: the log, WAV or input cannot be opened → `mt-cli: <what>: <error>`, exit 1, before connecting; a write failing mid-run is reported once on stderr and that output stops (Python would raise into the engine).
- Interrupt mid-write → AC-009 (manual).

## Out of scope

- Devices, `devices`, `--device`, `--mic`, real `--out` devices and the Player (C24, C39); `Display`'s live line; `--log` without a file name (`logs/<mode>-<date>.jsonl`, C39); `--engine openai` (C38, C39); usage counting (C09); exit codes and messages per engine error (C39).

## Review

What ran: code review, because the Public Surface is not empty and the diff adds more than 300 lines. Security review was also run, by my own choice, because the CLI reads the API key from the environment and from `.env`.

Round 1: FAIL.
- Security found:
  - SEC-1 (high): the Python golden ran the repo's `main.py`, which read the repo's real `.env`. Fixed: it now runs a copy of `main.py` in a temp folder.
  - SEC-2 (high): the Rust tests ran `mt-cli` in place, so a `.env` beside it could reach them. Fixed: they run a copy in a scratch folder.
  - SEC-3 (medium): `set_var` could panic on a name or value past Windows' limit, and the panic message would hold the value. Fixed: this is now an error that names the line, not the value.
- Code review found bugs CR-1, CR-3, CR-4, CR-8 and CR-10:
  - CR-1: if the Ctrl+C handler could not be installed, the run stopped at once and exited 0.
  - CR-3: `.env` could set the Soniox server settings. main.py reads them before it loads `.env`.
  - CR-4: a WAV cut short failed the run. Python reads it to the end and then sends the tail.
  - CR-8: the saved WAV header was written only when the run ended. It is now flushed after every chunk.
  - CR-10: tests ran the binary in place. Fixed together with SEC-2.
- All of these were fixed. The tests were changed for them and logged as deviations.
- CR-7 (NaN truthiness in the log filter) was reverted: C03's writer writes `null`, so the fix would have changed C03. It is a ticket.

Round 2: PASS.
- Security: PASS.
- Code review: PASS. It also found R2-1 (medium bug): escape codes were not enabled on a legacy console. R2-1 is fixed: `Display::new` runs `os.system("")` as main.py does.

Not proven by a test:
- CR-3: its test (`dotenv_does_not_change_the_soniox_servers`) was written after the fix, so it was never seen red.
- CR-1: there is no test, because a failure to register Ctrl+C cannot be triggered.
- R2-1: there is no test. It needs a real console and is owed as a manual check (chưa làm).

Manual AC-009: chưa làm.

Verify: the last run PASSED. Before it, three runs failed only on Python `app_test` timing tests (`test_echo_cancel` once and `test_passthrough` twice). No Python code changed in this change.

Tickets (not fixed here):
- CR-2: the CLI reads `.env` from beside the exe, where main.py reads it from beside main.py. **Cần Danh xem.**
- CR-6: `--log` without a file name and `--engine` are not taken (C39). R2-3 is the same item.
- CR-9: the `env.rs` unit test calls `set_var` while other tests run.
- CR-5 is not a ticket any more: it was fixed as R2-1.
- CR-7: the NaN payload truthiness differs in C03's log writer.
- SEC-4: text from the server reaches the terminal unfiltered, as in Python.
- SEC-5: the `--log` and `--save-wav` files are created before the key check, as in Python.
- SEC-6: tests use predictable temp folders; use `CARGO_TARGET_TMPDIR`.
- SEC-7: a huge WAV header can make the reader allocate a lot.
- R2-2: an empty resampler frame, which already existed and matches Python.
- R2-3: `--engine` and `--log` without a file name (C39).
- R2-4: the tests' temp folders are not cleaned up.
- R2-5: the 32 767-unit limit applies on every platform.
- The usage meter is not ported (C09, which waits on C06).
- `tests/mock_test.py` has the same `.env` exposure as main.py.

Deviations: see the state file. They cover the golden being written before red, the rule line in `cli.md`, cargo fmt layout changes and the test changes from round 1.

# C39a · `mt-cli`: `--engine openai`, `Display`'s live line, `--log` without a file name

## Why

**Request (verbatim):** Hoàn tất apps/cli ngang bằng main.py. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C39 và mục "Quy tắc chung"; .claude/rules/cli.md; mã F-58.
Phạm vi: lệnh `devices`; `listen` và `speak` với thiết bị thật (`--device`, `--mic`, `--out`); `--engine soniox|openai`; `Display` vẽ lại phụ đề trên console (phần của mt/text.py để lại từ change text); `--log` không kèm tên file; mã thoát và thông báo lỗi như main.py.
Bằng chứng: mọi lượt chạy của tests/mock_test.py lặp lại với `mt-cli` trong `cargo test` theo cách của C19; golden cho `Display` trên chuỗi sự kiện hư cấu với độ rộng console cố định; kiểm tay có ghi lại: `devices`, `listen` từ loa, `speak` ra CABLE Input.
Dừng và hỏi: mọi lần chạy với key thật.

F-58 (`meeting-translator-spec@5e57783:product/feature-inventory.md`): the developer command line. C19 ported `listen`/`speak` from a WAV file with Soniox; C39 finishes `apps/cli` against `main.py` at tag `python-baseline-2026-12-03` (unchanged on `main`).

**Split (handoff: a footprint over M is split before the build).** The whole request touches about 25 files in two independent halves. This change, **C39a**, is the half that runs from a file and needs no hardware: `--engine soniox|openai` (C38's engine, with mock_test's two OpenAI runs replayed), `Display`'s live line redrawn in place (with a golden at a fixed console width), `--log` without a file name, and the messages and exit codes of those paths. **C39b** remains: the `devices` command, `listen`/`speak` on real devices (`--device`, `--mic`, `--out` with C13's `Player` and C24's devices, so `--max-speed`/`--max-lag` take effect), the wording of device errors (C24 left `Run: python main.py devices`), and the manual checks (`devices`, `listen` from the speakers, `speak` to CABLE Input).

**The user's words:** None asked (unattended run; the handoff's "Quyết định trước" and the code settle it).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `apps/cli` turns on `mt-engine`'s `openai` feature itself | Relying on mt-engine's self dev-dependency | C38's ticket F9/R2-8: the feature must be declared where the engine is used; the boundary test allows `apps/cli` only |
| `--engine` is a clap value enum `soniox` (default) / `openai`; a bad value is clap's usage error, exit 2 | Free text | argparse `choices`, exit 2 |
| OpenAI path as `main.run`: `--terms` (non-empty after the split) warns `[warn] --terms is ignored: gpt-realtime-translate has no glossary.`, `--max-speed` > 1.0 or `--max-lag` > 0 warns `[warn] --max-speed/--max-lag need sentence boundaries: Soniox only.`, then `Missing OPENAI_API_KEY. Put it in .env (see .env.example).` exit 1; the WAV is streamed at 24 kHz; `want_audio` and `near_field` are on for `speak`, off for `listen` | | Copied from `main.py` (rule 5) |
| `OPENAI_RT_URL` and `OPENAI_RT_TRANSCRIBE_MODEL` are read at start, before the `.env` is loaded | Reading them after | `mt.openai_rt` reads them at import, before `load_env`, as C19 found for Soniox; the API key is still read where C19 reads it (unchanged: "Dừng và hỏi") |
| `Display` moves to `apps/cli/src/display.rs`, generic over its writer and given the width as a function, with the live line: `\r\x1b[2K<DST> > <tail>` where the tail is the pending translation plus the partial, newlines as spaces, leading whitespace dropped, cut to its last `max(20, columns − len(label) − 5)` characters (code points), wiped before every permanent line and at `close` | Leaving it in `sink.rs` | One place; the golden drives it with a `Vec<u8>` and a fixed width |
| Width as `shutil.get_terminal_size((100, 20)).columns`: `COLUMNS` when it parses as a positive integer (Python's `int()` text: whitespace, sign, single underscores between ASCII digits), else the console window's width (`GetConsoleScreenBufferInfo` on standard output) when positive, else 100; a huge `COLUMNS` saturates | `terminal_size` crates | Q5 lists `windows` (already in the lockfile through mt-platform); no new crate |
| `--log` takes an optional value (`num_args 0..=1`); no value or the text `auto` writes `logs/<mode>-<YYYYmmdd-HHMMSS>.jsonl` (local time) in a `logs` folder beside the executable, created if missing | Beside the current folder | main.py writes beside itself; C19 put the `.env` beside the executable for the same reason (CR-2, still for Danh to look at) |
| Local time from `GetLocalTime`; off Windows, UTC | A time crate | Not in Q5; the CLI is a Windows tool, other targets only have to build |
| The Python golden for the CLI grows: sessions may give `"engine": "openai"`, run against a fake OpenAI realtime server (as mock_test's) that records the path and `session.update`; three sessions added (mock_test's two OpenAI runs verbatim, and one with an error and an unfinished sentence) | A Rust-only test of the OpenAI runs | Same evidence as C19: `main.py` itself; recorded Soniox outputs do not move (regenerated under the same label, which refuses a moved output) |
| New golden module `display` (`tests/golden/display_golden.py`) records what `mt.text.Display` writes after each event at a fixed width (`COLUMNS`) | Adding a kind to the `text` golden | Leaves the merged `text` golden untouched |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each `"engine": "openai"` `listen` session of `tests/golden/cli.json`, when `mt-cli listen --engine openai --file …` runs against a fake OpenAI realtime server, then the Authorization header, request path, `session.update` (no noise reduction), audio bytes, caption lines, log and exit code equal `main.py`'s.
- **AC-002** Given each `"engine": "openai"` `speak` session, when `mt-cli speak --engine openai --file … --out none --save-wav …` runs, then the same fields plus near-field noise reduction, one `audio_start` and the saved WAV equal `main.py`'s.
- **AC-003** Given `--engine` other than `soniox` or `openai`, then `mt-cli` exits 2 naming the choices.
- **AC-004** Given `--engine openai` with `--terms`, `--max-speed` > 1 or `--max-lag` > 0 and no `OPENAI_API_KEY`, then stderr holds `main.py`'s two warnings (each only when it applies, in its order) and then `Missing OPENAI_API_KEY. Put it in .env (see .env.example).`, and the exit code is 1.
- **AC-005** Given the event sequences of `tests/golden/display.json`, when they are fed to `Display` at the recorded console width, then what it writes after each event and after `close` equals what `mt.text.Display` wrote.
- **AC-006** Given `COLUMNS` and a console width, then `Display`'s width is a positive `COLUMNS`, else a positive console width, else 100.
- **AC-007** Given `--log` with no file name or `--log auto`, then the JSONL log goes to `logs/<mode>-<YYYYmmdd-HHMMSS>.jsonl` beside the program, and stderr says `[log] <that path>`.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/cli/tests/file_runs.rs › openai_listen_runs_match_python_golden | `cargo test -p mt-cli --test file_runs openai_listen_runs_match_python_golden` |
| AC-002 | apps/cli/tests/file_runs.rs › openai_speak_runs_match_python_golden | `cargo test -p mt-cli --test file_runs openai_speak_runs_match_python_golden` |
| AC-003 | apps/cli/tests/args.rs › engine_is_soniox_or_openai | `cargo test -p mt-cli --test args engine_is_soniox_or_openai` |
| AC-004 | apps/cli/tests/file_runs.rs › openai_warns_of_soniox_only_options_then_needs_its_key | `cargo test -p mt-cli --test file_runs openai_warns_of_soniox_only_options_then_needs_its_key` |
| AC-005 | apps/cli/tests/display.rs › display_matches_python_golden | `cargo test -p mt-cli --test display display_matches_python_golden` |
| AC-006 | apps/cli/tests/display.rs › width_is_columns_then_the_console_then_100 | `cargo test -p mt-cli --test display width_is_columns_then_the_console_then_100` |
| AC-007 | apps/cli/tests/file_runs.rs › log_without_a_file_name_goes_to_logs_beside_the_program | `cargo test -p mt-cli --test file_runs log_without_a_file_name_goes_to_logs_beside_the_program` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: `mt-cli` is not shipped or documented for users yet (README: "Rust core being ported"); the Python CLI's `--engine`, `--log` and captions are already in docs/user-guide.md; docs/parity/protocol.md and .claude/rules/tests-tools.md updated for the new goldens
- [x] Screenshots of every window a UI change touches — n/a: no window changes (console captions only, covered by the `display` golden)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset changes; `windows` is a Rust crate already in Cargo.lock
- [x] User guide notes any new meeting data sent to a third party — n/a: the Rust CLI sends to OpenAI only what main.py's `--engine openai` already sends (documented); no test reaches a real server

## Must never break

- `app.py`, `main.py`, `mt/**`, `tests/mock_test.py` and the other Python tests stay as they are; recorded outputs in every golden file stay (new cases only).
- No test reaches Soniox or OpenAI: every run goes to fake servers on 127.0.0.1 or a closed port; the API keys stay read where C19 reads them.
- The Soniox file runs of C19 (`listen`, `speak`, `.env`, cut WAV, 8-bit WAV, missing key) still behave as `main.py`.
- The OpenAI engine stays out of every crate but `apps/cli` (C38's boundary test).

## Out of scope

- C39b: `devices`; real-device `listen`/`speak` (`--device`, `--mic`, `--out` other than `none`, with the `Player`, so `--max-speed`/`--max-lag` take effect); the device error wording; manual checks `devices`, `listen` from the speakers, `speak` to CABLE Input.
- A real run with an OpenAI or Soniox key (wave B, needs a go-ahead).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`--engine`, `--log [FILE]`, `COLUMNS`, `OPENAI_API_KEY`, `OPENAI_RT_URL`, the `windows` dependency); chosen by the trigger list (low risk, not asked). Security did not fire (risk low, nothing in `areas.sensitive`; `--log` was already a user-given path in C19); UI did not fire (no `areas.ui` path).
- **Verdicts:** built-in `code-review high --max-findings all`. Round 1 → `.sdlc/.work/findings/2026-12-05-m-cli-engines-display/code-reviewer-r1.md` → FAIL — F1, F2, F3 (low bugs, none high). Round 2 (closing check) → `code-reviewer-r2.md` → PASS (no high); its low bug R2-6 fixed after it, test first, closed by `verify.py`.
- **Fixed:** F1 `Display` flushes its wipe at once, as Python's console stdout shows a write holding `\r` (`display_review.rs` › `a_live_line_wiped_with_nothing_to_redraw_is_shown_wiped`); F2 only the exact text `auto` names the log itself; `auto/`, `auto\` and `./auto/` are file names (`log_review.rs` › `only_the_exact_text_auto_names_the_log_itself`); F3 a positive `COLUMNS` past `usize` saturates on 32-bit targets and the AC-006 bound compiles there (`display_review.rs` › `a_huge_columns_saturates`; passes on this 64-bit host before and after, checked by reading); R2-6 `--log=` (empty) is no log, as in main.py, not a clap error (`log_review.rs` › `an_empty_log_name_is_no_log`; red before the fix: exit 2); R2-2 the non-Windows `local_stamp` comment.
- **Tickets:**
  - F4/R2-3: `COLUMNS` with non-ASCII Unicode decimal digits (full-width) is accepted by Python's `int()`, not here (same gap as C24's device index).
  - F5/R2-1: the auto log name uses `GetLocalTime`; Python's `time.strftime` follows `TZ` through the CRT when it is set.
  - R2-4: `py_int` here and the private one in `mt_engine::soniox::client` (refuses overflow, this one saturates): one shared helper in mt-core.
  - R2-5: private items with multi-line `///` docs in `main.rs`/`display.rs` (the file's existing style).
  - Off Windows, `Display` uses width 100 when `COLUMNS` is unset (no console query) and the auto log name is UTC: the CLI is a Windows tool.
  - C39b (the rest of C39): `devices`; `--device`, `--mic`, `--out` on real devices with the `Player` (`--max-speed`/`--max-lag`); device error wording (C24's `Run: python main.py devices`); the manual checks below.
- **Drift and manual checks:** deviations: the AC-005/AC-006 tests moved from `src/display.rs` to `tests/display.rs` (compiles the module by `#[path]`), re-run red at Base; `cargo fmt` of `file_runs.rs`, re-run red at Base; the AC-006 bound changed for 32-bit (F3), re-run red at Base; new `display_review.rs`, `log_review.rs` for review fixes. No `manual` AC in C39a. Manual checks owed for F-58 (C39b, wave B): `devices`, `listen` from the speakers, `speak` to CABLE Input: chưa làm; a real `--engine openai` run (needs a paid call): chưa làm.
- **Lessons filed:** None.

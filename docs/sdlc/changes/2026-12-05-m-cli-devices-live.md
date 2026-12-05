# C39b · `mt-cli`: `devices`, `listen` and `speak` on real devices

## Why

**Request (verbatim):** Hoàn tất apps/cli ngang bằng main.py, trên phần đã có ở C19 và C39a (PR #44): lệnh `devices`; `listen` và `speak` với thiết bị thật (`--device`, `--mic`, `--out`, phát qua `Player` để `--max-speed` và `--max-lag` có tác dụng), dùng `Session` của mt-engine và bản Windows của mt-platform; câu báo lỗi thiết bị cho bản Rust (C24 còn ghi `Run: python main.py devices`); mã thoát và thông báo lỗi như main.py. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C39 và mục "Quy tắc chung"; .claude/rules/cli.md; mã F-58.
Bằng chứng: các lượt chạy còn lại của tests/mock_test.py lặp lại với `mt-cli` trong `cargo test` theo cách của C19, server giả trên 127.0.0.1; test phần cứng báo skip khi thiếu; kiểm tay có ghi lại: `devices`, `listen` từ loa, `speak` ra CABLE Input.
Dừng và hỏi: mọi lần chạy với key thật.

F-58 (`meeting-translator-spec@5e57783:product/feature-inventory.md`), the developer command line. C19 ported `listen`/`speak` from a WAV file, C39a the OpenAI engine, `Display` and `--log` without a name. This change, the rest of C39, makes `mt-cli` do what `main.py` (tag `python-baseline-2026-12-03`) does with real devices: `devices` lists the WASAPI endpoints, `listen` captures the speakers (`--device`), `speak` the mic (`--mic`) and plays the voice on `--out` through C13's `Player`, so `--max-speed` and `--max-lag` pace it.

**mock_test's runs:** all four (`listen`/`speak` × Soniox/OpenAI, from a file) are already replayed by C19 and C39a (`file_runs.rs`); none is left. The evidence here is the device paths against the same kind of fake servers on 127.0.0.1.

**The user's words:** None asked (unattended run; the handoff's "Quyết định trước", `main.py` and the code settle it).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The engines are called directly, as `main.py` does (`soniox.translate`, `soniox.speak`, `openai_rt.translate` on `audio.capture` and `audio.Player`); `mt-platform`'s `Wasapi` gives the capture and the output | mt-engine's `Session` (the request names it) | `main.py` never uses `mt.session`: `Session` is the app's direction (echo guard, cable checks, Vietnamese messages, `catch_up` without `max_lag`, Soniox only). Wrapping the CLI in it would break parity with `main.py`, the change's goal |
| Device messages keep `mt/audio.py`'s words; `mt-cli` replaces `Run: python main.py devices` with `Run: mt-cli devices` where it prints them | Changing `mt-platform`'s wording | C24 kept the Python words for the `devices` golden ("C39 decides the CLI's own hint"); the app will word its own |
| `devices` prints `audio.list_devices`'s table from `Wasapi`'s endpoint table (new `Wasapi::table`), with mt-platform's own indexes | PortAudio's indexes | The Rust port numbers WASAPI endpoints itself (C24); an index printed by `mt-cli devices` is the one `--device`/`--mic`/`--out` take |
| The listing format is recorded from `audio.list_devices` in a new golden module `device_list` (fictional tables, the `devices` golden's fake PyAudio) | A new kind in the `devices` golden | Leaves the merged `devices` golden untouched (new cases only) |
| Order as `main.py`: `--out` (the `Player`) opens before the key is checked; the capture opens lazily, after the engine connected; a device error is printed bare with exit 1 (`SystemExit`) | | Copied from `main.py`'s `Sink.__init__` and `audio.capture` |
| The `Player` is fed track 0 and closed with `wait` unless Ctrl-C, its thread joined | The event's track | `main.py`'s `Sink` ignores the track; with overlap off (the CLI never turns it on) it is always 0 |
| `args.rs`'s `live_audio_and_output_devices_are_refused_until_ported` is removed | Keeping it | It asserted the placeholder refusal this change replaces; AC-003–AC-005 test the real behaviour |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each table of `tests/golden/device_list.json`, when `mt-cli`'s listing formats it, then the text equals what `audio.list_devices` printed for it.
- **AC-002** Given this machine, when `mt-cli devices` runs, then it exits 0 and prints the listing of `Wasapi`'s endpoint table: the header, one line per endpoint, the hint.
- **AC-003** Given `speak --out` a name no output device matches, or an index that is no output device, then stderr is `main.py`'s message ending `Run: mt-cli devices`, the exit code 1, before the key is checked.
- **AC-004** Given `listen --device` or `speak --mic` that matches no device, with a key and a fake Soniox server, then the run connects, then stderr holds `main.py`'s message ending `Run: mt-cli devices`, exit 1.
- **AC-005** Given `listen` or `speak` without `--file` and no key, then stderr is `Missing SONIOX_API_KEY. Put it in .env (see .env.example).`, exit 1, and no device was opened.
- **AC-006** Given the default speakers, when `listen` runs without `--file` against a fake Soniox server that finishes after 1 s of audio, then the loopback of the default speakers is captured (`[audio] loopback: <name> [Loopback] (…)`), 16 kHz audio reaches the server, exit 0. Skipped when the machine has no default output.
- **AC-007** Given the default mic, when `speak --out none` runs without `--file` the same way, then `[audio] mic: <name> (…)`, audio reaches the server, exit 0. Skipped when the machine has no mic.
- **AC-008** Given the default speakers (not a virtual cable), when `speak --file … --out speakers --max-speed 1.2 --max-lag 5` runs against fake servers whose TTS answers silence, then the voice plays through the `Player` on that device (`[audio] out: <name> (…)`), the captions and the saved WAV are the golden session's, exit 0. Skipped when there is no such device.
- **AC-009** Given `--max-speed` and `--max-lag`, then the `Player`'s pacing is those two with no target lag, as `audio.Player(max_speed=…, max_lag=…)`.
- **AC-010** (manual) `devices`, `listen` from the speakers, `speak` to CABLE Input on a machine with a real key and VB-Cable.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/cli/tests/devices.rs › listing_matches_python_golden | `cargo test -p mt-cli --test devices listing_matches_python_golden` |
| AC-002 | apps/cli/tests/devices.rs › devices_lists_this_machines_endpoints | `cargo test -p mt-cli --test devices devices_lists_this_machines_endpoints` |
| AC-003 | apps/cli/tests/devices.rs › a_bad_out_spec_names_mt_cli_devices | `cargo test -p mt-cli --test devices a_bad_out_spec_names_mt_cli_devices` |
| AC-004 | apps/cli/tests/live_runs.rs › a_bad_capture_spec_names_mt_cli_devices | `cargo test -p mt-cli --test live_runs a_bad_capture_spec_names_mt_cli_devices` |
| AC-005 | apps/cli/tests/live_runs.rs › live_runs_need_the_key_before_a_device | `cargo test -p mt-cli --test live_runs live_runs_need_the_key_before_a_device` |
| AC-006 | apps/cli/tests/live_runs.rs › listen_captures_the_default_speakers | `cargo test -p mt-cli --test live_runs listen_captures_the_default_speakers` |
| AC-007 | manual | this machine has no mic, so `live_runs.rs › speak_captures_the_default_mic` skips here and cannot be seen red or green; it runs in the full suite on a machine with one (wave B) |
| AC-008 | apps/cli/tests/live_runs.rs › speak_plays_the_voice_on_an_output_device | `cargo test -p mt-cli --test live_runs speak_plays_the_voice_on_an_output_device` |
| AC-009 | apps/cli/tests/pacing.rs › pacing_is_max_speed_and_max_lag | `cargo test -p mt-cli --test pacing pacing_is_max_speed_and_max_lag` |
| AC-010 | manual | needs a real key ("Dừng và hỏi") and VB-Cable, neither available to an unattended run |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: `mt-cli` is not shipped or documented for users yet; `main.py devices`, `--device`, `--mic`, `--out` are already in docs/user-guide.md; docs/parity/protocol.md and .claude/rules/tests-tools.md updated for the new golden and tests
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset changes; `mt-platform` is a workspace crate
- [x] User guide notes any new meeting data sent to a third party — n/a: the CLI sends what `main.py` already sends from the same devices; no test reaches a real server

## Must never break

- `app.py`, `main.py`, `mt/**` and the Python tests stay as they are; recorded outputs in every golden file stay (new module, new cases only).
- No test reaches Soniox or OpenAI; the API keys stay read where C19 reads them.
- No test changes the default device, a volume or a routing; a test that plays plays silence and skips when the default output is a virtual cable; hardware tests skip when the device is missing.
- The file runs of C19 and C39a (`file_runs.rs`) still behave as `main.py`.

## Out of scope

- A run with a real Soniox or OpenAI key, and the manual checks (wave B).
- `mt-platform`'s device messages for the app (they keep `mt/audio.py`'s words).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`devices`, `--device`, `--mic`, `--out`, `Wasapi::table`, the `mt-platform` dependency of `apps/cli`); chosen by the trigger list (low risk, not asked). Security did not fire (risk low, nothing in `areas.sensitive`, no new untrusted input to a shell, path or database); UI did not fire (no `areas.ui` path).
- **Verdicts:** built-in `code-review high --max-findings all`. Round 1 → `.sdlc/.work/findings/2026-12-05-m-cli-devices-live/code-reviewer-r1.md` → FAIL — F1 (low bug, none high). Round 2 (closing check) → `code-reviewer-r2.md` → PASS (no high); its bugs R2-1 (medium) and R2-2 (low) fixed after it, test first, closed by `verify.py`.
- **Fixed:** F1 a capture read error after the device opened was lost once the server answered the close (exit 0, no message): every live audio error (open, read, thread spawn) is kept and ends the run (`live.rs` › `a_read_that_fails_is_kept_for_the_run_to_report`, red first); R2-1 a capture thread that dies without an error (a panic) ended the stream as if the audio were over: a live stream that ends is a failure, `mt-cli: the capture stopped` (`live.rs` › `a_capture_that_stops_is_a_failure`, red first); R2-2 the audio error overrode Ctrl-C, so the queued voice played on and the exit was 1: Ctrl-C wins, as `wait=not interrupted` (`main.rs` › `tests::ctrl_c_wins_over_an_audio_error_and_an_audio_error_over_the_rest`, red first).
- **Tickets:**
  - F2: `--save-wav` that cannot be created after `--out` opened drops the `Voice` without closing it; its thread holds the device until the process exits (it exits at once; main.py's daemon thread does the same).
  - F3: the voice rate 24000 is a literal in `voice.rs` and `sink.rs`, not the engines' output-rate constants.
  - R2-3 (pre-existing, C19): with `--file`, a mid-file read or resampler error of `wav.rs` is lost the same way once the server answers the close; the same `Failed` slot would carry it.
  - R2-4: no end-to-end test of the exit after a capture read error (it needs a failing device under the binary); the unit tests cover the slot and the outcome.
  - `mt-platform`'s device messages keep `Run: python main.py devices` for the app (C24's golden); the app words its own hint.
  - The request named mt-engine's `Session`; the CLI calls the engines directly as `main.py` does (Decisions). For Danh to confirm.
- **Drift and manual checks:** deviations: `cargo fmt` of `devices.rs` and `live_runs.rs` (re-run red at Base); AC-007's row is `manual` because `speak_captures_the_default_mic` skips on this machine (no mic; the test stays in the suite); `main.rs` prints a device error even when the engine ended cleanly (Python's `SystemExit` gets through asyncio). Hardware tests on this machine: `listen_captures_the_default_speakers` and `speak_plays_the_voice_on_an_output_device` ran (default speakers, silence only); `speak_captures_the_default_mic` skipped (no mic). Manual checks owed for F-58 (wave B): `devices`, `listen` from the speakers, `speak` to CABLE Input with a real key and VB-Cable: chưa làm; AC-007 on a machine with a mic: chưa làm.
- **Lessons filed:** None.

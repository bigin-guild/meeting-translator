# C35a · Session: the Listen direction's run in `mt-engine`

## Why

**Request (verbatim):** Port chiều Nghe của lớp `Session` trong mt/session.py sang crates/mt-engine: nối thu âm, engine, phụ đề và giọng dịch, nhận lệnh và phát sự kiện theo hợp đồng. Track đề xuất: M; nếu footprint vượt M thì tách tiếp trước khi build.
Spec: meeting-translator-spec handoff/loi-rust.md, change C35 và mục "Quy tắc chung"; .claude/rules/session.md; constitution mục IV; mã F-01, F-02, F-03, F-04, F-05, F-26.
Phạm vi: mọi thứ thuộc nền tảng đi qua trait của C23 và test bằng bản giả; bản Windows thật được nối ở `mt-cli` (C39). Bắt đầu, dừng, tạm dừng chiều Nghe; chọn nguồn theo `Plan` (toàn hệ thống trừ mình, một app, cáp, thiết bị) với tự chuyển sang thu loa; trừ giọng dịch khỏi âm thu từ loa; giảm tiếng gốc của app họp khi giọng dịch đọc và trả lại khi dừng, tạm dừng, thoát, đổi nguồn; chuyển âm của app sang cáp và trả lại; mức âm.
Bằng chứng: `test_session` và các ca phiên của chiều Nghe trong bảng C01 chuyển thành test Rust với nền tảng giả và server giả; sau mọi đường dừng (kể cả lỗi) không còn mục nào trong file khôi phục; kiểm tay có ghi lại với một video và một app họp.
Dừng và hỏi: mọi chỗ bản Rust phải đổi thứ tự "ghi backup rồi mới đổi".
Ngoài phạm vi: chiều Nói (C36), đọc lại câu (C37).

**Split before the build (as the request asks).** The request holds two intents that each ship on their own: (a) the `Session` class and the Listen direction's run of `mt/session.py` (`Session.start/stop/running/shutdown`, `_run` without its push-to-talk and own-voice branches: player, source choice, echo subtraction, self-echo filter, cable relay, level, recording, `speak`, cleanup), and (b) the app-level controllers of `app.py` that turn the meeting app down while the voice reads (`_update_original`, `OriginalVolume`) and move apps into the cable (`_update_routing`, `AppRouter`), with their restore files. Together they touch about 8 files and two layers; this change is **C35a, part (a)**. **C35b** takes part (b): ducking and routing with their put-back on stop, pause, quit and source change, `recover` at launch, and the evidence "no entry left in the restore file after every stop path". The "Dừng và hỏi" line (write the backup before the change) concerns C35b only: C35a writes no backup and changes no system state.

The Python reference is `mt/session.py` (lines 339–911, tag `python-baseline-2026-12-03`, unchanged on `main`). Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (C35, rules 1–16, Q1–Q8). Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): `test_session`'s continuous-run part becomes a Rust test with fake Soniox STT and TTS servers on 127.0.0.1 and the C23 fakes (`FakeAudio`, `FakeVolume`); nothing touches a real device, the system's routing or another app's volume (rule 15).

**The user's words:** None asked (unattended run; the handoff, "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| New file `crates/mt-engine/src/session/run.rs`: `Session`, `Platform`, `OnEvent` and the run, exported from `mt_engine::session` | Putting it in `session.rs` | Same layout as C33/C34's files under `session/` |
| `Session::new(api_key, stt, tts, platform, clock, on_event)` owns a current-thread tokio runtime on a thread of its own (Python's loop thread); `start`, `stop`, `running`, `shutdown` may be called from any thread; `Drop` shuts down | A runtime passed in | Python's `Session` owns its loop; the app and the CLI call it from their own threads |
| `Platform::new(audio, volume, raise_own)` takes one object that is both `AudioCapture` and `AudioOutput` (`FakeAudio`, `Wasapi`), the `AppVolume` and the relay's `raise_own` (C30: `Relay::open` gets it from outside) | Three loose parameters on `Session::new` | `Relay::open` needs the audio object as one `Arc<A>` |
| `start` sets `live.langs` to the plan's languages, cancels the old run once (`Cancel`) and starts the new one after the old one ended; a second `stop` does nothing; `shutdown` stops both directions and waits for them up to 5 s | | `Session.start`, `_start`, `_cancel`, `shutdown` |
| Pausing is stopping at the session level: the app's pause stops the directions and starts them again (`app.py toggle_pause`); there is no `pause` call on `Session` | A `pause` method | Python's `Session` has none |
| A plan with `ptt` or `own_voice` (the Speak direction's push-to-talk and real-voice modes) is refused: `error` "Chế độ giữ phím và giọng thật của chiều Nói chưa có trong bản Rust." then `stopped`, nothing opened | Running it as a continuous translation; ignoring the fields | Those branches are C36; running push-to-talk continuously would send audio while the key is up (constitution III). Removed by C36 |
| The echo guard is not fed by this change (`echo_guard.heard`, `activity`, `boundary`, the timed `on_tokens` path) | Feeding it now | Its only reader is the Speak direction's echo check, which the handoff gives to C36 ("echo guard nối với chiều Nghe"); `speak()` does not pass `Output::Tokens` on yet |
| Usage is not counted (`NoMeter`, as the CLI): `test_session`'s usage assertions are not ported | Porting `usage` | `usage` is C09, which waits for the parked C06 |
| Captured audio: the platform `Capture` runs on a thread of its own that opens it when the stream is first polled and sends each piece through a bounded channel; dropping the stream ends the thread after its current read, which closes the device | Reading on the runtime thread | `Capture::read` blocks (C23); Python reads in a thread too |
| A device error ends the run with its own message (Python's `SystemExit` from `mt.audio`); a Soniox or audio error with its text (Python adds the exception class name, which Rust errors do not have) | Inventing class names | Python's `ev("error", str(e))` for `SystemExit`; the class names are Python's (ticket as in C19) |
| `Played` gets `tempo` and `delay` rounded to 3 decimals as Python's `round(x, 3)`; TTS audio bytes become int16 samples with an odd last byte dropped | | `on_played`; Soniox sends whole samples |
| The loopback's echo reference is `mt_dsp::echo::Reference::default()` (12 s) fed by the player's `echo_ref` hook at the run clock; the capture goes through `CancelEcho` with the default parameters; an odd-length capture chunk is an error that ends the run (numpy's `frombuffer` error) | | `session.loopback`, `echo.cancel_echo` (C22 left the bytes step to C35) |
| No crate added | | Q5: `mt-engine` already has `tokio`, `futures-util`, `mt-dsp`, `mt-platform` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (`test_session`, continuous part) A run on a test source against the fake Soniox servers emits `started` "vi→en", `level` events, `speaking` "Hello everyone." then "Version 3.5 is ready", no `error`, and `stopped` as its last event; with the voice off nothing is spoken and `dst` captions still come.
- **AC-002** With a voice device in the plan, the translated voice plays on that device (frames are written to it) and each sentence's `played` event names it, track 0, in order; with `voice_out` "none" no output is opened.
- **AC-003** `stop` ends a running Listen run: one `stopped`, nothing after it, `running` false; a second `stop` does nothing. `start` while a run is going stops it first: the old run's `stopped` comes before the new run's `started`.
- **AC-004** The source follows the plan: `system` opens the all-but-us capture, `app` the app's capture by exe, `loopback` the device's loopback, `mic` the input device, each at 16 kHz.
- **AC-005** `cable`: the original of the cable plays on through a relay on the voice device (the speakers when there is no voice), the run says “Tiếng gốc của cuộc họp phát ra “<device>”.”, and Soniox hears the cable's recording end.
- **AC-006** `system` (or `app`) that stays silent while an app plays switches to the default speakers' loopback and says “Ứng dụng họp không cho thu riêng âm thanh cuộc gọi, app đã chuyển sang nghe từ loa mặc định của Windows.”
- **AC-007** Capturing the loopback of the device the voice plays on: the app's own voice heard back as speech in the target language ("Vâng.") while the voice plays becomes `same_echo`, not `same`; captured from another device, the same words stay `same`.
- **AC-008** Every failure ends the run with one `error` and then `stopped`, nothing running: a device that does not open (its message), and a voice that would play into the cable being captured (“Giọng dịch không thể phát vào chính cáp đang thu (…)”).
- **AC-009** A push-to-talk or real-voice plan is refused with its `error` and `stopped`, and no capture is opened.
- **AC-010** (manual) With `mt-cli` or the Tauri app wired to `Wasapi` (C39 or later): a video and a meeting app heard through each source, the voice subtracted from the speaker loopback, the cable relay audible. Not doable in this change (nothing calls `Session` on real devices yet): "chưa làm".

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_listen.rs › whole_run_against_fake_servers | `cargo test -p mt-engine --test session_listen whole_run_against_fake_servers` |
| AC-002 | crates/mt-engine/tests/session_listen.rs › voice_plays_on_its_device | `cargo test -p mt-engine --test session_listen voice_plays_on_its_device` |
| AC-003 | crates/mt-engine/tests/session_listen.rs › stop_and_restart | `cargo test -p mt-engine --test session_listen stop_and_restart` |
| AC-004 | crates/mt-engine/tests/session_listen.rs › source_follows_the_plan | `cargo test -p mt-engine --test session_listen source_follows_the_plan` |
| AC-005 | crates/mt-engine/tests/session_listen.rs › cable_plays_the_original_on | `cargo test -p mt-engine --test session_listen cable_plays_the_original_on` |
| AC-006 | crates/mt-engine/tests/session_listen.rs › silent_app_capture_falls_back | `cargo test -p mt-engine --test session_listen silent_app_capture_falls_back` |
| AC-007 | crates/mt-engine/tests/session_listen.rs › own_voice_on_the_loopback_is_same_echo | `cargo test -p mt-engine --test session_listen own_voice_on_the_loopback_is_same_echo` |
| AC-008 | crates/mt-engine/tests/session_listen.rs › failures_end_the_run | `cargo test -p mt-engine --test session_listen failures_end_the_run` |
| AC-009 | crates/mt-engine/tests/session_listen.rs › speak_modes_are_refused | `cargo test -p mt-engine --test session_listen speak_modes_are_refused` |
| AC-010 | manual | needs real devices wired through C39; chưa làm |

## Must never break

- No test opens a real device, changes the default device, another app's volume or its routing: every test uses `FakeAudio` and `FakeVolume` and servers on 127.0.0.1 (rule 15, recurring defect "a hardware test that sends real sound somewhere").
- Every run ends with `stopped` and closes what it opened (relay, player, recorder), whatever stopped it: an error, `stop`, a new `start`, or `shutdown`.
- Meeting audio goes to disk only at a path the plan gives (`record_path`, `voice_record_path`), off by default (constitution III).
- `mt/**`, `app.py`, `main.py` stay as they are; no golden file changes; C22–C34 behaviour is unchanged.

## Failure modes

- Concurrent use: `start`/`stop` from another thread while the run is cleaning up → the cleanup is outside `Cancel::run`, so a second cancel cannot skip it (AC-003).
- Device errors (refused device, odd-length chunk) → AC-008.
- A new run opening the same device before the old one closed it → the new run waits for the old task (AC-003).

## Out of scope

- C35b: turning the meeting app down while the voice reads and back (`OriginalVolume`, `duck_only`, `capture_gain`'s division by the lowered level), moving apps into the cable and back (`AppRouter`), restore files and `recover`, `speaking`.
- C36: the Speak direction (push-to-talk, `on_demand`, real voice, passthrough, the echo guard and its feeding from Listen, `span`, `target` on a press).
- C37: `replay`, `set_catch_up`, `set_voice_gain`, the warm TTS connection.
- The app's event filter and raw log file (the UI change); usage counting (C09).

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`Session`, `Platform`, `OnEvent` exported from `mt_engine::session`) and more than 300 lines were added; chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; tests reach only 127.0.0.1 and the platform fakes). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-04-m-session-listen/code-reviewer-r1.md` → FAIL — F1, F2, F3, F4, F6 (round 1, all fixed); `code-reviewer-r2.md` → PASS (round 2 closing check: no high; R2-1, R2-2, R2-4 medium bugs fixed test first without another round).
- **Fixed:** each with a test seen failing first in `crates/mt-engine/tests/session_listen_review.rs` unless said. F1 `shutdown` called from an event (the session's thread) waited on runs that could not move and joined its own thread (it now only stops them; `shutdown_from_an_event_returns`). F2 `stopped` went out while a capture thread still held its device (the run waits for its captures, at most 2 s; `the_capture_is_closed_before_stopped`). F3 a panic, or a task dropped by the runtime, skipped the cleanup (`catch_unwind` turns a panic into `error`, and `Opened` closes what is left when dropped; `a_panic_still_ends_the_run`). F4 (raised to high: it would fail AC-003) the detached TTS worker could emit after `stopped` (the run's emitter drops everything after it; `nothing_comes_after_stopped`, a regression check that passed before). F6 the "no output for `voice_out` none" check only ran with a test source (`no_output_for_voice_out_none_on_a_real_capture`, also a regression check). R2-1 the emitter held its lock while calling `on_event`, so a slow `played` handler on the player's thread stalled the session's thread (read lock for events, write lock only for `stopped`; `a_slow_event_on_the_player_thread_does_not_stall_the_run`). R2-2 shutdown from the session's thread or past its 5 s wait dropped runs with no `stopped` (an `Ending` guard says it once, after `Opened` closed its devices; `shutdown_from_started_still_says_stopped`). R2-4 a cable plan with no device: the relay took the first input, Soniox the default one (Soniox now captures the cable the relay resolved; `cable_without_a_device_captures_the_relayed_cable`). Found while fixing: libsoxr fills its FFT cache on first use without a lock, so sessions of parallel tests crashed (0xc0000409 / 0xc0000005, about 1 run in 4 for the review tests, 1 in 12 for the AC tests, 0 in 20 serial); `Session::new` now builds that cache once before its runtime starts (0 crashes in 40 more runs).
- **Tickets:** (1) the libsoxr first-use race belongs in `mt-dsp`'s `Soxr` (also the `golden_echo` STATUS_ACCESS_VIOLATION flake): the warm-up in `Session::new` covers only users that start after it. (2) F5/R2-3 `start` during or after `shutdown` is lost without an event (Python is silent too). (3) F2/R2-5 `with_fallback` opens the fallback while the dropped capture may still finish a read, and `Captures::wait` gives up after 2 s without saying so. (4) R2-1's other case: `shutdown` called from a `played` handler on the player's thread still deadlocks (the run's cleanup joins that thread). (5) R2-6 the voice recording file is created before the "voice into the captured cable" check, so a refused run leaves a short WAV at `voice_record_path`. (6) The TTS worker behind a dropped `speak` is detached (its events are dropped after `stopped`, but it may still run briefly). (7) Error texts do not carry Python's exception class names (Decisions). (8) Usage is not counted (`NoMeter`) until C09. (9) Feeding the echo guard from the Listen run is C36. (10) C35b: ducking (`OriginalVolume`, `duck_only`), routing (`AppRouter`), restore files and `recover`, `speaking`; its "Dừng và hỏi" on the order "write backup, then change" applies there.
- **Drift and manual checks:** Deviations: AC-002 runs on the mic capture instead of a test source and the "not running" checks wait for the task to end (the test was wrong against Python); `cargo fmt` and a `Log` type alias for clippy; the fake STT sends the echo 150 ms after the TTS answer (the test raced); review cases in a second test file; the libsoxr warm-up in `Session::new`. Red re-run at Base for every AC. AC-010 (manual, real devices through C39): chưa làm.
- **Lessons filed:** None.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only fake servers on 127.0.0.1

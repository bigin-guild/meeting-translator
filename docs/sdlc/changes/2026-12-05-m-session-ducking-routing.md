# C35b · Session: turning the meeting app down and moving it into the cable, in `mt-engine`

## Why

**Request (verbatim):** Port phần còn lại của chiều Nghe của lớp `Session` trong mt/session.py sang crates/mt-engine, trên phần đã có ở C35a (PR #37): giảm tiếng gốc của app họp khi giọng dịch đọc và trả lại khi dừng, tạm dừng, thoát, đổi nguồn (`OriginalVolume`, `duck_only`, phép chia của `capture_gain`); chuyển âm của app sang cáp và trả lại (`AppRouter`); file khôi phục và `recover`; `speaking`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C35 và mục "Quy tắc chung"; .claude/rules/session.md; constitution mục IV; mã F-01, F-02, F-03, F-04, F-05, F-26.
Phạm vi: mọi thứ thuộc nền tảng đi qua trait của C23 và test bằng bản giả; bản Windows thật của AppVolume (C27) và AppRouter (C28) không làm ở đây.
Bằng chứng: các ca phiên của chiều Nghe trong bảng C01 còn lại chuyển thành test Rust với nền tảng giả; sau mọi đường dừng (kể cả lỗi) không còn mục nào trong file khôi phục.
Dừng và hỏi: mọi chỗ bản Rust phải đổi thứ tự "ghi backup rồi mới đổi".
Ngoài phạm vi: chiều Nói (C36), đọc lại câu (C37).

The second half of C35 (the first, C35a, merged as PR #37). Python keeps this part in `app.py`, not in `Session`: `_update_original` and `_original_match` (the meeting app turned down, always or only while the voice reads, and back), `plan()`'s `capture_gain` (the capture made up for that turning-down), `_routing_wanted` and `_update_routing`'s Listen job with `_route_done` (apps moved into the cable and back), the `recover` calls at launch and the `restore` calls in `quit`; and `Session.speaking` in `mt/session.py`. Reference: tag `python-baseline-2026-12-03` (unchanged on `main`). Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (C35, rules 1–16, Q1–Q8), constitution IV.

Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`). The C01 table (`docs/parity/python-tests.md`) gives C35 `test_session` (ported in C35a) and the pause/stop logic of `test_gui_smoke`; the Python checks of this half are `test_gui_smoke`'s `capture_gain` line (`0.2 / max(0.1, a.orig.level)`) and the logic of `_update_original` / `_update_routing` the tests drive through the app. `test_original_volume_logic`, `test_app_router`, `test_mic_router` belong to C27/C28 (the platform side) and `test_mic_routing_kept_while_paused` to C28/C36 (the Speak side). Every test here runs on `FakeVolume`, `FakeRouter`, `NotSupported` and the fake Soniox servers on 127.0.0.1; nothing touches a real device, another app's volume or its routing (rule 15).

**"Dừng và hỏi" (write the backup, then change) does not fire.** The C23 traits put the restore file inside the platform: `AppVolume` and `AppRouter` back each change up before they make it (their doc comments; C27 and C28 implement it for Windows, Q6 keeps Python's file format and place). The session side ported here only calls `apply`, `restore`, `route`, `recover` in Python's order and writes no file, so no order changes.

**The user's words:** None asked (unattended run; the handoff, "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Two controllers in `mt_engine::session`: `Original` (`session/original.rs`) and `Routing` (`session/routing.rs`), plus `listen_gain` and `Session::speaking`; the app (the Tauri app, `mt-cli` in C39) calls `update` from its poll as `app.py poll()` does | Putting them inside `Session`'s run | Python keeps them app-wide, outside a direction's run: they also act while stopped and paused (putting back) and across restarts; the run must not own the restore |
| The app's side is passed in at every call as `Listening { active, paused, enabled, source, state }` (Python reads `self.active`, `self.paused`, `cfg.listen`, `self.state["listen"]`), and the time as `now` | Reading settings in the engine | Rule 7: the clock comes in as a parameter; settings are C06 (parked) |
| "Never yet" (`_orig_applied_at`, `_speak_seen`, `_orig_pids`' time, `_route_at` all `0.0` against `time.monotonic()`) is `None` | `0.0` | Python's 0.0 means "long ago" because the monotonic clock is large; a passed-in clock may start near 0 |
| `Routing::update` runs the route or restore in the call and returns its note | A worker thread as Python's `app-route` | The caller decides the thread (the Tauri app calls it off the UI thread); Python's thread only keeps Tk responsive. Its "skip while one still runs" holds because a call cannot overlap itself (`&mut self`) |
| `Original::new` and `Routing::new` call `recover` and ignore its error, as `App.__init__` (`except OSError: pass`) | A separate `recover` call | Python always recovers at launch; there is no launch without it |
| Notes come back as `Option<Result<String, String>>` (Ok: a note, Err: an error note, Python's `note(…, error=True)`), with Python's texts | A new note type | Smallest shape that keeps `error=True` |
| An `app_pids` failure is reported like an `apply` failure ("Không chỉnh được âm lượng giọng gốc: …") | Propagating it | Python calls `_original_match()` (and so `volume.app_pids`) inside the same `try` as `apply` |
| No crate added | | Q5: `mt-engine` already has what this needs |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Translating with "Giọng gốc" below 100 % and "chỉ khi đọc" off: every other app's mixer volume (never ours) goes to that fraction of its own; on stop (`active` false) it goes back and nothing is left in the restore file (`pending` false).
- **AC-002** "Chỉ khi đọc" on: the meeting is turned down only while the voice reads and for 0.6 s after it stops, then back.
- **AC-003** Every way out puts the meeting back and leaves the restore file empty: stop, pause, quit (`restore`), the source changed to the cable (Windows put back, the relay's level `cable_level` takes the fraction instead), and a Listen run that ended in an error, then stopped. A restore file left by a crashed run is undone when `Original` is made.
- **AC-004** Source `app:<exe>`: only that app's sessions are turned down; its process list is looked up again after 3 s.
- **AC-005** While turned down, the volumes are applied again every 2 s (a session that appears meanwhile is turned down at the next one, not before), and once back up, a program still pending is put back again every 2 s.
- **AC-006** A mixer that refuses: the update returns the error note "Không chỉnh được âm lượng giọng gốc: <reason>".
- **AC-007** `listen_gain`: the capture's gain is the input volume divided by `max(0.1, level)` of the mixer (read live), and the input volume unchanged for the cable.
- **AC-008** "Qua cáp ảo" with automatic routing: while the Listen direction is starting or on, the playing apps and the running meeting apps go into the cable's playback end, with the note naming them; on stop, pause, an error state, source change or quit they are put back and the restore file is empty; at most one route or restore per 2 s unless forced; a restore file left by a crash is undone when `Routing` is made.
- **AC-009** A route that fails returns the error note naming the cable and is not tried again for that cable until `retry`; a platform without the router (`NotSupported`) routes nothing.
- **AC-010** `Session::speaking(Listen)` is true while the translated voice plays and false after the run stopped; with `voice_out` "none" it stays false.
- **AC-011** (manual) With C27/C28 on Windows and the app wired (C39 or later): a meeting app turned down while the voice reads and back on stop, pause, quit and source change; moved into the cable and back; recovered after the process is killed midway. Not doable here (no Windows `AppVolume`/`AppRouter` yet): "chưa làm".

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_apps.rs › duck_while_translating | `cargo test -p mt-engine --test session_apps duck_while_translating` |
| AC-002 | crates/mt-engine/tests/session_apps.rs › duck_only_while_the_voice_reads | `cargo test -p mt-engine --test session_apps duck_only_while_the_voice_reads` |
| AC-003 | crates/mt-engine/tests/session_apps.rs › every_way_out_puts_the_meeting_back | `cargo test -p mt-engine --test session_apps every_way_out_puts_the_meeting_back` |
| AC-004 | crates/mt-engine/tests/session_apps.rs › app_source_turns_down_that_app | `cargo test -p mt-engine --test session_apps app_source_turns_down_that_app` |
| AC-005 | crates/mt-engine/tests/session_apps.rs › applied_again_every_two_seconds | `cargo test -p mt-engine --test session_apps applied_again_every_two_seconds` |
| AC-006 | crates/mt-engine/tests/session_apps.rs › mixer_failure_is_said | `cargo test -p mt-engine --test session_apps mixer_failure_is_said` |
| AC-007 | crates/mt-engine/tests/session_apps.rs › capture_gain_undoes_the_turning_down | `cargo test -p mt-engine --test session_apps capture_gain_undoes_the_turning_down` |
| AC-008 | crates/mt-engine/tests/session_apps.rs › apps_into_the_cable_and_back | `cargo test -p mt-engine --test session_apps apps_into_the_cable_and_back` |
| AC-009 | crates/mt-engine/tests/session_apps.rs › route_failure_and_no_router | `cargo test -p mt-engine --test session_apps route_failure_and_no_router` |
| AC-010 | crates/mt-engine/tests/session_speaking.rs › speaking_while_the_voice_plays | `cargo test -p mt-engine --test session_speaking speaking_while_the_voice_plays` |
| AC-011 | manual | needs Windows `AppVolume` (C27) and `AppRouter` (C28) wired through C39; chưa làm |

## Must never break

- No test changes a real app's volume, its device or the system's routing: only `FakeVolume`, `FakeRouter`, `NotSupported` and `FakeAudio` (rule 15).
- Our own process is never turned down or moved.
- After every stop path (stop, pause, quit, source change, an error state) nothing is left lowered or moved: `pending()` is false (constitution IV).
- C35a's run, events and tests are unchanged; `mt/**`, `app.py`, `main.py` and golden files untouched.

## Failure modes

- A crash mid-change → the platform's restore file (C27/C28) is replayed by `new` (AC-003, AC-008).
- The mixer or the router failing → a note, the next update tries again (volume) or not for that cable (routing) (AC-006, AC-009).
- The capture's gain read on the capture thread while the poll applies a level → both go through the shared `Arc<Mutex<dyn AppVolume>>`; the gain reads `level()` only.

## Out of scope

- The Windows `AppVolume` (C27) and `AppRouter` (C28) and their restore files.
- The Speak side: the meeting apps' mic on the cable (`mic_router`, `_mic_routing_wanted`), C36.
- C37: replay, `set_catch_up`, `set_voice_gain`.

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`Original`, `Listening`, `listen_gain`, `Routing`, `Session::speaking` exported from `mt_engine::session`); chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; the tests reach only 127.0.0.1 and the platform fakes). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-05-m-session-ducking-routing/code-reviewer-r1.md` → FAIL — F1, F3 (both fixed); `code-reviewer-r2.md` → PASS (closing check: no high; R2-3, a medium race in a test, fixed without another round).
- **Findings and ratings:** F1 (medium, bug) `listen_gain` locked the shared mixer for every captured chunk on the session's runtime while `Original::update` held that lock through `apply`/`restore`/`app_pids` (COM work in C27): the whole runtime would stall at each reapply. F2 (medium, not a bug here: Python's `_orig_pids` has it, Q8) the app pid cache is keyed on time only. F3 (low, bug) `Session::start` dropped the old run's voice from `speaking` at once, while Python keeps it in `players` until the old run ends. F4 (medium, not a bug here: Python, Q8) after a Listen run ends in `error` while the app stays active, the meeting stays turned down until stop. F5 (low, Python, Q8) a failing restore of the routing is retried silently. R2-1 = F2. R2-2 (low) no `Drop` that restores. R2-3 (medium, bug in a test) `speaking_through_a_restart` raced the old run's cleanup. R2-4 (low) `original_volume` is not clamped here (Python clamps in the settings setter). R2-5 = F5. R2-6 (low) this file's Decisions row lists `Listening` as `{ active, paused, enabled, source, state }`; the struct also carries `original_volume`, `duck_only` and `cable_auto`, and AC-010's test file also holds `speaking_through_a_restart` (F3's test), which its row does not name.
- **Fixed:** each with a test seen failing first. F1: `Original` keeps a copy of the mixer's level, updated under the mixer's lock after each change, and `listen_gain(level, input, capture)` takes `Original::level()` (`capture_gain_undoes_the_turning_down` holds the mixer's lock and checks the gain still answers; it waited on the lock before). F3: each direction's voice slot belongs to `Session` and is cleared only by the run that set it, when it ends or is dropped (`speaking_through_a_restart`). R2-3: that test's fake capture reads every 300 ms, so the old run stays open past the new start.
- **Tickets:** (1) F2/R2-1: key the app pid cache on the exe too (Python's flaw, Q8). (2) F4: turn the meeting back up when the Listen run is in `error` while still active (Python keeps it down, Q8; product call). (3) F5/R2-5: say when putting the apps back from the cable fails (Python silent, Q8). (4) R2-2: a `Drop` on `Original`/`Routing` that restores, or a documented obligation for the app (C39/Tauri). (5) R2-4: the app (C39/Tauri) clamps "Giọng gốc" to 0.1 as `set_original_volume`. (6) `Routing::update` runs the route on the caller's thread (Python: a worker thread); the app calls it off its UI thread. (7) The Speak side's mic routing (`mic_router`) is C36.
- **Drift and manual checks:** Deviations: `app_source_turns_down_that_app` expected a new session of a lowered program at 1.0, the fake (as Python's `OriginalVolume`) gives it the program's own volume (test was wrong); `cargo fmt` and a type alias for clippy in the tests; F1 adds the export `Original::level` and changes `listen_gain`'s first parameter; F3's and R2-3's test changes. Red re-run at Base for every AC after each test change. "Dừng và hỏi" did not fire: the backup is written by the platform before each change (C23 trait contract, C27/C28), and this side keeps Python's call order. AC-011 (manual, needs C27/C28 on Windows wired through C39): chưa làm.
- **Lessons filed:** None.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only fake servers on 127.0.0.1

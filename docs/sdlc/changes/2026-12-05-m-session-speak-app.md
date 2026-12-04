# C36c · Session: the Speak direction's app side (meeting apps' mic, your own voice into the cable, language keys, switching directions), in `mt-engine`

## Why

**Request (verbatim):** Port phần còn lại của chiều Nói của lớp `Session` sang crates/mt-engine, trên C36a/C36b: chuyển mic của app họp sang cáp và trả lại (`mic_router`); khi chiều Nói không chạy thì mic thật đi thẳng vào cáp (F-13); đổi ngôn ngữ đích bằng phím; hai chiều bật tắt độc lập khi đang chạy. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C36 và mục "Quy tắc chung"; .claude/rules/session.md; mã F-01, F-13, F-14, F-15, F-16.
Phạm vi: nền tảng đi qua trait của C23 và test bằng bản giả; bản Windows thật của AppRouter (C28) không làm ở đây.
Bằng chứng: `test_mic_routing_kept_while_paused` và các ca phiên còn lại của chiều Nói trong bảng C01 chuyển thành test Rust.
Ngoài phạm vi: đọc lại câu và đổi thiết lập khi đang chạy (C37).

The third and last part of C36 (`meeting-translator-spec@5e57783:handoff/loi-rust.md`, C36; split recorded in `docs/sdlc/changes/2026-12-05-m-session-speak-modes.md`). Python keeps all four pieces in `app.py`, not in `Session` (tag `python-baseline-2026-12-03`): `mic_router` with `_mic_routing_wanted`, `_update_routing`'s Speak job and `_route_done` (lines 600–606, 2196–2265, 3431); `_idle_voice_target`, `_update_idle_voice`, `_close_idle_voice` (2826–2867, F-13); `pick_speak_lang` and `set_dir`'s language branch (2061–2072, 2395–2418, F-15); and `set_dir`'s `enabled` branch, which starts or stops one direction while the other runs (2048–2055, F-01). As C35b did for the Listen side, they become controllers the app calls from its poll, beside `Routing` and `Original`.

The C01 table (`docs/parity/python-tests.md`) gives C36 three cases: `test_echo_not_spoken` and `test_transcript_speakers_and_echo` (ported in C36b) and `test_mic_routing_kept_while_paused`, ported here. The own-voice part of `test_gui_smoke` (lines 5075–5091) is ported with F-13. `test_mic_router` stays with C28 (the platform side). Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): `FakeRouter`, `FakeVirtualMic`, `NotSupported`, `FakeAudio` and fake Soniox servers on 127.0.0.1; nothing touches a real device, another app's mic or the system's routing (rule 15).

**"Dừng và hỏi" (write the backup, then change) does not fire.** As in C35b, the C23 `AppRouter` backs each change up before it makes it (C28 implements it for Windows, Q6 keeps Python's file); this side only calls `recover`, `route`, `restore` in Python's order and writes no file.

**The user's words:** None asked (unattended run; the handoff, "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `MicRouting` and `IdleVoice` in `session/mic.rs`, `pick_speak_lang` with `LANG_NAMES` in `session/lang_key.rs`; the app's side is passed in as `Speaking { active, paused, enabled, voice_out, device, state, mode, dst, mic_auto }` (Python reads `self.active`, `self.paused`, `cfg.speak`, `self.state["speak"]`, `cfg.mic_auto`) | Inside `Session`'s run; reading settings in the engine | Same shape as C35b's `Routing`/`Original`: Python keeps them app-wide (they act while stopped and paused); settings are C06 (parked) |
| `MicRouting` takes its own `Box<dyn AppRouter>` (the platform builds it for the recording side, limited to the meeting apps, as Python's `flow=E_CAPTURE, only=MEETING_APPS`) and `Arc<dyn VirtualMic>` for `cable_mic` | A flag on `Routing` | Python has two routers with two restore files; the router's flow and `only` are platform construction (C28) |
| `MicRouting` has its own 2 s throttle | Sharing `Routing`'s | Python shares one `_route_at` because one worker thread runs both jobs; with the caller choosing the thread, both are called at the same poll and each moves at most every 2 s, as Python's |
| The move, the restore and the passthrough's opening run in the call (`update`) | Python's worker threads (`app-route`, `idle-voice`) | As C35b decided for `Routing`: the caller (Tauri, `mt-cli` in C39) decides the thread; Python's threads only keep Tk responsive |
| `IdleVoice` opens through the session's `Platform` (`Passthrough` with gain 1.0, never closed by itself, the app's `OwnVoice` read live, the session's clock); a cable that does not open is said once and not tried again until the target changes, as Python's `_idle_target` | | `_update_idle_voice` and `open_()` |
| `pick_speak_lang` returns the note and a `LangSwitch` (`Same`, `Live`: the app sets `Live::langs`, `Restart`: the app's `restart_later` with languages only); it does not touch `Live` itself | Changing `Live` inside | Python changes `cfg.speak.dst` and the UI too; the engine only decides, as `Routing` returns notes |
| `LANG_NAMES` copied from `app.py` (rule 5) | Waiting for C06 | The note's text needs it now; nothing in Rust has the table yet |
| No crate added | | Q5: `mt-engine` already depends on `mt-platform` and `mt-dsp` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (F-12, `test_mic_routing_kept_while_paused`) Speak into a cable with automatic mic routing: while translating, the running meeting apps (only those) are moved to the cable's recording end, with the note naming them; paused, they stay there and nothing is put back; on a full stop they are back on their own mic and the restore file is empty.
- **AC-002** (F-12) Nothing is moved when the voice plays to real speakers or "none", automatic routing is off, Speak is off, or the platform has no router; at most one move every 2 s unless forced; quit (`restore`) puts every meeting app back; a restore file left by a crash is undone when `MicRouting` is made.
- **AC-003** (F-12) A move that fails (no recording end for that cable, or the router refusing) returns Python's error note naming the cable's recording side ("Input" → "Output") and is not tried again for that cable until `retry`; another cable is tried at once.
- **AC-004** (F-13, own-voice part of `test_gui_smoke`) While the Speak direction is not running (not started, failed, or switched off while translating) and its voice goes to a virtual cable, your own mic goes straight into that cable; never to real speakers; closed while the Speak direction starts or runs, and by `close`; opened again when wanted; a chosen mic is used.
- **AC-005** (F-13) A cable that cannot be opened says "Không chuyển được giọng thật vào <cable>: <reason>" once and opens nothing; another cable opens.
- **AC-006** (F-15) A language key: an unused slot is the error "Chưa chọn ngôn ngữ cho phím <key> (tab Họp, thẻ Nói, mục “Phím đổi ngôn ngữ”)."; the current target says "Lời bạn đang được dịch sang <name>." and changes nothing; another language says "Lời bạn được dịch sang <name>." and moves a running, non-real-voice direction live, else restarts it; real voice adds " Đang dùng giọng thật: Ctrl+Alt+V để bật giọng dịch.", Speak not translating adds " Chiều Nói đang tắt."; an unknown code is shown as it is.
- **AC-007** (F-15) A language key while a continuous Speak run reads: the run says `target` with the new pair, its next connection asks Soniox for the new language and its sentence is read; the sentence before the key was read in the old one; the run is not restarted (one `started`, no `stopped` before the stop).
- **AC-008** (F-01, F-13) With both directions running, Speak switched off: Listen goes on reading and is not restarted, your own voice goes into the cable; Speak switched on again: the passthrough closes and Speak runs from its first sentence; Listen switched off: Speak goes on.
- **AC-009** (manual) With C28's Windows `AppRouter`, VB-Cable and a meeting app wired through C39: the app's mic moved to the cable and kept while paused, back on stop and after a crash; your own voice heard in the meeting while Speak is off; a language key heard switching. Not doable here (no Windows `AppRouter`, nothing runs `Session` on real devices yet): "chưa làm".

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_mic.rs › mic_routing_kept_while_paused | `cargo test -p mt-engine --test session_mic mic_routing_kept_while_paused` |
| AC-002 | crates/mt-engine/tests/session_mic.rs › mic_routing_only_into_a_cable | `cargo test -p mt-engine --test session_mic mic_routing_only_into_a_cable` |
| AC-003 | crates/mt-engine/tests/session_mic.rs › mic_route_failure_is_said_once | `cargo test -p mt-engine --test session_mic mic_route_failure_is_said_once` |
| AC-004 | crates/mt-engine/tests/session_mic.rs › own_voice_into_the_cable_while_speak_is_not_running | `cargo test -p mt-engine --test session_mic own_voice_into_the_cable_while_speak_is_not_running` |
| AC-005 | crates/mt-engine/tests/session_mic.rs › own_voice_cable_that_does_not_open | `cargo test -p mt-engine --test session_mic own_voice_cable_that_does_not_open` |
| AC-006 | crates/mt-engine/tests/session_mic.rs › language_key | `cargo test -p mt-engine --test session_mic language_key` |
| AC-007 | crates/mt-engine/tests/session_switch.rs › language_key_while_speaking | `cargo test -p mt-engine --test session_switch language_key_while_speaking` |
| AC-008 | crates/mt-engine/tests/session_switch.rs › directions_switched_on_and_off_on_their_own | `cargo test -p mt-engine --test session_switch directions_switched_on_and_off_on_their_own` |
| AC-009 | manual | needs Windows `AppRouter` (C28), VB-Cable and a meeting app wired through C39; chưa làm |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only fake servers on 127.0.0.1

## Must never break

- No test moves a real app's mic, opens a real device or changes the system's routing: `FakeRouter`, `FakeVirtualMic`, `NotSupported`, `FakeAudio` only (rule 15).
- Our own process and apps that are not meeting apps are never moved (the router's `only`).
- After a full stop and after quit nothing is left on the cable: `pending()` is false (constitution IV).
- A pause never puts the meeting apps' mic back.
- C35a–C36b's runs, events and tests unchanged; `mt/**`, `app.py`, `main.py` and golden files untouched.

## Failure modes

- A crash while the apps are on the cable → the router's restore file is replayed by `MicRouting::new` (AC-002).
- The router or the cable lookup failing → a note once per cable (AC-003); the passthrough's device refusing → a note once per target (AC-005).
- Your own voice and the Speak run both writing the cable → `IdleVoice` is closed while Speak starts or runs (AC-004, AC-008).

## Out of scope

- C28: the Windows `AppRouter` for the recording side (`flow`, `only`, its restore file).
- C37: `replay`, `set_catch_up`, `set_voice_gain`, the other settings changed while running.
- The Listen side's idle relay (`_idle_listen_target`, the meeting played on while Listen is not running): not in this request; left for C39 with the app wiring.
- The settings themselves (`quick_langs`, the language hotkeys, `mic_auto`): C06.

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`MicRouting`, `IdleVoice`, `Speaking`, `pick_speak_lang`, `LangPick`, `LangSwitch`, `LANG_NAMES`); chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; tests reach only 127.0.0.1 and the platform fakes). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-05-m-session-speak-app/code-reviewer-r1.md` → PASS (no high, no bug; the port was compared with `app.py` at `python-baseline-2026-12-03` for the cable the mic goes to, the notes, when your own voice is passed through, `set_dir`'s Live/Restart choice and `LANG_NAMES`).
- **Findings and ratings:** F1 (medium, not a bug) `IdleVoice::update` opens devices and `MicRouting::update` routes in the caller's call, where Python used worker threads; the Decisions row settles it (the caller picks the thread, as C35b's `Routing`). F2 (low, Python's own behaviour, Q8) a passthrough that failed to open is not tried again until the target changes. F3 (low, Python's own, Q8) a failed mic route is not tried again for that cable until `retry`. F4 (low) `IdleVoice::update` returns nothing when it opened or closed; the caller reads `names()`. F5 (low, Python's own, Q8) the language-key note says "Chiều Nói đang tắt." while paused.
- **Fixed:** None needed.
- **Tickets:** (1) F1: say in the doc comments of `MicRouting::update`/`IdleVoice::update` that they block, and call them off the UI thread in C39/Tauri. (2) F2/F3: retry a failed own-voice open and a failed mic route without the user choosing again (Python's behaviour, Q8: product lead decides). (3) F4: an outcome from `IdleVoice::update` for the UI's redraw (C39/Tauri). (4) F5: the language-key note while paused (Python's text, Q8). (5) The Listen side's idle relay (`_idle_listen_target`, `_update_idle_listen`: the meeting played on from the cable while Listen is not running) has no Rust port yet; C39 with the app wiring, or a change of its own. (6) `Session::running` stays true for a moment after `stopped` (the task ends just after it): the app's next poll sees it; noted, not a change.
- **Drift and manual checks:** Deviations: `session_switch.rs` waits for `Session::running(Speak)` to turn false after `stopped` instead of asserting at once (red again at Base for AC-007/AC-008). Verify: run 1 failed only at `test_passthrough` (Python, known flake; cargo did not run), run 2 passed in full. AC-009 (manual, Windows `AppRouter` through C28/C39, VB-Cable and a meeting app): chưa làm.
- **Lessons filed:** None.

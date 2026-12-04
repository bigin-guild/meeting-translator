# C36a · Session: the Speak direction's three modes, in `mt-engine`

## Why

**Request (verbatim):** Port chiều Nói của lớp `Session` sang crates/mt-engine. Track đề xuất: M; nếu footprint vượt M thì tách tiếp trước khi build.
Spec: meeting-translator-spec handoff/loi-rust.md, change C36 và mục "Quy tắc chung"; .claude/rules/session.md; knowledge/decisions/2026-12-echo-guard.md; mã F-01, F-10, F-11, F-12, F-13, F-14, F-15, F-16.
Phạm vi: nền tảng đi qua trait của C23 như ở C35. Ba chế độ (giọng thật; dịch khi giữ phím; luôn dịch); chuyển mic của app họp sang cáp và trả lại; khi chiều Nói không chạy thì mic thật đi thẳng vào cáp; đổi ngôn ngữ đích bằng phím; không đọc vào cuộc họp câu mà mic thu lại từ loa (echo guard nối với chiều Nghe); hai chiều bật tắt độc lập khi đang chạy.
Bằng chứng: `test_echo_not_spoken`, `test_transcript_speakers_and_echo`, `test_mic_routing_kept_while_paused` và các ca phiên của chiều Nói trong bảng C01 chuyển thành test Rust; kiểm tay có ghi lại với VB-Cable và một app họp ở cả ba chế độ.
Ngoài phạm vi: đọc lại câu và đổi thiết lập khi đang chạy (C37).

**Split before the build (as the request asks).** The request holds three intents that each ship on their own, in three layers:

- **C36a (this change):** the Speak direction's run inside `Session` (`mt/session.py` `_run`, lines 668–872 at tag `python-baseline-2026-12-03`): "giọng thật" (the mic straight to the voice device through a `Passthrough`, with the level meter and no Soniox), "dịch khi giữ phím" (`on_demand`: one Soniox connection per press, `connect`, `target` when the language was switched since the last press, `started` again after a failed press, the recording of what was sent, and your own voice passed through while the key is up, gated by `own_voice_gate`), and "luôn dịch" (the continuous run C35a already has). It removes C35a's refusal of those plans.
- **C36b:** the echo guard: the echo check inside `speak()` (`soniox.py` `echo=`, the `echo` event, `utt`/`unit_echo`, `same_of`), the timed token reports (`on_tokens`, `Output::Tokens`) feeding the session's `EchoGuard` from the Listen run (`heard`, `heard_speech`, `activity`, `boundary`) and the Speak run's `span` event; `test_echo_not_spoken`, `test_transcript_speakers_and_echo`.
- **C36c:** the app-level side of `app.py`: the meeting apps' mic moved to the cable and back (`mic_router`, `_mic_routing_wanted`, `test_mic_routing_kept_while_paused`), the mic straight into the cable while the Speak direction is not running (`app.py` 2845, F-13), the target-language key (`set_target` on `Live::langs`), and the two directions switched on and off independently while running.

This change is C36a. Its footprint is 3 source files and 2 test files. Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (C36, rules 1–16, Q1–Q8), F-10, F-11 (`meeting-translator-spec@5e57783:product/feature-inventory.md`). Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): the Speak modes run against fake Soniox servers on 127.0.0.1 and the C23 fakes; nothing touches a real device, the system's routing or another app's volume (rule 15).

**The user's words:** None asked (unattended run; the handoff, "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The modes go into `session/run.rs`'s `body` as Python's `_run` branches; `Platform` gets the passthrough's opener next to the relay's, built in `Platform::new` from the same audio object | A new type per mode | Same shape as `_run` and as the relay (C35a) |
| "Giọng thật" with `voice_out` "none" fails with Python's text; otherwise a `Passthrough` from the plan's mic to `voice_out`, never closed (`closed` false), `own` the plan's (Python's default `OwnVoice` when none), on the session's clock; the 16 kHz capture is only metered | | `_run` lines 672–685 |
| Hold-to-translate builds each press's `speak` from the plan again (options, voice, terms, repair, live); `Repair` becomes `Clone` (its clock shared behind a lock) so every press may repair, as Python passes `plan.repair` to every press | Repair on the first press only | Python calls `soniox.speak(..., repair=plan.repair)` per press |
| A failed press says `error` with the error's text (no Python class name, as C35a) and the run goes on; the next press that works says `started` again | | `one()`'s `except` and `failed` |
| The passthrough beside push-to-talk is closed by `own_voice_gate(ptt, player active, translating)`; `translating` counts presses being translated; a passthrough that does not open is a warning "Không chuyển được giọng gốc vào <voice_out>: <error>" and the run goes on | | `_run` lines 705–710, 850–862 |
| The run's cleanup closes the passthrough first, after the captures, as Python's `finally` | | Python's order |
| The kept-open TTS connection for lines read between presses (`replay_tts`, `_replay_emit`) is not built here | Building it now | It only serves `replay`, which is C37 |
| No crate added | | Q5: `mt-engine` already has what this needs |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (F-10, giọng thật) A real-voice plan sends the mic straight to the voice device (the mic's sound reaches it), says `started` "giọng thật" and `level` events, opens no Soniox connection and no player; after `stop` it says `stopped` and nothing more is written to the device.
- **AC-002** (F-10) A real-voice plan with `voice_out` "none" ends with `error` "Giọng thật cần chọn nơi phát (CABLE Input) ở tab Thiết bị, mục “Phát giọng dịch vào”." and `stopped`, nothing opened.
- **AC-003** (F-10, F-11) Hold-to-translate opens no Soniox connection while the key is up; each press opens one, said by `connect`, and its sentence is read on the voice device (`speaking`, `played`); `started` "vi→en" is said once.
- **AC-004** (F-15 within a run) A language switched between presses (`Live::langs`) is said by `target` with the new pair after that press's `connect` and before its sentence, and that press's connection asks Soniox for the new target language; a later press in the same languages says no `target` again.
- **AC-005** A press whose connection fails says `error` and the run keeps going; the next press that works says `started` "vi→en" again.
- **AC-006** (F-11) Hold-to-translate with passthrough: your own voice reaches the voice device while the key is up and is silent there while the key is held; a passthrough that cannot open is the warning "Không chuyển được giọng gốc vào <voice_out>: <error>" and the run still translates.
- **AC-007** Hold-to-translate with `record_path`: the WAV holds the whole run, the pressed audio as captured and silence for what was not sent.
- **AC-008** (manual) With `mt-cli` or the Tauri app wired to `Wasapi` (C39 or later), VB-Cable and a meeting app: each of the three modes heard in the meeting. Not doable here (nothing runs `Session` on real devices yet): "chưa làm".

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_speak.rs › real_voice_goes_straight_to_the_device | `cargo test -p mt-engine --test session_speak real_voice_goes_straight_to_the_device` |
| AC-002 | crates/mt-engine/tests/session_speak.rs › real_voice_needs_a_device | `cargo test -p mt-engine --test session_speak real_voice_needs_a_device` |
| AC-003 | crates/mt-engine/tests/session_speak.rs › hold_to_translate_connects_per_press | `cargo test -p mt-engine --test session_speak hold_to_translate_connects_per_press` |
| AC-004 | crates/mt-engine/tests/session_speak.rs › language_switched_between_presses | `cargo test -p mt-engine --test session_speak language_switched_between_presses` |
| AC-005 | crates/mt-engine/tests/session_speak.rs › failed_press_then_working_again | `cargo test -p mt-engine --test session_speak failed_press_then_working_again` |
| AC-006 | crates/mt-engine/tests/session_speak.rs › own_voice_off_while_the_key_is_held | `cargo test -p mt-engine --test session_speak own_voice_off_while_the_key_is_held` |
| AC-007 | crates/mt-engine/tests/session_speak.rs › press_recording_holds_the_whole_run | `cargo test -p mt-engine --test session_speak press_recording_holds_the_whole_run` |
| AC-008 | manual | needs real devices and VB-Cable wired through C39; chưa làm |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only fake servers on 127.0.0.1

## Must never break

- No test opens a real device or changes routing or volumes: `FakeAudio`, `FakeVolume` and servers on 127.0.0.1 only (rule 15, recurring defect "a hardware test that sends real sound somewhere").
- Hold-to-translate sends nothing to Soniox while the key is up, apart from the 0.3 s before a press and the tail after it (constitution III).
- Every run ends with `stopped` and closes what it opened (passthrough, player, recording), whatever stopped it.
- The Listen run and C33–C35b behaviour are unchanged; `mt/**`, `app.py`, `main.py` and golden files untouched.

## Failure modes

- A press's connection failing → AC-005.
- The passthrough's devices refusing → AC-006 (a warning, the translation still runs); the real-voice passthrough refusing ends the run with its error (as Python's).
- Stop while a press is being translated → the press's `speak` is dropped with the run, cleanup as C35a (must-never-break).

## Out of scope

- C36b: the echo guard (echo check in `speak()`, `on_tokens`/`span`, feeding from the Listen run).
- C36c: mic routing of the meeting apps, the mic straight into the cable while Speak is stopped, the target-language key, switching directions independently.
- C37: `replay`, the warm TTS connection between presses (`replay_tts`), `set_catch_up`, `set_voice_gain`.

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`Repair` becomes `Clone`) and about 250 lines of code were added; chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; tests reach only 127.0.0.1 and the platform fakes). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-05-m-session-speak-modes/code-reviewer-r1.md` → FAIL — F1, F2; `code-reviewer-r2.md` → PASS (closing check: no high; R2-2, a low bug, fixed without another round).
- **Findings and ratings:** F1 (medium, rated bug in round 1) `Press::one` reads `Live::langs` for `target`, then `speak()` reads it again; a switch from another thread between the two reads makes a press translate into a language not yet announced (the next press announces it). Decided as Python's own flaw (Q8): `app.py` writes `live.langs` from the Tk thread (line 2090) while the loop thread reads it in `one()` and again in `soniox.speak` (`first = …`, no await in between), so the GIL can switch there too; the round 2 reviewer agreed. F2 (low, bug) `translating.n` was not lowered when a press future was dropped (Python lowers it in `finally`). R2-1 = F1. R2-2 (low, bug) no test showed your own voice coming back after a press. R2-3 (low) the "cable keeps playing while held" check can be met by the player's writes on the same device. R2-4 (low) `Press::failed` was an `Arc` never shared.
- **Fixed:** F2: a `Counted` guard raises `translating.n` for a press and lowers it on drop (every path: return, error, panic, dropped future); checked by reading (a dropped press only happens when the run ends), then covered by R2-2's test. R2-2: `own_voice_off_while_the_key_is_held` also checks your own voice is back on the cable within 5 s after the press was read; seen failing with the decrement removed ("did not come back", 5.6 s), passing with it. R2-4: a plain `AtomicBool`.
- **Tickets:** (1) F1/R2-1: one read of `Live::langs` per press for both the announcement and the connection (Python's window, Q8). (2) R2-3: count only the passthrough's writes in the "while held" check. (3) C36b: echo guard (echo check in `speak()`, `on_tokens`/`span`, feeding the session's `EchoGuard` from Listen; `test_echo_not_spoken`, `test_transcript_speakers_and_echo`). (4) C36c: meeting apps' mic to the cable and back (`mic_router`, `test_mic_routing_kept_while_paused`), the mic straight into the cable while Speak is stopped (F-13), the target-language key, directions switched independently. (5) C37: the warm TTS connection between presses (`replay_tts`). (6) Error texts of a failed press carry no Python class name (as C35a). (7) Usage not counted per press (`NoMeter`) until C09. (8) Flaky test seen: `mt-platform` `tests/process_reader.rs` failed in one full run (crate untouched; passes alone and in the rerun).
- **Drift and manual checks:** Deviations: `Key::press` waits past the 0.3 s tail (back-to-back presses had joined one utterance, as Python's `on_demand` does); C35a's `speak_modes_are_refused` removed (it tested the refusal this change replaces); `Repair` derives `Clone` with its clock behind a lock; F2 fixed by reading first, then R2-2's test. Red re-run at Base for every AC after each test change. AC-008 (manual, VB-Cable and a meeting app in the three modes through C39): chưa làm.
- **Lessons filed:** None.

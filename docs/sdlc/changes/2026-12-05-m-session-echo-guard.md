# C36b · Session: the echo guard between the two directions, in `mt-engine`

## Why

**Request (verbatim):** Nối echo guard vào lớp `Session` trong crates/mt-engine, trên phần đã có ở C35a/C35b/C36a: không đọc vào cuộc họp câu mà mic thu lại từ loa. Gồm phần kiểm tiếng vọng trong `speak()` (sự kiện `echo`, `utt`/`unit_echo`, `same_of`), `on_tokens`/`Output::Tokens` nuôi `EchoGuard` (mt_core::echoguard, C20) từ chiều Nghe, và sự kiện `span` của chiều Nói. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C36 và mục "Quy tắc chung"; .claude/rules/session.md; knowledge/decisions/2026-12-echo-guard.md; mã F-01, F-10, F-11, F-12.
Phạm vi: nền tảng đi qua trait của C23 và test bằng bản giả.
Bằng chứng: `test_echo_not_spoken`, `test_transcript_speakers_and_echo` chuyển thành test Rust.
Ngoài phạm vi: chuyển mic của app họp sang cáp, mic thật vào cáp khi chiều Nói không chạy, phím đổi ngôn ngữ, bật tắt hai chiều khi đang chạy (C36c); đọc lại câu và đổi thiết lập khi đang chạy (C37).

Without a headset the mic hears the meeting from the speakers; without this change the Speak direction translates it and reads it back into the meeting. This is the second part of C36 (`meeting-translator-spec@5e57783:handoff/loi-rust.md`, C36; split recorded in `docs/sdlc/changes/2026-12-05-m-session-speak-modes.md`). Behaviour comes from `mt/soniox.py` `speak()` (lines 882–1150) and `mt/session.py` `_run` (lines 727–787, 852–882) at tag `python-baseline-2026-12-03`, and `knowledge/decisions/2026-12-echo-guard.md`: a mic sentence is dropped only when its words match what the Listen direction heard and it was said while the meeting was speaking. Evidence tier `test` (fake Soniox servers on 127.0.0.1, the C23 platform fakes; nothing opens a real device).

**The user's words:** None asked (unattended run; the handoff, the Python code and its tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `Speak` gets two fields, `echo` (Python's `echo=`: `Fn(original, span) -> bool`) and `on_tokens` (Python's `on_tokens=`); the existing literal `Speak { … }` in five test files get `echo: None, on_tokens: None` | A second `speak_with` entry point | Python adds keyword arguments to the same `speak()`; one entry point stays |
| The STT side keeps the utterance (`utt`: text since the last endpoint, the translation's verdict, the final tokens with times) and judges a translation once per segment (`unit_echo`); the worker judges speech already in the target language when it is released (`same_of`) | | Python's `tap` and `worker` |
| `Session` owns one `EchoGuard` (Python's `self.echo_guard`) and lends it with `Session::echo_guard()`, for the app's transcript and `EchoGate` (`app.py` 590, 1928) | The app building its own | One guard fed by Listen and asked by Speak, as Python |
| The Listen run feeds the guard with times from `on_tokens` once a report came (`timed`), else from `src`/`same` as they arrive, `src_partial`/`dst_partial` as activity, `endpoint` as a boundary; the Speak run asks `is_echo(text, now, false, None, span)` on the session's clock and says `span` for each report's final words | | `_run` lines 760–787 |
| No crate added | | Q5: `mt-engine` already depends on `mt-core` |

## Acceptance criteria

- **AC-001** (F-16, `test_echo_not_spoken`) With an echo check that has heard the meeting, `speak` reads only your own sentence: speech in the target language the meeting said (`speak_same`) and a translation whose original the meeting said are each reported as `echo` with their text and not read; diarization is asked for and every new speaker is announced before their words (speakers 1, 2, 1).
- **AC-002** (F-16) With Soniox token times, `on_tokens` gets each report's final words and spans on the caller's clock, and the echo check gets the original since the last endpoint with when its last words were said; a segment's translation is judged once however many pieces it comes in, and the next segment after an endpoint is judged anew.
- **AC-003** (F-16, F-01) A Listen run feeds the session's echo guard: with token times, what it heard is an echo for a span inside those times and not for a span outside them; without token times, what it heard is an echo when judged now. The Listen run says no `span`.
- **AC-004** (F-16, F-10) With both directions running, the Speak run says `echo` for a sentence the Listen run just heard and does not read it, and reads your own sentence; the Listen run reads its own sentence and says no `echo`.
- **AC-005** (F-16) The Speak run says `span` (earliest start, latest end of the report's final words, on the session's clock) for its words.
- **AC-006** (F-16, F-43, `test_transcript_speakers_and_echo`) A transcript whose echo check is the session's guard (whole phrase), after the Listen run heard the meeting: the mic's repeat of it is not written as yours; entries are Người 1, Người 2, Người 1, Tôi, with one echo dropped and four lines; after the listen languages are set again an unlabelled speaker is "Người khác".

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_echo.rs › echo_not_spoken | `cargo test -p mt-engine --test soniox_echo echo_not_spoken` |
| AC-002 | crates/mt-engine/tests/soniox_echo.rs › echo_judged_on_audio_times | `cargo test -p mt-engine --test soniox_echo echo_judged_on_audio_times` |
| AC-003 | crates/mt-engine/tests/session_echo.rs › listen_feeds_the_echo_guard | `cargo test -p mt-engine --test session_echo listen_feeds_the_echo_guard` |
| AC-004 | crates/mt-engine/tests/session_echo.rs › speak_drops_what_listen_heard | `cargo test -p mt-engine --test session_echo speak_drops_what_listen_heard` |
| AC-005 | crates/mt-engine/tests/session_echo.rs › speak_says_span | `cargo test -p mt-engine --test session_echo speak_says_span` |
| AC-006 | crates/mt-engine/tests/session_echo.rs › transcript_speakers_and_echo | `cargo test -p mt-engine --test session_echo transcript_speakers_and_echo` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crates are not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python import, asset or dependency changes and no new crate
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only fake servers on 127.0.0.1

## Must never break

- With no echo check (`echo: None`), `speak` behaves as before: every golden case of `soniox_speak` and `soniox_relay` still passes unchanged.
- The Listen direction never judges its own words as echo (no echo check on Listen).
- No test opens a real device or changes routing or volumes: `FakeAudio`, `FakeVolume`, servers on 127.0.0.1 (rule 15).
- `mt/**`, `app.py`, `main.py` and golden files untouched.

## Failure modes

- Concurrent use: the guard is fed from the Listen run and asked from the Speak run and the app's transcript at once; `EchoGuard` locks inside (C20), the session only shares it.
- A new STT connection after a language switch: its times are on the same clock (`t0` from the session's clock), so the utterance's tokens stay comparable; the utterance is reset at each endpoint as Python's.

## Out of scope

- C36c: meeting apps' mic to the cable and back, the mic straight into the cable while Speak is stopped, the target-language key, switching directions independently.
- C37: `replay`, `set_catch_up`, `set_voice_gain`.
- The app's `EchoGate` and transcript wiring (C39/Tauri): this change only lends the guard.

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not `- none` (`Speak::echo`, `Speak::on_tokens`, `Echo`, `OnTokens`, `Session::echo_guard`); chosen by the trigger list (low risk, not asked). Security did not fire (risk low; no `areas.sensitive` path; tests reach only 127.0.0.1 and the platform fakes). UI did not fire.
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-05-m-session-echo-guard/code-reviewer-r1.md` → PASS (no correctness bug found; port compared against `python-baseline-2026-12-03` for `utt`/`unit_echo`/`same_of`, the timeout endpoint, the `echo` text, the guard feeding, `span`, the push-to-talk wiring and `echo: None` keeping the old behaviour; no lock-order problem between the guard and the connection gates).
- **Findings and ratings:** R1-1 (low, not a bug) `listen_feeds_the_echo_guard` cannot tell a guard fed both with and without token times from one fed with times only. R1-2 (low, not a bug) `speak_drops_what_listen_heard` drove only the `speak_same` path through `Session`.
- **Fixed:** R1-2: the test's Speak script also sends a translated sentence whose original the Listen run heard and asserts two `echo` events and only your own sentence read; red again at Base, verify passed.
- **Tickets:** (1) R1-1: a test that tells a double-fed guard (timed and untimed) from a timed one, if the guard ever exposes that. (2) C36c: meeting apps' mic to the cable and back (`mic_router`, `test_mic_routing_kept_while_paused`), the mic straight into the cable while Speak is stopped (F-13), the target-language key, directions switched independently. (3) C39/Tauri: the app's `EchoGate` and transcript take `Session::echo_guard()` (`app.py` 590, 1899, 1928).
- **Drift and manual checks:** Deviations: the Speak literals of `apps/cli/src/main.rs` and four older test files get `echo: None, on_tokens: None` (no behaviour change; mt-cli has no Listen direction); the API was added as a stub first so the new tests compiled and failed on their assertions; `transcript_speakers_and_echo` dropped `translate = false` (the fake STT picks its script by target language), red again at Base for AC-003–AC-006; R1-2's test change, red again at Base. No manual AC in this change (AC-008 of C36a, the three modes with VB-Cable and a meeting app through C39, stays "chưa làm").
- **Lessons filed:** None.

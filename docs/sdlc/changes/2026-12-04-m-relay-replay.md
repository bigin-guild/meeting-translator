# C17 · Language switch without a break and lines read again in `mt_engine::soniox::speak`, with tier-3 goldens

## Why

**Request (verbatim):** Port `_Relay`, `_replay` và `replay_once` của mt/soniox.py sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C17 và mục "Quy tắc chung"; knowledge/decisions/2026-12-transcript-replay-via-speak.md; mã F-15, F-41 (phần engine).
Phạm vi: đổi ngôn ngữ đích bằng cách kết nối lại mà câu đang đọc không bị ngắt (`base_ms` cộng vào thời gian token, trạng thái giọng và người nói đặt lại theo kết nối, sự kiện `target`); yêu cầu "đọc câu này" chen sau câu đang đọc, đổi ngôn ngữ TTS tạm thời rồi trả lại; `replay_once` khi chiều Nói không có kết nối.
Bằng chứng: các ca `test_speak_switch_language`, `test_listen_switch_language`, `test_speak_replay_line`, `test_replay_leaves_connection_language` chuyển thành test Rust với server giả; tin nhắn gửi đi khớp bản Python.
Ngoài phạm vi: dịch câu bằng AI trước khi đọc lại (C32), lệnh `replay` của phiên (C37).

Changing the target language mid-meeting (F-15) and reading a transcript line into the meeting (F-41, engine part), `meeting-translator-spec@5e57783:product/feature-inventory.md`: the Rust `speak` (C16) must move to a new STT connection when `Live.langs` changes without losing audio or cutting the sentence being read, and read a line asked for again between sentences, as `mt/soniox.py` at tag `python-baseline-2026-12-03` does (unchanged since). Rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung"; the replay constraints from `knowledge/decisions/2026-12-transcript-replay-via-speak.md` (the speak direction's TTS and voice; the connection's language is left as it was). Evidence tier 3 (`docs/parity/protocol.md`, section "Language switch and lines read again").

**The user's words:** None asked (unattended run). The API key stays a caller's parameter (rule 10), as in C11, C15 and C16.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Evidence: a new golden module `soniox_relay` (`tests/golden/soniox_relay_golden.py`, cases, golden) recorded from `mt.soniox.speak` and `replay_once` unchanged against fake STT and TTS servers, replayed by `crates/mt-engine/tests/soniox_relay.rs`; the four Python tests' scenarios are sessions tagged `from-test-…` (their switch languages and line texts), plus switch and replay edge sessions | Extending `soniox_speak`'s harness and golden | `soniox_speak` is merged (C16): its harness and file stay as they are. The new harness imports its fake pitch source and constants |
| The harness scripts one STT connection per list, gates steps on the connection's frames, streams answered (`after_said`) and its finalize, and records a connection's frame count only when the script fixes both ends by frame number (otherwise both harnesses check every frame went to exactly one connection and record `"checked"`) | Recording every count | The end of the audio and an `after_said` switch rest on timing; 3 Python runs and 3 Rust runs gave the same file |
| API: `Live` gains `langs: Option<(String, String)>` (so `Live` is `Clone`, no longer `Copy`); `Speak` gains `replayers: Replayers` (Python's `Live.replayers`: `replay(Line) -> bool`, `is_empty()`); `Line { text, lang, token: ReplayToken }`; `replay_once(ReplayOnce { tts, api_key, voice, clock }, &Live, Line, meter, emit)`; `GenderSource::restart` (a new connection numbers speakers anew, as Python's new `pitch.Genders(tape)`); `speak` takes `stt_meter: &mut dyn FnMut() -> Box<dyn Meter + Send>`, one meter per STT connection as Python's `translate` makes one per call | A separate entry point beside C16's `speak`; replayers inside `Live` | One `speak` as Python; `Live` stays plain data (`PartialEq`, `Debug`). C16's test file is updated for these signatures only |
| The relay runs the STT connections as futures in `speak`'s own task (`FuturesUnordered`): connection k's outputs wait behind its gate until every connection before it ended, then `target` and the voice's language follow; a failing connection ends `speak` with its error when its turn comes, dropping the newer ones (Python's `_after` cancel) | A spawned task per connection | The connections borrow the server, key, clock and tap; same order and error rules as `_Relay` |
| The voice worker keeps the target language and passes it with every sentence (`Tts::say(…, Some(lang), …)`); a line read again passes its own | Making the TTS connection's language mutable | Same messages (the stream configuration carries the language either way); `tts.rs` (C15) stays as merged |
| A connection after a switch is asked as the first, with the new languages: hints from them (a caller's `hints` apply to the languages they were given for), the repair retargeted to the new language on `speak`'s clock | Keeping the caller's hints | Python's `speak` computes hints per connection; it has no hints parameter |
| Kept from Python (rule 1, Q8): a `mishear` or speech time from any connection is moved by `base_ms` as a float, also on the first connection (`+ 0.0`); a line whose stream is cut when `speak` stops gets no `replayed` (only those still waiting do); a TTS failure other than a Soniox error while reading a line stops the voice, as for a sentence | | Same outputs as `tap_here`, `on_speech` and `_replay` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given each session of `tests/golden/soniox_relay.json`, when `cargo test` runs `speak` (and `replay_once` after it) against Rust fake STT and TTS servers playing that session's scripts, then each STT connection's configuration, audio frames and finalize messages, what the TTS server received, the STT side's events (`target`, and each word's time given to the pitch source, `base_ms` added), the voice's events (`tts_start`, audio, `tts_end`, `voice_pick`, `error`, `replayed`) and the result are what `mt/soniox.py` gave, each in order; no line taker is left after `speak` ended.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/soniox_relay.json` matches what `mt/soniox.py` produces now, case by case.
- **AC-003** The corpus has sessions from `test_speak_switch_language`, `test_listen_switch_language`, `test_speak_replay_line` and `test_replay_leaves_connection_language` (their switch languages and line texts), and sessions for: the old connection finishing slowly while the new one already has words, every frame kept, `base_ms`, speakers and voices numbered anew, a pending sentence read in the old language, two switches in a chain, a switch to the same languages (no new connection), a line after the sentence being read, `replay_once` (voice on and off), the connection's language kept, a line whose stream is cut, a Soniox error on a line, voice off, a line after a switch.
- **AC-004** A drifted golden output is reported by its case id and step; regenerating under the recorded label only adds cases; a session with an unknown or missing field, an unknown `Live` field, no connection or an empty one, a step without `send` or with an unknown field, a non-int `after`, a non-bool `finalized`, a switch without two languages, a line without a `[count, entry id, language]` token, a `once` with an unknown `Live` field, a TTS drop below 1, and a repeated id are refused, each naming the wrong field.
- **AC-005** When the STT connection fails while one line is being read and another waits, `speak` returns the error, the waiting line is answered `replayed` {token, error: "Chiều Nói đã dừng trước khi kịp đọc."}, and no `speak` takes lines any more.
- **AC-006** When the old connection fails after a switch, `speak` returns its error and nothing of the new connection (`target`, its translations, a voice) comes out.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_relay.rs › sessions_match_python_golden | `cargo test -p mt-engine --test soniox_relay` |
| AC-002 | tests/golden_test.py › test_soniox_relay_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_soniox_relay_corpus_covers_the_scenarios_and_the_python_tests | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_soniox_relay_drift_names_the_case_and_step_and_regenerating_only_adds, test_soniox_relay_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-005 | crates/mt-engine/tests/soniox_relay.rs › a_line_waiting_when_the_stt_connection_fails_is_answered_that_the_voice_stopped | `cargo test -p mt-engine --test soniox_relay` |
| AC-006 | crates/mt-engine/tests/soniox_relay.rs › an_old_connection_failing_after_a_switch_ends_speak_with_its_error_before_the_new_one_speaks | `cargo test -p mt-engine --test soniox_relay` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes, and no crate is added
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only 127.0.0.1

## Must never break

- `mt/soniox.py`, `app.py`, `main.py`, every other file under `mt/` and `tests/mock_test.py` stay as they are (handoff rule 1).
- The recorded outputs of every merged golden file (`soniox_speak`, `soniox_tts`, `soniox_client` and the rest) do not change; C16's `soniox_speak` sessions still pass with the new `speak` (one connection, no switch, no line).
- No test reaches anything but 127.0.0.1: no Soniox, no paid API. The API key is never logged or put in an error, event or golden (`test-key`).
- Event names and payloads stay C03's (`target` a pair, `replayed` its two shapes); no crate outside Q5 (none is added).

## Failure modes

- Concurrent connections (the old one finishing while the new one already has results) → AC-001 (`switch-language`, `two-switches`: the old connection waits 300 ms), AC-006.
- A connection failing mid-switch → AC-006; the voice stopping with lines waiting → AC-005.
- A TTS connection lost or refused while reading a line → AC-001 (`replay-connection-dropped`, `replay-tts-error`).

## Out of scope

- Translating a line by AI before it is read (C32); the session's `replay` command, `Session.replay_tts` and `_replay_alone` (C37); two overlapping voices and `_Tracks.language` on open slots (C18); the echo check (`same_of`, C20/C36); the real pitch source (C21).

## Review

- **What fired and ran:** code review (`## Public Surface` lists the new `mt_engine::soniox::speak` exports), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security did not fire (risk low; no `areas.sensitive` path; the API key is only passed to C11's and C15's clients). UI did not fire.
- **Code round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-relay-replay/code-reviewer-r1.md`); no parity break found against `_Relay`, `_replay`, `replay_once`. My ratings:
  - F1 (medium, bug) and F4 (low, bug, same cause): a voice worker that panicked or was aborted left its entry in `Replayers` (`is_empty()` stayed false, `replay()` returned false). Fixed: `Worker::retire` (stop taking lines, answer the waiting ones) on every path; test `a_voice_that_panics_leaves_no_line_taker_behind`, seen failing first.
  - F3 (low, bug): switching back to the first languages (A→B→A) dropped the caller's `hints`, against this file's decision. Fixed: `Ask` keeps the given languages and hints; test `a_switch_back_to_the_first_languages_asks_with_the_callers_hints_again`, seen failing first.
  - F2 (low): ticket (below).
- **Code round 2: PASS** (`code-reviewer-r2.md`, no high). Fixed after it, closed by verify: R2-F1 (medium, bug: the worker's `Drop` emitted while the thread unwinds; a second panic in `emit` would abort). The worker now catches a panic of its loop, answers the waiting lines and closes the TTS connection, then resumes the panic (Python's `finally` order); `Drop` only stops taking lines while unwinding. No test for the abort itself (it would kill the test process). R2-F4 (low, bug: the panic test did not check a waiting line): test `a_line_waiting_when_the_voice_panics_is_answered_that_the_voice_stopped`, seen failing with the worker's `Drop` emptied, and it caught that the first R2-F1 fix skipped the answer. R2-F5 (low): the `Replayers` doc named `Live.replayers`; it now says `Speak::replayers`.
- **Tickets:**
  - F2: a connection after a switch builds its `Repair` on `speak`'s clock, not the caller's repair clock (`Repair`'s clock box cannot be cloned); a `mishear` event's `ms` may change timebase if the caller gave a different clock. Give `Repair` a way to retarget its `dst` keeping its clock, or document that it must be `speak`'s clock.
  - R2-F2 (Q8, kept as Python): a line whose stream is being read when the voice stops gets no `replayed` answer (it is already off the queue; Python's `finally` has the same gap). The window would wait for it; C37 (session replay) should decide.
  - R2-F3 (Q8, kept as Python): a TTS failure other than a Soniox error while reading a line (in `speak` or `replay_once`) returns the error without a `replayed` answer; Python catches only `RuntimeError` the same way.
  - `mishear` times from the first connection are floats (`+ 0.0`), as Python's `tap_here`; C16's single-connection `speak` gave ints. No golden covers `repair` with a switch yet (needs a fake repair in the harness).
- **Drift:** deviations in the state file: implementation, golden harness and golden written before the red step and set aside for it; locked test `soniox_relay.rs` gained three tests in the two rounds, each with a fresh red at Base; the R2-F1 fix's shape changed after its test failed. C16's `crates/mt-engine/tests/soniox_speak.rs` changed only for the new signatures (`Live::langs`, `Speak::replayers`, the meter factory, `GenderSource::restart`); its assertions and `tests/golden/soniox_speak.json` did not change, and it passes.
- **Manual checks:** none required by an AC. Not done ("chưa làm"): switching the target language and reading a transcript line again over the real Soniox STT and TTS (`wss://`), and hearing that the sentence being read is not cut (needs a real key and spends money; handoff rule 4).
- **Golden:** `tests/golden/soniox_relay.json` is new (label `python-baseline-2026-12-03`, 12 sessions); no other golden file changed. 3 Python runs and repeated Rust runs gave the same output.
- **Lessons filed:** None.

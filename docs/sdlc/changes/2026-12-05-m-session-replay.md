# C37 · Session: reading a transcript line again and settings changed while running, in `mt-engine`

## Why

**Request (verbatim):** Port `Session.replay` và các lệnh đổi thiết lập khi đang chạy sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C37 và mục "Quy tắc chung"; knowledge/decisions/2026-12-transcript-replay-via-speak.md; mã F-27, F-41.
Phạm vi: `replay` (đọc một dòng transcript hoặc ghi chú vào cuộc họp bằng ngôn ngữ khác, kết nối TTS ấm, `_replay_alone` khi chiều Nói không có kết nối, sự kiện `replayed`); `set_catch_up`, `set_voice_gain`, `speaking`, `running`, `shutdown`.
Bằng chứng: `test_session_replay_needs_speak_running`, `test_session_replay_warm_connection`, `test_speak_replay_line` (mức phiên), `test_diagnostics_switches` chuyển thành test Rust.
Lưu ý: bản Python ghi nhận một lệch đã biết: giữ phím đúng lúc câu đọc lại đang phát thì hai giọng có thể chồng nhau. Giữ nguyên, ghi ticket.

The last piece of `Session` (`meeting-translator-spec@5e57783:handoff/loi-rust.md`, C37). Python (`mt/session.py` at tag `python-baseline-2026-12-03`, lines 539–659 and 687–704, 903–905): `replay` hands a line to the running `speak()`'s voice worker (`Live.replayers`, ported in C17 as `Replayers`), or, between push-to-talk presses, reads it on a TTS connection the run keeps open for that (`replay_tts`, opened with the run when it has push-to-talk and a voice), or on one of its own (`replay_once`); two lines asked for at once are read one after the other (`_replay_lock`); every line is answered by `replayed`. `set_catch_up` and `set_voice_gain` change the running voices' `Player`. `speaking`, `running` and `shutdown` were ported with C35a and are not changed. The knowledge decision `2026-12-transcript-replay-via-speak.md` holds: lines go through the Speak direction's voice and connection. Evidence tier `test` (`meeting-translator-spec@5e57783:architecture/parity.md`): fake Soniox servers on 127.0.0.1 and `FakeAudio`; the AI translation of a line before it is read is C32.

**The user's words:** None asked (unattended run; the handoff, "Quyết định trước", the code and the Python tests settle every choice below).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `Session::replay(dir, text, lang, token)` reads what the run left for it (its player, `Live`, voice, `Replayers`, the kept connection) at the call and does the rest on the session's runtime; a refusal is said from there too | Calling `on_event` from the caller's thread | Python schedules `_replay` on the loop thread: the app's call never re-enters its own event handler |
| One `Replayers` per run, shared by its `speak` (or every press's), instead of a new one per `Speak` | Keeping `Replayers::default()` per call | Python's `plan.live.replayers` is the run's; a line must reach the press being translated |
| A line read outside `speak` goes to the player as Python's `_replay_emit`: audio and sentence marks on track 0, `tts_start` named in `played` and said as `speaking`, everything else passed on; through the run's emitter, so nothing is said after `stopped`, except `replayed` | Python's direct `on_event` for everything | C35a's rule (F4): no event after `stopped` |
| `replayed` goes straight to `on_event`, from a line read alone and from the run's `speak` worker alike; a line taken and not answered when its reader ends (the worker stopped mid-read, or the session shut down while it waited or was read) is answered "Chiều Nói đã dừng trước khi kịp đọc." | (b) the run's cleanup waits for lines in flight before `stopped` | Product lead's decision D1 (a), 2026-12-05 (handoff `dot-a2.md`): every token is answered, as Python; (b) makes `stopped` later than Python's |
| The class of AC-007: each way a line goes (read alone, through the running worker) × each moment its reader ends (stop or shutdown, while it waits or while it is read), one test a cell | A line asked for after `shutdown` | Not answered, as Python's `call_soon_threadsafe` on a stopped loop (Q8): ticket R2-3 |
| `soniox::speak::replay` becomes public | A copy in `session` | It is `_replay`, which Python's session calls too |
| `Player::set_max_speed` in `mt-dsp`, read at each sentence that waited | Rebuilding the player | Python sets `Player.max_speed`, read at each sentence; the Rust `Pacing` was fixed at construction |
| `parse_translation_terms` (from `app.py`) in `mt_engine::session`, returning Soniox's `{source, target}` objects as `Plan::translation_terms` takes them; whitespace as Python's `strip` | Leaving it to the app | `test_diagnostics_switches` checks it, and the plan's field is built from it |
| `app.ui_text` (provider names replaced in what the window shows) is not ported | Porting it here | It is the window's text, not the engine's (the engine keeps "Soniox STT 401 …", as the raw log does); ticket for the Tauri UI |
| `replay` takes `mt_core::events::ReplayToken` | A generic token | The contract (C03) already types it |
| No crate added | | Q5 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (F-41, `test_session_replay_needs_speak_running`) A line asked for while the direction does not run, after its run ended, or while it runs without a voice device is refused at once with `replayed` {token, error "Chiều Nói không chạy, hoặc chưa chọn nơi phát giọng dịch (tab Thiết bị)."}; nothing is read.
- **AC-002** (F-41, `test_session_replay_warm_connection`) Between push-to-talk presses lines are read on the one TTS connection the run opened when it started, each in its own language, one after the other when two are asked for at once; each is answered by `replayed` {token, text, lang}, said as `speaking`, and named by its `played` event.
- **AC-003** (F-41, `test_speak_replay_line` at the session's level) While the direction translates, a line asked for during a sentence is read after it by the run's voice on the run's connection, in the line's language, answered by `replayed`.
- **AC-004** (F-41) A line asked for while the run has its voice but nothing takes lines yet and no connection is kept is read on a connection of its own (`replay_once`).
- **AC-005** (F-27) `set_catch_up` changes the catch-up speed of every running voice, read at the next sentence that waited; `set_voice_gain` changes one direction's voice volume; for a direction not running they do nothing. `Player::set_max_speed` is read at each sentence (1.3 catches up as a player made with 1.3; back to 1.0 turns pacing off).
- **AC-006** (F-57, F-58, `test_diagnostics_switches`) The translation-terms box is parsed as Python's (`,` `;` newline separate, the first `=` splits, a bare term maps to itself, Python's whitespace); the plan's terms reach Soniox's `context.translation_terms`; every finalize request of a run is reported as `finalize`; a Soniox error reaches the run's `error` naming the provider ("Soniox STT 401 …").
- **AC-007** (F-41, D1 (a)) Every line asked for while its direction runs is answered by exactly one `replayed`, whatever ends its reader: read alone or by the running worker, while it waits or while it is read, when the run stops or the session shuts down; one answered after the run's `stopped` still comes.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/session_replay.rs › replay_needs_speak_running | `cargo test -p mt-engine --test session_replay replay_needs_speak_running` |
| AC-002 | crates/mt-engine/tests/session_replay.rs › replay_between_presses_on_the_warm_connection | `cargo test -p mt-engine --test session_replay replay_between_presses_on_the_warm_connection` |
| AC-003 | crates/mt-engine/tests/session_replay.rs › replay_while_speak_runs | `cargo test -p mt-engine --test session_replay replay_while_speak_runs` |
| AC-004 | crates/mt-engine/tests/session_replay.rs › replay_before_the_run_takes_lines | `cargo test -p mt-engine --test session_replay replay_before_the_run_takes_lines` |
| AC-005 | crates/mt-engine/tests/session_replay.rs › catch_up_and_voice_gain_while_running | `cargo test -p mt-engine --test session_replay catch_up_and_voice_gain_while_running` |
| AC-005 | crates/mt-dsp/tests/player_live.rs › player_max_speed_read_at_each_sentence | `cargo test -p mt-dsp --test player_live player_max_speed_read_at_each_sentence` |
| AC-006 | crates/mt-engine/tests/session_diagnostics.rs › translation_terms_box | `cargo test -p mt-engine --test session_diagnostics translation_terms_box` |
| AC-006 | crates/mt-engine/tests/session_diagnostics.rs › diagnostics_of_a_run | `cargo test -p mt-engine --test session_diagnostics diagnostics_of_a_run` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_the_worker_reads_is_answered_when_its_run_stops | `cargo test -p mt-engine --test session_replay_review a_line_the_worker_reads_is_answered_when_its_run_stops` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_waiting_for_the_worker_is_answered_when_its_run_stops | `cargo test -p mt-engine --test session_replay_review a_line_waiting_for_the_worker_is_answered_when_its_run_stops` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_the_worker_reads_is_answered_when_the_session_shuts_down | `cargo test -p mt-engine --test session_replay_review a_line_the_worker_reads_is_answered_when_the_session_shuts_down` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_waiting_for_the_worker_is_answered_when_the_session_shuts_down | `cargo test -p mt-engine --test session_replay_review a_line_waiting_for_the_worker_is_answered_when_the_session_shuts_down` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_read_alone_is_answered_after_its_run_stopped | `cargo test -p mt-engine --test session_replay_review a_line_read_alone_is_answered_after_its_run_stopped` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_on_the_warm_connection_is_answered_when_its_run_stops | `cargo test -p mt-engine --test session_replay_review a_line_on_the_warm_connection_is_answered_when_its_run_stops` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_waiting_to_be_read_alone_is_answered_after_its_run_stopped | `cargo test -p mt-engine --test session_replay_review a_line_waiting_to_be_read_alone_is_answered_after_its_run_stopped` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_read_alone_is_answered_when_the_session_shuts_down | `cargo test -p mt-engine --test session_replay_review a_line_read_alone_is_answered_when_the_session_shuts_down` |
| AC-007 | crates/mt-engine/tests/session_replay_review.rs › a_line_waiting_to_be_read_alone_is_answered_when_the_session_shuts_down | `cargo test -p mt-engine --test session_replay_review a_line_waiting_to_be_read_alone_is_answered_when_the_session_shuts_down` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Rust engine is not shipped to users yet; the Python app is unchanged
- [x] Screenshots of every window a UI change touches — n/a: no UI change
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python build changed; no crate added
- [x] User guide notes any new meeting data sent to a third party — n/a: no new data sent (lines go to Soniox TTS as in Python)

## Must never break

- The kept-open TTS connection is closed at the end of every run, whatever ended it; nothing of a run is said after its `stopped`, except `replayed`: every line asked for is answered once, also after its run's `stopped` (product lead's decision D1 (a), 2026-12-05: Python's behaviour; the window must accept `replayed` after `stopped`).
- A line never opens an audio device: it plays on the direction's own player.
- No test reaches a real Soniox server or a real device (rule 4, rule 15).
- C35a–C36c's runs, events and tests unchanged; the `Player` golden unchanged; `mt/**`, `app.py`, `main.py` and golden files untouched.

## Failure modes

- A line asked for while the run is ending → refused (not running) or answered on a player being closed; never a panic.
- The kept connection lost → the line's `replayed` carries the error, the next keeper round or line opens it again (`Tts`).
- Two lines at once, from two threads → one after the other (the session-wide lock), each answered once (AC-002).

## Out of scope

- The AI translation of a line before it is read (C32); the window's `ui_text` (Tauri UI).
- Known Python overlap, kept (Q8): the key held while a line read between presses is playing lets the press's voice and the line's play at once (ticket).

## Review

**What fired:** Code review only (`## Public Surface` is not `- none`); Security (risk low, no `areas.sensitive`, no untrusted input to a shell, path or database) and UI (no `areas.ui` file) did not fire. Chosen by the table, not asked (low risk). Built-in `code-review high --max-findings all`, three rounds (the third allowed by the product lead); ratings mine.

**Round 1** (`.sdlc/.work/findings/2026-12-05-m-session-replay/code-reviewer-r1.md`, FAIL — F1, F6):
- F1 (medium, bug) a line still being read when its run stopped was never answered (`replayed` went through the run's emitter, closed by `stopped`; Python's `_replay_emit` uses `on_event`). Fixed: `replay_emit` sends `replayed` to `on_event`; tests `session_replay_review.rs` (seen failing first for the line read alone).
- F6 (low, bug: missing test) the player test set the speed before playing. Fixed: `crates/mt-dsp/tests/player_live.rs` changes it from the `played` hook and checks each sentence's tempo (AC-005's second row).
- F2 (medium, Q8) after a restart a line asked for during the old run's cleanup goes to the old run's player and connection, as Python's `players`/`replay_tts` do: ticket. F3 (low, pre-existing) a TTS stream without audio leaves its text in `playing`: ticket. F4 (low) on the drop path a replay task holding the kept `Tts` keeps its keeper alive: ticket. F5 (low, Q8) `replay` after `shutdown` is never answered, as Python: ticket.

**Round 2** (`code-reviewer-r2.md`, FAIL — R2-1):
- R2-1 (high: breaks the must-never-break line "nothing of a run is said after its `stopped`") the F1 fix answers a line read alone after the run's `stopped`. Not fixed: it needs a decision, below.
- R2-2 (medium, bug, same class) a line handed to the running `speak`'s worker is answered through the run's emitter, so a worker that retires after `stopped` loses its answer. Not fixed: its fix follows R2-1's decision.
- R2-3 (= F5), R2-4 (a line read alone and a starting worker can both write track 0 in a non-PTT run; Python has the same window), R2-5 (error text without Python's class name, as C35a), R2-6 (a line read alone is not given to the self-echo filter, as Python), R2-7 (`session_replay_review.rs` duplicates the rig): tickets.

**Decision (Review cap):** the product lead allowed one more fix round and one more review, and chose (a) on 2026-12-05 (decision D1 of handoff `dot-a2.md`): the must-never-break line now excepts `replayed`, every line asked for is answered once, also after `stopped`, as Python. Ticket for the Tauri UI: it must accept `replayed` after `stopped`.

**Fix round 3** (after `origin/main` was merged in; Base 9019272):
- R2-1: the line amended as above (Must never break, Decisions); AC-007 added.
- R2-2, by class (AC-007, `session_replay_review.rs`, one test a cell): a line read alone or through the running worker × waiting or being read × the run stopped or the session shut down. Four cells failed first (the worker cut mid-read, at stop and at shutdown; read alone at shutdown, read or waiting). Fix: the session keeps the lines asked for (`Answers`) and says each `replayed` once, straight to `on_event`, from a line read alone and from the run's `speak` alike; a line whose reader ends without answering is answered "Chiều Nói đã dừng trước khi kịp đọc." (`Pending`, and `Replayers::replay_until_ended` to know when the worker ended). `speak()` itself is unchanged: a first try inside its worker broke `soniox_relay.rs`'s parity test (the line being read is cut there, as Python).

**Round 3** (`code-reviewer-r3.md`, built-in `code-review high --max-findings all` on the round-3 diff, ratings mine; PASS):
- R3-7 (medium, bug) the worker-waiting tests waited 300 ms for the hand-over: `Session::replay` now hands the line to a running worker before it returns (nothing is said there) and the sleep is gone. R3-4 (low, bug) a task waited for the worker's end the whole run: it also ends when the line is answered. R3-8 (low) comments cited AC and decision ids: removed. Fixed without another round; verify closes them.
- R3-1 (= R2-3, Q8), R3-2 (a line asked for as the key is released is answered "stopped"; Python's window too; the send is now under the `Replayers` lock, the fallback is a ticket), R3-3 (a line waiting for the lock is read after its run's cleanup into the closed player, as Python's `_replay_alone`; with F2), R3-5 (= R2-4), R3-6 (Listen lines get the Speak wording, as Python): tickets.

**Tickets:** F2 with R3-3, F3, F4, F5/R2-3/R3-1, R2-4/R3-5, R2-5, R2-6, R2-7, R3-2 (fallback to the warm connection), R3-6; the Tauri UI must accept `replayed` after `stopped` (D1) and has its own `app.ui_text`; known Python overlap (key held while a line read between presses plays), kept.

**Drift:** see the state file's Deviations (no-op stubs for the red step; test-changes in `session_replay.rs`, `session_diagnostics.rs`, `session_replay_review.rs`; `player_live.rs` added; AC-005's rows; Base moved to 9019272 by the merge of `origin/main`; red runs re-recorded after the local record was lost; the new export `Replayers::replay_until_ended`).

**Manual checks:** none in this change (evidence tier `test`).

**Lessons filed:** `docs/sdlc/recurring-defects.md` (a request the window waits on whose answer can be lost).

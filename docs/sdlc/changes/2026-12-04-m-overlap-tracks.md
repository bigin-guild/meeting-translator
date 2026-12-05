# C18 · Two overlapping voices (`_Tracks`) in `mt_engine::soniox::speak`

## Why

**Request (verbatim):** Port `_Tracks` của mt/soniox.py sang crates/mt-engine: tối đa hai giọng dịch cùng lúc khi đổi người nói. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C18 và mục "Quy tắc chung"; knowledge/decisions/2026-12-overlap-voices-default-off.md; docs/goals/overlap-voices.md; mã F-24.
Phạm vi: `OVERLAP_VOICES`, `OVERLAP_MIN_SENTENCES`, chọn track cho câu, giữ kết nối TTS ấm cho từng track, gắn track vào `audio`, `tts_start`, `tts_end`, sự kiện `played`, đóng và dọn khi dừng hoặc khi một track lỗi.
Bằng chứng: các ca `test_overlap_tracks_choice`, `test_overlap_track_survives_errors`, `test_speak_overlap_voices`, `test_speak_overlap_switch_and_stop` chuyển thành test Rust; với công tắc tắt, chuỗi tin nhắn và sự kiện giống hệt C16 (kiểm bằng cùng corpus).
Ngoài phạm vi: trộn âm (đã ở C13); đổi mặc định của công tắc.

Overlapping voices (F-24, `meeting-translator-spec@5e57783:product/feature-inventory.md`): with `Live.overlap` on, the Rust `speak` (C16, C17) must read a new speaker's sentence on a second warm TTS connection while the previous voice is still being read, as `_Tracks` and `_on_track` in `mt/soniox.py` at tag `python-baseline-2026-12-03` do (unchanged since); with it off, nothing may change (`knowledge/decisions/2026-12-overlap-voices-default-off.md`). Rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung". Evidence tiers 1 and 3 as `docs/parity/python-tests.md` maps the four Python tests (rows for C18).

**The user's words:** None asked (unattended run). The API key stays a caller's parameter (rule 10), as in C11, C15–C17.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `_Tracks` becomes `mt_engine::soniox::tracks::Tracks<T: TrackVoice>`: `T` is `Tts` in `speak`, a stand-in in the tests; slots are tokio tasks reading a job queue (`say`, `lang`, end) kept with the choice state under one mutex, so `busy` and the queue sizes `choose` reads are exact (Python's `qsize()`, `empty()`, `saying`) | `mpsc` channels per slot; a private module with unit tests | Python's `_Tracks(main, make, emit)` takes any TTS factory and its tests drive it with fakes; an integration test needs it public (a red step cannot see a unit test in a file that does not exist yet). The inspection helpers the Python tests reach into (`count`, a slot's task) are `#[doc(hidden)]` |
| Evidence: the four Python tests ported as Rust tests with their own assertions (`soniox_tracks.rs` for the two `_Tracks` tests, `soniox_overlap.rs` with fake STT and TTS servers on 127.0.0.1 for the two `speak` tests); no new golden module | A recorded golden of overlap sessions | Two voices interleave by timing: the order of events across tracks is not fixed run to run, so a golden would rest on timing. The Python tests' expected values are the parity evidence the handoff names. With the switch off, C16's `soniox_speak` corpus (and C17's `soniox_relay`) must still match: the switch-off evidence |
| Track languages: each connection's language (Python's mutable `_TTS.language`) is kept per slot in `Tracks` and passed with every sentence; a `lang` job changes it when the slot reaches it, `language()` changes the connections without a slot at once | Making `Tts`'s language mutable | Same messages; `tts.rs` (C15) stays as merged, as C17 decided for the main connection |
| `speak` takes the TTS meters as a factory (`tts_meter: Box<dyn FnMut() -> Box<dyn Meter + Send> + Send>`), called for the main connection and for each track's | One meter shared | Python makes one `usage.Meter` per `_TTS`. C16's and C17's test files change only for this signature and `Live::overlap` |
| `Live` gains `overlap: bool` (default false) | | Python's `Live.overlap` |
| Dropping the `speak` future stops its voice worker as a failure does (the worker's stop channel closes with the future): the tracks are stopped and their connections closed, then the main one, as Python's cancellation of `speak` cancels the worker | A guard of its own | C16's stop channel already ends the worker when its sender is dropped (checked by removing a guard first written for it: AC-006 still passed); `test_speak_overlap_switch_and_stop` checks stopping ends at once |
| `played` stays the session's: `Session._run` emits it from the Player's `on_played` (C13 has `on_played`; the session is C35). This change gives it what it needs: `tts_start`, `audio`, `tts_end` of a track above 0 carry their track (`Event::{TtsStart,TtsEnd,Audio}::track`, C03) | Emitting `played` from the engine | Python's engine never emits `played`; moving it would change the event contract (rule 6) |
| Kept from Python (rule 1, Q8): a track's failure of any kind is an `error` event and the slot reads the next sentence; a slot's task that ended is never busy; a speaker's count and slot are per connection (a language switch numbers them anew; the old ones' sentences are still read and not counted) | | `_Tracks._run`, `busy`, `language` |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `Tracks` with stand-in voices, when sentences are given as `test_overlap_tracks_choice` gives them, then: `warm` twice opens exactly one more connection and starts no slot; a language change before any slot changes every connection's language; a speaker keeps their slot while it has sentences to read; one with fewer than `OVERLAP_MIN_SENTENCES` (2) read goes behind the voice read last; then the free slot (the speaker's own first, else the least recently used); with every slot busy, the one with the least queued; a language change clears speakers and their counts, and each slot reads what it holds in the old language first; slot 0 reads a1 b1 a2 b2 a3 c1 a4 and slot 1 b3 b4; never more than `OVERLAP_VOICES` (2) connections.
- **AC-002** Given a slot whose voice fails a sentence (a refused handshake), then an `error` event carries the failure, the slot reads the next sentence, and `idle` does not wait on a slot whose task ended.
- **AC-003** Given overlap on and a fake meeting (`test_speak_overlap_voices`), when speaker 2's sentence comes while speaker 1's long sentence is still synthesized, then it is synthesized on another TTS connection and starts before the long one ends; a new speaker's first sentences go behind the voice read last (same connection); every `audio` of a track above 0 says track 1; `tts_start` for that sentence comes once with track 1; no `error`.
- **AC-004** Given overlap off and the same meeting, then one TTS connection reads every sentence, one after the other, and no `audio`, `tts_start` or `tts_end` carries a track above 0.
- **AC-005** Given overlap on and a language switch mid-meeting (`test_speak_switch_language`), then the connections and frames are as without overlap (10 frames to the old, finalized; 50 to the new), the TTS reads `[en] Hello.` in en, then `[ko] Thanks.` in ko, events order `dst` old, `target`, `dst` new, and no `error`.
- **AC-006** Given overlap on and voices still being synthesized, when the `speak` future is dropped, then within 1.5 s every TTS connection is closed, no `speak` takes lines, and no new sentence is sent to TTS.
- **AC-007** Given overlap off (set explicitly), when C16's `tests/golden/soniox_speak.json` sessions run, then STT configuration, TTS messages and events match Python's, each in order (the switch-off behaviour is C16's).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/soniox_tracks.rs › tracks_choose_the_voice_as_python | `cargo test -p mt-engine --test soniox_tracks` |
| AC-002 | crates/mt-engine/tests/soniox_tracks.rs › a_failing_sentence_is_lost_alone_and_idle_skips_an_ended_slot | `cargo test -p mt-engine --test soniox_tracks` |
| AC-003 | crates/mt-engine/tests/soniox_overlap.rs › overlap_reads_the_next_speaker_on_its_own_connection_while_the_other_is_read | `cargo test -p mt-engine --test soniox_overlap` |
| AC-004 | crates/mt-engine/tests/soniox_overlap.rs › overlap_off_reads_one_sentence_after_the_other_on_one_connection | `cargo test -p mt-engine --test soniox_overlap` |
| AC-005 | crates/mt-engine/tests/soniox_overlap.rs › overlap_on_a_language_switch_reads_the_old_language_first | `cargo test -p mt-engine --test soniox_overlap` |
| AC-006 | crates/mt-engine/tests/soniox_overlap.rs › dropping_speak_while_voices_are_synthesized_closes_everything_at_once | `cargo test -p mt-engine --test soniox_overlap` |
| AC-007 | crates/mt-engine/tests/soniox_speak.rs › sessions_match_python_golden | `cargo test -p mt-engine --test soniox_speak` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes, and no crate is added
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent; tests reach only 127.0.0.1

## Must never break

- `mt/soniox.py`, `app.py`, `main.py`, every other file under `mt/` stay as they are (handoff rule 1).
- With overlap off, `speak` sends and emits exactly what C16 and C17 did: the recorded outputs of `soniox_speak.json`, `soniox_relay.json` and every other merged golden do not change, and their Rust tests pass.
- No test reaches anything but 127.0.0.1: no Soniox, no paid API. The API key is never logged or put in an error, event or golden.
- Event names and payloads stay C03's (`track` 0 bare, above 0 the overlap form); no crate outside Q5 (none is added).

## Failure modes

- Concurrent use (two slots reading while the worker chooses) → AC-001 (exact busy and queue sizes), AC-003.
- A track's TTS failing (refused handshake, Soniox error) → AC-002; stopping mid-synthesis → AC-006.
- A language switch while slots hold sentences → AC-001, AC-005.

## Out of scope

- Mixing the two voices (C13, merged); changing the switch's default; the session's `played` event and Player routing by track (C35); the echo check (C20/C36).

## Review

- **What fired and ran:** code review (`## Public Surface` lists the new `mt_engine::soniox::tracks` exports, `Live::overlap` and `speak`'s `tts_meter` factory), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security did not fire (risk low; no `areas.sensitive` path; the API key is only passed to C15's client). UI did not fire.
- **Code round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-overlap-tracks/code-reviewer-r1.md`). My ratings:
  - F3 (medium, bug): a panic in a slot's task was swallowed by `join`, so `speak` returned Ok and the slot's queue was lost unseen. Fixed: `join` keeps the first panic, `finish` and `close` resume it (`close` after closing its connections), and the worker holds a track's panic until the lines waiting are answered and the main connection closed, as its own. Tests `a_slot_that_panics_is_not_hidden_when_the_tracks_finish` and `…_close`, seen failing first.
  - F7 (low): comments citing change ids; reworded.
  - F1, F2, F4, F5, F6: Python does the same (Q8, kept); tickets below.
- **Code round 2: PASS** (`code-reviewer-r2.md`, no high). Fixed after it, closed by verify: R2-F1 (medium, bug, from the F3 fix: `join` took a handle out before awaiting it, so a `finish` dropped midway detached the slot's task and `close` could not stop it; now awaited in place), test `a_finish_dropped_midway_leaves_the_slots_for_close_to_stop`; R2-F5 (low, bug: the hidden `abort` helper dropped a slot's panic), test `a_slot_that_panicked_is_not_hidden_when_it_is_aborted`. Both seen failing first. R2-F2, R2-F3, R2-F4 repeat F4, F1, F2.
- **Tickets (Q8: kept as Python, for Danh to decide):**
  - F1/R2-F3: with overlap on, a line read again goes to the main connection while slot 0 may be reading on it: its `tts_start` (track 0) can come inside slot 0's sentence and it can go before slot 0's queue (Python `_replay(tts, …)` shares `_Tracks`' slot 0 connection the same way).
  - F2/R2-F4: with overlap on, a fatal TTS failure (refused handshake, unreadable message) is an `error` event per sentence and `speak` returns Ok; without overlap it ends `speak` (Python `_Tracks._run` catches every `Exception`).
  - F4/R2-F2: a slot whose task ended still gets sentences (`busy` false, `left` never decremented); in Rust only a panic ends one, and it now surfaces at `finish`/`close`, not at once.
  - F5: the second connection, once warmed, stays open with keep-alives after overlap is switched off, and is warmed even with the voice off (Python's worker does the same).
  - F6: `Tracks::close` leaves `started()` true (nothing uses the tracks after it).
  - The `error` text of a refused handshake on a track is the Rust connect error's text (`TtsError::Connect`'s), not Python's `InvalidStatus` wording.
  - `played` is emitted by the session from the Player (C35); this change gives it the track on `tts_start`, `audio`, `tts_end`.
- **Drift:** deviations in the state file: no stop-on-drop guard (C16's stop channel already ends the worker when `speak` is dropped; a guard written first changed nothing); locked tests changed by `cargo fmt` and by the review rounds' new tests (`soniox_tracks.rs`, `soniox_overlap.rs`, `soniox_speak.rs` comment), each with a fresh red at Base. C16's and C17's test files changed only for `Live::overlap` and the `tts_meter` factory; their assertions and goldens did not change, and they pass.
- **Manual checks:** none required by an AC. Not done ("chưa làm"): two overlapping voices over the real Soniox STT and TTS (`wss://`), heard on a real stereo device (needs a real key and spends money; handoff rule 4).
- **Golden:** no golden file changed or was added.
- **Lessons filed:** None.

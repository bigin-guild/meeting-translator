# 2026-12-05-m-session-replay
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-session-replay.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 7 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 9019272
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: e2b8c36 tree dd069e79ce31a86d5e168da7c69a2e06fbd8010a
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference: mt/session.py at tag python-baseline-2026-12-03, Session 539-659, replay_tts in _run 700-704 and 903-905; app.py parse_translation_terms 94
- Replayers per run: body() in run.rs built Replayers::default() per Speak; one shared per run now
- Red step uses todo!() stubs so the new tests compile (as C25)

## Tasks
1. **Replay and settings on Session** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `crates/mt-engine/src/session/run.rs`, `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/tests/session_replay.rs`
2. **Player max speed live** — AC-005
   - Files: `crates/mt-dsp/src/player.rs`, `crates/mt-dsp/tests/player.rs`
3. **Translation terms and diagnostics** — AC-006
   - Files: `crates/mt-engine/src/session.rs`, `crates/mt-engine/tests/session_diagnostics.rs`

## Public Surface
- export `mt_engine::session::Session::replay` — AC-001
- export `mt_engine::session::Session::set_catch_up` — AC-005
- export `mt_engine::session::Session::set_voice_gain` — AC-005
- export `mt_engine::soniox::speak::replay` — AC-002
- export `mt_dsp::Player::set_max_speed` — AC-005
- export `mt_engine::session::parse_translation_terms` — AC-006

## Test lock
- `crates/mt-dsp/tests/player.rs` sha256:e1a408f5d97d91519e52c88b65b8b6fcd8f0bcd0ae668c9ebe91cfb4da40fb51
- `crates/mt-dsp/tests/player_live.rs` sha256:c18f54a5218b27963362ffb40a0f3745b8831528733a69a01e25ef5cd0072c24
- `crates/mt-engine/tests/session_diagnostics.rs` sha256:6196c57ca32ad1f50c1121b8f9c5a2baf869b16abc8e799ee9cac7f48dd38c59
- `crates/mt-engine/tests/session_replay.rs` sha256:d3a5e2f61306eca44bba81183a7fa6cf95c8a8d192161acbf0a8e7d94bad6f5d
- `crates/mt-engine/tests/session_replay_review.rs` sha256:65cd8e31b0e9c8640b88449d161b655cfb6d5911ff91ce4784e68f234cec1805

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-05 Stage 3: fail — review r1: F1, F6 to fix
- 2026-12-05 Stage 2: pass
- 2026-12-06 Stage 3: fail — review r2: R2-1 (D1 a, product lead 2026-12-05), R2-2 to fix; round 3 allowed by Danh
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass — review r3 PASS; fixing R3-4, R3-7, R3-8 (low/medium bugs), closed by verify without another round
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass — review r3 PASS (round allowed by the product lead); R3-4, R3-7, R3-8 fixed and closed by verify

## Deviations
- 2026-12-05 red step: What: the new API was stubbed as no-ops (empty bodies, empty Vec) so the tests compile and fail by assertion. Why: a todo!() stub aborts the test process through the session's Drop. Effect: none on the shipped code.
- 2026-12-05 test-change crates/mt-engine/tests/session_replay.rs What: AC-001 waits for the second run's own Started and second TTS connection (the captions-only run opens one for its voice too); AC-005 checks the median of the samples heard instead of the peak; AC-001 checks that no line was read instead of nothing at all. Why: the test stopped the third run before it started (wrong wait), the peak measured resampling ring, and the captions-only run may read its own sentence. Effect: same behaviours, checked without the race.
- 2026-12-05 test-change crates/mt-engine/tests/session_diagnostics.rs What: cargo fmt layout, the event sink made poison-tolerant, and the wait loop's message built before its assert. Why: a failing assert held the events lock, poisoning it, and the session's thread then panicked again and aborted the test process. Effect: same assertions.
- 2026-12-05 test-change crates/mt-dsp/tests/player.rs What: player_max_speed_changed_live now changes the speed while the player plays (from its played hook) and checks each sentence's tempo. Why: review r1 F6, setting it before playing did not prove it is read per sentence. Effect: AC-005 proved as written.
- 2026-12-05 crates/mt-engine/tests/session_replay_review.rs What: new test file for review r1 F1 (every line answered by replayed, also when its run stopped while it was read; seen failing before the fix). Why: review fix, test first. Effect: replay_emit sends replayed straight to on_event, as Python's _replay_emit; the other replay events still stop at stopped (Decisions row 3 holds for them).
- 2026-12-05 docs/sdlc/changes/2026-12-05-m-session-replay.md crates/mt-dsp/tests/player_live.rs What: AC-005's player row now names player_live.rs › player_max_speed_read_at_each_sentence (the speed changed between sentences of one player, review r1 F6), listed first; player.rs is back as locked (player_max_speed_changed_live kept). Why: verify.py keeps one red-at-Base record per AC, the last row's, so an AC with two changed locked files cannot pass the lock; the new file is not locked. Effect: AC-005 proved per sentence as written; no AC text changed.
- 2026-12-05 docs/sdlc/changes/2026-12-05-m-session-replay.md What: AC-005's rows back in their first order (session_replay first, player_live second). Why: red --at reads only an AC's first row, so the locked session_replay.rs must be first. Effect: none on what is tested.
- 2026-12-06 Base What: Base moved from 4467328 to 9019272 (origin/main merged into the branch, conflict in run.rs resolved: main's removal of warm_soxr kept, the replay helpers kept; Tts::new takes ctx.api_key.expose() after SEC-001). Why: A2-6 continues PR #42 on current main (merge, no rebase). Effect: the diff against Base is this change's own again; the anchor change is for the coordinator to report to the product lead.
- 2026-12-06 docs/sdlc/changes/2026-12-05-m-session-replay.md crates/mt-engine/tests/session_replay_review.rs What: the must-never-break line now excepts replayed (every line asked for is answered once, also after its run's stopped), Decisions row 3 says so and two rows record the routing and the class; AC-007 added with session_replay_review.rs as its tests (one per cell: read alone or through the running worker x waiting or being read x stop or shutdown; the rig takes the TTS delay), red recorded for AC-007. Why: product lead's decision D1 (a) of 2026-12-05 (handoff dot-a2.md, A2-6) for review r2 R2-1 and R2-2. Effect: the two existing tests unchanged; four new cells failed before the fix (worker read at stop and at shutdown, read alone at shutdown, waiting alone at shutdown); the two worker-waiting cells and waiting-alone-at-stop already passed (retire answered before stopped; replay_emit routes to on_event).
- 2026-12-06 crates/mt-engine/src/soniox/speak.rs crates/mt-engine/src/session/run.rs What: new export mt_engine::soniox::speak::Replayers::replay_until_ended (AC-007; the Public Surface gains it; SPEAK_STOPPED becomes pub(crate)); the session keeps the lines asked for (Answers) and answers each once, by whoever reads it or, when its reader ends without answering (the worker stopped mid-read, the session shut down), 'Chiều Nói đã dừng trước khi kịp đọc.'. Why: R2-2 by decision D1 (a); a first try answered the cut line inside speak's worker and broke soniox_relay.rs a_line_waiting_when_the_stt_connection_fails (speak() keeps Python's behaviour: the line being read is cut), so speak() is unchanged and the session answers instead. Effect: speak()'s events and tests unchanged; Session's replayed is never doubled nor lost.
- 2026-12-06 test-change crates/mt-engine/tests/session_replay.rs crates/mt-engine/tests/session_diagnostics.rs What: no change in this round; their red records (AC-001 to AC-006) were re-run with red --at 9019272. Why: the local verify record (.sdlc/.work, not committed) had been overwritten by other features since round 2, and Base moved with the merge. Effect: each still fails at the new Base.
- 2026-12-06 red step AC-001 to AC-006 What: re-recorded with verify.py red while the four source files of the change (run.rs, speak.rs, session.rs, player.rs) were put back to Base 9019272, then restored byte for byte. Why: the local verify record had lost the round-1 red runs (overwritten by other features); the tests were unchanged. Effect: each AC's test seen failing without the feature (it does not compile there, as at red --at), then passing with it.
- 2026-12-06 test-change crates/mt-engine/tests/session_replay_review.rs What: the 300 ms wait for the hand-over (handed_over) removed, and the comments say the behaviour instead of citing AC-007 and D1. Why: review r3 R3-7 (a sleep is a flaky wait) and R3-8 (code style); Session::replay now hands a line to the running worker before it returns, so there is nothing to wait for. Effect: same assertions.
- 2026-12-06 crates/mt-engine/src/session/run.rs crates/mt-engine/src/soniox/speak.rs What: review r3 fixes without another round: R3-7 Session::replay hands the line to a running worker in the caller's thread (no event is said there) and spawns only the wait and any event; R3-4 the wait also ends when the line is answered (a oneshot per asked line), so no task is parked for the rest of the run; R3-2's part: replay_until_ended sends under the Replayers lock; R3-8 the Answers comment no longer cites D1. Why: review r3. Effect: closed by verify.

## Open questions
-

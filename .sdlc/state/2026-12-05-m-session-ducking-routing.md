# 2026-12-05-m-session-ducking-routing
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-session-ducking-routing.md   (this feature's record for people)
Track: M   (sized up because: C35's second half (C35a split it off): two app-level controllers, Session::speaking and their tests; footprint: 6 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: f1fd45f
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f1fd45f tree 55585c41aa769bcc2a49dd0ac2c4404ab0bef8a2
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python reference: app.py _original_match/_update_original (2140-2185), plan() gain (1800-1806), _routing_wanted/_update_routing/_route_done Listen job (2187-2268), App.__init__ recover (592-606), quit restore (3420-3432); mt/session.py speaking (578)
- Backups are the platform's: AppVolume/AppRouter back up before each change (C23 trait docs); the controllers only call apply/restore/route/recover, so the 'write backup, then change' order is unchanged
- Python's 0.0 'never yet' timestamps against time.monotonic() become None (a passed-in clock may start near 0)

## Tasks
1. **Original: turn the meeting down / back, cable level, capture gain** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/session/original.rs`, `crates/mt-engine/src/session.rs`, `crates/mt-engine/tests/session_apps.rs`
2. **Routing: apps into the cable and back** — AC-008 AC-009
   - Files: `crates/mt-engine/src/session/routing.rs`, `crates/mt-engine/tests/session_apps.rs`
3. **Session::speaking** — AC-010
   - Files: `crates/mt-engine/src/session/run.rs`, `crates/mt-engine/tests/session_speaking.rs`
4. **Change record** — AC-011
   - Files: `docs/sdlc/changes/2026-12-05-m-session-ducking-routing.md`

## Public Surface
- export `mt_engine::session::Original` — AC-001
- export `mt_engine::session::Listening` — AC-001
- export `mt_engine::session::listen_gain` — AC-007
- export `mt_engine::session::Routing` — AC-008
- export `mt_engine::session::Session::speaking` — AC-010

## Test lock
- `crates/mt-engine/tests/session_apps.rs` sha256:72e177be64eec779dad058dc9675985e8195c11389113197510a4a06f2e29589
- `crates/mt-engine/tests/session_speaking.rs` sha256:a33d1f3f7b61ddff0cf982d57f693afd663ba4de1b20ce57bd130b17c6bfc70e

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none: Original, Listening, listen_gain, Routing, Session::speaking), not asked: low risk
- 2026-12-05 Stage 3: fail — review r1: F1, F3 bugs to fix
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass — review r2 PASS; fixing R2-3 (medium test race) without another round
- 2026-12-05 verify after R2-3: run 1 red in the Python tests (log tail only), full test rerun red only at test_passthrough (known clock flake, tests/app_test.py), verify run 3 PASS
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change crates/mt-engine/tests/session_apps.rs What: app_source_turns_down_that_app expects Teams' new pid at the program's own volume (0.8), then 0.8x0.3, instead of 1.0 then 0.3. Why: the mixer (FakeVolume, as volume.OriginalVolume) keeps one original per program, so a new session of a lowered program gets the program's volume; the test was wrong, not weakened.
- 2026-12-05 test-change crates/mt-engine/tests/session_apps.rs crates/mt-engine/tests/session_speaking.rs What: cargo fmt layout only. Why: lint runs cargo fmt --check.
- 2026-12-05 test-change crates/mt-engine/tests/session_apps.rs crates/mt-engine/tests/session_speaking.rs What: a type alias for the ways-out table (clippy type_complexity); session_speaking re-locked after cargo fmt. Why: lint (clippy -D warnings, fmt --check); no assertion changed.
- 2026-12-05 test-change crates/mt-engine/tests/session_speaking.rs What: cargo fmt layout only. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-05 test-change crates/mt-engine/tests/session_apps.rs What: capture_gain_undoes_the_turning_down takes the level from Original::level() and checks the gain does not wait on the mixer's lock (review F1). Why: listen_gain no longer locks the mixer for every chunk; no assertion weakened.
- 2026-12-05 test-change crates/mt-engine/tests/session_speaking.rs What: added speaking_through_a_restart (review F3). Why: speaking stays true while the old run's voice still plays through a restart, as Python's players.
- 2026-12-05 crates/mt-engine/src/session/original.rs What: export Original::level() and listen_gain(level, input, capture) takes that level instead of the mixer. Why: review F1, the capture must not wait on the mixer's lock. Effect: Public Surface adds Original::level (AC-007).
- 2026-12-05 test-change crates/mt-engine/tests/session_speaking.rs What: the fake capture's read time is a parameter; speaking_through_a_restart reads every 300 ms so the old run stays open past the new start (review R2-3). Why: with 20 ms reads the old run's cleanup could clear the voice before the assertion (a race in the test, not the code).

## Open questions
-

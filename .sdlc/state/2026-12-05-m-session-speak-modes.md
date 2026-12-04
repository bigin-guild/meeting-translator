# 2026-12-05-m-session-speak-modes
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-session-speak-modes.md   (this feature's record for people)
Track: M   (sized up because: split: C36 holds three intents (run modes, echo guard, app-level routing/keys); this is C36a; footprint: 5 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 50c8b62
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 50c8b62 tree f1629b5087d9e8c7f390ac57443db9c11b63c475
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference: mt/session.py _run lines 668-872 at tag python-baseline-2026-12-03
- Repair (src/soniox.rs) is not Clone: its clock goes behind Arc<Mutex<..>> so each press gets the plan's repair
- C35a's test speak_modes_are_refused (tests/session_listen.rs) tests the refusal this change removes

## Tasks
1. **Speak modes in the run: own voice, push-to-talk per press, passthrough gate, recording** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/session/run.rs`
2. **Repair shared by every press** — AC-003
   - Files: `crates/mt-engine/src/soniox.rs`
3. **Tests; C35a's refusal test removed** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/tests/session_speak.rs`, `crates/mt-engine/tests/session_listen.rs`
4. **Change file** — AC-008
   - Files: `docs/sdlc/changes/2026-12-05-m-session-speak-modes.md`

## Public Surface
- export `Repair: Clone` — AC-003

## Test lock
- `crates/mt-engine/tests/session_speak.rs` sha256:22126c093c5c3c9ba6659629db29827782911436099f64aa6170f97478e3031f

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 verify run 1 FAIL only at mt-platform tests/process_reader.rs (untouched crate; 3 isolated reruns pass: flake); run 2 PASS
- 2026-12-05 review: ran code (Public Surface: Repair Clone; 250+ added lines), not asked: low risk
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: fail — review r1: F1, F2 to fix
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass — review r2 PASS; fixing low R2-2 (test), R2-4
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change crates/mt-engine/tests/session_speak.rs What: Key::press waits 0.6 s after release; cargo fmt. Why: a press within the 0.3 s tail of the previous one joins its utterance (as Python's on_demand), so the test's back-to-back presses were one press. Effect: none on the code
- 2026-12-05 crates/mt-engine/tests/session_listen.rs What: C35a's speak_modes_are_refused removed (and its AtomicBool import). Why: it checked the refusal of push-to-talk and real-voice plans that this change replaces with the modes themselves (C35a's Decisions: removed by C36). Effect: AC-009 of C35a no longer holds by design
- 2026-12-05 crates/mt-engine/src/soniox.rs What: Repair derives Clone, its clock behind Arc<Mutex<..>>. Why: every press builds its own speak with the plan's repair, as Python. Effect: Repair::new unchanged
- 2026-12-05 crates/mt-engine/src/session/run.rs What: F2 fixed with a Counted guard that lowers translating.n on drop; no failing test first. Why: a dropped press only happens when the run itself ends, so the counter's value after it cannot be observed from outside (checked by reading). F1 not changed: decided as Python's flaw (Q8): app.py writes live.langs from the Tk thread while the loop thread reads it in one() and again in speak(), so Python has the same window between the two reads; ticket. Effect: none on behaviour seen by tests
- 2026-12-05 test-change crates/mt-engine/tests/session_speak.rs What: own_voice_off_while_the_key_is_held also checks your own voice comes back within 5 s after the press was read (R2-2). Why: covers the Counted fix of F2; seen failing with the decrement removed (5.6 s, 'did not come back'), passing with it. Effect: AC-006 test stronger

## Open questions
-

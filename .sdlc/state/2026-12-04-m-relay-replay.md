# 2026-12-04-m-relay-replay
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-relay-replay.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 090c8ba
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 090c8ba tree 0a39012ce55b153652b2edf3772c7c660f00067c
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/soniox.py:225-246 (_replay, replay_once), :772-863 (_Feed, _Gate, _Relay), :1026-1164 (speak: replay, worker say/lang items, stream base_ms, switched); unchanged since tag python-baseline-2026-12-03
- Golden: tests/golden/soniox_relay_golden.py imports soniox_speak_golden's fake pitch; steps gated on frames, after_said and finalized, never on time; frame counts recorded only when fixed by the script
- Risk low as C11/C15/C16: the API key is a caller's parameter passed to the existing clients

## Tasks
1. **Relay, replayers, replay and replay_once in speak** — AC-001 AC-005 AC-006
   - Files: `crates/mt-engine/src/soniox/speak.rs`
2. **Rust parity and failure tests; C16 test updated for the new signatures** — AC-001 AC-005 AC-006
   - Files: `crates/mt-engine/tests/soniox_relay.rs`, `crates/mt-engine/tests/soniox_speak.rs`
3. **Python golden harness, corpus and golden** — AC-002 AC-003 AC-004
   - Files: `tests/golden/soniox_relay_golden.py`, `tests/golden/soniox_relay_cases.json`, `tests/golden/soniox_relay.json`, `tests/golden_test.py`
4. **Docs** — AC-001
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`

## Public Surface
- export `mt_engine::soniox::speak::{Replayers, Line, ReplayOnce, replay_once, Clock}` — AC-001
- export `mt_engine::soniox::speak::Live::langs, Speak::replayers, GenderSource::restart, speak(stt_meter factory)` — AC-001

## Test lock
- `crates/mt-engine/tests/soniox_relay.rs` sha256:cd80efaa81a4ef0d2033079ab62a62056aba386ff0dc52c077711299e15347e5
- `tests/golden_test.py` sha256:c5e857c7d5cd0ee56e05c87624bf8e92716f9178d497b9f0839615204814f4a0

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface lists the speak exports), not asked: low risk; security not fired (risk low, no areas.sensitive path, key only passed to C11/C15 clients)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 red step What: the implementation (speak.rs), the C16 test's signature updates (soniox_speak.rs), the golden harness and the golden were written before the red step, to prove the golden stable on Python and Rust first; the red run took them out of the tree and put them back unchanged after. Why: the golden's shape (per-connection scripts, which frame counts are fixed) had to be proven deterministic first, as in C16. Effect: every AC was seen failing for the missing code, then passing.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_relay.rs What: two tests added, a voice that panics leaves no line taker behind (review F1/F4) and a switch back to the first languages asks with the caller's hints again (F3); no existing assertion changed. Why: review round 1 bugs, each test seen failing before its fix.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_relay.rs What: a test added, a line waiting when the voice panics is answered that the voice stopped (review round 2 R2-F4); seen failing with the worker's Drop emptied. Why: the round-1 panic test did not check the waiting line. R2-F1 (no emit while unwinding) has no test: a second panic during unwinding aborts the test process.
- 2026-12-04 crates/mt-engine/src/soniox/speak.rs What: the worker catches a panic of its loop (catch_unwind), answers the waiting lines, closes the TTS connection, then resumes the panic; Drop only stops taking lines while unwinding. Why: R2-F1's fix (no emit while unwinding) made the R2-F4 test fail: the worker is dropped while the thread unwinds. Effect: Python's finally order kept on a panic, no emit during unwinding.

## Open questions
-

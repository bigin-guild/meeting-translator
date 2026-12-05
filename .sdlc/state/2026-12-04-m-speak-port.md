# 2026-12-04-m-speak-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-speak-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: f409f6a
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f409f6a tree a7f22d5bb8f1cedbf3c27edc202fde099e44fc86
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/soniox.py:772-810 (_Feed, _Gate), :881-1164 (speak: tap, heard, report, pick, worker); unchanged since tag python-baseline-2026-12-03
- Golden: tests/golden/soniox_speak_golden.py patches STT_URL, TTS_URL, usage, pitch; steps gated on after (audio frames) and after_said (TTS streams answered), never on time; STT-side and voice events kept as two lists
- Fake pitch source: flush() measures nothing, so every pitch event is STT-side and deterministic
- Risk low as C11/C15: the API key is a caller's parameter passed to the existing clients

## Tasks
1. **speak() port, Feed, Gate, GenderSource** — AC-001 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/src/soniox.rs`
2. **Rust parity and failure tests** — AC-001 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/tests/soniox_speak.rs`
3. **Python golden harness, corpus and golden** — AC-002 AC-003 AC-004
   - Files: `tests/golden/soniox_speak_golden.py`, `tests/golden/soniox_speak_cases.json`, `tests/golden/soniox_speak.json`, `tests/golden_test.py`
4. **Docs** — AC-001
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`

## Public Surface
- export `mt_engine::soniox::speak::speak` — AC-001
- export `mt_engine::soniox::speak::{Speak, Live, Flush, SpeakError, GenderSource, PitchStats, SentencePitch, Emit, PITCH_LOG_STEP_HZ}` — AC-001
- export `mt_engine::soniox::speak::{Feed, Gate}` — AC-005

## Test lock
- `crates/mt-engine/tests/soniox_speak.rs` sha256:124b0a19cd43ef04a85298234309244103cd9cb4a069c32be72f8f320d8b9467
- `tests/golden_test.py` sha256:40896d94e992b454046d6baba6a11998fb205e7965d75ce357d4f87e8afc7168

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface lists the speak exports), not asked: low risk; security not fired (risk low, no areas.sensitive path, key only passed to C11/C15 clients)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 red step What: the implementation, golden harness and golden were written before the red step (to design the deterministic golden), so the red run took them out of the tree (speak.rs and its mod line, soniox_speak_golden.py, soniox_speak.json) and put them back unchanged after. Why: the golden's shape had to be proven stable on Python first. Effect: every AC was seen failing for the missing code, then passing.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_speak.rs What: cargo fmt reformatted it after the red step. Why: lint runs cargo fmt --check; no assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_speak.rs What: AC-006's pending text shortened below min_chunk (idle flush, not the 0.15 s burst flush) and a per-step wait shorter than the session timeout. Why: review round 1 F2 (timing-dependent test) and F3 (a stuck step was not named).
- 2026-12-04 test-change tests/golden_test.py What: the drift test asserts the one order of added cases; the bad-corpus test checks the error names only the wrong field. Why: review round 1 F5 and F4 (the harness listed valid optional fields as unknown or missing).
- 2026-12-04 test-change tests/golden_test.py and crates/mt-engine/tests/soniox_speak.rs What: the bad-corpus test checks which fields each error names (unknown, missing, pitch, step without send) with an else branch each, and refuses non-list or float hz and a non-bool settled; the fake STT server's steps share one deadline. Why: review round 2 R2-F2, R2-F3, R2-F4, R2-F6 (the new checks failed first).

## Open questions
-

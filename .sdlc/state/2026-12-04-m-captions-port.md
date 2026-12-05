# 2026-12-04-m-captions-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-captions-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 78c881e
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 78c881e tree ff7f1912d067dba5004f6e0aefcc40a333ed0320
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Clock: Captions.feed and Paragraphs.feed set updated = time.monotonic() (mt/captions.py:130, :290); Rust takes now
- Paragraphs.waiting is an object reference that outlives deque eviction (mt/captions.py:217, :253-260)
- SentenceBuffer, words, strip already ported: crates/mt-core/src/text.rs

## Tasks
1. **Caption model in Rust** — AC-001 AC-002
   - Files: `crates/mt-core/src/captions.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/tests/golden_captions.rs`
2. **Golden corpus, script and checks** — AC-003 AC-004 AC-005 AC-006
   - Files: `tests/golden/captions_cases.json`, `tests/golden/captions_golden.py`, `tests/golden/captions.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-captions-port.md`

## Public Surface
- export `mt_core::captions::speaker_name` — AC-001
- export `mt_core::captions::Captions` — AC-002
- export `mt_core::captions::Paragraphs` — AC-002
- export `mt_core::captions::Line` — AC-002
- export `mt_core::captions::Paragraph` — AC-002
- export `mt_core::captions::Stream` — AC-002

## Test lock
- `crates/mt-core/tests/golden_captions.rs` sha256:dccb3a4490aeded62d18b36345732fce5f7fc421a8931e8ec673555d188f71a2
- `tests/golden_test.py` sha256:79c86b66993cab9c1b62536338150030cb890e02fa114c50e8c2da3424f8e234

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — code review r1: F1-F3 to fix
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-core/tests/golden_captions.rs What: module comment names the event log type instead of change id C03. Why: review r1 F5 (code style). Effect: comment only
- 2026-12-04 test-change tests/golden_test.py What: caption_inputs reads events fed in loops over constants; live texts checked against single payloads (uncovered_texts); new test test_caption_inputs_reads_loops_and_checks_single_payloads. Why: review r1 F2, F3. Effect: AC-006 check stricter
- 2026-12-04 crates/mt-core/tests/captions_history.rs What: new test for lines(usize::MAX) with nobody speaking. Why: review r1 F1 (overflow). Effect: task 1 gains a test file

## Open questions
-

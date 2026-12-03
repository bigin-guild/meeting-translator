# 2026-12-04-m-transcript-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-transcript-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 2080bfe
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 2080bfe tree 8a5aeae76bff19631dbedb90dbd3fffc9ded7993
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Clock reads (11): mt/transcript.py:94,111 strftime; :159 time.time; :218 time+monotonic; :246 monotonic; :253 monotonic; :269 localtime; :286,:291 time.time
- Entry ids: module-level itertools.count at mt/transcript.py:36, shared by every Transcript of the run
- Python text-mode files: \n written as os.linesep, read back with universal newlines (mt/transcript.py:110,268,299,309)
- fillers::clean, text::strip, captions::speaker_name already ported in crates/mt-core/src

## Tasks
1. **Transcript in Rust** — AC-001 AC-006
   - Files: `crates/mt-core/src/transcript.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/tests/golden_transcript.rs`, `crates/mt-core/tests/transcript_io.rs`
2. **Golden corpus, script and checks** — AC-002 AC-003 AC-004 AC-005
   - Files: `tests/golden/transcript_cases.json`, `tests/golden/transcript_golden.py`, `tests/golden/transcript.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-transcript-port.md`

## Public Surface
- export `mt_core::transcript::Transcript` — AC-001
- export `mt_core::transcript::Clock` — AC-001
- export `mt_core::transcript::LocalTime` — AC-001
- export `mt_core::transcript::EntryIds` — AC-001
- export `mt_core::transcript::Item` — AC-001
- export `mt_core::transcript::ends_sentence` — AC-001
- export `mt_core::transcript::EchoCheck` — AC-001
- export `mt_core::transcript::Listener` — AC-006

## Test lock
- `crates/mt-core/tests/golden_transcript.rs` sha256:cd463e343ad7ea5da7bf6a7b9c4f41badb2a8d2fbb56915ebe4e17053ee4b6bf
- `crates/mt-core/tests/transcript_io.rs` sha256:9b2b8b2d14b2d9b063742819e747d491b090f968f9c34e2801db0c46265bfb0a
- `tests/golden_test.py` sha256:1ae8752b3734abefe24761a7419b2b9485f84a131f987365f9345c52ca0ab82e

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: fail — code review r1: F2 to fix (F6 style fixed in passing)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-core/tests/golden_transcript.rs What: cargo fmt layout only. Why: lint (cargo fmt --check). Effect: none
- 2026-12-04 test-change crates/mt-core/tests/transcript_io.rs What: cargo fmt layout only. Why: lint (cargo fmt --check). Effect: none
- 2026-12-04 test-change tests/golden_test.py What: test_transcript_bad_corpus_is_refused also refuses a carriage return in notes, asides and the title. Why: review r1 F2 (golden held on Windows only). Effect: AC-004 check stricter; corpus aside drops its \r
- 2026-12-04 knowledge/gotchas/python-rust-text-parity.md What: a bullet on files in Python's text mode. Why: Learn, the lesson behind review r1 F2. Effect: docs only

## Open questions
-

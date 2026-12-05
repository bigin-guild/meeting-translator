# 2026-12-04-s-voices-port
Status: done
Process: 3
Track: S   (footprint: 9 files)
Risk: low
Top model: opus
Base: 7ae2ee4
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 7ae2ee4 tree dcd1842ad1857e4d55f19e9e7301743637c951ef
Current: Stage 4 – Ship

## Tasks
1. **Golden script, corpus and checks for the voice choice** — AC-002 AC-003 AC-004 AC-005 AC-006
   - Files: `tests/golden/voices_golden.py`, `tests/golden/voices_cases.json`, `tests/golden/voices.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`
2. **mt_core::voices port and its golden test** — AC-001
   - Files: `crates/mt-core/src/voices.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/src/fillers.rs`, `crates/mt-core/tests/golden_voices.rs`

## Public Surface
- export `mt_core::voices` — AC-001

## Gate log
- 2026-12-04 Stage 1: pass
- 2026-12-04 Stage 2: pass — code review round 1 PASS, 4 low findings, 3 fixed, 1 Q8 ticket

## Deviations
-

## Open questions
-

# 2026-12-03-s-baseline-fixes
Status: done
Process: 3
Track: S   (footprint: 6 files)
Risk: low
Top model: opus
Base: 0168d67
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 0168d67 tree df9b90d008ad691532306b3f7b2f740d0bb8014a
Current: Stage 4 – Ship

## Tasks
1. **Drop unused store in endpoints()** — AC-003
   - Files: `mt/approute.py`
2. **Give the narrow overlay case room to grow on any display** — AC-001
   - Files: `tests/app_test.py`
3. **Shared runner naming failures with a pytest-style summary, used by all three test scripts** — AC-002
   - Files: `tests/runner.py`, `tests/app_test.py`, `tests/pace_test.py`, `tests/mock_test.py`, `knowledge/conventions/testing.md`

## Public Surface
- none

## Gate log
- 2026-12-03 Stage 1: pass
- 2026-12-03 Stage 2: pass — No review: low risk, no ui/sensitive path, no public surface

## Deviations
- 2026-12-03 tests/app_test.py What: added test_approute_lint_clean as AC-003's test Why: verify needs a test row per AC; the lint fix had none Effect: one more test

## Open questions
-

# 2026-12-06-s-m1-latency-compare
Status: done
Process: 3
Track: S   (footprint: 3 files)
Risk: low
Top model: opus
Base: 0fc2f8c
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 0fc2f8c tree 0b3feea6e6b6b9a9c511ca339a8c674fc58db531
Current: Stage 4 – Ship

## Tasks
1. **M1 latency compare tool and its tests** — AC-001 AC-002
   - Files: `tools/m1_latency.py`, `tests/app_test.py`
2. **Cách chạy M1 page** — AC-003
   - Files: `docs/parity/m1.md`

## Public Surface
- none

## Gate log
- 2026-12-06 Stage 1: pass
- 2026-12-06 Red step recorded with tools/m1_latency.py moved out of the tree: the tool was drafted before the record; both AC tests fail without it (ModuleNotFoundError)
- 2026-12-06 Stage 2: pass — no review: no trigger fired

## Deviations
- 2026-12-06 tools/m1_latency.py What: the tool's module functions M1Error, sentences, audio_starts, latencies, p90, compare, report and main are top-level names. Why: a script under tools/, imported by its tests in tests/app_test.py as tools/usage_report.py is; nothing else imports it. Effect: none outside the tool; no package export.
- 2026-12-06 docs/parity/python-tests.md What: two rows for the new tests, class drop-tool. Why: golden_test's test_python_test_map_matches_the_tests requires a row for every app_test test. Effect: the map stays complete; footprint 4 files.

## Open questions
-

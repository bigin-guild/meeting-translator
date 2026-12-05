# 2026-12-05-m-pricing-usage
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-pricing-usage.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 14 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 6f13795
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 6f13795 tree cb6d95c882e104656a3b49173434eed1c03a2237
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python behaviour: mt/pricing.py, mt/usage.py at python-baseline-2026-12-03; the golden (tests/golden/usage.json) is the spec for every edge
- pyjson::MAX_DEPTH (2997) holds for both files (cases deep-2996/2997, deep-line/deeper-line)
- Python 3.12 sum() of floats is Neumaier-compensated; rows sort is CPython binary insertion for n<64 on (cost,total) reversed

## Tasks
1. **Golden generator, corpus and Python checks** — AC-011 AC-012
   - Files: `tests/golden/usage_golden.py`, `tests/golden/usage_cases.json`, `tests/golden/usage.json`, `tests/golden_test.py`, `.claude/rules/tests-tools.md`
2. **Rust golden tests** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-core/tests/golden_usage.rs`
3. **Python value rules on Json (int, float, str, truthiness, sums, compare)** — AC-002 AC-003 AC-009
   - Files: `crates/mt-core/src/pyval.rs`, `crates/mt-core/src/pyjson.rs`, `crates/mt-core/src/settings.rs`, `crates/mt-core/src/lib.rs`
4. **pricing: defaults, template, load, find, cost, fromisoformat, fmt** — AC-001 AC-002 AC-003 AC-004 AC-010
   - Files: `crates/mt-core/src/pricing.rs`
5. **usage: conversions, record, Call, Meter, feature/retry, load, summarize, path** — AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-core/src/usage.rs`

## Public Surface
- export `mt_core::pricing (PRICES_DATE, USD_VND, Prices, Zone, LocalTime, write_template, fmt_usd, fmt_vnd, path_in, path)` — AC-001
- export `mt_core::usage (Clock, Counts, Call, Meter, record, record_in, load, summarize, feature, set_feature, retry, from_anthropic, from_openai, from_gemini, counts_json, path_in, path)` — AC-006
- export `mt_core::pyval::Num and pyjson::dumps_compact, settings::PyError variants UnicodeDecodeError, RuntimeError, Unsupported` — AC-002
- env `MT_USAGE_PATH` — AC-010
- env `MT_PRICES_PATH` — AC-010

## Test lock
- `crates/mt-core/tests/golden_usage.rs` sha256:c1fdab1c2070a9f8a97709fc2b9ca15415aa5e517382a21512336daca12d29e3
- `tests/golden_test.py` sha256:c6210b05f819f986a6206e5d3007366203892e80083c93f6ffafee1f9ede1ee3

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: fail
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: fail
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass

## Deviations
- 2026-12-06 test-change crates/mt-core/tests/golden_usage.rs What: scratch dir names sanitized to alphanumerics and '-', Python repr of inf/nan in the usd_vnd check, rustfmt layout. Why: case ids with quotes made invalid Windows paths, and Python prints inf not Infinity; no assertion weakened, every case still compared to the golden
- 2026-12-06 test-change crates/mt-core/tests/golden_usage.rs What: added price_bounds_past_i128_are_refused_not_misread. Why: review finding, a peak bound past i128 was read as off-peak instead of refused

## Open questions
-

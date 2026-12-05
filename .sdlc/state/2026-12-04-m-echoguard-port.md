# 2026-12-04-m-echoguard-port
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-echoguard-port.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 10 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 0d879dc
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 0d879dc tree 9ae9b3adc3db26216321e1282f9c8ad27c8c803d
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- mt/echoguard.py unchanged since tag python-baseline-2026-12-03; port it line by line (clock as now: f64 argument, 8 reads)
- Python \w and lower(): crates/mt-core/src/fillers.rs (newer!, lower) and the CJK range in crates/mt-core/src/text.rs:14; expose as pub(crate), do not change their behaviour
- EchoGate takes and returns mt_core::events::Event; text kinds src/same/dst; payload[:1].isspace() is text::is_space on the first char
- Golden JSON: python tests/golden_test.py --write echoguard python-baseline-2026-12-03

## Tasks
1. **Share Python's word class, lower() and CJK range** — AC-001
   - Files: `crates/mt-core/src/fillers.rs`, `crates/mt-core/src/text.rs`
2. **mt_core::echoguard: words, covered, Params, EchoGuard, Judge, EchoGate, Mode** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `crates/mt-core/src/echoguard.rs`, `crates/mt-core/src/lib.rs`
3. **Golden script, corpus and recorded golden** — AC-006 AC-007 AC-008
   - Files: `tests/golden/echoguard_golden.py`, `tests/golden/echoguard_cases.json`, `tests/golden/echoguard.json`, `tests/golden_test.py`
4. **Rust golden test** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `crates/mt-core/tests/golden_echoguard.rs`
5. **Golden module list in the test rules** — AC-006
   - Files: `.claude/rules/tests-tools.md`

## Public Surface
- export `mt_core::echoguard (words, covered, Span, Params, EchoGuard, Judge, EchoGate, Mode)` — AC-001

## Test lock
- `crates/mt-core/tests/golden_echoguard.rs` sha256:9cbe34d695b2a786fc8f15b5854f6c36a395c5fae564f94715e0e376f644128e
- `tests/golden_test.py` sha256:41e02e2f517b192aae04596d70d45bb877e1b8f3fd1e6eec029aa0eaa98b13e3

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code review (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — review r1: F3, F4 (test gaps) to fix; F1, F2, F5 fixed alongside
- 2026-12-04 verify after r1 fixes: run 1 failed only test_passthrough (known flaky, AssertionError: fades back in); rerun PASS
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — review r2 PASS; fixing R2-2 (low bug) test first
- 2026-12-04 R2-2 not confirmed: a test feeding NaN times passed before any fix (covered's filter b + pad > s and a - pad < e is false for NaN, and f64::max/min drop NaN, so no NaN reaches the sort); test removed, no code change
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-core/tests/golden_echoguard.rs What: cargo fmt rewrapped one line (guard_scripts_match_python_golden). Why: lint (cargo fmt --check) failed on the locked file; no assertion changed.
- 2026-12-04 test-change crates/mt-core/tests/golden_echoguard.rs What: AC-005 starts both threads at a barrier and checks every concurrent answer against the answers after each prefix of the feed, asking through Arc<EchoGuard> with Judge in scope; the probe implements the renamed Judge::judge. Why: review r1 F4 (concurrent answers were discarded) and F1 (trait method shadowed is_echo on Arc). Seen failing before the fix (E0061).
- 2026-12-04 test-change tests/golden_test.py What: bad-corpus cases for pause, level, audio, fin and language payloads; coverage asks for pause and fin during a hold and a drop and non-text events released by a pass. Why: review r1 F3 (the gate golden refused every non-text kind but speaker/endpoint/span, so their handling was never compared).
- 2026-12-04 crates/mt-core/src/echoguard.rs What: two public constants HOLD_S and SWITCH_WORDS (Python's EchoGate defaults) beyond the planned surface. Why: review r1 F2 (defaults unusable from the generic impl). Effect: two more exports of mt_core::echoguard.

## Open questions
-

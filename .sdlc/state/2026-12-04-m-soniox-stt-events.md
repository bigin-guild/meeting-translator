# 2026-12-04-m-soniox-stt-events
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-soniox-stt-events.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: f81dee6
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: f81dee6 tree 6c1df4fdf75c0a2fe347a08c3b9365daaed9564a
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/soniox.py:257-385 (_transcribe), :386-477 (_Mishear), :479-503 (_split_at_end, _report_tokens), :866-878 (_tail_span), :184-188 (language_hints); unchanged since tag python-baseline-2026-12-03
- Golden drives soniox.translate with soniox.connect/usage/time patched (tests/golden/soniox_golden.py); repair answers text/error/timeout; ms is 0 because the clock is fixed
- Python whitespace: mt_core::text::is_space/strip (made pub); Python round for ms: round_ties_even

## Tasks
1. **Golden corpus, script and Python checks** — AC-002 AC-003 AC-004
   - Files: `tests/golden/soniox_cases.json`, `tests/golden/soniox_golden.py`, `tests/golden/soniox.json`, `tests/golden_test.py`
2. **State machine in mt-engine** — AC-001 AC-005 AC-006
   - Files: `crates/mt-engine/src/soniox.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`, `crates/mt-core/src/text.rs`
3. **Rust tests, drop the smoke test** — AC-001 AC-005 AC-006
   - Files: `crates/mt-engine/tests/golden_soniox.rs`, `crates/mt-engine/tests/soniox_machine.rs`, `crates/mt-engine/tests/smoke.rs`
4. **Docs and rules** — AC-004
   - Files: `docs/parity/replay.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-soniox-stt-events.md`

## Public Surface
- export `mt_engine::soniox (Transcriber, Output, Repair, RepairRequest, RepairError, SttError, tail_span, language_hints, constants)` — AC-001
- export `mt_core::text::is_space, mt_core::text::strip` — AC-001
- dependency `mt-engine: mt-core (path), serde_json` — AC-001

## Test lock
- `crates/mt-engine/tests/golden_soniox.rs` sha256:b3e4757267ce848ca62eef9330050c772646b127a2d4123ecc1669f4678a85fe
- `crates/mt-engine/tests/soniox_machine.rs` sha256:44852cd3d6fdc6d1d3ee0d15c94a24bee6f42e681baacab968fd2a6c7778b439
- `tests/golden_test.py` sha256:46b31fbe33aea185bb7b573496460879a329dee01e2429a2634ef8cf923653e3

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface lists exports and a dependency), not asked: low risk
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/tests/golden_soniox.rs What: reformatted by cargo fmt (line wrapping only). Why: lint runs cargo fmt --all --check.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_machine.rs What: reformatted by cargo fmt (line wrapping only). Why: lint runs cargo fmt --all --check.
- 2026-12-04 tests/golden/soniox_cases.json What: added case from-test-split-at-end (the tokens 'a' and 'b' test_soniox_reports_times_per_utterance gives _split_at_end), and moved two times in py-space-and-float-times before the golden was first committed. Why: the AC-004 check found the missing texts; a mutation (trim for strip) passed the first py-space case. Effect: corpus only.
- 2026-12-04 test-change crates/mt-engine/tests/golden_soniox.rs What: return the cloned ops directly (clippy let_and_return). Why: lint runs clippy -D warnings.
- 2026-12-04 test-change tests/golden_test.py What: test_soniox_bad_corpus_is_refused also refuses a repair asked twice more than it has answers. Why: review r1 F1 (the sentinel let a second extra request through).
- 2026-12-04 test-change crates/mt-engine/tests/soniox_machine.rs What: new test a_gap_past_i64_is_a_pause_not_an_error. Why: review r1 F2 (an overflow error after outputs were emitted).

## Open questions
-

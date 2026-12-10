# 2026-12-10-m-ai-helpers
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-10-m-ai-helpers.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 16 files)
Risk: high   (secrets and meeting content: reads API keys, sends meeting text to AI providers (areas.sensitive mt/llm.py's port; precedent C31, U0))
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-10
Base: 9878657
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 1 – Define

## Stages
- [ ] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, one part, after the product lead approves the plan

## Handoff
- C10 Repair::call spawns a thread per repair and cuts at MISHEAR_TIMEOUT_S 2.0 (crates/mt-engine/src/soniox.rs:117-160); RepairFn is blocking: build a current-thread tokio runtime inside it
- usage::feature guard is per thread and !Send (crates/mt-core/src/usage.rs:45): set it on the thread that polls the call
- fake LLM server and env/clock helpers: crates/mt-engine/tests/llm_fake/mod.rs (script steps json/sse/delay/status)
- WAV writer as Python wave: crates/mt-engine/src/session/record.rs Wav (make pub(crate))
- Python lower per char with Unicode 15 rules: crates/mt-core/src/fillers.rs lower/newer; casefold table = 297 chars where Python 3.12 casefold != lower
- Python sources: git show python-baseline-2026-12-03:mt/{summary,linetrans,mishear}.py; app.py _mishear_fix (1820) and _mishear_save (1829); tests/app_test.py test_linetrans 1269, test_summary_* 1474/1526, test_mishear 3358, test_mishear_prompt 3441, test_mishear_saved_only_when_asked 3493

## Tasks
1. **casefold in mt-core** — AC-002
   - Files: `crates/mt-core/src/text.rs`, `crates/mt-core/src/fillers.rs`
2. **golden ai module** — AC-001 AC-002 AC-003 AC-004 AC-005
   - Files: `tests/golden/ai_golden.py`, `tests/golden/ai_cases.json`, `tests/golden/ai.json`, `tests/golden_test.py`
3. **summary, linetrans, mishear modules and repair/save glue** — AC-001 AC-002 AC-003 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-engine/src/lib.rs`, `crates/mt-engine/src/summary.rs`, `crates/mt-engine/src/linetrans.rs`, `crates/mt-engine/src/mishear.rs`, `crates/mt-engine/src/session/record.rs`, `crates/mt-engine/src/session.rs`
4. **Rust tests** — AC-001 AC-002 AC-003 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-engine/tests/golden_ai.rs`, `crates/mt-engine/tests/ai_python.rs`, `crates/mt-engine/tests/ai_key_not_logged.rs`, `crates/mt-engine/tests/llm_fake/mod.rs`
5. **parity docs** — AC-004
   - Files: `docs/parity/protocol.md`, `docs/parity/python-tests.md`

## Public Surface
- export `mt_core::text::casefold` — AC-002
- export `mt_engine::summary::{SYSTEM, MODEL, summarize}` — AC-001
- export `mt_engine::linetrans::{TIMEOUT, REPLAY_ORDER, SYSTEM, ready_text, source_text, reference, terms_in, pick, translate_line}` — AC-001
- export `mt_engine::mishear::{TIMEOUT, FAST_ORDER, LANG_EN, SYSTEM, pick, prompt, fix, repair, save}` — AC-008

## Gate log
- (oldest first: each new line goes at the bottom of this list)

## Deviations
-

## Open questions
-

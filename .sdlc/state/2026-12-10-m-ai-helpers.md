# 2026-12-10-m-ai-helpers
Status: done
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
Verified: 83d267e tree 3608f08fc1a8e02ae7789a0f0d9c51dd1ad54946
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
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

## Test lock
- `crates/mt-engine/tests/ai_key_not_logged.rs` sha256:2062a41e9bd8895f8d19fb62ef944b6666bdedea2da6d50fc75ce482f893eab3
- `crates/mt-engine/tests/ai_python.rs` sha256:be096d2c3330a85ede394ae4ffca1f3971914d9540a4e67fe60edd46e7032d90
- `crates/mt-engine/tests/golden_ai.rs` sha256:aed117b2ada756c931e67f08e15abbcfcac43aebf9a3ad9177dc2eb3b3d7ebd1
- `tests/golden_test.py` sha256:935d9244a7b483fd74b02e59908b66cd9e77d1c8a6e394cae9623c9e469eb8ae

## Gate log
- 2026-12-10 2026-12-10 Danh duyệt plan (Approve plan -> Approve, qua coordinator) và nhận Q1 (lời io::Error, ticket Q8), Q2 (S5, S6 giữ như Python) như đề xuất
- 2026-12-10 Stage 1: pass — plan approved by Danh 2026-12-10 (Approve plan)
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 3: pass

## Deviations
- 2026-12-10 test-change crates/mt-engine/tests/ai_key_not_logged.rs What: bỏ import thừa ApiKey, thay script.repeat(3) (Value không Copy) bằng concat, cargo fmt Why: test chưa biên dịch được ở lần red; assert không đổi
- 2026-12-10 test-change crates/mt-engine/tests/ai_python.rs What: chỉ cargo fmt định dạng lại Why: lint cargo fmt --check; không đổi assert
- 2026-12-10 test-change crates/mt-engine/tests/golden_ai.rs What: chỉ cargo fmt định dạng lại Why: lint cargo fmt --check; không đổi assert
- 2026-12-10 test-change crates/mt-engine/tests/ai_python.rs What: mishear_gives_up_after_two_seconds chờ (tối đa 5 s) dòng usage của lời gọi bị bỏ lại rồi mới kết thúc, và khẳng định nó được đếm là mishear; thư mục tạm của test (ai_python temp_dir, llm_fake UsageFile) thêm đồng hồ ns vào tên Why: AC-007 đỏ một lần trong verify: lời gọi bị bỏ ở 2 s ghi usage sau khi test xoá thư mục, Windows dùng lại PID nên tiến trình test sau mở đúng file cũ (4 thư mục rác đều chứa đúng dòng đó); chỉ thêm assert, không nới assert nào
- 2026-12-10 test-change crates/mt-engine/tests/ai_python.rs What: thêm interleaved_calls_keep_their_own_feature (CR-1, đỏ trước khi sửa: [mishear, listen, line_replay]) và a_key_that_is_not_unicode_is_passed_over (CR-2, viết sau khi sửa) Why: review vòng 1; không đổi assert cũ
- 2026-12-10 public-surface mt_engine::mishear::SharedEnv What: type alias Arc<dyn Fn(&str)->Option<OsString>+Send+Sync>, tham số env của mishear::repair Why: CR-4 vòng 1, plan chưa ghi; là một phần chữ ký của repair (đã có trong Public Surface)

## Open questions
-

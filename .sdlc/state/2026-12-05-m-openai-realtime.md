# 2026-12-05-m-openai-realtime
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-openai-realtime.md   (this feature's record for people)
Track: M   (sized up because: footprint about 12 files (handoff suggested S); footprint: 12 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 4467328
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 4467328 tree 732e3ae451e5fb0b9d8fb4d47993607cd7640f4b
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/openai_rt.py (whole file, 87 lines), unchanged since tag python-baseline-2026-12-03; main.py:100-122 is its only caller
- Golden harness probed 5 runs identical; audio-source-fails loses the error and ends with endpoint (as C11)
- API key is a parameter only (rule 10); never log key, header or env (SEC-001 from C11)
- Feature openai on mt-engine, self dev-dependency turns it on for tests; apps/cli turns it on in C39

## Tasks
1. **Golden corpus, harness and Python checks** — AC-002 AC-003 AC-004 AC-005
   - Files: `tests/golden/openai_rt_cases.json`, `tests/golden/openai_rt_golden.py`, `tests/golden/openai_rt.json`, `tests/golden_test.py`
2. **OpenAI realtime engine in mt-engine behind feature openai** — AC-001 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-engine/src/openai_rt.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/src/soniox/client.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`
3. **Rust tests against a fake server** — AC-001 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-engine/tests/openai_rt.rs`, `crates/mt-engine/tests/openai_rt_env.rs`, `crates/mt-engine/tests/openai_rt_boundary.rs`
4. **Docs and rules** — AC-002
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-05-m-openai-realtime.md`

## Public Surface
- export `mt_engine::openai_rt::translate` — AC-001
- export `mt_engine::openai_rt::{Server, Options, Error, AudioError, URL, TRANSCRIBE_MODEL, IN_RATE, OUT_RATE, DRAIN}` — AC-006
- config `mt-engine feature openai` — AC-008
- env `OPENAI_RT_URL, OPENAI_RT_TRANSCRIBE_MODEL` — AC-006
- dependency `base64 (optional, mt-engine)` — AC-001

## Test lock
- `crates/mt-engine/tests/openai_rt.rs` sha256:f7ef383d4ba82b324cf7688aab844040707754740db2401b74856b329139d1ec
- `crates/mt-engine/tests/openai_rt_boundary.rs` sha256:b5d8416803a9a5b2e0a538193080b919ef80ef9cc23614f49802bcdf274f0f85
- `crates/mt-engine/tests/openai_rt_env.rs` sha256:ac71085ee52e4c8df7ebe8cc02262b251c1577b215c5e8f495600a9829b6a441
- `tests/golden_test.py` sha256:58bdc43696da5ef4d1d4baf2d097f67f9dcce14647c2fb2eb484afb32620617f

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 verify run 1 red only at test_passthrough (known flaky, tests/app_test.py); full test rerun red again at test_passthrough; verify run 3 PASS
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change tests/golden_test.py What: fixed an escaped newline in test_openai_rt_golden_matches_python that the generating script wrote as a real line break. Why: the first red run failed on a SyntaxError, not on the missing harness; re-red at Base.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt.rs, openai_rt_env.rs, openai_rt_boundary.rs What: cargo fmt only. Why: lint runs cargo fmt --all --check.
- 2026-12-05 crates/mt-engine/src/soniox.rs What: truthy() made pub(crate). Why: openai_rt reads an error field with Python's truth value. Effect: visibility only.
- 2026-12-05 tests/golden/openai_rt_cases.json What: mock_test runs use 960-byte chunks, not 9600. Why: the golden fell from 151 KB to 42 KB; the scripts trigger by frame count, not by bytes.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt.rs What: cargo fmt only (line wrapping). Why: lint runs cargo fmt --all --check.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt_env.rs What: cargo fmt only (line wrapping). Why: lint runs cargo fmt --all --check.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt_boundary.rs What: cargo fmt only (line wrapping). Why: lint runs cargo fmt --all --check.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt.rs What: the unreachable URL is 127.0.0.1:1, not a port freed from a listener. Why: review F8, a parallel test could take the freed port.
- 2026-12-05 test-change crates/mt-engine/tests/openai_rt_boundary.rs What: any non-comment mention of openai counts (other members, other features incl. a multi-line default, mt-engine dependencies). Why: review F2, the literal "openai" check could be bypassed.
- 2026-12-05 test-change tests/golden_test.py What: bad-corpus cases for a float or bool after, a float close and drop false. Why: review F7, the Python and Rust fake servers must read a script the same way.
- 2026-12-05 crates/mt-engine/tests/openai_rt_review.rs What: new test file for review round 1 (F3 frames tungstenite rejects, F4 Python's lenient base64, F5 null delta), seen failing before the fix. Why: fixes are test first. Effect: covers AC-009 and AC-001's parity edges.
- 2026-12-05 crates/mt-engine/tests/openai_rt_review.rs What: round 2 cases (non-ASCII base64, a reset after the handshake) and an expect(deprecated) on tokio's set_linger. Why: R2-1, R2-2 fixed test first; a zero linger is the only way to send a reset. Effect: none on product code.

## Open questions
-

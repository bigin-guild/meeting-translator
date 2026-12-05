# 2026-12-05-m-session-speak-app
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-session-speak-app.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 6 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: ffd1f7b
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: ffd1f7b tree ac7bb7e9499b696c9507932e9b38dc834e2c6a30
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python reference: app.py at tag python-baseline-2026-12-03, mic_router 600-606, _mic_routing_wanted 2196, _update_routing 2207, _route_done 2249, _idle_voice_target 2826, pick_speak_lang 2395, set_dir 2040
- Platform::passthrough (run.rs) is the crate-internal opener IdleVoice uses

## Tasks
1. **MicRouting and IdleVoice** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-008
   - Files: `crates/mt-engine/src/session/mic.rs`, `crates/mt-engine/src/session/run.rs`, `crates/mt-engine/src/session.rs`, `crates/mt-engine/tests/session_mic.rs`
2. **Language key** — AC-006 AC-007
   - Files: `crates/mt-engine/src/session/lang_key.rs`, `crates/mt-engine/tests/session_switch.rs`

## Public Surface
- export `mt_engine::session::MicRouting` — AC-001
- export `mt_engine::session::IdleVoice` — AC-004
- export `mt_engine::session::Speaking` — AC-001
- export `mt_engine::session::pick_speak_lang` — AC-006
- export `mt_engine::session::LangPick` — AC-006
- export `mt_engine::session::LangSwitch` — AC-006
- export `mt_engine::session::LANG_NAMES` — AC-006

## Test lock
- `crates/mt-engine/tests/session_mic.rs` sha256:47686867bb641f15441980698f01d0a5dac096192fae021ef1c1501a7b8d7da3
- `crates/mt-engine/tests/session_switch.rs` sha256:a2418828b45ec60f62cdec99ac6152e9d0e682e974c9cfca6ede0aeb93c0565e

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change crates/mt-engine/tests/session_switch.rs What: waits for Session::running(Speak) to turn false after the stopped event instead of asserting it at once. Why: a run says stopped just before its task ends, so the old assertion raced. Effect: none on what is checked.

## Open questions
-

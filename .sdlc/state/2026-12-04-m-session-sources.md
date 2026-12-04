# 2026-12-04-m-session-sources
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-session-sources.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 8eae2c3
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 8eae2c3 tree f1b7bc7237ba2592f92e98877acfe4ee1c73eddb
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/session.py lines 76-162 and 252-536 at tag python-baseline-2026-12-03 (unchanged on main); silence hint app.py SILENT_LEVEL/SILENT_HINT_S/_silence_check (lines 40-41, 2965-2990, 3110-3120)
- own_voice_off/Translating/TRANSLATE_WAIT_S/amplify already in mt-dsp (C12); Relay/AppVolume/FakeVolume/FakeAudio in mt-platform (C23-C30)
- Python's async generators start their body at the first pull: initialise 'last' clocks lazily at the first poll

## Tasks
1. **Wrappers over the audio stream** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/session/sources.rs`, `crates/mt-engine/tests/session_sources.rs`, `crates/mt-dsp/src/levels.rs`, `crates/mt-dsp/src/lib.rs`, `crates/mt-engine/src/soniox/client.rs`
2. **Mixer and cable pieces** — AC-008 AC-009
   - Files: `crates/mt-engine/src/session/cable.rs`, `crates/mt-engine/tests/session_cable.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`
3. **Plan, own voice gate, silence hint, cancel and finish, start_speak** — AC-007 AC-010 AC-011 AC-012
   - Files: `crates/mt-engine/src/session.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/tests/session_run.rs`
4. **Record** — AC-001
   - Files: `docs/sdlc/changes/2026-12-04-m-session-sources.md`

## Public Surface
- export `mt_engine::session (Audio, Held, Gain, Check, Plan, own_voice_gate, SilenceHint, Cancel, finish, start_speak, wrappers and constants)` — AC-001
- export `mt_dsp::rms` — AC-001
- dependency `mt-platform (workspace crate) in mt-engine` — AC-009

## Test lock
- `crates/mt-engine/tests/session_cable.rs` sha256:18aa4e72f14b03f3123a501fdc03788c56bfecafb9bc54942c9d669942ec5dc1
- `crates/mt-engine/tests/session_run.rs` sha256:a196aabdca039aa85bb0bc3aa11d9041c29e6e04e6e2584f269ed47b802b4993
- `crates/mt-engine/tests/session_sources.rs` sha256:006df6c52f85f8b8ae360e48e3d56e359178d349eea0ed06f4255081305175b0

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none), not asked: low risk
- 2026-12-04 Stage 3: fail — review r1: F1-F3 bugs to fix, F4 comment
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass — round 2 passed; low style findings R2-2..R2-5 fixed (comments, test split), verify again
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/tests/session_sources.rs What: amplified test gives five gains, not four. Why: Python's amplified reads gain() for every chunk, the finalize request too; the test ran out of gains. Effect: none on the code
- 2026-12-04 test-change crates/mt-engine/tests/session_sources.rs crates/mt-engine/tests/session_cable.rs crates/mt-engine/tests/session_run.rs What: cargo fmt reflowed lines. Why: lint runs cargo fmt --check. Effect: formatting only, no assertion changed
- 2026-12-04 test-change crates/mt-engine/tests/session_cable.rs What: cargo fmt reflowed lines. Why: lint runs cargo fmt --check. Effect: formatting only
- 2026-12-04 test-change crates/mt-engine/tests/session_run.rs What: cargo fmt reflowed lines. Why: lint runs cargo fmt --check. Effect: formatting only
- 2026-12-04 crates/mt-engine/tests/session_review.rs What: new test file for review round 1 (F1 errors end the stream after a fallback or a warning, F2 empty exe, F3 restart on a fresh Cancel). Why: fixes are test-first. Effect: three more tests

## Open questions
-

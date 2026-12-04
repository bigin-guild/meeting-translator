# 2026-12-05-m-session-echo-guard
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-session-echo-guard.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 43f50e8
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 43f50e8 tree f13368200fbacdbf9c1c545b670c58a16920d479
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline

## Handoff
- Python: mt/soniox.py speak() 882-1150 (utt, unit_echo, same_of, timed) and mt/session.py _run 760-787 (guard fed, span, echo_check) at tag python-baseline-2026-12-03
- Speak literals in run.rs and 4 older test files get echo: None, on_tokens: None (no behaviour change)

## Tasks
1. **Echo check and token times in speak()** — AC-001 AC-002
   - Files: `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/tests/soniox_echo.rs`, `crates/mt-engine/tests/soniox_overlap.rs`, `crates/mt-engine/tests/soniox_pitch.rs`, `crates/mt-engine/tests/soniox_relay.rs`, `crates/mt-engine/tests/soniox_speak.rs`
2. **Session's EchoGuard fed by Listen, asked by Speak, span event** — AC-003 AC-004 AC-005 AC-006
   - Files: `crates/mt-engine/src/session/run.rs`, `crates/mt-engine/tests/session_echo.rs`

## Public Surface
- export `Speak::echo` — AC-001
- export `Speak::on_tokens` — AC-002
- export `speak::Echo` — AC-001
- export `speak::OnTokens` — AC-002
- export `Session::echo_guard` — AC-006

## Test lock
- `crates/mt-engine/tests/session_echo.rs` sha256:e2d81f4062ec23cbba3afc3ba9b508aa8e70898eb1c78cffa5d45096789c5b47
- `crates/mt-engine/tests/soniox_echo.rs` sha256:1bd78b1c4326ec14661115a8c85e95e6ac87b22797841f6c5996b52501c28d83

## Gate log
- 2026-12-05 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-05 Stage 2: pass
- 2026-12-05 review: ran code (Public Surface not none: Speak::echo, Speak::on_tokens, Session::echo_guard), not asked: low risk
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-05 test-change crates/mt-engine/tests/session_echo.rs What: transcript_speakers_and_echo no longer sets translate=false on the Listen plan. Why: the fake STT picks its script by target language, which a no-translation config does not carry, so the first red was the script never sent, not the guard; with the session's guard replaced by an empty one the fixed test fails on the echo not dropped (5 entries, Tôi twice), passes with it fed.
- 2026-12-05 apps/cli/src/main.rs What: its Speak literal gets echo: None, on_tokens: None. Why: Speak gained the two fields; mt-cli reads WAV files and has no Listen direction to guard against. Effect: none on its behaviour.
- 2026-12-05 test-change crates/mt-engine/tests/session_echo.rs What: the same edit as AC-006's (one file holds AC-003..AC-006), plus cargo fmt. Why: the test lock covers the whole file. Effect: AC-003..AC-005 red again at Base.
- 2026-12-05 test-change crates/mt-engine/tests/session_echo.rs What: speak_drops_what_listen_heard also sends a translated sentence whose original the Listen run heard and asserts two echo events. Why: review R1-2, the translated-echo path was only tested with a hand-built guard. Effect: AC-004 covers both echo paths through Session.

## Open questions
-

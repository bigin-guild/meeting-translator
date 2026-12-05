# 2026-12-04-m-session-listen
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-session-listen.md   (this feature's record for people)
Track: M   (sized up because: request asks to split: C35a of C35 (Session and the Listen run); C35b ducking and routing; footprint: 4 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 709bc39
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 709bc39 tree b17e170f789b505f211624bec949cb0986765681
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/session.py:339-911 (Session, _run) at tag python-baseline-2026-12-03
- Reuse C33 sources (with_fallback, cable_watch, metered, amplified, finalize_on_pause, mark_finalize), C34 (SelfEchoFilter, recorded, VoiceRecorder), C30 Relay::open, C22 echo::{Reference, CancelEcho}, C13 Player
- speak() drops Output::Tokens: the echo guard feeding is C36

## Tasks
1. **Session, Platform and the Listen run** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-engine/src/session/run.rs`, `crates/mt-engine/src/session.rs`, `crates/mt-engine/src/session/sources.rs`
2. **Tests** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-engine/tests/session_listen.rs`

## Public Surface
- export `mt_engine::session::Session` — AC-001
- export `mt_engine::session::Platform` — AC-004
- export `mt_engine::session::OnEvent` — AC-001

## Test lock
- `crates/mt-engine/tests/session_listen.rs` sha256:cd02939da42d475061235129858e8449c908def7b5cedf96bbf062285828a972

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface not none, more than 300 added lines), not asked: low risk
- 2026-12-05 Stage 2: pass
- 2026-12-05 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/tests/session_listen.rs What: AC-002 runs on the platform's mic capture instead of a test source, and the 'not running' checks wait up to 2 s for the task to end after its stopped event (helper ended). Why: the test was wrong against Python: a plan.source replaces the player too (session.py: player only when plan.source is None), and running() turns false just after stopped is emitted, as Python's task.done().
- 2026-12-04 test-change crates/mt-engine/tests/session_listen.rs What: cargo fmt rewrapped lines and the event log type got an alias (Log) for clippy's type_complexity. Why: lint only; no assertion changed.
- 2026-12-04 test-change crates/mt-engine/tests/session_listen.rs What: the fake STT server sends the echo 'Vâng.' 150 ms after the TTS server answered, not at once. Why: the test raced: the voice's audio comes on the TTS connection and could reach the player after the STT words, so the voice was not yet playing (busy_until 0), which Python would also judge as the meeting. Seen once in 5 runs.
- 2026-12-05 file crates/mt-engine/tests/session_listen_review.rs What: a second test file not named in the plan, five cases from review round 1 (shutdown from an event, the capture closed before stopped, a panic still ends the run, nothing after stopped, voice_out none on a platform capture); it builds libsoxr's FFT cache once before any session starts. Why: the review's findings F1-F4 and F6 needed regression tests, kept out of the locked AC file; libsoxr builds that cache on first use without a lock, so parallel test sessions crashed (0xc0000409, the golden_echo flake) about 1 run in 4. Effect: tests only; no AC test changed; the libsoxr race itself is a ticket for mt-dsp.
- 2026-12-05 design What: Session::new builds libsoxr's FFT cache once (a throwaway resample under a static Once) before its runtime starts; the review test file no longer does it itself. Why: libsoxr fills that cache on first use without a lock and a run resamples on several threads at once (player, recorder, relay); parallel test sessions crashed with 0xc0000409/0xc0000005 (about 1 run in 4 for the review tests, 1 in 12 for the AC tests; 0 of 20 serial). Effect: 0 crashes in 40 more runs; the proper fix belongs in mt-dsp's Soxr (the golden_echo flake), left as a ticket since mt-dsp is outside this change.

## Open questions
-

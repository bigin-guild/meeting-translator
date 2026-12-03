# 2026-12-04-m-soniox-stt-client
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-soniox-stt-client.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 12 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: 16d8944
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 16d8944 tree b5faf975b19634e71d251baf8ced9c2de8a23228
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/soniox.py:172-178 (_auth, _check), :191-255 (translate, config, meter), :257-383 (_transcribe socket part); unchanged since tag python-baseline-2026-12-03
- Golden: tests/golden/soniox_client_golden.py drives soniox.translate against a websockets server on 127.0.0.1 with STT_URL/STT_MODEL/ENDPOINT_DELAY_MS/usage/time patched; 15 runs identical
- Python loses a failing audio source's error (sender cancelled inside ws.close()); golden records a clean end: Rust waits the 10 s close timeout before reporting it
- Risk low: the key is a parameter put in the Authorization header only; handoff marks C11 as M (not 'nhạy cảm', wave A); a security review runs anyway

## Tasks
1. **Golden corpus, script and Python checks** — AC-002 AC-003 AC-004
   - Files: `tests/golden/soniox_client_cases.json`, `tests/golden/soniox_client_golden.py`, `tests/golden/soniox_client.json`, `tests/golden_test.py`
2. **STT client in mt-engine** — AC-001 AC-005 AC-006 AC-007
   - Files: `crates/mt-engine/src/soniox/client.rs`, `crates/mt-engine/src/soniox.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`
3. **Rust tests with a fake server** — AC-001 AC-005 AC-006
   - Files: `crates/mt-engine/tests/soniox_client.rs`
4. **Docs and rules** — AC-002
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-soniox-stt-client.md`

## Public Surface
- export `mt_engine::soniox::client (translate, Server, Options, T0, Chunk, AudioError, Count, Meter, ClientError, STT_URL, STT_MODEL, ENDPOINT_DELAY_MS)` — AC-001
- env `SONIOX_STT_URL, SONIOX_STT_MODEL, SONIOX_ENDPOINT_DELAY_MS (read by Server::from_env)` — AC-007
- dependency `mt-engine: tokio, tokio-tungstenite (native-tls), futures-util` — AC-001

## Test lock
- `crates/mt-engine/src/soniox/client.rs` sha256:eba0fbf049b8a288477d53cc92a9174c34bd10235001af9e3157ec353f47ee30
- `crates/mt-engine/tests/soniox_client.rs` sha256:a6e9dbd32d2d7aeda588b1005fff8bbde1715afc5ba3df0882a2668c57072b4c
- `crates/mt-engine/tests/soniox_client_close.rs` sha256:df09f8a47ac5aaf1ec65b71cc381c57a27a555bc46bd129ac2e21d7da52a63f7
- `tests/golden_test.py` sha256:809ac642f77f47dcd85032d81c31456e93a83c827ef2131176031ed8aca0fa3d

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface lists exports, env vars and dependencies), not asked: low risk; security also run though no row fired, because the client carries the API key
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/src/soniox/client.rs What: the client's code filled in around its test module; the test module (AC-007) is unchanged since the red step. Why: AC-007 tests a private function, so its test lives in the module it tests.
- 2026-12-04 crates/mt-engine/tests/soniox_client_env.rs What: AC-007's test moved out of client.rs into its own test binary, testing Server::from_env with env vars set; client.rs keeps no test module. Why: a unit test inside the new module cannot fail at Base (no test is found there), so verify.py red --at could not record it. Effect: the change file's AC-007 row names the new test.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_client.rs What: the fake server plays a close reason and a dropped connection; two tests added (AC-008 opening timeout, AC-009 counting with a non-object token). Why: review round 1 F7 (no parity test for error closes and lost connections), F2 and F4.
- 2026-12-04 test-change tests/golden_test.py What: scenario tags server-closes-error and connection-lost required; a step racing the close failing audio makes is refused. Why: review round 1 F7 and F9.
- 2026-12-04 crates/mt-engine/Cargo.toml What: dev-dependency tokio with test-util (same crate, Q5). Why: AC-008 runs the 10 s opening timeout on a paused clock. Effect: ACs AC-008 and AC-009 added; change file ACs, tests table and two Decisions rows updated in review round 1.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_client.rs What: the opening-timeout test bounds its wait at 60 s of the paused clock. Why: without the fix it would wait forever instead of failing.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_client.rs What: AC-008's test waits on the real clock until the server has the upgrade request, then pauses the clock. Why: review round 2 R2-F7, so the timeout is proven to bound the handshake itself. Also new test file soniox_client_close.rs for AC-010 (R2-F1).
- 2026-12-04 crates/mt-engine/tests/soniox_client_close.rs What: new test file for AC-010 (close wording after the client closed first). Why: review round 2 R2-F1. Effect: AC-010 added to the change file.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_client.rs What: an unused binding removed from AC-008's test. Why: clippy -D warnings.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_client.rs What: AC-008's wait is checked as between 9 and 11 s. Why: tokio's timer rounds up to the next millisecond (10.001 s seen under load).

## Open questions
-

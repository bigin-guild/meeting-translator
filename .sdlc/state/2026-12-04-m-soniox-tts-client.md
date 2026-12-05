# 2026-12-04-m-soniox-tts-client
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-04-m-soniox-tts-client.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 13 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-04
Base: b936599
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: b936599 tree 5cec994efe2e505158aadce1008a15d91b5ffee1
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python source: mt/soniox.py:505-599 (_TTS), :172-178 (_auth, _check); unchanged since tag python-baseline-2026-12-03
- Golden: tests/golden/soniox_tts_golden.py drives soniox._TTS with TTS_URL/TTS_MODEL/usage/time/asyncio patched; asyncio.sleep parked until each tick, so a tick is one keeper round; 6 runs identical
- Server closes/drops only while the client waits for a stream (after a text frame): websockets sees a close in the background, tungstenite only on read
- Risk low as C11: the key is a caller's parameter put in the Authorization header only; a security review runs anyway

## Tasks
1. **Golden corpus, script and Python checks** — AC-002 AC-003 AC-004
   - Files: `tests/golden/soniox_tts_cases.json`, `tests/golden/soniox_tts_golden.py`, `tests/golden/soniox_tts.json`, `tests/golden_test.py`
2. **TTS client in mt-engine, shared opening and counts with the STT client** — AC-001 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-engine/src/soniox/tts.rs`, `crates/mt-engine/src/soniox/client.rs`, `crates/mt-engine/src/soniox.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`
3. **Rust tests with a fake server** — AC-001 AC-005 AC-006 AC-007 AC-008 AC-009
   - Files: `crates/mt-engine/tests/soniox_tts.rs`, `crates/mt-engine/tests/soniox_tts_env.rs`, `crates/mt-engine/tests/soniox_client.rs`
4. **Docs and rules** — AC-002
   - Files: `docs/parity/protocol.md`, `.claude/rules/tests-tools.md`, `docs/sdlc/changes/2026-12-04-m-soniox-tts-client.md`

## Public Surface
- export `mt_engine::soniox::tts (Tts, TtsServer, TtsError, TTS_URL, TTS_MODEL, OUT_RATE, KEEPALIVE_S)` — AC-001
- export `mt_engine::soniox::client::Count (Chars, Input, AudioOutS)` — AC-001
- env `SONIOX_TTS_URL, SONIOX_TTS_MODEL (read by TtsServer::from_env)` — AC-007
- dependency `mt-engine: base64` — AC-001

## Test lock
- `crates/mt-engine/tests/soniox_tts.rs` sha256:12e0a9b19c179577919f28029d082cb0eb521d2bc59f6a6068d20e9055247fdf
- `crates/mt-engine/tests/soniox_tts_env.rs` sha256:443e65ccc980d35226da8aadb23337bc61c3ed2ae423aea995f12d8bf3313ebc
- `tests/golden_test.py` sha256:afdfe2fce8c6187853689dd55141d4f2cc10ada760507974aaf345fec1fe8eca

## Gate log
- 2026-12-04 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-04 Stage 2: pass
- 2026-12-04 review: ran code (Public Surface lists exports, env vars and a dependency), not asked: low risk; security also run though no row fired, because the client carries the API key (as C11)
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 2: pass
- 2026-12-04 Stage 3: pass

## Deviations
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tts.rs What: cargo fmt reformatted it after the red step; no assertion changed. Why: lint runs cargo fmt --check.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tts.rs What: AC-008's bad audio is now QUJ (Python refuses it too, QUJD= is valid for Python); tests added for AC-010 (close ends a waiting sentence) and AC-011 (audio decoded as Python's b64decode). Why: review round 1 F1 and F2.
- 2026-12-04 test-change tests/golden_test.py What: a server step whose drop is not true is refused (AC-004). Why: review round 1 F5, the Python fake server read any drop key as a drop.
- 2026-12-04 crates/mt-engine/Cargo.toml What: base64 is a dev-dependency only (the fake servers encode audio); the client decodes base64 by hand. Why: review round 1 F1, the crate's padding rules refuse strings Python's b64decode reads. Effect: Public Surface's dependency line is a dev-dependency; ACs AC-010 and AC-011 added to the change file.
- 2026-12-04 crates/mt-engine/src/soniox/tts.rs What: AC-010 and AC-011 red runs recorded with the round-1 fixes taken out for the run (close waiting for the connection first, padding refused as the base64 crate did), then put back unchanged. Why: the ACs were added in the fix round, after the code; red --at Base also shows them failing.
- 2026-12-04 test-change crates/mt-engine/tests/soniox_tts.rs What: AC-010's test waits for the audio event instead of a fixed 100 ms; tests added for AC-012 (close while opening), AC-013 (a sentence after close), AC-014 (no keeper connection after close). Why: review round 2 R2-F6, R2-F1, R2-F2, R2-F4.
- 2026-12-04 test-change tests/golden_test.py What: a close that is not an int and a reason without close are refused (AC-004). Why: review round 2 R2-F8. No test for R2-F3 (the close frame's send now inside the close timeout: needs a peer with a full send buffer) or R2-F7 (messages already received are handled once closing: a race no test can hold still); both checked by reading the code.

## Open questions
-

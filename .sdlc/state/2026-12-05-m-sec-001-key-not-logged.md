# 2026-12-05-m-sec-001-key-not-logged
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-sec-001-key-not-logged.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: high   (secrets: the API key on the connection path)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 6f80dfe
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 1 – Define

## Stages
- [ ] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: one part; the red step needs the log dev-dependency, so it runs only after the product lead allows log (Q5)

## Handoff
- Leak site: tungstenite-0.30.0 src/handshake/client.rs:197 traces the whole request text, Authorization header included; HeaderValue::set_sensitive (soniox/client.rs:585) does not stop it
- All three clients open through soniox::client::open (soniox/client.rs:581); openai_rt imports it (openai_rt.rs:19)
- Fake servers to copy: soniox_client.rs serve() with reject, soniox_tts.rs serve()/client() with reject, openai_rt.rs server; mt-cli runs: apps/cli/tests/file_runs.rs stt_server/rt_server/tts_server, mt_cli(), bin_alone() (copy the exe to a scratch dir so no .env is read)
- log allows one global logger per process: install it once (OnceLock) in key_not_logged.rs, set_max_level(Trace); AC-005 lives in its own file api_key.rs so a compile error there does not stop the other red tests
- log 0.4.35 rejects two max_level_* features at compile time (log src/lib.rs:362-373): enable max_level_info and release_max_level_info only in crates/mt-engine/Cargo.toml
- Test sites write api_key: "test-key".into() (soniox_echo/overlap/pitch/relay/speak.rs): ApiKey needs From<&str>; mt-cli main.rs:480 passes a String, so From<String>
- Leak forms to check: key, Bearer key, base64 standard and URL-safe at the three byte offsets, hex lower and upper; fake key mt-fake-key-A2-3-canary-5b7e; never a real key, never read .env

## Tasks
1. **Capture-logger tests for the three clients and the cap; log as dev-dependency** — AC-001 AC-002 AC-003 AC-004
   - Files: `crates/mt-engine/tests/key_not_logged.rs`, `crates/mt-engine/Cargo.toml`, `Cargo.lock`
2. **ApiKey test** — AC-005
   - Files: `crates/mt-engine/tests/api_key.rs`
3. **Cap the log facade at info in mt-engine** — AC-004 AC-001 AC-002 AC-003
   - Files: `crates/mt-engine/Cargo.toml`
4. **ApiKey newtype and its holders; module comments name the cap** — AC-005
   - Files: `crates/mt-engine/src/api_key.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/src/soniox/speak.rs`, `crates/mt-engine/src/soniox/tts.rs`, `crates/mt-engine/src/soniox/client.rs`, `crates/mt-engine/src/openai_rt.rs`, `crates/mt-engine/src/session/run.rs`, `apps/cli/src/main.rs`
5. **mt-cli guard: no key in --log, stdout, stderr** — AC-001
   - Files: `apps/cli/tests/key_not_logged.rs`

## Public Surface
- export `mt_engine::ApiKey` — AC-005
- dependency `log 0.4 (max_level_info, release_max_level_info; dev: capture logger)` — AC-004

## Gate log
- 2026-12-05 define: change file and plan written; stopped before advance 2 (high risk + log outside Q5); unattended run, no question asked in-session

## Deviations
-

## Open questions
- Dừng và hỏi (D7, Q5): needs crate log 0.4 (already in Cargo.lock at 0.4.35 via tungstenite and native-tls) as a direct dependency of mt-engine with max_level_info + release_max_level_info, and as dev-dependency for the capture logger. Proposal: allow it.
- High-risk M (secrets): plan approval before Build; not advanced to Build, coordinator asks the product lead.

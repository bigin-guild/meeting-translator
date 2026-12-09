# 2026-12-09-m-windows-proxy
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-windows-proxy.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 30 files)
Risk: high   (secrets: proxy credentials (Proxy-Authorization) and the route API-key requests take; precedent C31, SEC-001)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-09
Base: 22bae00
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
- urllib: ProxyHandler(getproxies()) built once per process at the first urlopen (_opener); proxy_bypass read per request
- Anthropic SDK 2.15 / httpx2 2.17: anthropic/_utils/_httpx.py get_environment_proxies; ProxyOverride not used; socks4 -> ValueError, socks5 -> ImportError (no socksio)
- websockets 17.4: websockets/proxy.py get_proxy, parse_proxy, prepare_connect_request; asyncio/client.py connect_http_proxy; no python-socks on the build machine
- single WebSocket open site: crates/mt-engine/src/soniox/client.rs:582 (STT, TTS, OpenAI realtime)
- reqwest 0.13.5 auto_sys_proxy reads env through hyper-util unless .proxy()/.no_proxy() is called (async_impl/client.rs:417)

## Tasks
1. **Pure proxy rules and golden** — AC-001 AC-002 AC-003
   - Files: `crates/mt-core/src/proxy.rs`, `crates/mt-core/src/lib.rs`, `crates/mt-core/tests/golden_proxy.rs`, `tests/golden/proxy_golden.py`, `tests/golden/proxy_cases.json`, `tests/golden/proxy.json`, `tests/golden_test.py`
2. **Registry reader behind a trait** — AC-004 AC-010
   - Files: `crates/mt-platform/Cargo.toml`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/src/proxy.rs`, `crates/mt-platform/src/win.rs`, `crates/mt-platform/src/win/proxy.rs`, `crates/mt-platform/src/fake.rs`, `crates/mt-platform/src/fake/proxy.rs`, `crates/mt-platform/src/unsupported.rs`, `crates/mt-platform/tests/proxy_settings_windows.rs`, `Cargo.lock`
3. **Proxies source and urllib/SDK wiring in llm** — AC-005 AC-006 AC-008
   - Files: `crates/mt-engine/src/lib.rs`, `crates/mt-engine/src/proxy.rs`, `crates/mt-engine/src/llm.rs`, `crates/mt-engine/src/llm/anthropic.rs`, `crates/mt-engine/tests/llm_proxy.rs`, `crates/mt-engine/tests/llm.rs`, `crates/mt-engine/tests/llm_key_not_logged.rs`, `crates/mt-engine/tests/llm_python.rs`, `crates/mt-engine/src/session/run.rs`
4. **WebSocket CONNECT tunnel** — AC-007
   - Files: `crates/mt-engine/src/soniox/client.rs`, `crates/mt-engine/src/soniox/tts.rs`, `crates/mt-engine/src/openai_rt.rs`, `crates/mt-engine/tests/ws_proxy.rs`
5. **Leak and dependency tests** — AC-009 AC-010
   - Files: `crates/mt-engine/tests/proxy_key_not_logged.rs`, `crates/mt-engine/tests/proxy_deps.rs`
6. **Approved departures list** — AC-011
   - Files: `docs/parity/protocol.md`

## Public Surface
- export `mt_core::proxy` — AC-001
- export `mt_platform::ProxySettings, WinProxySettings, fake::FakeProxySettings` — AC-004
- export `mt_engine::proxy::Proxies` — AC-005
- export `llm::Ctx.proxies, Server.proxies, TtsServer.proxies, openai_rt::Server.proxies` — AC-005
- dependency `windows feature Win32_System_Registry` — AC-010

## Gate log
- 2026-12-09 Define: websockets 17.4 dung proxy (tu 15.0) -> port phia WebSocket, khong co ticket Q8 giu bo qua; Anthropic SDK co luat proxy rieng; dung o duyet plan (high-risk M)

## Deviations
-

## Open questions
- Q1 duyet plan (risk high: Proxy-Authorization va duong di cua request mang key)
- Q2 Anthropic: theo luat SDK (ProxyOverride khong ap dung, NO_PROXY theo URLPattern) hay dung luat urllib
- Q3 proxy https:// (TLS toi proxy) cho WebSocket: bao loi + ticket, hay them native-tls/tokio-native-tls (ngoai Q5)
- Q4 loi trich URL proxy bo URL (cung lop R2-1/E2): duyet nhu lech

# 2026-12-09-m-windows-proxy
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-windows-proxy.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 30 files)
Risk: high   (secrets: proxy credentials (Proxy-Authorization) and the route API-key requests take; precedent C31, SEC-001)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-09
Base: a0a6868
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 4832a07 tree 160fadc99724d2e6007852aa8dc4629743cc4d07
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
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

## Test lock
- `crates/mt-core/tests/golden_proxy.rs` sha256:003af28a4136c0ba35e823225ee0c38f680abfb4251572ab49e3a24159732073
- `crates/mt-engine/tests/llm_proxy.rs` sha256:915f645832def6af48aa8325d5bd5d74e9d0fe8b87f734e9e8ae10fd35e61e72
- `crates/mt-engine/tests/proxy_deps.rs` sha256:dee299e63abda26401c9dd67f6cb20cc10f7af2bd3bc3484300f3c21626d8603
- `crates/mt-engine/tests/proxy_key_not_logged.rs` sha256:99df82f3f9ecee0d0deef588759f00ff93c44a63b7a71433fd72b1d47c9dc653
- `crates/mt-engine/tests/ws_proxy.rs` sha256:a2794e6e4c0811166513893046d0590edc3e37c76e5afc2d9d6389e18161c437
- `crates/mt-platform/tests/proxy_settings_windows.rs` sha256:b5b3d28473b70350303846200b3735b87871bd38176721e9882a125622621b5f
- `tests/golden_test.py` sha256:5822eb8c99538d946bad231f1a0d817c8f85914b0929e4a43d78a5906db25f39

## Gate log
- 2026-12-09 Define: websockets 17.4 dung proxy (tu 15.0) -> port phia WebSocket, khong co ticket Q8 giu bo qua; Anthropic SDK co luat proxy rieng; dung o duyet plan (high-risk M)
- 2026-12-09 2026-12-09 coordinator (Danh dan: cho khong critical chon huong an toan nhat): Q2 luat SDK; Q3 https proxy cho WebSocket bao loi, khong them dependency, lech + ticket; Q4 bo URL trong loi, ghi Lech da duyet (agent chot, cho Danh xac nhan). Q1 duyet plan CHUA: do o go-ahead
- 2026-12-09 2026-12-09 Danh duyet plan (Approve plan -> Approve) va xac nhan Q2-Q4 (Anthropic theo luat SDK; proxy https cho WebSocket bao loi, khong them dependency; loi bo URL proxy). Q1 dong
- 2026-12-09 Stage 1: pass — plan approved by Danh 2026-12-09 (Approve plan)
- 2026-12-09 Base doi tu 22bae00 sang a0a6868 (merge-base voi origin/main): coordinator da merge origin/main vao nhanh (4832a07), diff tu Base cu tinh ca thay doi cua U1/U8 vao change nay.
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 3: pass
- 2026-12-10 Ship: commit b0518c0, push, PR #56 ready (khong merge). Test/lint/typecheck day du sau commit cuoi: exit 0.

## Deviations
- 2026-12-09 Proxies::default() la rong (khong proxy), khong phai system() nhu plan ghi: de test nao dung ..Server::default() cung khong doc proxy that cua may (luat an ninh). from_env() cua Server/TtsServer/openai_rt::Server dung Proxies::system(); desktop real_deps truyen Proxies::system() (sua apps/desktop/src-tauri/src/lib.rs, them UI review).
- 2026-12-09 Sua them test co san de them truong proxies: tests/key_not_logged.rs, soniox_tts.rs, soniox_client.rs, openai_rt.rs (..Default), cung llm.rs/llm_key_not_logged.rs/llm_python.rs (Ctx.proxies).
- 2026-12-09 urllib voi dich http ma kieu proxy khong phai http (Python se re-open theo scheme cua proxy): ban Rust bao loi offline, khong bao gio di thang.
- 2026-12-09 TTS: loi proxy (tu choi, hong) la Fatal(Connect); loi IO khi noi TCP toi proxy la Lost (thu lai nhu mat mang).
- 2026-12-09 test-change crates/mt-core/tests/golden_proxy.rs What: lay danh sach dau vao tu chinh golden (firsts(out[..])) thay vi tu case. Why: case khong co cac khoa hosts/urllib/ws/sdk o cung cap; golden ghi cap [dau vao, dau ra]. Effect: so sanh day du moi dau vao Python da ghi, khong bot assert.
- 2026-12-09 test-change crates/mt-engine/tests/llm_proxy.rs What: kiem header Proxy-Authorization khong phan biet hoa thuong. Why: reqwest gui ten header chu thuong (proxy-authorization), HTTP khong phan biet. Effect: van doi dung gia tri Basic, khong noi long.
- 2026-12-09 test-change crates/mt-engine/tests/proxy_deps.rs What: chi cargo fmt sap dong. Why: lint. Effect: khong doi assert.
- 2026-12-09 test-change crates/mt-engine/tests/proxy_key_not_logged.rs What: dich vu gia tra 400 va doc het body truoc khi dong; 'khong co gi' la endpoint cup may thay cong 1; URL proxy hong chi chay voi mot dich; sua loi muon (let meter/emit). Why: Windows mat ~2 s moi lan tu choi ket noi va RST khi dong socket con byte chua doc, lam SDK thu lai: test mat 208 s. Effect: con ~20 s, van phu moi loai loi, moi bien, moi dang bi mat.
- 2026-12-09 test-change crates/mt-engine/tests/ws_proxy.rs What: tokio::test mac dinh thay multi_thread; them type Handshake; let emit/meter. Why: mt-engine khong bat rt-multi-thread (khong them feature); clippy type_complexity; loi muon tam. Effect: khong doi assert.
- 2026-12-09 test-change crates/mt-platform/tests/proxy_settings_windows.rs What: chi cargo fmt. Why: lint. Effect: khong doi assert.
- 2026-12-09 test-change tests/golden_test.py What: sua chuoi '\n' bi viet thanh xuong dong that trong assert. Why: SyntaxError. Effect: khong doi assert.
- 2026-12-09 test-change crates/mt-engine/tests/openai_rt_env.rs, soniox_client_env.rs, soniox_tts_env.rs What: from_env() so voi Default co proxies: Proxies::system(). Why: Default rong, from_env doc proxy cua may (Decision). Effect: assert chat hon: from_env phai dung system().
- 2026-12-09 apps/desktop/src-tauri/src/lib.rs What: real_deps truyen Server/TtsServer voi proxies: Proxies::system(). Why: Default cua Proxies la rong (khong doc proxy that trong test), nen ban chay that phai chon system() ro rang. Effect: app desktop that di qua proxy cua may; replay/fake khong doi.
- 2026-12-09 crates/mt-engine/tests/key_not_logged.rs What: them ..Default() vao struct literal Server/TtsServer. Why: struct co them truong proxies. Effect: khong doi assert; test van khong dung proxy.
- 2026-12-09 crates/mt-engine/tests/openai_rt.rs What: them ..Default() vao struct literal Server/TtsServer. Why: struct co them truong proxies. Effect: khong doi assert; test van khong dung proxy.
- 2026-12-09 crates/mt-engine/tests/soniox_client.rs What: them ..Default() vao struct literal Server/TtsServer. Why: struct co them truong proxies. Effect: khong doi assert; test van khong dung proxy.
- 2026-12-09 crates/mt-engine/tests/soniox_tts.rs What: them ..Default() vao struct literal Server/TtsServer. Why: struct co them truong proxies. Effect: khong doi assert; test van khong dung proxy.
- 2026-12-09 crates/mt-engine/tests/soniox_client_env.rs What: from_env() so voi Default co proxies: Proxies::system(). Why: Default rong, from_env doc proxy cua may. Effect: assert chat hon.
- 2026-12-09 crates/mt-engine/tests/soniox_tts_env.rs What: from_env() so voi Default co proxies: Proxies::system(). Why: Default rong, from_env doc proxy cua may. Effect: assert chat hon.
- 2026-12-09 test-change crates/mt-core/tests/golden_proxy.rs, tests/golden_test.py corpus, tests/golden/proxy_golden.py What: golden urllib ghi them 'connect' (dia chi http.client noi toi: 443 cho https, 80 cho http); loi cua Python bo phan trich port/host; them case mat khau co / # ? [ ], proxy khong port, ngoac IPv4/IPvFuture, fnmatch nhieu dau sao. Why: review vong 1 (S1/M3, S2/H1, M1, S5/L2). Effect: golden phu nhieu hon; proxy.json sinh lai (chua ship nen khong co dau ra cu nao bi doi tren main).
- 2026-12-09 test-change crates/mt-engine/tests/proxy_key_not_logged.rs apps/cli/tests/file_runs.rs apps/cli/tests/key_not_logged.rs apps/cli/tests/live_runs.rs What: AC-009 them URL proxy co mat khau ma parser doc thanh port hoac ngoac; test CLI xoa *_PROXY va dat NO_PROXY=*. Why: review vong 1 S1 va M2 (from_env doc proxy cua may). Effect: chat hon; test CLI khong di qua proxy that cua may test.
- 2026-12-09 docs/user-guide.md What: mot dong ve proxy trong Engine details and limitations. Why: DoD, review L8. Effect: nguoi dung biet app theo proxy Windows/bien moi truong, SOCKS va https:// cho WebSocket bao loi.

## Open questions
-

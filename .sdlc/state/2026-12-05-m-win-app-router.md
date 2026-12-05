# 2026-12-05-m-win-app-router
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-win-app-router.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: high   (changes other apps' audio devices through an undocumented Windows API; restore file (constitution IV); D5 sensitive)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: f0aae22
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 1 – Define

## Stages
- [ ] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, after Danh approves the plan and after C27 merges

## Handoff
- Python source: mt/approute.py at tag python-baseline-2026-12-03 (differs only by an unused variable in endpoints); tests: tests/app_test.py:4467 test_app_router, :4628 test_mic_router, :6214 test_mic_routing_kept_while_paused
- Trait: crates/mt-platform/src/route.rs (C23), unchanged; session callers crates/mt-engine/src/session/routing.rs and mic.rs already port when to route
- Reuse C25's windows_build() and processes() in crates/mt-platform/src/win.rs:305/316, C24's names()/DeviceEnumerator for endpoints (win.rs:143) and device::cable_mic/best_match
- DEPENDS ON C27: _playing needs volume.sessions()/capture_sessions() (pids with an audio session per flow); if C27 already added endpoints/endpoint_id, reuse them; else add here and C27 reuses
- Backup file names and JSON must equal Python's (Q6): app.py:597-600; json.dumps default separators and ensure_ascii; literal expected strings come from running Python's json.dumps once
- STOP and ask on any GUID, slot, parameter-order or role-order difference from mt/approute.py:44-50,208-237 (prompt's stop)
- Never call set_output on real Windows in automated tests; never touch the real %APPDATA%\MeetingTranslator files in tests

## Tasks
1. **Router core: RouteOs seam, Router bookkeeping, Flow, backup read/write (Q6, P1), supported_build, API constants and id conversions** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010
   - Files: `crates/mt-platform/src/router.rs`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/Cargo.toml`, `crates/mt-platform/tests/router.rs`, `Cargo.lock`
2. **Windows side: AudioPolicyConfig factory and raw slot calls, endpoints/endpoint_id, get_output/set_output, WinRouteOs over C25 processes and C27 sessions, WinRouter** — AC-011 AC-012
   - Files: `crates/mt-platform/src/win/route.rs`, `crates/mt-platform/src/win.rs`, `crates/mt-platform/tests/router_windows.rs`
3. **Manual driver (only if P2 approved)** — AC-012
   - Files: `crates/mt-platform/examples/route_manual.rs`

## Public Surface
- export `mt_platform::router (RouteOs, Router, Flow, supported_build, ROUTE_BACKUP, MIC_ROUTE_BACKUP, full_id, short_id, factory_iid, API constants)` — AC-001
- export `mt_platform::WinRouter` — AC-011
- dependency `serde_json (dev-dependency to dependency, Q5)` — AC-007
- dependency `windows feature Win32_System_WinRT (Q5)` — AC-011

## Gate log
- 2026-12-05 Define done; stopped at plan approval (high-risk M, D5 sensitive). Not advanced to Build: waits for Danh's Approve. Build also waits for C27 merge.

## Deviations
-

## Open questions
- Plan approval by product lead (D5); open: P1 atomic backup write, P2 manual driver example; build after C27 merges

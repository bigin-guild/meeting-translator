# 2026-12-05-m-win-app-router
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-05-m-win-app-router.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 9 files)
Risk: high   (changes other apps' audio devices through an undocumented Windows API; restore file (constitution IV); D5 sensitive)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-05
Base: 05824f7
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 05824f7 tree fc165a823f4f355e21643db5dba767e447d92528
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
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

## Test lock
- `crates/mt-platform/tests/router.rs` sha256:4a14b717f86b8b00824a2d788d07549f778402fb028c04ae07e272170405ad23
- `crates/mt-platform/tests/router_windows.rs` sha256:f4c33f45431f05d42657c23d0d961b6b2ed0a3345107235de5cf4f44b4addcb0

## Gate log
- 2026-12-05 Define done; stopped at plan approval (high-risk M, D5 sensitive). Not advanced to Build: waits for Danh's Approve. Build also waits for C27 merge.
- 2026-12-06 Stage 1: pass — plan approved by Danh (approval hook 2026-12-06T06:39:59Z); C27 merged (a449c22)
- 2026-12-06 Stage 2: pass
- 2026-12-06 review: ran security (Risk: high) and code (Public Surface, Risk: high, crash mid-write failure mode); high-risk M review choice taken as recommended, no one to ask (headless A2 run)
- 2026-12-06 Stage 3: fail — review r1: CR1 CR3(=S1) high, CR2 CR5 CR6 CR7 fixed now; CR4, S3, S4 tickets
- 2026-12-06 Stage 2: pass
- 2026-12-06 Stage 3: pass — review r2 PASS (security, code); fixing r2 medium/low bugs R2-1 R2-2 R2-3 R2-5 test first
- 2026-12-06 Stage 2: pass — r2 medium/low bugs fixed test first (router_review.rs), closed by verify
- 2026-12-06 Stage 3: pass

## Deviations
- 2026-12-06 Base: What: origin/main (a449c22, C26+C27) merged into the branch after Define (05824f7); Base f0aae22 kept. Why: the build needed C27. Effect: the diff against Base also shows C26/C27; the coordinator asks Danh.
- 2026-12-06 crates/mt-platform/Cargo.toml, Cargo.lock What: unchanged; serde_json stays a dev-dependency and no windows feature is added. Why: C27 reads/writes its restore file with mt_core::pyjson, reused here; RoGetActivationFactory declared via windows::core::link! with the IID as a parameter. Effect: no dependency change; saved keeps the file's order after recover (Decisions).
- 2026-12-06 router.rs RouteOs What: the seam gives processes, session pids per flow and endpoints; Router derives _playing, _pids and endpoint_id itself. Why: more of the Python logic under test, thinner Windows layer. Effect: same behaviour; endpoint_id is a pub fn in router.
- 2026-12-06 router.rs Router::new What: takes the backup file path (as C27's OriginalVolume::new), not the folder. Why: same shape as C27 and Python's AppRouter(backup=path). Effect: callers join ROUTE_BACKUP / MIC_ROUTE_BACKUP to the settings folder.
- 2026-12-06 router.rs write before change What: a backup that cannot be written before a change skips that app and counts as the route's error (Python swallows the write error and changes anyway). Why: constitution IV, a change with no record cannot be put back. Effect: invisible while the write works.
- 2026-12-06 crates/mt-platform/src/win/mixer.rs What: each_session made pub(super) for the router's session pids per flow. Why: C27's Mixer::sessions only covers render; capture needs eCapture. Effect: no behaviour change in C27.
- 2026-12-06 crates/mt-platform/src/volume.rs What: C27's temp-file-and-rename write moved into a shared crate helper used by both restore files. Why: P1 asks the same atomic write; one copy. Effect: C27 behaviour unchanged (its tests).
- 2026-12-06 test-change crates/mt-platform/tests/router.rs What: the expected Python json.dumps bytes spell the \u escapes through a helper (and the file was rewritten after a scripted edit truncated it); cargo fmt. Why: the file-writing tool turned the escapes in the literal into the characters themselves, so the test expected ensure_ascii=False output, wrong against Python. Effect: same assertions, the literal now equals Python's output.
- 2026-12-06 Base What: Base moved from f0aae22 to 05824f7 (the merge of origin/main a449c22 into this branch, before any C28 code). Why: the merge brought C26/C27 and other merged work, which the drift check counted as this change's. Effect: the diff and drift are C28's own; the red step was recorded against f0aae22, where the router did not exist either.
- 2026-12-06 crates/mt-platform/tests/router_review.rs What: new test file for review round 1 (CR1/S2 half-applied route, CR3/S1 refused restore and recover, CR2 unwritable backup for an idle app). Why: review fixes test first; the locked router.rs left as is. Effect: route keeps a record unless every process still reads as before; restore drops a record only when a put-back was accepted; a backup write failure fails route only for a playing app.

## Open questions
- Plan approval by product lead (D5); open: P1 atomic backup write, P2 manual driver example; build after C27 merges

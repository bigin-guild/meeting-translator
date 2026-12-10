# 2026-12-09-m-main-window-session
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-main-window-session.md   (this feature's record for people)
Track: M   (sized up because: nhiều file Rust và UI, cách làm rõ; footprint: 20 files)
Risk: low   (không thêm nơi đọc hay ghi key; key chỉ đi vào Session)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-09
Base: 5613d38
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 5613d38 tree 731f516ffea3e3704b83d0d7cbb2199f02447b9b
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Session API: crates/mt-engine/src/session.rs (start/stop/shutdown, Plan::new)
- app.py tại tag: plan/_start_dir/toggle_pause/_update_routing là nguồn của Live::plan, start_dir, pause, update_system

## Tasks
1. **Máy trạng thái cửa sổ và phân loại lỗi** — AC-008 AC-011
   - Files: ``apps/desktop/src-tauri/src/watch.rs``
2. **Runner phiên thật và replay** — AC-002 AC-003 AC-012
   - Files: ``apps/desktop/src-tauri/src/runner.rs``
3. **Controller Live: thiết bị, bắt đầu, dừng, tạm dừng, đổi lựa chọn, khôi phục** — AC-001 AC-002 AC-004 AC-005 AC-006 AC-007 AC-009 AC-010 AC-013
   - Files: ``apps/desktop/src-tauri/src/live.rs``
4. **Lệnh Tauri, capability, nối app và RunEvent::Exit** — AC-015 AC-005
   - Files: ``apps/desktop/src-tauri/src/commands.rs``, ``apps/desktop/src-tauri/src/lib.rs``, ``apps/desktop/src-tauri/build.rs``, ``apps/desktop/src-tauri/capabilities/default.json``, ``apps/desktop/src-tauri/Cargo.toml``, ``Cargo.lock``
5. **Test Rust với nền tảng giả và Soniox giả** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008 AC-009 AC-010 AC-011 AC-012 AC-013 AC-015
   - Files: ``apps/desktop/src-tauri/tests/live.rs``, ``apps/desktop/src-tauri/tests/shell.rs``
6. **Webview: view thuần, nguồn dữ liệu, cửa sổ chính có điều khiển** — AC-014
   - Files: ``ui/src/engine/live.ts``, ``ui/src/engine/session.ts``, ``ui/src/engine/source.ts``, ``ui/src/screens/Main.tsx``, ``ui/src/screens/shared.tsx``, ``ui/src/App.tsx``, ``ui/tests/live.test.mjs``, ``ui/tests/engine-review.test.mjs``
7. **README và ảnh E9** — AC-016
   - Files: ``ui/README.md``

## Public Surface
- command `session_status/session_config/session_devices/session_start/session_stop/session_pause/session_dismiss/session_set` — AC-015
- env `SONIOX_API_KEY` — AC-003
- dependency `mt-platform, mt-dsp (workspace); dev tokio, tokio-tungstenite, futures-util` — AC-002

## Test lock
- `apps/desktop/src-tauri/tests/live.rs` sha256:2203a7912c8d9f8204daf468e7124eb978eefd740f601665222ba215a6626ed3
- `apps/desktop/src-tauri/tests/shell.rs` sha256:6c4750738e029069109a4ca9812d2beaddb519c3cd27a136c042bea96ede2fb3
- `ui/tests/live.test.mjs` sha256:ebd1d65f5e78fa3940ee7e4c2b78b99a2ef33c6561de08a913386e7c2197c9c8

## Gate log
- 2026-12-09 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-09 red: code was written before the tests in this session; red recorded with the feature's code moved aside (Base versions of lib.rs, commands.rs, build.rs, capabilities; live.rs, runner.rs, watch.rs, live.ts removed), then restored unchanged
- 2026-12-09 Stage 2: pass
- 2026-12-09 review: ran code-review (built-in, Public Surface not none, >5 source files) and ui-reviewer (areas.ui), not asked: low risk
- 2026-12-09 Stage 3: fail — fix round 1: CR-1..CR-9, CR-11, UI-1..UI-4
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 3: pass

## Deviations
- 2026-12-09 exports TypeScript của webview: DEFAULT_MIC, DeviceList, DirConfig, DirName, DirState, EngineMain, LiveStatus, MainConfig, MainControls, MainWindow, Option, Problem, Segmented, SelectField, changeOf, formatSeconds, langLabel, liveControls, liveView, useEngineMain What: kiểu và hàm của ui/src/engine/live.ts, session.ts, source.ts và props mới của MainWindow, SelectField, Segmented Why: module nội bộ của ui/, chỉ App.tsx, Main.tsx và ui/tests/live.test.mjs dùng; Public Surface chỉ liệt kê bề mặt ngoài app (lệnh Tauri, env, dependency) Effect: không ai ngoài ui/ đọc chúng; test AC-014 kiểm hành vi
- 2026-12-09 test-change apps/desktop/src-tauri/tests/live.rs What: thêm test của review vòng 1 (CR-1..CR-8) và rig_with; log của the_replay_runs_through_the_same_window_state thêm một dòng ở t=60 Why: log cũ hết ở 0,01 s nên replay tự dừng (CR-5) trước khi test đọc gợi ý im lặng; không nới assert nào Effect: các test cũ giữ nguyên assert
- 2026-12-09 test-change ui/tests/live.test.mjs What: trạng thái mẫu thêm no_signal và seq; lỗi mất kết nối có câu tiếng Việt (text) và chữ của engine (detail) Why: UI-4 (chữ engine tiếng Anh đứng một mình) và CR-6, CR-8 đổi hình dạng LiveStatus Effect: assert cũ của các trạng thái khác giữ nguyên
- 2026-12-09 ui/tests/live-review.test.mjs What: test mới của review vòng 1 (CR-6 thứ tự trạng thái, CR-8 hai gợi ý im lặng) Why: hành vi sửa sau review, không thuộc task nào của plan Effect: chạy trong lệnh test đầy đủ
- 2026-12-09 export newer (ui/src/engine/live.ts) What: hàm thuần so seq của hai LiveStatus Why: CR-6, trả lời của lệnh bị sự kiện mới hơn vượt thì bỏ Effect: chỉ source.ts và ui/tests/live-review.test.mjs dùng
- 2026-12-09 test-change apps/desktop/src-tauri/tests/live.rs What: review vòng 2: test R2-1 (đổi chiều khi replay hết), R2-3 (Đóng lỗi không phải key giữ phiên), R2-4 (log hỏng chỉ đọc một lần, phiên kết thúc); test cũ của vòng 1 bỏ Watch::superseded Why: R2-2 thay bộ đếm bằng luật bỏ stopped khi chiều đang starting Effect: không nới assert nào

## Open questions
-

# 2026-12-09-m-compact-tray
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-compact-tray.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 20 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-09
Base: 94201e3
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 94201e3 tree 67dee3d52ccf599cab077df0d027088654491eeb
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python: mt/tray.py (COLORS, icon_image, menu) và app.py CompactBar 409, _overall 3194, _tray_update 3252, enter/leave_compact 3293, go_background 3316, quit 3407, main 3458 tại tag python-baseline-2026-12-03
- Live::publish gọi on_status ngoài khoá inner (live.rs ~370); Tray::refresh chỉ gửi việc sang luồng chính (run_on_main_thread), không chờ: RunEvent::Exit join luồng poll trên luồng chính
- Tạo cửa sổ webview trong handler sự kiện trên luồng chính có thể treo trên Windows: việc của menu, thu nhỏ, lần mở hai chạy trên luồng riêng
- Prefs::saved_keys ghi qua save_fields (U5); compact_x/compact_y không cho đổi qua settings_set (U5 AC-003): thêm Prefs::keep

## Tasks
1. **Tray: trạng thái, biểu tượng, menu, thu gọn, khay, thoát, lần mở hai; Desk Tauri** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `apps/desktop/src-tauri/src/tray.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/prefs.rs`, `apps/desktop/src-tauri/src/overlay.rs`, `apps/desktop/src-tauri/tests/tray.rs`
2. **Lệnh, cửa sổ compact, capability, dependency** — AC-010
   - Files: `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/src-tauri/Cargo.toml`, `Cargo.lock`, `apps/desktop/src-tauri/capabilities/compact.json`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/tests/shell.rs`
3. **Thanh thu gọn ở webview** — AC-009 AC-011
   - Files: `ui/src/engine/live.ts`, `ui/src/engine/session.ts`, `ui/src/screens/CompactBar.tsx`, `ui/src/screens/Main.tsx`, `ui/src/App.tsx`, `ui/tests/compact.test.mjs`
4. **Tài liệu, ảnh, kiểm mở lần hai** — AC-011 AC-012
   - Files: `ui/README.md`, `docs/user-guide.md`

## Public Surface
- command `compact_enter compact_leave compact_fit captions_toggle` — AC-010
- export `mt_desktop::tray::Tray Desk TrayState icon_rgba` — AC-001
- dependency `tauri-plugin-single-instance 2.5.5, tauri feature tray-icon` — AC-010
- config `compact compact_x compact_y (ghi từ app desktop)` — AC-007

## Test lock
- `apps/desktop/src-tauri/tests/shell.rs` sha256:0185fc935b0f9df20436dc4464072b53ba49a2eb7b53836bf0015a596eddf259
- `apps/desktop/src-tauri/tests/tray.rs` sha256:b06157181f61cfefe80d2fc95f7b08813411c8a226078c64b2882a3e88629379
- `ui/tests/compact.test.mjs` sha256:b8c530e62331d69eb6a4b58d90d65088288aaca0fa50b955d1bee535a9cc0f56

## PRs
- main: https://github.com/bigin-guild/meeting-translator/pull/62

## Gate log
- 2026-12-09 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-09 Stage 2: pass
- 2026-12-09 review: ran code, ui (Public Surface not none, diff large; diff touches areas.ui), not asked: low risk
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 2: pass
- 2026-12-09 review: 2 vòng; vòng 2 code PASS, ui PASS; CR2-1, CR2-2 sửa trước Ship; không có high
- 2026-12-09 Stage 3: pass
- 2026-12-09 shipped: PR #62 https://github.com/bigin-guild/meeting-translator/pull/62 (commit 9f323f6); not merged

## Deviations
- 2026-12-09 test-change apps/desktop/src-tauri/tests/tray.rs What: settings::save gọi sai thứ tự đối số (không biên dịch); AC-001 kỳ vọng Dừng sau lỗi về off. Why: lỗi gõ của test; Python giữ 'error' sau stopped (app.py poll: stopped không xoá error), Live của U2 cũng vậy, nên khay còn đỏ tới khi đóng lỗi hay chạy lại; AC-001 sửa chữ theo đó. Effect: test thêm bước dismiss rồi chạy lại.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/shell.rs What: cargo fmt xuống dòng lại một assert (chỉ định dạng). Why: lint chạy cargo fmt --check; nội dung kiểm không đổi.
- 2026-12-09 exports ui/src/screens/CompactBar.tsx (CompactBar, CompactDir, CompactProps), ui/src/engine/live.ts (compactBar, pairLabel), ui/src/screens/Main.tsx (MainWindow thêm prop onCompact) What: export nội bộ của ui/ cho cửa sổ thanh nhỏ và test node. Why: CompactApp trong App.tsx dùng lại thành phần của route duyệt; compact.test.mjs nạp module thuần. Effect: không phải API công khai của app; không ai ngoài ui/ dùng.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/shell.rs What: danh sách quyền của compact.json bỏ allow-session-start, allow-session-pause, thêm allow-compact-run, core:event:allow-emit-to; build.rs khai thêm compact_run. Why: review vòng 1 (CR-5/UI-1): Bắt đầu/Tạm dừng của thanh đi qua compact_run để lời từ chối tới cửa sổ chính; lỗi khác của thanh gửi mt-note. Effect: thanh không gọi thẳng session_start/session_pause nữa.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/tray.rs What: thêm hai test (AC-013, AC-014) và FakeDesk.note; cargo fmt định dạng lại. Why: review vòng 1 (CR-1, CR-2, CR-5/UI-1). Effect: test cũ không đổi điều kiện. Quy trình: test viết ngay sau bản sửa trong cùng lượt, không chạy đỏ trước trên code đã sửa; đỏ được chứng bằng verify red --at Base.
- 2026-12-09 drift ui/src/engine/source.ts useEngineMain What: thêm tham số bar (mặc định false); ở thanh, Bắt đầu/Tạm dừng gọi compact_run, lỗi khác gửi mt-note cho cửa sổ chính rồi compact_leave; cửa sổ chính nghe mt-note và hiện như lỗi. Why: review vòng 1 (CR-5/UI-1): lỗi bấm trên thanh không hiện ở đâu. Effect: cửa sổ chính không đổi hành vi khi không có mt-note; AC-014 test phía Rust, phía webview kiểm trên app thật (UI evidence).
- 2026-12-09 process AC-013, AC-014 What: test viết sau bản sửa; red ghi bằng cách tạm bỏ hai đoạn sửa (xoá bộ nhớ đệm của menu, note và rời thanh của from_bar), chạy verify red (exit 101), rồi khôi phục file. Why: bản sửa review viết trước test trong cùng lượt. Effect: không đổi code giao.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/tray.rs, apps/desktop/src-tauri/tests/shell.rs What: AC-014 thêm bước Tiếp tục từ menu khay bị từ chối và refused_on_bar, số lời báo cuối thành 4; quyền của thanh bỏ allow-session-devices. Why: review vòng 2 (CR2-1, CR2-2): thanh không đọc thiết bị nữa, mọi việc menu khay bị từ chối báo ở cửa sổ chính. Effect: điều kiện cũ giữ nguyên, chỉ thêm. Drift ui/src/engine/source.ts useEngineMain What: ở thanh, lần đọc nền mt-settings lỗi chỉ ghi log, không đọc session_devices. Why: CR2-1. Effect: thanh ẩn không kéo cửa sổ chính lên.

## Open questions
-

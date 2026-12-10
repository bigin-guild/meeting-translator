# 2026-12-09-m-settings-window
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-settings-window.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 24 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-09
Base: bf29a13
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: bf29a13 tree 32e9e8d83e14f4be8b752b9a2f6dc7a53230048b
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- U3 đã có save_section và khoá apply của Overlays (overlay.rs ~879 write); mọi ghi file qua prefs::file_lock() lấy sau apply
- Live (live.rs) giữ cfg trong Inner; lock order runner, ops, inner; không join dưới khoá (recurring defect)
- Bản Python: app.py tại tag python-baseline-2026-12-03 (_tab_devices 1351, _tab_voice 1423, _tab_captions 1250, _tab_settings 1533, HotkeyField 335, hotkey_conflict 737, profiles 2606)
- Commands thử qua tauri::test::mock_builder + get_ipc_response; handler dùng chung commands::handler()

## Tasks
1. **save_fields trong mt_core::settings** — AC-008
   - Files: `crates/mt-core/src/settings.rs`, `crates/mt-core/tests/settings_save_fields.rs`
2. **Prefs, lệnh Tauri, Live/Overlays nối vào, cửa sổ settings, capability** — AC-001 AC-003 AC-004 AC-005 AC-006 AC-007 AC-010
   - Files: `apps/desktop/src-tauri/src/prefs.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/live.rs`, `apps/desktop/src-tauri/src/overlay.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/src-tauri/capabilities/settings.json`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/tests/settings.rs`, `apps/desktop/src-tauri/tests/shell.rs`, `apps/desktop/fixtures/settings-window-before.json`, `apps/desktop/fixtures/settings-window-after.json`
3. **Python đọc file do Rust ghi** — AC-002
   - Files: `tests/app_test.py`, `docs/parity/python-tests.md`
4. **Cửa sổ Cài đặt ở webview** — AC-009 AC-011
   - Files: `ui/src/engine/settings.ts`, `ui/src/engine/source.ts`, `ui/src/screens/SettingsWindow.tsx`, `ui/src/screens/Settings.tsx`, `ui/src/screens/Main.tsx`, `ui/src/App.tsx`, `ui/tests/settings.test.mjs`
5. **Tài liệu và ảnh** — AC-011
   - Files: `ui/README.md`

## Public Surface
- export `mt_core::settings::save_fields` — AC-008
- command `settings_open settings_view settings_set settings_hotkey profile_use profile_save profile_delete` — AC-001
- export `mt_desktop::prefs::Prefs` — AC-001
- config `settings.json profiles current_profile hotkeys (ghi từ app desktop)` — AC-001

## Test lock
- `apps/desktop/src-tauri/tests/settings.rs` sha256:c9111025d003c095c582aeac19cf990fb31fbe09aec1d17c7220a6733ee6738f
- `apps/desktop/src-tauri/tests/shell.rs` sha256:632b028db9fc7c3059e13c4f1af6aa7e0d87cddb1a8ebbeadfde092e0c7feb0f
- `crates/mt-core/tests/settings_save_fields.rs` sha256:3f9842975bb7d85b5992be437f3900a00993e5a6d4b78f9772dcfda132267fa8
- `tests/app_test.py` sha256:62f5bb73afee8e31861c2f0bd1614b83d605905f66f39800b23702437258c356
- `ui/tests/settings.test.mjs` sha256:36fbfa35cdff56d3a795c06d3b83e5d7bfd9cffdffa40d03b444c6b9c1ba52ed

## Gate log
- 2026-12-09 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-09 Stage 2: pass
- 2026-12-09 review: ran code, ui (Public Surface not none, diff large; diff touches areas.ui), not asked: low risk
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 3: pass
- 2026-12-09 shipped: PR #61 https://github.com/bigin-guild/meeting-translator/pull/61 (commit d7dea28); not merged

## Deviations
- 2026-12-09 test-change apps/desktop/src-tauri/tests/settings.rs What: số dòng phím tắt mong đợi 12 thành 11. Why: bản Python có 8 phím người dùng chọn và 3 dòng phím cố định (Ctrl+Alt+V, Ctrl+Alt+C, Ctrl+Alt+Up / Down) = 11; 12 là đếm nhầm khi viết test.
- 2026-12-09 test-change apps/desktop/fixtures/settings-window-after.json What: fixture sinh từ file lệnh Tauri ghi ra rồi kiểm bằng mắt từng khoá. Why: như U3, file kỳ vọng dài; đã kiểm: khoá lạ còn ở mọi cấp, hồ sơ dùng theo F-51 (khoá thiếu trong hồ sơ về mặc định như apply_profile của Python), phím tắt toàn app giữ.
- 2026-12-09 test-change crates/mt-core/tests/settings_save_fields.rs What: dựng Settings mong đợi bằng struct update thay vì gán trường sau Default. Why: clippy field_reassign_with_default (-D warnings); cùng giá trị, cùng assert.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/settings.rs What: cargo fmt (cùng với đổi 12 thành 11 đã ghi). Why: lint. Effect: none.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/shell.rs What: cargo fmt. Why: lint. Effect: none.
- 2026-12-09 ui exports What: SettingsWindow (screens/SettingsWindow.tsx); SECTIONS, SettingsShell, Group, Pick, SliderValue (screens/Settings.tsx, export và Pick/SliderValue thêm chế độ có điều khiển, route duyệt giữ nguyên); useEngineSettings, EngineSettings (engine/source.ts); hotkeyPress, keysOf, outputChoices, profileDetail, LAYOUTS và các type SettingsView, HotkeyRow, ProfileRow, HotkeyAnswer, KeyPress, HotkeyPress (engine/settings.ts); DeviceList.outs (engine/live.ts); MainWindow thêm prop onSettings. Why: cửa sổ Cài đặt dùng lại bố cục và thành phần của route duyệt; module thuần là thứ node --test nạp. Effect: nội bộ ui/, không API công khai.
- 2026-12-09 docs/parity/python-tests.md What: một dòng cho tests/app_test.py › test_settings_window_file_written_by_rust_loads. Why: test map của golden_test phải liệt kê mọi test Python. Effect: none.
- 2026-12-09 ui/src/engine/live.ts What: DeviceList thêm trường outs (danh sách loa từ session_devices). Why: cửa sổ Cài đặt chọn loa phát giọng dịch. Effect: chỉ thêm trường; cửa sổ chính không đổi.
- 2026-12-09 ui/src/styles/globals.css What: color-scheme: dark trong .dark. Why: thanh cuộn của trang Cài đặt (dài hơn cửa sổ) vẽ sáng trên theme tối khi chụp E9. Effect: chỉ phần tự vẽ của trình duyệt (thanh cuộn, ô gốc) theo theme; màn khác không có thanh cuộn thì không đổi.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/settings.rs What: hai test hồi quy cho review vòng 1: caption_settings_and_edit_mode_keep_each_other (CR-1: đổi phụ đề và dùng hồ sơ khi đang chỉnh vị trí) và every_save_tells_the_windows_and_a_card_takes_effect_when_the_file_cannot_be_written (CR-3, CR-4, CR-5); cửa sổ giả ghi hiện/ẩn, Rig giữ hai cửa sổ. Why: fix theo test trước, cùng AC-003, AC-006, AC-007. Effect: thêm kiểm, không bớt assert nào.
- 2026-12-09 test-change apps/desktop/src-tauri/tests/settings.rs What: thêm bước 'đổi số dòng khi đang kéo chưa lưu' vào caption_settings_and_edit_mode_keep_each_other. Why: review vòng 2 CR2-1, test trước. Effect: thêm kiểm, không bớt assert nào.

## Open questions
-

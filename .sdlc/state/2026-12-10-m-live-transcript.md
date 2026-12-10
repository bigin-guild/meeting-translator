# 2026-12-10-m-live-transcript
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-10-m-live-transcript.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 24 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-10
Base: a7df116
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: a7df116 tree b4782c58c212e5d853384f9e4e16a5ad5e5c64c9
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline: this session builds it, one part

## Handoff
- Python: mt/transcriptwin.py (MAX_ENTRIES, add, _draw_live, HOVER_MS 150, set_status) và app.py replay_ready 2486, _line_translation 2496, prefetch_line 2522, replay_line 2528, _replay_send 2551, _replay_done 2559, _mishear_fix 1820, plan repair 1818 tại tag python-baseline-2026-12-03
- Lock order của Live: runner → ops → inner; sự kiện phiên chỉ lấy inner rồi gọi sink ngoài khoá (live.rs on_event). Lines không bao giờ gọi Live khi giữ khoá của nó; móc on_run được gọi khi Live giữ runner
- Runner thêm replay/echo_guard có mặc định để FakeRunner của test cũ không phải sửa; Live thêm set_ai/on_run bằng OnceLock, không đổi Deps (test cũ dựng Deps)
- Test AI dùng server giả của C31 qua #[path] tới crates/mt-engine/tests/llm_fake/mod.rs, base URL qua biến *_BASE_URL trong env tiêm vào

## Tasks
1. **Lines: bản ghi, 500 dòng, dòng đang nói, đọc lại, dịch dòng, dịch lại** — AC-001 AC-002 AC-003 AC-004 AC-005 AC-007
   - Files: `apps/desktop/src-tauri/src/lines.rs`, `apps/desktop/src-tauri/src/live.rs`, `apps/desktop/src-tauri/src/runner.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/tests/lines.rs`, `crates/mt-engine/src/linetrans.rs`, `crates/mt-platform/src/lib.rs`, `crates/mt-platform/src/time.rs`
2. **Replay engine trả lời token, sửa nghe nhầm** — AC-006 AC-008
   - Files: `apps/desktop/src-tauri/src/runner.rs`, `apps/desktop/src-tauri/src/live.rs`
3. **Cửa sổ, lệnh, capability, mở từ cửa sổ chính, thanh nhỏ, khay** — AC-009
   - Files: `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/src-tauri/capabilities/transcript.json`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/capabilities/compact.json`, `apps/desktop/src-tauri/src/tray.rs`, `apps/desktop/src-tauri/tests/tray.rs`, `apps/desktop/src-tauri/tests/shell.rs`
4. **Webview: trạng thái thuần, màn Bản ghi trực tiếp, nối engine** — AC-002 AC-003 AC-006 AC-007 AC-010 AC-011
   - Files: `ui/src/engine/lines.ts`, `ui/src/engine/live.ts`, `ui/src/engine/source.ts`, `ui/src/screens/LiveTranscript.tsx`, `ui/src/screens/Main.tsx`, `ui/src/App.tsx`, `ui/src/mock/index.ts`, `ui/tests/lines.test.mjs`
5. **Tài liệu** — AC-011
   - Files: `ui/README.md`, `docs/user-guide.md`

## Public Surface
- command `transcript_open` — AC-009
- command `transcript_view` — AC-001
- command `transcript_replay` — AC-004
- command `transcript_prefetch` — AC-005
- command `transcript_again` — AC-007
- command `transcript_pin` — AC-009
- export `mt_engine::linetrans::translate_now` — AC-005
- export `mt_platform::local_time` — AC-005
- export `mt_platform::now_epoch` — AC-001

## Test lock
- `apps/desktop/src-tauri/tests/lines.rs` sha256:a77a65431b9d01f9e525aa15f4c98f417dcc8a4f23f8c3c43af71ba2ffa61780
- `ui/tests/lines.test.mjs` sha256:d3b9b8778a6be9669a2c679d76c645725b8ca54a6c80dc2e1d6471e0b39c7ba6

## Gate log
- 2026-12-10 Stage 1: pass — plan not stopped for approval: low-risk M
- 2026-12-10 red AC-012..AC-015 (tách từ AC-002/003/006/007): ghi bằng verify.py red với ui/src/engine/lines.ts tạm chuyển ra ngoài, như lần red đầu khi module chưa có; red --at a7df116 cũng đã ghi.
- 2026-12-10 Stage 2: pass
- 2026-12-10 review: ran code (built-in code-review high, round 1), ui (sdlc:ui-reviewer opus) (Public Surface có lệnh, diff hơn 5 file; diff chạm ui/** và apps/desktop/**), not asked: low risk
- 2026-12-10 Stage 2: pass
- 2026-12-10 Review cap vòng 2: Danh chọn 'Thêm một vòng' (qua coordinator, 2026-12-10); sửa CR2-1, CR2-2, UI2-1, UI2-2, CR2-3.
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 3: pass

## Deviations
- 2026-12-10 test-change apps/desktop/src-tauri/tests/lines.rs What: AC-002 thêm một sự kiện src_partial rỗng trước câu kết thúc; hàm replay_events dùng alias kiểu Heard. Why: Soniox xoá phần chưa chắc khi chữ thành final, test cũ giữ phần chưa chắc nên dòng đang nói không bao giờ rỗng (transcript giữ đúng hành vi Python); alias để clippy type_complexity qua. Effect: không nới assertion nào.
- 2026-12-10 exports What: ui/src/engine/lines.ts xuất Entry, LiveLine, LinesView, Update, empty, apply, merge, MAX_ROWS, HOVER_MS, ReplayState, ReplayStatus, Statuses, asked, sent, refused, onEvent, Again, again, RowView, clockOf, rowView, liveRow, filterRows, copyText; source.ts xuất EngineLines, useEngineLines; LiveTranscript.tsx xuất TranscriptWindow, TranscriptWindowProps (LiveTranscriptScreen đổi thân); MainWindow thêm prop onTranscript. Why: plan nêu các file này nhưng không liệt kê từng tên; đều là module nội bộ của ui, test node gọi trực tiếp các hàm thuần. Effect: không phải API công khai ngoài gói ui, không đổi hành vi màn khác.
- 2026-12-10 test-change ui/tests/lines.test.mjs What: thêm test 'a replayed for a line not asked from this window changes nothing' (AC-006). Why: chụp ảnh ở replay cho thấy sự kiện replayed của log demo (token [1, 3, en]) gắn 'Đã đọc vào cuộc họp' vào dòng 3 dù cửa sổ không hỏi; token của cửa sổ Ghi chú (U7) cũng sẽ trùng id. onEvent bỏ qua dòng chưa hỏi. Effect: không nới test nào, chỉ thêm.
- 2026-12-10 test-change ui/tests/lines.test.mjs What: nhãn AC trong tên test đổi AC-002/003/006/007 thành AC-012/013/014/015; trong change file các tiêu chí webview tách khỏi AC-002, AC-003, AC-006, AC-007 thành AC-012..AC-015, mỗi AC chỉ còn một file test. Why: verify.py ghi một lần red --at cho mỗi AC với một file, nên AC có test ở hai file (Rust và node) không thể qua khoá test sau khi đổi test. Effect: không đổi assertion nào; cùng các test, cùng hành vi.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/lines.rs What: thêm a_rows_languages_come_from_its_directions_start, a_speakers_measured_voice_names_the_rows (AC-001), translating_again_asks_the_ai_each_time (AC-007). Why: review vòng 1 CR-1, CR-2, CR-3; mỗi test thấy đỏ trước khi sửa. Effect: chỉ thêm test.
- 2026-12-10 test-change ui/tests/lines.test.mjs What: thêm test 'a clicked-again row ignores the earlier request's late answer' (AC-014) và một assert copyText với bản dịch lại (search and copy). Why: review vòng 1 CR-4, CR-6; thấy đỏ trước khi sửa. Effect: chỉ thêm.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/lines.rs What: thêm a_language_switch_keeps_an_untranslated_direction_untranslated (AC-001). Why: review vòng 2 CR2-3; thấy đỏ trước khi sửa. Effect: chỉ thêm test.
- 2026-12-10 test-change ui/tests/lines.test.mjs What: thêm 'translating again a row already read shows its progress and its error' (AC-015) và 'the session as the window shows it, before and without the app's status'. Why: review vòng 2 CR2-2, UI2-1; thấy đỏ trước khi sửa. Effect: chỉ thêm.
- 2026-12-10 surface What: export mt_platform::now_epoch (giờ epoch của máy, đồng hồ time() của bản ghi) thêm vào Public Surface. Why: review vòng 2 CR2-1, export có từ Build nhưng plan chỉ ghi local_time. Effect: không đổi code.
- 2026-12-10 exports What: ui/src/engine/lines.ts xuất thêm SessionView, sessionView (trạng thái phiên như cửa sổ hiện). Why: review vòng 2 UI2-1, để test node kiểm được. Effect: module nội bộ của ui.
- 2026-12-10 test-change ui/tests/lines.test.mjs What: thêm 'reading a row whose translating again failed drops that error, so the reading shows' (AC-015). Why: review vòng 3 CR3-1/UI3-1 (medium bug); thấy đỏ trước khi sửa. Effect: chỉ thêm. Export mới readAsked ở ui/src/engine/lines.ts (module nội bộ).
- 2026-12-10 exports What: ui/src/engine/lines.ts xuất thêm readAsked. Why: review vòng 3 CR3-1, để test node kiểm được. Effect: module nội bộ của ui.

## Open questions
-

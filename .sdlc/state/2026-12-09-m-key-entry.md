# 2026-12-09-m-key-entry
Status: active
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-key-entry.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 24 files)
Risk: high   (secrets: API keys to Credential Manager)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-09
Base: 5613d38
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Current: Stage 2 – Build

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [ ] 2 Build
- [ ] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, this session; one part

## Handoff
- E7: plan only, parked at go-ahead; nothing built until Danh approves
- U2 (main window, session commands) is in flight on another branch: whoever merges second rebases; U2's session start must read the key from KeyRing::get, not std::env
- C26 tickets to honour: S-004 (key screen refuses NUL itself), CR-3 (Unsupported store at start-up = no keys, not a failure)
- ApiKey (crates/mt-engine/src/api_key.rs) redacts Debug and has no Display; reuse it for every key in transit
- Soniox header pattern: crates/mt-engine/src/soniox/client.rs:584 (HeaderValue set_sensitive); providers and base URLs: crates/mt-engine/src/llm.rs:50-120
- .env parser to move: apps/cli/src/env.rs (parse, load, beside_exe); caller apps/cli/src/main.rs:261
- cable helpers: crates/mt-platform/src/device.rs:142-200 (cable_key, cable_mic, is_virtual_mic); Wasapi devices: crates/mt-platform/src/win.rs:254
- commands must be declared in apps/desktop/src-tauri/build.rs and capabilities/default.json or Tauri refuses them
- mock invalid value is 'not-a-real-key-000000' (ui/src/screens/FirstRun.tsx); replay checker rejects that prefix

## Tasks
1. **Key check client (Soniox and AI providers, list endpoints)** — AC-001 AC-002
   - Files: `crates/mt-engine/src/key_check.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/tests/key_check.rs`
2. **Shared .env parser moved to mt-core (E11, no behaviour change)** — AC-007
   - Files: `crates/mt-core/src/dotenv.rs`, `crates/mt-core/src/lib.rs`, `apps/cli/src/env.rs`, `apps/cli/src/main.rs`
3. **KeyRing, start-up loading and key commands in the desktop app** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `apps/desktop/src-tauri/src/keys.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/main.rs`, `apps/desktop/src-tauri/src/options.rs`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/tests/keys.rs`, `apps/desktop/src-tauri/tests/keys_leak.rs`, `apps/desktop/src-tauri/tests/options.rs`
4. **Cable status command** — AC-009
   - Files: `apps/desktop/src-tauri/src/cable.rs`, `apps/desktop/src-tauri/tests/cable.rs`
5. **Key field, first run and Settings AI wired to the commands** — AC-010 AC-011
   - Files: `ui/src/engine/keys.ts`, `ui/src/screens/FirstRun.tsx`, `ui/src/screens/Settings.tsx`, `ui/src/App.tsx`, `ui/tests/keys.test.mjs`
6. **Docs: credential decision (desktop app now loads and saves keys), ui README** — AC-007
   - Files: `knowledge/decisions/2026-12-credential-storage.md`, `ui/README.md`

## Public Surface
- command `key_status` — AC-006
- command `key_check` — AC-003
- command `cable_status` — AC-009
- config `--first-run / MT_FIRST_RUN (replay only)` — AC-011
- export `mt_engine::key_check::{check_soniox, check_provider, Verdict}` — AC-001
- export `mt_core::dotenv::{parse, load}` — AC-007
- export `mt_desktop::keys::KeyRing (get, env) for U2` — AC-008

## UI mapping
- **First run** (`ui/src/screens/FirstRun.tsx`, already built from `Card`, `Badge`, `Button`, `Input`, `Label`, `Icon` and tokens; ảnh `first-run-{empty,key-invalid,ready}`): giữ nguyên bố cục; thay `defaultValue` mock bằng ô key có kiểm soát (component dùng chung), nút "Kiểm tra" gọi `key_check`, badge bước 1 theo kết quả ("Cần nhập" outline, "Bị từ chối" destructive, "Key hợp lệ" success), bước 2 theo `cable_status` ("Chưa kiểm tra" outline, "Đã tìm thấy" success; mới: "Chưa có" outline + chữ hướng dẫn + `Button variant="outline" size="sm"` "Kiểm tra lại"), "Bắt đầu dùng" bật khi key hợp lệ, "Để sau" sang màn chính. Lúc đang kiểm: nút "Kiểm tra" `disabled` với `Icon` loading như các nút khác (không thêm thành phần).
- **Settings › AI** (`ui/src/screens/Settings.tsx` mục `ai`; ảnh `settings-ai`): nhóm Soniox giữ `Row` + `Badge` + `Button` "Đổi key"; badge mới "Đã lưu" (`variant="outline"`) và "Chưa có" (`variant="outline"`, chữ destructive như "Cần nhập"); "Đổi key" mở ô key dùng chung ngay dưới `Row`. Nhóm Trợ lý AI giữ `Pick` + ô key + "Kiểm tra"; placeholder khi có key: chuỗi che 12 `•` + " đã lưu".
- **Ô key dùng chung**: chỉ ghép `Input type=password` + nút mắt `Button ghost icon-sm` + `Button` "Kiểm tra" + `p.text-meta` trợ giúp như FirstRun đang có; không thành phần hay token mới.
- Ảnh chờ duyệt (E9): bước 2 "Chưa có"; badge "Đã lưu" và "Chưa có" ở Settings › AI; ô AI có key đã lưu; lỗi "không kiểm được" (chữ `text-destructive` như key sai).

## Gate log
- 2026-12-09 Define done; parked at go-ahead (E7, high-risk M): waiting for Danh's Approve plan; nothing built, no test/lint/build run (U2 building on the main checkout)
- 2026-12-10 Stage 1: pass — Danh duyệt plan (Approve, 2026-12-10, qua coordinator): Q1–Q4 theo đề xuất; E7 được Danh bỏ, build U4

## Deviations
-

## Open questions
- Q1 Badge Soniox ở Settings › AI khi chưa kiểm trong lần chạy này: đề xuất "Đã lưu", không tự gọi mạng (ảnh chờ duyệt); khác: tự kiểm một lần khi mở Settings để khớp ảnh "Hợp lệ".
- Q2 Endpoint kiểm key Soniox: đề xuất `GET https://api.soniox.com/v1/models` (Bearer), đối chiếu tài liệu Soniox lúc build, không gọi thật; lần gọi thật đầu tiên ở Buổi kiểm (AC-012).
- Q3 Key AI: đề xuất kiểm bằng lệnh liệt kê không tốn token (OpenRouter dùng `/key`, Gemini header `x-goog-api-key`), khớp nút "Kiểm tra" của ảnh; khác: chỉ lưu như Python (lệch ảnh).
- Q4 Đọc key lúc start-up (`.env` cạnh exe, `.env` thư mục settings, rồi kho; F-52): đề xuất U4 làm (task 2–3, có security review); nếu U2 merge trước với phần này thì U4 dùng lại và ghi deviation.

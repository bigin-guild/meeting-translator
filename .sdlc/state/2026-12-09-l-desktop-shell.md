# 2026-12-09-l-desktop-shell
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-l-desktop-shell.md   (this feature's record for people)
Track: L   (sized up because: nhiều phần riêng: vỏ Tauri, cầu, replay, log, frontend, config (handoff U1 đề xuất L); footprint: 30 files)
Risk: low
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && cargo test --workspace`
Started: 2026-12-09
Base: 22bae00
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 22bae00 tree 72cf9921e01c9c0b213b24c4e4d18a4c8e8bd1f3
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, một phần: các phần phụ thuộc nhau qua crate mt-desktop và frontend

## Handoff
- Sự kiện và dòng log: crates/mt-core/src/events.rs (LogRecord::parse chặt, to_line; Event::kind; tts_*/audio không có dạng log)
- Lọc log của mt-cli: apps/cli/src/sink.rs:117-170 (Sink.emit)
- OnEvent của phiên: crates/mt-engine/src/session/run.rs:46
- Bản debug của tauri 2.13 (không custom-protocol) dùng devUrl, không cần frontendDist (thử ở scratch); feature test của tauri chạy runtime giả
- *.jsonl bị .gitignore: cần dòng phủ định cho fixtures và replay
- Node 24 chạy .ts bằng type stripping: ui/src/engine/events.ts và session.ts không import @tauri-apps/api hay alias @/

## Tasks
1. **Vỏ Tauri và workspace** — AC-001
   - Files: `Cargo.toml`, `Cargo.lock`, `.gitignore`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/tauri.conf.json`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/src/main.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/tests/shell.rs`
2. **Cầu sự kiện và test hợp đồng** — AC-002 AC-003
   - Files: `apps/desktop/src-tauri/src/bridge.rs`, `apps/desktop/src-tauri/tests/bridge.rs`, `apps/desktop/fixtures/contract.jsonl`, `apps/desktop/fixtures/bridge-contract.json`, `ui/src/engine/events.ts`, `ui/tests/engine.test.mjs`
3. **Chế độ engine, replay và lệnh** — AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `apps/desktop/src-tauri/src/options.rs`, `apps/desktop/src-tauri/src/replay.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/tests/options.rs`, `apps/desktop/src-tauri/tests/replay.rs`, `apps/desktop/src-tauri/tests/commands.rs`, `apps/desktop/replay/demo-listen.jsonl`, `apps/desktop/replay/demo-speak.jsonl`
4. **Log JSONL như mt-cli** — AC-010
   - Files: `apps/desktop/src-tauri/src/log.rs`, `apps/desktop/src-tauri/tests/log.rs`
5. **Nguồn dữ liệu frontend và cửa sổ chính** — AC-009 AC-011
   - Files: `ui/src/engine/session.ts`, `ui/src/engine/source.ts`, `ui/src/App.tsx`, `ui/src/screens/Main.tsx`, `ui/package.json`, `ui/package-lock.json`, `ui/tests/engine.test.mjs`
6. **Config E6 và tài liệu** — AC-012
   - Files: `.sdlc/config.json`, `ui/README.md`, `README.md`

## Public Surface
- command `engine_status` — AC-008
- command `replay_start` — AC-008
- command `replay_stop` — AC-008
- env `MT_ENGINE` — AC-004
- env `MT_REPLAY` — AC-004
- env `MT_REPLAY_SPEAK` — AC-004
- env `MT_REPLAY_SPEED` — AC-004
- env `MT_LOG_DIR` — AC-010
- config `tauri.conf.json` — AC-001
- config `.sdlc/config.json commands.install/test/typecheck, areas.ui` — AC-012
- dependency `tauri 2` — AC-001
- dependency `tauri-build 2` — AC-001
- dependency `@tauri-apps/api` — AC-009

## UI mapping
- **Cửa sổ chính (`ui/src/screens/Main.tsx`)**, ảnh duyệt `main-{idle,running,error-key,error-no-audio}-{1280,960}-{light,dark}.png`: giữ nguyên thành phần và token đang có (`Card`, `Badge`, `Button`, `Switch`, `Alert`, `LevelMeter`, `Segmented`, `SelectField`, `Kbd`; `text-heading`, `text-body`, `text-label`, `text-meta`, `bg-speaker-*`, `shadow-e2`). Chỉ đổi nguồn dữ liệu: `MainView` (đang chạy, đã dừng do key, không có âm thanh, đồng hồ, dòng cuối, Nói bật) từ mock hay engine; nút Bắt đầu/Dừng gọi `replay_start`/`replay_stop` ở chế độ replay; ở `real` nút Bắt đầu tắt (dạng `disabled` sẵn có của `Button`, như ảnh `main-error-key`). Không thành phần, token hay biến thể mới.
- Các màn khác không đổi ở U1.

## Test lock
- `apps/desktop/src-tauri/tests/bridge.rs` sha256:6e3fefd1d5f0e17d393000ff84f6bd2d2ccaa1b820e198377bb36722b4e0b10c
- `apps/desktop/src-tauri/tests/commands.rs` sha256:ca52f1a47e0a9b78b68cfbc275768cda871f984a10554344511000986b89581d
- `apps/desktop/src-tauri/tests/log.rs` sha256:0e069f0a0d7259b12aa455959b19d685e64fdcfbeef5974386145d694a5fa87c
- `apps/desktop/src-tauri/tests/options.rs` sha256:d25964facfe6c5474b2f2599018c49a7b54d90541df9b41e6a998813a3e73361
- `apps/desktop/src-tauri/tests/replay.rs` sha256:7440df012eb047212dd7e1f0cab457344120006a9744001b07a5e9c537888d5b
- `apps/desktop/src-tauri/tests/shell.rs` sha256:d5a7023759885cc4101dd457e222fd2dc4c357eacf6325a7b1d2a3c39d6a060a
- `ui/tests/engine.test.mjs` sha256:b8c9a443cbedbfbd97dbc768fc1e09ac3371aa8fefa585bc68e2d50120cb77d3

## Gate log
- 2026-12-09 Stage 1: pass — plan self-approved (L): (1) mỗi mục phạm vi U1 có AC (AC-001..012), README và ticket license ở DoD/Review; (2) không câu hỏi mở; (3) quyết định theo spec E4–E11, Q2, Q5 và code, chỗ còn lại chọn hướng an toàn theo lời Danh; (4) không gì không đảo được
- 2026-12-09 Stage 2: pass
- 2026-12-09 review: ran code, UI (Code: L, Public Surface không rỗng, diff lớn; UI: diff chạm areas.ui ui/**, apps/desktop/**), self-chosen: L; Security không kích hoạt (không chạm areas.sensitive, risk low)
- 2026-12-09 Stage 3: fail — review r1: code FAIL (CR-1 high, CR-2 medium bug, CR-3 unconfirmed); UI PASS với medium UI-1..3: sửa test trước
- 2026-12-09 Trust anchor (.sdlc/config.json: commands.install/test/typecheck, areas.ui theo E6): Danh trả lời Accept, coordinator đợt C chuyển lời
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 3: fail — review r2: code PASS, sửa CR2-1 (medium) test trước, kèm CR2-3, CR2-4, FP2-1; CR2-2 ticket
- 2026-12-09 Stage 2: pass
- 2026-12-09 Stage 3: pass — review 2 vòng: code r1 FAIL→sửa, r2 PASS (CR2-1 sửa test trước, low sửa/ticket); UI r1 PASS (medium sửa/deviation)

## Deviations
- 2026-12-09 .sdlc/config.json What: lệnh test dùng node --test "ui/tests/*.test.mjs" thay cho node --test ui/tests. Why: Node 24 coi đối số ui/tests là một module và báo MODULE_NOT_FOUND; mẫu glob do chính node mở rộng, chạy được dưới mọi shell. Effect: chạy đúng các file test của ui/tests như spec muốn.
- 2026-12-09 ui/tests/design.test.mjs What: hàm read chuẩn hoá CRLF thành LF. Why: trên danh-station git checkout với core.autocrlf=true nên research.md có CRLF và test AC-001 của change thiết kế đỏ ngay ở Base; lệnh test mới chạy file này. Effect: không nới kiểm tra nào, chỉ bỏ phụ thuộc vào kiểu xuống dòng.
- 2026-12-09 ui/src/engine/*.ts, ui/src/screens/Main.tsx What: export TypeScript mới của frontend: kiểu sự kiện (Dir, Kind, Payloads, EngineEvent, Mishear, Pitch, VoicePick, Played, ReplayToken, Replayed, TranslationTerm, Config), decodeEnvelope; SessionState, initialSession, reduce, replayEnded, mainView, MainView; EngineStatus, inTauri, useEngineMain; MainWindow. Why: Public Surface của plan chỉ ghi lệnh, biến môi trường và dependency, không liệt kê từng export TS mà phạm vi 'kiểu TypeScript trong ui/src/engine' và 'lớp nguồn dữ liệu' cần. Effect: không thêm hành vi ngoài AC-003, AC-009; các kiểu là hợp đồng cho U2–U8.
- 2026-12-09 apps/desktop/src-tauri/src/*.rs What: export Rust công khai của lib mt_desktop (bridge::{EVENT, STATUS_EVENT, Envelope, dir_name, envelope, forward, sink}, commands::{Status, OnStatus, Engine, engine_status, replay_start, replay_stop}, log::AppLog, options::{Mode, Options, parse}, replay::{DEMO_LISTEN, DEMO_SPEAK, parse_log, load, Player, play}, run), cờ dòng lệnh --engine, --replay, --replay-speak, --speed, --log-dir và feature cargo custom-protocol. Why: review r1 (CR-7, FP-1): Public Surface chỉ ghi lệnh Tauri, biến môi trường và dependency. Effect: không đổi hành vi; ghi để đủ bề mặt.
- 2026-12-09 ui/src/screens/Main.tsx What: nút Tạm dừng trong cửa sổ engine vẫn bật nhưng chưa làm gì (review r1 UI-3). Why: tạm dừng là lệnh phiên (Command::Pause/Resume) thuộc U2; tắt nút sẽ làm ảnh trạng thái đang chạy lệch ảnh duyệt. Effect: U2 nối nút vào lệnh pause/resume.
- 2026-12-09 apps/desktop/src-tauri/tests/log_review.rs, apps/desktop/src-tauri/tests/replay_review.rs, ui/tests/engine-review.test.mjs, engineNote What: ba file test mới cho các finding review r1 (CR-1, CR-3, CR-2/UI-1) và export TS engineNote trong ui/src/engine/session.ts (lý do không khởi động được, hiện ở chân trang). Why: sửa finding review vòng 1 theo kiểu test trước; tách file để không sửa test đã khoá của AC. Effect: không đổi hành vi đã duyệt; replay không còn panic, mỗi lần chạy một file log, lỗi hiện trong cửa sổ.

## Open questions
-

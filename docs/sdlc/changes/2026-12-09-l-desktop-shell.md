# U1 · Vỏ app Tauri, cầu sự kiện, engine phát lại

## Why

**Request (verbatim):**

```
Dựng app desktop Tauri 2 tại `apps/desktop`, dùng `ui/` làm frontend, nối vào lõi Rust bằng một cầu sự kiện, kèm chế độ engine phát lại log JSONL để kiểm giao diện không cần API. Track đề xuất: L.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U1, E4–E11; docs/sdlc/design-system.md; docs/sdlc/changes/2026-12-03-l-ui-v2-design.md; `mt_core::events` (C03).
Phạm vi:
- `apps/desktop/src-tauri` là thành viên workspace cargo; `frontendDist` trỏ `ui/dist`, `devUrl` trỏ Vite. Capability của webview chỉ gồm những gì change cần (không `fs`, `shell`, `http`).
- Cầu: mọi sự kiện của `mt_core::events` đi sang frontend với tên và payload giữ nguyên (Q2). Kiểu TypeScript tương ứng nằm trong `ui/src/engine/`. Test hợp đồng: một file JSONL hư cấu có đủ mọi loại sự kiện, đọc bằng Rust, đi qua cầu, và frontend nhận đúng từng trường.
- Hai chế độ engine: `real` (mt-engine) và `replay` (đọc JSONL hư cấu, phát theo mốc thời gian trong log, có hệ số tăng tốc). Chọn bằng cờ dòng lệnh hoặc biến môi trường; replay không mở thiết bị âm thanh và không gọi mạng. Có sẵn một log replay hư cấu đủ cho mọi trạng thái trong ảnh đã duyệt.
- Lệnh Tauri trong change này: trạng thái engine, bắt đầu và dừng replay. Lệnh của phiên thật để U2.
- Màn hình đọc dữ liệu qua một lớp nguồn dữ liệu đổi được giữa `ui/src/mock` (route duyệt thiết kế vẫn chạy như cũ) và engine.
- App ghi log JSONL cùng định dạng `--log` của mt-cli khi bật (F-57), để `tools/m1_latency.py` chạy được trên log của app.
- E6: sửa `.sdlc/config.json`. `install` thêm `npm --prefix ui ci`; `test` thêm `node --test ui/tests` và build `ui/` trước `cargo test --workspace` (tauri-build cần `frontendDist` có sẵn lúc biên dịch); `typecheck` kiểm kiểu TS của `ui/`; `areas.ui` thêm `ui/**`, `apps/desktop/**`. Plan nêu từng dòng đổi.
- Cập nhật `ui/README.md` (đang ghi là chưa nối engine).
Lưu ý: crate mới dùng `license.workspace`; `Cargo.toml` của workspace vẫn ghi `license = "MIT"` trong khi `LICENSE` đã là proprietary: ghi ticket, không sửa ở đây.
Bằng chứng: test hợp đồng cầu; app chạy ở replay và ảnh cửa sổ chính ở trạng thái đang chạy, so theo E9; `test`, `lint`, `typecheck` mới đều xanh sau commit cuối.
Không bao giờ: bundle, installer, ký số; chạm `installer.iss`, `build.bat`, `MeetingTranslator.spec`; plugin ngoài E5.
Dừng và hỏi: nếu cầu đòi đổi tên hay payload sự kiện; nếu lệnh `test` mới cần toolchain ngoài Rust, Python, Node và WebView2 đã có trên danh-station.
```

Spec: `meeting-translator-spec@5e57783+worktree:handoff/dot-c-ui.md` (file chưa commit trong repo spec lúc Define), mục "Quyết định trước" E1–E11 và change U1; `handoff/loi-rust.md` "Quy tắc chung" và Q2, Q5; `handoff/dot-a2.md` D4.

Đợt C (Danh, 2026-12-09) làm giao diện trước rồi kiểm chức năng qua giao diện. U1 là nền cho U2–U8: một app Tauri 2 chạy được, nối frontend `ui/` (7 màn đã duyệt ở `2026-12-03-l-ui-v2-design`) vào lõi Rust qua một cầu sự kiện giữ nguyên hợp đồng C03, và một engine phát lại log JSONL hư cấu để agent chạy và chụp giao diện mà không cần API, mic hay cáp ảo (E8). App ghi log cùng định dạng `mt-cli --log` để M1 (`tools/m1_latency.py`) chạy được trên log của app ở Buổi kiểm qua UI.

**The user's words:** Không hỏi (chạy không người, theo `handoff/dot-c-ui.md`; Danh dặn chỗ không critical thì chọn hướng an toàn nhất và ghi vào Decisions). Cầu không đổi tên hay payload sự kiện nào và lệnh `test` mới chỉ cần Rust, Python, Node và WebView2, nên "Dừng và hỏi" của request không kích hoạt.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Crate mới `mt-desktop` tại `apps/desktop/src-tauri` (lib `mt_desktop` + bin), thành viên workspace, `version/edition/license/publish.workspace`. `tauri.conf.json`: `frontendDist` = `../../../ui/dist`, `devUrl` = `http://localhost:5173` (cổng mặc định của Vite), `bundle.active = false`, icon dùng lại `assets/app.ico`; cửa sổ chính 1280×800 (kích thước ảnh duyệt), tối thiểu 960×600 | Đặt frontend trong `apps/desktop/ui`; chép icon | Request chỉ định `ui/` là frontend; `bundle.active = false` giữ E4 ngay trong cấu hình; không thêm file nhị phân |
| Không thêm `@tauri-apps/cli`. Chạy app bằng `cargo run -p mt-desktop` (dev, cần Vite) hoặc `cargo run -p mt-desktop --features custom-protocol` (nhúng `ui/dist`) | Thêm CLI (E5 cho phép) | Không change nào cần nó; ít dependency hơn là an toàn hơn (recurring defect "unrequested dev dependencies"). `tauri build --no-bundle` để lúc cần |
| Dependency mới: Rust `tauri` 2 (mặc định; dev thêm feature `test` cho runtime giả), `tauri-build` 2; npm `@tauri-apps/api` (dependency). Ngoài ra chỉ dùng crate đã có trong workspace: `mt-core`, `mt-engine`, `serde`, `serde_json`. Cờ dòng lệnh tự đọc, không `clap` | `clap` (Q5 cho phép); `tokio` cho replay | Hai cờ và một luồng phát lại không cần thêm crate |
| Capability `default` cho cửa sổ `main`: `core:event:allow-listen`, `core:event:allow-unlisten` và ba lệnh của app (`allow-engine-status`, `allow-replay-start`, `allow-replay-stop`, khai báo qua `AppManifest` của `tauri-build`, nên lệnh không khai báo bị từ chối). CSP chặt: `default-src 'self'`, `connect-src ipc: http://ipc.localhost`, `style-src 'self' 'unsafe-inline'`, `img-src 'self' data:`, `font-src 'self' data:` | `core:default`; CSP `null` | Capability tối thiểu theo request; `unsafe-inline` chỉ cho style vì Radix chèn style |
| **Cầu (Q2).** Một kênh sự kiện Tauri `mt-event`, payload `{"dir": "listen"\|"speak", "kind": <tên C03>, "track": <số>, "text": <payload>}`. `kind` là `Event::kind()`; `text` là đúng giá trị JSON mà `LogRecord::to_line` ghi ở trường `text` (cùng cách viết số nguyên/thực của Python). `tts_start`/`tts_end` (không có dạng log) đi với `text` là câu / `""` và `track` của chúng; các kind khác `track` 0 | Mỗi kind một tên sự kiện Tauri; đổi payload cho tiện frontend | Tên và payload giữ nguyên, phong bì chỉ thêm chiều và track mà Python truyền ngoài payload (`on_event(direction, kind, payload)`, `(track, payload)`) |
| `audio` không đi qua cầu | Gửi PCM sang webview | `docs/parity/events.md`: `audio` "never sent to the interface"; Python không bao giờ đưa nó tới app. Không phải đổi hợp đồng |
| Không sửa `crates/`: cầu dùng API công khai sẵn có (`LogRecord::at(..).to_line()`, `Event::kind()`) | Thêm hàm `Event::payload()` vào mt-core (E11 cho phép) | Không cần đổi lõi thì không đổi |
| Chế độ `real`: dựng `OnEvent` của `mt_engine::session` từ cầu (cùng đường với replay), chưa tạo `Session` vì lệnh phiên là U2 và tạo phiên cần key (E8 cấm đọc `.env`). Nút Bắt đầu bị tắt ở chế độ này | Tạo `Session` ngay | Lệnh phiên thật để U2; không đọc key |
| **Chọn chế độ:** `--engine real\|replay` hoặc `MT_ENGINE`; cờ thắng biến môi trường; mặc định `real`. Replay: `--replay <file>` / `MT_REPLAY` (chiều Nghe), `--replay-speak <file>` / `MT_REPLAY_SPEAK` (chiều Nói), `--speed <x>` / `MT_REPLAY_SPEED` (số thực dương hữu hạn, mặc định 1). Không cho file nào thì phát log demo nhúng sẵn (`include_str!` từ `apps/desktop/replay/`). Giá trị sai: một dòng lỗi tiếng Việt trên stderr, mã thoát 2, không mở cửa sổ | Một file cho cả hai chiều | Log của `mt-cli` và của app là một chiều một file; nhúng log demo để app chạy được từ bất kỳ thư mục nào |
| **Replay** đọc từng dòng bằng `LogRecord::parse` (chặt như Python ghi); một dòng hỏng thì cả lần phát bị từ chối, lỗi nêu file và số dòng. Hai chiều trộn theo `t`, mỗi sự kiện phát không sớm hơn `t / speed` giây sau khi bắt đầu; một luồng `std::thread` với `Condvar` để dừng ngay. Bắt đầu khi đang phát thì dừng lần cũ trước. Hết log hoặc bị dừng thì phát sự kiện trạng thái `mt-engine` | Tokio; bỏ qua dòng hỏng | Replay không cần runtime async; bỏ qua dòng hỏng che lỗi của log |
| **Log JSONL (F-57)** bật bằng `--log-dir <thư mục>` / `MT_LOG_DIR`; mỗi chiều một file `<listen\|speak>-<giây unix>.jsonl`, mở khi chiều đó có sự kiện đầu tiên, dòng `[log] <path>` ra stderr. Lọc như `Sink.emit` của mt-cli: bỏ `dst_partial` và payload rỗng (trừ `endpoint`), `tts_*` không ghi, `audio` ghi `audio_start` khi tiếng bắt đầu lại sau 0,5 s; `config` và `audio_start` đọc từ log replay được ghi nguyên. Lỗi ghi: báo một lần và ngừng ghi | Một file chung; tên theo ngày giờ địa phương như mt-cli | `m1_latency.py` so từng chiều; tên theo giây unix không cần API Windows và không ghi đè log cũ |
| **Nguồn dữ liệu frontend.** `ui/src/engine/events.ts` (kiểu và hàm `decodeEnvelope` kiểm từng trường), `session.ts` (hàm thuần gộp sự kiện thành trạng thái phiên), `source.ts` (nghe `mt-event`/`mt-engine`, gọi lệnh). `Main` nhận một `MainView`; route duyệt `?screen=main&state=…` dựng `MainView` từ `ui/src/mock` như cũ, app Tauri mở không có `?screen` thì dựng từ engine. Ở U1 engine điền: đang chạy/idle theo `started`/`stopped`, đồng hồ từ `started`, dòng cuối (người nói và bản dịch `dst`/`same` của chiều Nghe). Trạng thái lỗi (không có âm thanh, key bị từ chối) để U2 | Viết lại các màn khác ngay | Request chỉ yêu cầu lớp đổi được; ánh xạ lỗi và các màn khác là U2–U8 |
| Theme của app theo `prefers-color-scheme` của Windows; route duyệt vẫn theo `?theme` | Cố định sáng | Ảnh duyệt có cả hai theme |
| Tên người nói ở engine: `Người nói <n>` (màu `speaker-((n-1) mod 6)+1`) | Tên giả của mock | Engine chỉ có nhãn số; lệch chữ do dữ liệu thật được phép theo E9 |
| `*.jsonl` bị `.gitignore` bỏ qua (log họp thật): thêm hai dòng phủ định cho `apps/desktop/fixtures/*.jsonl` và `apps/desktop/replay/*.jsonl` | Đổi đuôi file | Fixture hư cấu phải được commit; log thật vẫn bị bỏ qua |
| **E6, `.sdlc/config.json`** (từng dòng ở plan): `install` thêm `&& npm --prefix ui ci`; `test` thêm `&& node --test "ui/tests/*.test.mjs" && npm --prefix ui run build` trước `&& cargo test --workspace` (Node 24 không nhận thư mục `ui/tests` làm đối số: báo `MODULE_NOT_FOUND`, nên dùng mẫu glob do node tự mở rộng); `lint` không đổi (`cargo fmt --all` và `cargo clippy --workspace` đã gồm crate mới; bản debug dùng `devUrl` nên không cần `ui/dist`, đã thử với tauri 2.13); `typecheck` từ `null` thành `npm --prefix ui run typecheck` (script mới `tsc -b`); `areas.ui` thêm `ui/**`, `apps/desktop/**`. Phần Python và cargo giữ nguyên | Thêm build `ui/` trước clippy; thêm linter TS; để `design.test.mjs` đỏ trên máy checkout CRLF | `test` build `ui/` trước `cargo test` đúng như spec (bản nhúng `custom-protocol` cần nó). Linter TS sẽ là dependency mới ngoài E5. `ui/tests/design.test.mjs` (của change thiết kế) đỏ ngay ở Base trên danh-station vì `core.autocrlf=true` cho `research.md` dòng CRLF; hàm `read` của nó chuẩn hoá CRLF thành LF, không nới kiểm tra nào |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** U1 phạm vi 1: `Cargo.toml` của workspace có `apps/desktop/src-tauri`; crate dùng `license.workspace`; `tauri.conf.json` có `frontendDist` trỏ `ui/dist`, `devUrl` trỏ Vite, `bundle.active` là `false`; capability của webview chỉ gồm `core:event:allow-listen`, `core:event:allow-unlisten`, `allow-engine-status`, `allow-replay-start`, `allow-replay-stop` (không quyền `fs`, `shell`, `http` nào).
- **AC-002** U1 phạm vi 2 (phía Rust): mỗi dòng của `apps/desktop/fixtures/contract.jsonl` (mọi kind có dạng log, cả hai dạng `replayed`, `pause` số nguyên và số thực), đọc bằng `LogRecord::parse` và đưa qua cầu, tới listener `mt-event` của một app Tauri (runtime giả) với `kind` bằng tên trong log và `text` bằng đúng payload trong log; `tts_start`/`tts_end` tới với câu và `track`; `audio` không tới; danh sách phong bì bằng `apps/desktop/fixtures/bridge-contract.json`.
- **AC-003** U1 phạm vi 2 (phía frontend): `decodeEnvelope` của `ui/src/engine/events.ts` nhận mọi phong bì trong `bridge-contract.json` và mỗi trường của payload đã giải mã bằng trường tương ứng trong dòng JSONL; phong bì có kind lạ, chiều lạ hay trường sai kiểu bị từ chối với lỗi nêu kind.
- **AC-004** U1 phạm vi 3: chế độ chọn bằng `--engine` hoặc `MT_ENGINE` (cờ thắng, mặc định `real`), tốc độ bằng `--speed`/`MT_REPLAY_SPEED`, file bằng `--replay`/`--replay-speak` hoặc biến môi trường; giá trị chế độ lạ, tốc độ không phải số dương hữu hạn hay cờ thiếu giá trị cho lỗi tiếng Việt nêu cờ đó.
- **AC-005** U1 phạm vi 3: replay phát sự kiện của hai chiều theo thứ tự `t`, mỗi sự kiện không sớm hơn `t / speed` sau khi bắt đầu; `replay_stop` làm ngừng mọi sự kiện sau đó; hết log thì trạng thái về không phát.
- **AC-006** U1 phạm vi 3: log replay có một dòng không đúng dạng Python ghi thì không phát gì và lỗi nêu tên file và số dòng.
- **AC-007** U1 phạm vi 3: log demo nhúng sẵn (`apps/desktop/replay/demo-listen.jsonl`, `demo-speak.jsonl`) đọc được bằng `LogRecord::parse` và có sự kiện cho mọi trạng thái trong ảnh đã duyệt: `started` của hai chiều, ≥ 12 s `level` dưới 0,2 sau `started` (không có âm thanh), dòng `src`/`dst` với `speaker`/`dst_speaker`, partial đang dở cuối log (phụ đề, transcript đang nói), `same`, `replayed` cả hai dạng (transcript đang đọc lại), `error` rồi `stopped`.
- **AC-008** U1 phạm vi 4: `engine_status` trả chế độ, đang phát hay không và tốc độ; ở chế độ `real`, `replay_start` bị từ chối với thông báo tiếng Việt và không phát gì; ở `replay`, `replay_start` rồi `replay_stop` đổi trạng thái tương ứng.
- **AC-009** U1 phạm vi 5: trạng thái phiên mà `session.ts` gộp từ log demo đi qua idle → đang chạy (đồng hồ chạy, dòng cuối là người nói và bản dịch mới nhất của chiều Nghe) → dừng sau `stopped` của cả hai chiều; route duyệt `?screen=main` vẫn dựng từ `ui/src/mock` (test `design.test.mjs` và ảnh duyệt không đổi).
- **AC-010** U1 phạm vi 6 (F-57): với thư mục log bật, mỗi chiều được ghi một file JSONL mà mỗi dòng đọc lại được bằng `LogRecord::parse`; lọc như `Sink.emit` của mt-cli (bỏ `dst_partial`, payload rỗng trừ `endpoint`, `tts_*`), và `audio` ghi `audio_start` khi tiếng bắt đầu lại sau hơn 0,5 s.
- **AC-011** E9: app chạy ở chế độ replay, ảnh cửa sổ chính ở trạng thái đang chạy (sáng và tối) khớp bố cục, màu và thành phần của `main-running-1280-{light,dark}.png`.
- **AC-012** E6: `.sdlc/config.json` chỉ đổi `commands.install`, `commands.test`, `commands.typecheck` và `areas.ui` như Decisions, và `test`, `lint`, `typecheck` mới chạy xanh sau commit cuối.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/desktop/src-tauri/tests/shell.rs › shell_is_a_workspace_member_with_a_minimal_capability | `cargo test -p mt-desktop --test shell` |
| AC-002 | apps/desktop/src-tauri/tests/bridge.rs › every_logged_kind_reaches_the_webview_unchanged | `cargo test -p mt-desktop --test bridge` |
| AC-003 | ui/tests/engine.test.mjs › decodes every bridge envelope field by field | `node --test ui/tests/engine.test.mjs` |
| AC-004 | apps/desktop/src-tauri/tests/options.rs › engine_mode_speed_and_files_from_flags_or_env | `cargo test -p mt-desktop --test options` |
| AC-005 | apps/desktop/src-tauri/tests/replay.rs › replay_plays_both_directions_on_time_and_stops | `cargo test -p mt-desktop --test replay` |
| AC-006 | apps/desktop/src-tauri/tests/replay.rs › a_malformed_line_names_the_file_and_line | `cargo test -p mt-desktop --test replay` |
| AC-007 | apps/desktop/src-tauri/tests/replay.rs › demo_logs_cover_every_approved_state | `cargo test -p mt-desktop --test replay` |
| AC-008 | apps/desktop/src-tauri/tests/commands.rs › commands_report_and_drive_the_replay | `cargo test -p mt-desktop --test commands` |
| AC-009 | ui/tests/engine.test.mjs › the demo replay drives the main view from idle to running to stopped | `node --test ui/tests/engine.test.mjs` |
| AC-010 | apps/desktop/src-tauri/tests/log.rs › the_app_log_is_written_as_mt_cli_writes_it | `cargo test -p mt-desktop --test log` |
| AC-011 | manual | Cần chạy app thật ở replay và chụp cửa sổ (skill `danh-runbook:visual-check`); không có test tự động so ảnh |
| AC-012 | manual | Kiểm diff của `.sdlc/config.json` trong Review; `verify.py` chạy chính các lệnh mới |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `README.md` (bố cục dự án, dòng test node) và `ui/README.md` (chạy app desktop, cờ và biến môi trường, cầu sự kiện).
- [x] Screenshots of every window a UI change touches — `.sdlc/state/2026-12-09-l-desktop-shell/ui/main-{idle,running,running-waiting}-1280-{light,dark}.png`, chụp app thật ở chế độ replay.
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi Python, import hay asset của bản Python.
- [x] User guide notes any new meeting data sent to a third party — n/a: không gửi dữ liệu mới cho bên thứ ba (replay không gọi mạng).

## Must never break

- Tên và payload của mọi sự kiện C03 không đổi (Q2); `crates/` và golden không đổi.
- Replay không mở thiết bị âm thanh, không gọi mạng, không đọc `.env` hay kho bí mật (E8): module replay và lệnh của app không gọi `mt_platform` hay client mạng nào.
- Route duyệt thiết kế (`?screen=…&state=…`) và các ảnh đã duyệt hiển thị như trước.
- Bản Python và đóng gói không bị chạm: `app.py`, `main.py`, `mt/**`, `build.bat`, `installer.iss`, `MeetingTranslator.spec`, `requirements*.txt`, `.github/**`, `.sdlc/baseline.md`.
- Phần Python và cargo đang có của các lệnh trong `.sdlc/config.json` giữ nguyên (E6).
- Không bundle, installer hay ký số (E4).

## Failure modes

- Log replay hỏng hoặc không đọc được (dữ liệu từ đĩa) → AC-006.
- Cờ hay biến môi trường sai → AC-004.
- Dừng replay khi luồng đang chờ sự kiện kế (dùng chung trạng thái giữa lệnh và luồng phát) → AC-005, AC-008.
- Ghi log lỗi giữa chừng (đĩa đầy, thư mục không có) → báo một lần, app chạy tiếp, phần đã ghi vẫn là JSONL hợp lệ → AC-010.
- Webview nhận payload sai kiểu → AC-003.

## Out of scope

- Lệnh phiên thật (bắt đầu/dừng Nghe, Nói, thiết bị, ngôn ngữ), ánh xạ lỗi sang trạng thái lỗi đã duyệt, nút Tạm dừng: U2.
- Các màn khác nối engine (overlay, transcript, Notes, settings, first run, thanh thu gọn): U3–U8.
- `tauri-plugin-single-instance`: U8.
- Sửa `license = "MIT"` của workspace (ticket).
- Linter cho TypeScript (cần dependency ngoài E5).

## UI evidence

- manual: không bật `guards.ui_evidence`; ảnh E9 nằm ở `.sdlc/state/2026-12-09-l-desktop-shell/ui/`.
- So với ảnh duyệt cùng màn, trạng thái, theme (`.sdlc/state/2026-12-03-l-ui-v2-design/ui/`), ngưỡng 40/255: idle 0,35% (sáng) / 0,38% (tối); running 0,74% / 0,73%. Chỉ khác dữ liệu (đồng hồ, "Người nói 2", câu thoại), bố cục, màu và component khớp.
- Ảnh chờ duyệt (trạng thái engine sinh ra, chưa có ảnh duyệt, dựng từ component và token sẵn có):
  - `main-running-waiting-1280-{light,dark}.png`: đang chạy, chưa có câu dịch, chân trang "Đang chờ câu dịch đầu tiên…" (chữ muted).
  - Chế độ real, nút Bắt đầu tắt và chân trang báo "Chế độ real chưa có lệnh phiên…": chưa chụp, vì E8 chỉ cho chạy app ở replay; dùng `Button` disabled như ảnh duyệt `main-error-key`.

## Review

Vòng 1 (code-reviewer opus: FAIL — CR-1, CR-2; ui-reviewer opus: PASS với 3 medium). Báo cáo ở `.sdlc/.work/findings/2026-12-09-l-desktop-shell/`.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR-1 | high | `Duration::from_secs_f64(t / speed)` panic với tốc độ rất nhỏ hay `t` rất lớn; luồng chết, trạng thái kẹt ở "đang phát" | Sửa: `try_from_secs_f64` + `checked_add`, thời điểm không tới được thì chờ lệnh dừng; cờ `playing` tắt bằng drop guard kể cả khi sink panic. Test `tests/replay_review.rs` |
| CR-2 | medium | Lỗi replay (file hỏng, dòng sai) và lỗi `engine_status` chỉ vào console | Sửa: in stderr `[replay] …`, hiện ở chân trang cửa sổ (`engineNote`). Test `ui/tests/engine-review.test.mjs` |
| CR-3 | medium | Một file log mỗi hướng cho cả đời app, lần phát sau nối tiếp và `t` không về 0 | Sửa: mỗi `started` mở file mới (`listen-<unix>[-n].jsonl`), không ghi đè. Test `tests/log_review.rs` |
| CR-4 | low (test gap 5) | Chưa test lỗi ghi giữa chừng sau khi mở file | Ticket |
| CR-5 | low | Bản release dùng subsystem GUI nên stderr mất | Ticket (U8: log ra file/hộp thoại) |
| CR-6 | low | `env::args()` panic với đối số không Unicode | Sửa: `args_os` + báo lỗi, mã thoát 2 |
| CR-7, FP-1 | low | Public surface Rust, cờ CLI, feature `custom-protocol` chưa ghi | Ghi deviation |
| FP-2, UI-5 | low | Theme đặt trong lúc render | Sửa: `useEffect` + lắng nghe `matchMedia` change |
| UI-1 | medium | Chế độ real hay lỗi status: nút tắt mà chân trang vẫn bảo bấm Bắt đầu | Sửa cùng CR-2 (`engineNote`) |
| UI-2 | medium | Chỉ Nghe chạy thì thẻ Nói vẫn có meter động | Sửa: meter Nói theo `running && on` |
| UI-3 | medium | Tạm dừng bật mà không làm gì | Deviation, U2 nối lệnh pause/resume |
| UI-4 | low | Chân trang trống khi chưa có câu dịch | Sửa: "Đang chờ câu dịch đầu tiên…" |

Vòng 2 (code-reviewer opus: PASS, `code-reviewer-r2.md`). Các sửa vòng 1 đúng; thêm:

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR2-1 | medium | Log mở file mới ở `started` nhưng một lần chạy bắt đầu bằng `config`, nên `config` rơi vào file riêng hoặc file của lần trước | Sửa: lần chạy mới bắt đầu ở `config`, hoặc ở `started` khi lần hiện tại đã có `started`. Test `a_run_that_opens_with_its_config_keeps_it_in_its_own_log` |
| CR2-2 | low | Sink panic thì `playing` tắt nhưng không gửi trạng thái, cửa sổ vẫn "Đang dịch" | Ticket |
| CR2-3 | low | Biến `MT_*` không Unicode bị coi như chưa đặt | Sửa: báo lỗi, mã thoát 2 |
| CR2-4 | low | Theme đặt sau lần vẽ đầu, cửa sổ tối có thể nháy sáng | Sửa: `useLayoutEffect` |
| FP2-1 | low | Chú thích đầu file test nhắc lịch sử review | Sửa |

Review dừng ở 2 vòng (`review_rounds` = 2); vòng 2 PASS nên không cần hỏi Review cap.

Tickets: CR2-2 (trạng thái khi sink panic); CR-4 (test lỗi ghi giữa chừng); CR-5 (stderr ở bản release); `license = "MIT"` của workspace khác LICENSE; nút Tạm dừng và lệnh phiên (U2); ánh xạ lỗi engine sang trạng thái lỗi đã duyệt (U2).

AC thủ công: AC-011 làm (ảnh E9 ở trên); AC-012 làm (reviewer đối chiếu `.sdlc/config.json`: chỉ đổi `commands.install`, `commands.test`, `commands.typecheck`, `areas.ui`).

# U2 · Cửa sổ chính: Nghe và Nói

## Why

**Request (verbatim):**

```
Nối cửa sổ chính của app desktop vào phiên thật của mt-engine: chọn chiều Nghe và Nói, thiết bị, ngôn ngữ; bắt đầu và dừng; ba trạng thái idle, đang chạy, lỗi như ảnh đã duyệt. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U2, E8, E9, E11; product/feature-inventory.md F-01–F-16, F-26; ảnh đã duyệt của màn main (idle, running, error: không có âm thanh, key bị từ chối).
Phạm vi:
- Lệnh Tauri cho phiên: liệt kê thiết bị (C24), bắt đầu và dừng chiều Nghe, chiều Nói, cả hai; đổi ngôn ngữ khi đang chạy (C17, C37). Đọc `app.py` tại tag để biết đúng các điều khiển và mặc định của cửa sổ chính bản Python.
- Lỗi từ engine (không có âm thanh, key bị từ chối, mất kết nối) hiện đúng trạng thái lỗi đã duyệt; lỗi chưa có ảnh: theo E9.
- Dừng phiên luôn khôi phục âm lượng và định tuyến (C27, C28), kể cả khi đóng app khi đang chạy.
Bằng chứng: test Rust cho các lệnh với bản giả nền tảng và server giả Soniox (bắt đầu, dừng, lỗi key, dừng khi đóng app thì gọi khôi phục); ảnh ba trạng thái ở replay so theo E9.
Không bao giờ: chạy phiên thật trên máy; đổi thiết bị mặc định của Windows.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U2), `handoff/loi-rust.md` (Quy tắc chung, Q1–Q8), `product/feature-inventory.md` F-01–F-16, F-26; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/main-*.png`. Bản Python tham chiếu: `app.py` tại tag (`_direction_card`, `plan`, `_start_dir`, `toggle_run`, `toggle_pause`, `set_dir`, `_update_original`, `_update_routing`, `poll`, `_silence_check`, `on_event`, `quit`).

U1 dựng vỏ app và engine phát lại; cửa sổ chính mới chỉ chạy được ở replay. U2 nối nó vào `mt_engine::session::Session`: hai thẻ Nghe và Nói chọn được nguồn, micro, ngôn ngữ, chế độ; Bắt đầu, Tạm dừng, Dừng chạy phiên thật; lỗi của engine hiện thành trạng thái lỗi đã duyệt; dừng hay đóng app luôn trả âm lượng và thiết bị của các app về như cũ. U1 để lại cho U2: nút Tạm dừng và ánh xạ lỗi engine.

**The user's words:** Không hỏi (chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical chọn hướng an toàn nhất và ghi vào Decisions). Ghi chú của coordinator: giữ đúng đường đọc key sẵn có, gom vào một chỗ, không thêm nơi đọc hay ghi key, không `std::env::set_var` sau khi app chạy; U4 (draft PR #58) sẽ thay bằng `KeyRing`.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Một controller `Live`** (`apps/desktop/src-tauri/src/live.rs`) cho cả hai chế độ, qua trait `Runner` (`runner.rs`): `SessionRunner` bọc `Session` của mt-engine (real), `ReplayRunner` bọc `Engine` phát lại của U1 (replay). Trạng thái cửa sổ (`Watch`, `watch.rs`) là máy trạng thái thuần đọc sự kiện C03 | Hai đường riêng cho real và replay | Ảnh ở replay chứng minh đúng màn của chế độ real; test Rust chạy cùng controller với nền tảng giả |
| **Key** đọc ở đúng một chỗ, `live::key_from_env()` (biến `SONIOX_API_KEY`, như `mt-cli` đọc), mỗi lần Bắt đầu; chỉ đi vào `Session::new`, không vào trạng thái, ghi chú hay lỗi gửi webview. Không đọc `.env`, không đọc kho bí mật, không `set_var` | Đọc `.env` rồi kho bí mật (F-52) ngay ở U2 | Coordinator: U4 thêm `KeyRing` và phần đọc key lúc khởi động; U2 không làm phần đọc key mới. Ticket "U4 thay bằng KeyRing". Thiếu key: Bắt đầu báo "Chưa có API key của Soniox (SONIOX_API_KEY), nên chưa bắt đầu được." |
| **Lệnh Tauri** `session_status`, `session_config`, `session_devices`, `session_start`, `session_stop`, `session_pause`, `session_dismiss`, `session_set(change)`; trạng thái đẩy qua sự kiện `mt-live` (bỏ qua thay đổi chỉ ở đồng hồ). Bỏ `engine_status`, `replay_start`, `replay_stop` của U1 (cửa sổ không còn dùng); capability chỉ còn 8 lệnh này và `core:event:allow-listen/unlisten` | Giữ lệnh cũ song song | Capability tối thiểu; replay đi qua cùng lệnh phiên |
| **Lựa chọn trên thẻ** khởi đầu từ `settings.json` (`mt_core::settings::load`, chỉ đọc; lỗi đọc thì mặc định), đổi trong lúc app chạy, không ghi lại | Ghi `settings.json` ngay | Lưu cài đặt là U5; không ghi file người dùng khi chưa có màn cài đặt |
| **Port `app.py plan`**: nguồn `system`/`app:<exe>`/`cable:<tên>`; Nói với chế độ `real` (giọng thật qua cáp, F-12), `key` (giữ phím, `WinHotkeys::key_down`, không đăng ký phím toàn cục), `always`; ngôn ngữ đích của Nói là các quick langs (`1 · English`…). Danh sách nguồn bỏ cáp mà Nói đang phát vào (tránh cuộc họp nghe lại chính nó) | Cho chọn mọi cáp | Như `app.py refresh_sources` |
| **Đổi khi đang chạy**: ngôn ngữ đổi `Live.langs` của phiên, không khởi động lại (C17, F-15); nguồn, micro hay chế độ thì khởi động lại riêng chiều đó ngay; bật/tắt một chiều thì chạy/dừng riêng chiều đó | Chờ 400 ms như Python | Không có lý do giữ độ trễ; test kiểm "không restart" bằng số sự kiện `started` |
| **Khôi phục (C27, C28, F-26, F-06, F-12)**: `Ops` giữ `Listening` (hạ âm lượng app họp), `Routing` (đưa app vào cáp khi nghe từ cáp), `MicRouting` (đưa mic của app họp sang cáp khi Nói giọng thật/`cable_auto`), `IdleVoice`. Dừng, Tạm dừng và `RunEvent::Exit` gọi khôi phục trước khi đóng phiên; backup ghi cạnh `settings.json` (`route_restore.json`, `mic_route_restore.json`) như bản Python. Replay không có `Ops` | Khôi phục sau khi phiên đóng | Đóng app khi đang chạy vẫn trả lại; replay không chạm hệ thống (E8) |
| **Ánh xạ lỗi** (`watch::classify`): chữ có `401`/`403`, `unauthorized`, `unauthenticated`, `api key` → key; `connect`, `closed`, `timed out`, `network`, `kết nối`, mã đóng `1xxx` → mất kết nối; còn lại → lỗi khác. Key bị từ chối: dừng cả phiên, khôi phục, Bắt đầu bị tắt, Alert đã duyệt; "Nhập lại key" gọi `session_dismiss` (U4 thay bằng màn nhập key). Lỗi khác không dừng phiên | Dừng phiên với mọi lỗi | Key sai thì chạy tiếp chỉ tốn lỗi; mất kết nối thì engine tự nối lại |
| **Không có âm thanh**: `SilenceHint` của mt-engine (mức dưới 0,2 trong 12 s) cho Nghe và Nói; chữ "{Teams\|Máy tính\|…} chưa phát tiếng nào trong 12 giây. Kiểm tra cuộc họp đang có tiếng, hoặc đổi nguồn." theo ảnh duyệt (ảnh ghi 20 giây là dữ liệu giả; số giây theo engine). "Đổi nguồn" đưa focus về ô Nguồn âm thanh | Số giây cố định 20 | Lệch dữ liệu được phép theo E9 |
| **Trạng thái chưa có ảnh** (E9, dựng từ component và token sẵn có): Alert destructive đầu màn cho mất kết nối ("Mất kết nối với dịch vụ dịch") và lỗi khác ("Chiều Nghe/Nói gặp lỗi") với nút Đóng; Tạm dừng (badge secondary "Tạm dừng · hh:mm:ss", nút Tiếp tục); Alert ghi chú dưới hai thẻ (cảnh báo của engine, app được chuyển vào cáp); Alert "Micro không có tín hiệu" ở thẻ Nói | Màn mới | Không màn nào mới; liệt kê ở UI evidence |
| `SelectField`, `Segmented` của `ui/src/screens/shared.tsx` nhận `onChange` tuỳ chọn: có thì có kiểm soát, không thì như cũ (route duyệt) | Component mới | Giữ route duyệt và ảnh đã duyệt nguyên |
| Sửa test của U1: `tests/shell.rs` (danh sách capability mới), xoá `ui/tests/engine-review.test.mjs` (kiểm `engineNote` của chế độ real "chưa có lệnh phiên", hành vi này bị bỏ vì real chạy được) | Giữ test cũ | Hành vi được thay theo phạm vi U2, không nới kiểm tra nào còn hiệu lực |
| Dependency: crate trong workspace `mt-platform`, `mt-dsp`; dev `tokio`, `tokio-tungstenite`, `futures-util` (Q5, đã có trong workspace) cho server Soniox giả | Crate mới ngoài Q5 | E5/Q5 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** C24: `session_devices` liệt kê nguồn Nghe (toàn hệ thống, từng app họp đang chạy "Ứng dụng: <tên>", từng cáp "Cable: <tên>" trừ cáp mà Nói phát vào) và micro (đầu là "Mặc định của Windows"), có báo cáp của Nói có hay không; `session_config` trả lựa chọn từ settings.
- **AC-002** Bắt đầu chạy chiều đang bật (Nghe) với key qua header, app họp bị hạ âm lượng theo `original_volume`; Dừng dừng phiên và trả âm lượng.
- **AC-003** Bắt đầu khi không có key hay không bật chiều nào: báo lỗi tiếng Việt, không chạy, không đổi âm lượng.
- **AC-004** C28: nguồn là cáp và Nói giọng thật: app được đưa vào cáp, mic app họp vào cáp; Dừng và đóng app (`shutdown`) khi đang chạy trả cả hai về thiết bị cũ; sau khi đóng không chạy lại được.
- **AC-005** C27: đóng app khi đang dịch trả âm lượng app họp và phiên kết thúc.
- **AC-006** Key bị Soniox từ chối (401): trạng thái lỗi key ở chiều đó, phiên dừng, âm lượng trả lại; key không xuất hiện trong bất kỳ trạng thái hay sự kiện nào; `session_dismiss` xoá lỗi.
- **AC-007** Mất kết nối: lỗi thuộc chiều đó, không phải lỗi key, phiên không bị dừng.
- **AC-008** Phân loại chữ lỗi của engine: key, mất kết nối, khác.
- **AC-009** C17/C37: đổi ngôn ngữ đích khi đang chạy dùng ngôn ngữ mới mà không khởi động lại chiều đó; giá trị sai kiểu hay chiều lạ bị từ chối.
- **AC-010** Bật Nói khi đang chạy thì Nói chạy, tắt thì dừng; Tạm dừng dừng mọi chiều và trả âm lượng, Tiếp tục chạy lại và đồng hồ đi tiếp; không có gì để tạm dừng thì báo lỗi.
- **AC-011** Không có âm thanh: sau 12 s mức thấp thì gợi ý một lần; có tiếng lại thì xoá.
- **AC-012** Replay đi qua cùng controller (không cần key) và sinh gợi ý không có âm thanh với chữ theo nguồn.
- **AC-013** Trạng thái không đổi thì không gửi lại webview.
- **AC-014** Webview: idle, đang chạy, key bị từ chối, không có âm thanh, mất kết nối, lỗi khác, tạm dừng ra đúng `MainView`; thẻ hiện lựa chọn và nhãn đồng hồ đo; lựa chọn gửi `session_set` đúng dạng.
- **AC-015** Capability chỉ gồm 8 lệnh phiên và `core:event:allow-listen/unlisten`.
- **AC-016** E9: ảnh cửa sổ chính ở replay (idle, running, error-key, error-no-audio; sáng và tối) khớp bố cục, màu, thành phần của ảnh duyệt cùng trạng thái.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/desktop/src-tauri/tests/live.rs › devices_list_the_sources_and_mics | `cargo test -p mt-desktop --test live -- --exact devices_list_the_sources_and_mics` |
| AC-002 | apps/desktop/src-tauri/tests/live.rs › start_runs_the_enabled_direction_and_stop_puts_the_volume_back | `cargo test -p mt-desktop --test live -- --exact start_runs_the_enabled_direction_and_stop_puts_the_volume_back` |
| AC-003 | apps/desktop/src-tauri/tests/live.rs › start_without_a_key_or_a_direction_says_why | `cargo test -p mt-desktop --test live -- --exact start_without_a_key_or_a_direction_says_why` |
| AC-004 | apps/desktop/src-tauri/tests/live.rs › stop_and_quit_put_the_apps_devices_back | `cargo test -p mt-desktop --test live -- --exact stop_and_quit_put_the_apps_devices_back` |
| AC-005 | apps/desktop/src-tauri/tests/live.rs › quitting_while_translating_puts_the_volume_back | `cargo test -p mt-desktop --test live -- --exact quitting_while_translating_puts_the_volume_back` |
| AC-006 | apps/desktop/src-tauri/tests/live.rs › a_refused_key_stops_everything_and_says_so | `cargo test -p mt-desktop --test live -- --exact a_refused_key_stops_everything_and_says_so` |
| AC-007 | apps/desktop/src-tauri/tests/live.rs › a_lost_connection_is_an_error_of_its_direction | `cargo test -p mt-desktop --test live -- --exact a_lost_connection_is_an_error_of_its_direction` |
| AC-008 | apps/desktop/src-tauri/tests/live.rs › engine_errors_are_classified | `cargo test -p mt-desktop --test live -- --exact engine_errors_are_classified` |
| AC-009 | apps/desktop/src-tauri/tests/live.rs › languages_change_while_running_without_a_restart | `cargo test -p mt-desktop --test live -- --exact languages_change_while_running_without_a_restart` |
| AC-010 | apps/desktop/src-tauri/tests/live.rs › a_direction_switched_on_while_running_starts_and_pause_resumes | `cargo test -p mt-desktop --test live -- --exact a_direction_switched_on_while_running_starts_and_pause_resumes` |
| AC-011 | apps/desktop/src-tauri/tests/live.rs › silence_shows_the_hint_until_sound_is_back | `cargo test -p mt-desktop --test live -- --exact silence_shows_the_hint_until_sound_is_back` |
| AC-012 | apps/desktop/src-tauri/tests/live.rs › the_replay_runs_through_the_same_window_state | `cargo test -p mt-desktop --test live -- --exact the_replay_runs_through_the_same_window_state` |
| AC-013 | apps/desktop/src-tauri/tests/live.rs › every_status_sent_counts_once | `cargo test -p mt-desktop --test live -- --exact every_status_sent_counts_once` |
| AC-014 | ui/tests/live.test.mjs | `node --test ui/tests/live.test.mjs` |
| AC-015 | apps/desktop/src-tauri/tests/shell.rs › shell_is_a_workspace_member_with_a_minimal_capability | `cargo test -p mt-desktop --test shell` |
| AC-016 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/main-*.png` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md` (chế độ real, lệnh phiên, sự kiện `mt-live`, Dừng/Tạm dừng/đóng app khôi phục, `live.test.mjs`).
- [x] Screenshots of every window a UI change touches — `.sdlc/state/2026-12-09-m-main-window-session/ui/main-{idle,running,error-key,error-no-audio,paused}-1280-{light,dark}.png`, chụp app thật ở replay.
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi Python, import hay asset của bản Python.
- [x] User guide notes any new meeting data sent to a third party — n/a: âm thanh và cấu hình gửi Soniox như `mt-cli`, không có dữ liệu mới.

## Must never break

- Không chạy phiên thật trên máy, không đổi thiết bị mặc định của Windows (E8): test chỉ dùng `mt_platform::fake` và server giả trên 127.0.0.1; ảnh chỉ chụp ở replay; replay không có `Ops`.
- Dừng, Tạm dừng, lỗi key và đóng app luôn khôi phục âm lượng và định tuyến.
- Key chỉ đi vào `Session`; không có trong trạng thái, lỗi, ghi chú, log hay sự kiện.
- Tên và payload sự kiện C03 không đổi; `crates/` không đổi.
- Route duyệt thiết kế và ảnh đã duyệt hiển thị như trước.
- File cấm: `app.py`, `main.py`, `mt/**`, `build.bat`, `installer.iss`, `MeetingTranslator.spec`, `requirements*.txt`, `.github/**`, `.sdlc/baseline.md`, `.sdlc/config.json`.

## Failure modes

- Không có key, không bật chiều nào → AC-003.
- Key bị từ chối → AC-006; mất kết nối → AC-007; chữ lỗi lạ → AC-008.
- Giá trị `session_set` sai kiểu, khoá hay chiều lạ (dữ liệu từ webview) → AC-009.
- `settings.json` hỏng → mặc định (`settings::load`), ghi một dòng stderr.
- Lệnh của hệ điều hành lỗi khi đưa app vào cáp hay hạ âm lượng → ghi chú lỗi dưới thẻ, phiên chạy tiếp, backup không bị xoá (khôi phục do `mt_platform` giữ).
- Đóng app khi đang chạy → AC-004, AC-005.

## Out of scope

- Đọc key từ `.env` và kho bí mật lúc khởi động (F-52), màn nhập key: U4 (`KeyRing`). Ticket "U4 thay bằng KeyRing".
- Lưu lựa chọn vào `settings.json`, màn cài đặt: U5.
- Transcript, phụ đề, overlay, ghi chú: U3, U6. Sửa nghe nhầm (C32): U6.
- Nghe khi rảnh (F-07, relay idle), lưu âm thanh, cổng chặn vọng tiếng cho phụ đề Nói.
- Phím tắt toàn cục (Ctrl+Alt+S, Ctrl+Alt+1/2/3): U8.

## UI evidence

- manual (AC-016): `node capture-u2.mjs` (script tạm ngoài repo: chạy `target/debug/mt-desktop.exe --engine replay` sau `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, điều khiển WebView2 qua CDP bằng `playwright-core` sẵn có trong `ui/node_modules`, chụp ở 1280×800 CSS px), trên danh-station (Windows 11). Idle, running, error-key: log demo nhúng sẵn; error-no-audio và paused: log hư cấu tạm (chỉ `started` và mức 0,05 trong 70 s), không commit.
- 10 ảnh ở `.sdlc/state/2026-12-09-m-main-window-session/ui/`. So với ảnh duyệt cùng màn, trạng thái, theme (`.sdlc/state/2026-12-03-l-ui-v2-design/ui/`), ngưỡng 40/255: idle 0,66% (sáng) / 0,65% (tối); running 0,88% / 0,90%; error-key 0,67% / 0,70%; error-no-audio 1,48% / 1,51% (chụp lại sau vòng review 1; log tạm của chiều Nói cũng im nên thẻ Nói hiện thêm Alert "Micro không có tín hiệu", lệch thành phần có chủ ý: trạng thái chờ duyệt dưới đây). Chỉ khác dữ liệu: không có badge hồ sơ (replay không có hồ sơ), Nói bật ở idle và error-key, micro "Mặc định của Windows", nhãn phím "Ctrl phải", "12 giây", đồng hồ, người nói; error-key có thêm Alert ghi chú (cảnh báo của log demo ở 54,2 s). Bố cục, màu, thành phần khớp; không tràn, không cắt chữ.
- Ảnh chờ duyệt (chưa có ảnh duyệt; dựng từ `Alert`, `Badge`, `Button` sẵn có):
  - `main-paused-1280-{light,dark}.png`: badge secondary "Tạm dừng · 00:00:13", nút Tiếp tục, chân trang "Đã tạm dừng: không dịch, không tính phí…".
  - Alert ghi chú dưới hai thẻ (thấy trong `main-error-key-1280-*.png`).
  - Alert "Micro không có tín hiệu" ở thẻ Nói (thấy trong `main-error-no-audio-1280-*.png`).
  - Chưa chụp: Alert mất kết nối / lỗi khác ở đầu màn (câu tiếng Việt, chữ của engine bên dưới cỡ meta), Alert "Chưa làm được" khi một lệnh trả lỗi, màn chờ khi `session_config` lỗi, nhãn "Chưa thấy <cáp>" (replay không sinh các trạng thái này; dựng cùng `Alert` destructive như ảnh duyệt `main-error-key`, kiểm bằng AC-014).
- Không chụp 960 px: cửa sổ app mở 1280×800, không thay đổi bố cục theo bề rộng trong change này.

## Review

Kích hoạt: Code (Public Surface có lệnh Tauri, env, dependency; diff hơn 5 file nguồn), UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`). Chạy cả hai, không hỏi (low-risk M). Báo cáo ở `.sdlc/.work/findings/2026-12-09-m-main-window-session/`.

Vòng 1: built-in `code-review high --max-findings all` (FAIL: CR-1, CR-2 high và các bug), `sdlc:ui-reviewer` opus (PASS, 6 medium, 5 low). Mức do agent này đánh theo review-brief.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR-1 | high | Dừng, Tạm dừng, tắt một chiều ở replay gọi `runner.stop` khi giữ khoá `inner`; `ReplayRunner::stop` join luồng replay đang chờ khoá đó: treo app | Sửa: `Runner::stop` không chờ; replay chỉ ẩn chiều, player dừng ở `close` (gọi khi không giữ khoá). Test `stopping_a_replay_while_its_events_flow_returns` (không tái hiện được treo trước khi sửa: cửa sổ race quá hẹp; giữ làm test chặn hồi quy) |
| CR-2 | high | `stopped` muộn của lần chạy bị thay (đổi nguồn, chế độ, tạm dừng rồi tiếp) xoá hẹn giờ im lặng của lần chạy mới: gợi ý không có âm thanh không bao giờ hiện | Sửa: `stopped` tới khi chiều đang `starting` bị bỏ qua (lần chạy cũ luôn kết thúc trước khi lần mới bắt đầu); `started` bật lại hẹn giờ. Test `a_replaced_runs_late_stopped_keeps_the_new_run_and_its_silence_hint` |
| CR-3 | medium | Đổi micro khi đang chạy không khởi động lại Nói | Sửa. Test `another_mic_restarts_speak` |
| CR-4 | medium | Replay không mở được log (hay real trên máy không phải Windows) chạy mãi, không báo | Sửa: `Runner::start` trả lỗi thành lỗi của chiều; `ReplayRunner::open` từ chối chế độ real. Test `a_replay_that_cannot_start_says_why` |
| CR-5 | medium | Replay hết log thì cửa sổ vẫn "Đang dịch" | Sửa: `Runner::ended`, `tick` dừng phiên. Test `a_replay_at_its_end_stops_the_window` |
| CR-6 | medium | Trả lời của lệnh tới sau sự kiện `mt-live` mới hơn ghi đè trạng thái | Sửa: `LiveStatus.seq`, `newer()` bỏ trạng thái cũ. Test `statuses_sent_carry_a_growing_number`, `ui/tests/live-review.test.mjs` |
| CR-7 | low | Ghi chú lỗi bị ghi chú thành công che | Sửa: lỗi được ưu tiên. Test `a_failure_to_route_is_not_hidden_by_a_route_that_worked` |
| CR-8 | low | Nghe và Nói cùng im thì thẻ Nói không hiện gợi ý | Sửa: trường `no_signal` cho Nói. Test `both_silence_hints_show_at_once` và test UI |
| CR-9, UI-1 | low / medium | Lỗi của lệnh khi đang chạy không hiện; khi idle chỉ là chữ xám ở chân trang | Sửa: Alert destructive "Chưa làm được" trên hai thẻ |
| CR-10, UI-5 | low | "Nhập lại key" chỉ đóng lỗi | Ticket: chỗ giữ của U4 (màn nhập key), nhãn giữ theo ảnh duyệt |
| CR-11, UI-2 | low / medium | `session_config` lỗi thì cửa sổ trắng | Sửa: hiện lỗi giữa màn |
| UI-3 | medium | "Đổi nguồn" focus mà không thấy vòng focus | Sửa: `focus({ focusVisible: true })` |
| UI-4 | medium | Alert lỗi in nguyên chữ engine (tiếng Anh) | Sửa: câu tiếng Việt, chữ engine bên dưới cỡ meta. Đổi test `live.test.mjs` (deviation) |
| UI-6 | medium | Badge "Chưa thấy cáp" dùng `outline`, không có biến thể warning | Ticket; đề xuất thêm biến thể `warning` cho Badge vào design system (người duyệt quyết) |
| UI-7..UI-11 | low | Alert mic che badge cáp và không có nút; ghi chú không đóng được, còn sau Dừng; nhãn nguồn thô trước khi danh sách về; chữ lỗi `session_set` kiểu dev; Bắt đầu không có trạng thái chờ | Ticket |

Vòng 2: `sdlc:code-reviewer` opus, kiểm các sửa (PASS; R2-1 high nhưng unconfirmed). CR-3..CR-9, CR-11, UI-1..UI-4 hết ở mọi chỗ; thứ tự khoá đúng; `seq` chỉ tăng; key không vào trạng thái hay sự kiện.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| R2-1 | high (unconfirmed) | Cùng lớp CR-1: `start_dir` (tiếp tục, đổi nguồn, bật một chiều) giữ `inner` rồi `start_replay` dừng player cũ đang chờ `inner` trong `on_end` | Sửa cả lớp: replay chỉ bắt đầu một lần mỗi lần mở (`begun`), không còn dừng player dưới khoá; bỏ sự kiện `stopped` tổng hợp ở cuối replay. Test `switching_directions_as_a_replay_ends_returns`. Ghi vào `docs/sdlc/recurring-defects.md` |
| R2-2 | medium | Bộ đếm `stopped` cũ có thể đếm thừa và nuốt một `stopped` thật | Sửa: bỏ bộ đếm, thay bằng luật "bỏ `stopped` khi đang `starting`" (CR-2) |
| R2-3 | medium | Luật tự dừng "mọi chiều bật đều off" dừng phiên khi bấm Đóng một lỗi không phải key | Sửa: chỉ dừng khi runner báo hết (`Runner::ended`). Test `closing_an_error_that_is_not_the_key_keeps_translating` |
| R2-4 | low | Log replay hỏng bị đọc hai lần, lỗi Nói đè lỗi Nghe, phiên vẫn chạy | Sửa cùng R2-1; test `a_replay_that_cannot_start_says_why` thêm assert |
| R2-5 | low | Hai chú thích nhắc vòng review | Sửa |

Review dừng ở 2 vòng (`review_rounds` = 2); vòng 2 PASS, các bug của vòng 2 sửa và `verify.py` đóng (PASS, tree `3d368cb`).

Drift và test lock: deviations cho exports TypeScript nội bộ của `ui/`, `ui/tests/live-review.test.mjs`, và test-change `apps/desktop/src-tauri/tests/live.rs`, `ui/tests/live.test.mjs` (đều `red --at 5613d38` lại). Bước red đầu: code viết trước test trong phiên này; red ghi khi đã tạm bỏ code của feature (Gate log).

AC thủ công: AC-016 làm (ảnh E9, UI evidence ở trên; ui-reviewer đối chiếu ảnh).

Tickets: U4 thay `live::key_from_env` bằng `KeyRing` (F-52: `.env` rồi kho bí mật lúc khởi động) và màn nhập key cho "Nhập lại key"; UI-6 biến thể Badge `warning`; UI-7..UI-11; lưu lựa chọn vào `settings.json` (U5); `license = "MIT"` của workspace (từ U1).

Lessons filed: `docs/sdlc/recurring-defects.md` (join hay chờ dưới khoá mà callback của chính nó cần).

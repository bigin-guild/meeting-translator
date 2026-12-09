# U8 · Thanh thu gọn, khay, một bản chạy

## Why

**Request (verbatim):**

```
Thanh thu gọn, biểu tượng khay đổi màu theo trạng thái, đóng cửa sổ là thu vào khay, và chỉ một bản app chạy trên mỗi máy. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U8, E5, E9; F-54, F-55; `mt/tray.py`, `app.py` tại tag; ảnh đã duyệt của compact bar (chỉ theme tối).
Phạm vi: khay dùng tính năng tray có sẵn của Tauri; một bản chạy bằng `tauri-plugin-single-instance`, mở lần hai thì đưa cửa sổ đang có lên trước; menu khay theo bản Python (menu khay là giao diện hệ điều hành, không có ảnh duyệt).
Bằng chứng: test chuyển trạng thái khay theo sự kiện phiên; ảnh thanh thu gọn so theo E9; kiểm tay mở app lần hai ghi "chưa làm" nếu không tự động được.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U8), `handoff/loi-rust.md` (Quy tắc chung), `product/feature-inventory.md` F-54, F-55; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/compact-bar-{idle,running}-1280-dark.png`. Bản Python tham chiếu tại tag `python-baseline-2026-12-03`: `mt/tray.py` (`COLORS`, `icon_image`, `Tray`), `app.py` (`CompactBar`, `_overall`, `_tray_update`, `_on_unmap`, `enter_compact`, `leave_compact`, `show_window`, `go_background`, `close_window`, `toggle_real_voice`, `toggle_captions`, `toggle_edit`, `open_transcripts`, `quit`, `main`), `mt/settings.py` (`compact`, `compact_x`, `compact_y`, `close_to_tray`).

App desktop đã có cửa sổ chính (U2), overlay (U3) và Cài đặt (U5) nhưng đóng cửa sổ chính là tắt app, không có biểu tượng khay, không có thanh thu gọn, và mở app hai lần thì hai bản tranh nhau thiết bị và định tuyến. U8 thêm ba thứ của bản Python: thanh nổi nhỏ thay cửa sổ chính khi họp, biểu tượng khay đổi màu theo trạng thái phiên với menu như `mt/tray.py`, đóng cửa sổ là thu xuống khay (bật mặc định, tắt được ở Cài đặt), và chỉ một bản chạy.

**The user's words:** chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical tự chọn hướng an toàn nhất và ghi vào Decisions. Ghi chú của coordinator: tái dùng U1–U5; test khay và một bản chạy bằng logic thuần; đóng cửa sổ thu vào khay phải còn đường thoát (menu Thoát) có test, tắt app khi đang có phiên phải dừng phiên sạch; chụp ảnh chỉ ở replay.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Một bộ điều khiển `Tray`** (`apps/desktop/src-tauri/src/tray.rs`) giữ mọi hành vi: trạng thái khay, menu, thu gọn, thu xuống khay, thoát, lần mở thứ hai. Nó điều khiển cửa sổ và khay qua trait `Desk` (Tauri thật: `AppDesk`; test: bản giả ghi lại), như `Surface` của U3 | Logic rải trong closure của `lib.rs` | Test được không cần mở app (ghi chú coordinator) |
| **Trạng thái khay** như `_overall`: tạm dừng → `paused`; một chiều `error` → `error`; không chạy → `off`; một chiều `starting` → `starting`; còn lại `on`. Màu `COLORS` của Python (xám 140,146,156; xanh lá 46,157,74; vàng 214,160,20; đỏ 211,51,51; xanh dương 59,130,246); tooltip `Meeting Translator: đang tắt / đang dịch / đang kết nối / có lỗi / tạm dừng`. Cập nhật mỗi lần `Live` gửi trạng thái (`on_status`), sau mỗi việc của menu và mỗi lần thiết lập đổi | Màu theo token UI | Menu và biểu tượng khay là giao diện hệ điều hành, không có ảnh duyệt: theo Python |
| **Biểu tượng khay** vẽ trong Rust như `icon_image` (ô bo góc màu trạng thái, ba người trắng, siêu lấy mẫu 4×), 32 px, thành `tauri::image::Image` RGBA. Không thêm crate ảnh | Đọc `assets/app.ico` rồi tô màu; crate `image` | E5: không crate mới; giữ hình của Python |
| **Menu khay** đúng thứ tự và chữ của `mt/tray.py`: Hiện cửa sổ · Thu gọn (thanh nổi) · Bắt đầu dịch/Dừng dịch · Tạm dừng/Tiếp tục dịch (chỉ bật khi đang chạy hay tạm dừng) · — · Dùng giọng thật (không dịch lời tôi) ☑ · Phụ đề ☑ · Chỉnh vị trí phụ đề ☑ · Transcript trực tiếp · Ghi chú · — · Mở thư mục biên bản · Thoát. Bấm chuột trái vào biểu tượng = "Hiện cửa sổ" (mục mặc định của Python). "Transcript trực tiếp" và "Ghi chú" có mặt nhưng tắt (cửa sổ của U6, U7 chưa có). "Mở thư mục biên bản" tạo rồi mở `transcript_dir` bằng `explorer` (không plugin `shell`); tắt ở replay | Bỏ hai mục chưa có cửa sổ | Giữ menu như Python; U6, U7 chỉ cần bật mục |
| **Việc của menu**: Bắt đầu/Dừng như `toggle_run` (đang tạm dừng thì dừng hẳn); Tạm dừng = `Live::pause`; giọng thật như `toggle_real_voice` (`speak.mode` ↔ `speak.last_mode`, qua `Live::set` và lưu như thẻ); Phụ đề như `toggle_captions` (`visible` của cả hai overlay qua `Overlays::configure`); Chỉnh vị trí như `toggle_edit` (`Overlays::edit`). Mỗi việc chạy trên một luồng riêng, không trên luồng sự kiện của cửa sổ; lỗi của Bắt đầu thì đưa cửa sổ chính lên (nó hiện lỗi qua trạng thái phiên) | Chạy ngay trong handler menu | Bắt đầu phiên thật mở thiết bị: không chặn vòng sự kiện; tránh lớp lỗi "chờ dưới khoá" |
| **Đóng cửa sổ chính** (`CloseRequested`): `close_to_tray` bật (mặc định) và khay đã tạo → ẩn cửa sổ chính và thanh nhỏ, phiên chạy tiếp; tắt, hay khay không tạo được → đóng như trước (app thoát, phiên dừng sạch qua `RunEvent::Exit`). Thông báo một lần "App vẫn chạy dưới khay…" của Python **không làm** (Tauri không có thông báo khay; plugin `notification` ngoài E5): ticket | Luôn ẩn | `go_background`: không khay thì không có đường về, nên thoát |
| **Thoát** (menu khay): lưu chỗ của thanh nhỏ nếu đang hiện, đóng overlay, `Live::shutdown` (dừng mọi chiều, trả âm lượng và thiết bị như U2), rồi `exit(0)`. `RunEvent::Exit` vẫn gọi lại `shutdown` (không làm gì lần hai) | Chỉ `exit(0)` | Ghi chú coordinator: thoát khi đang có phiên phải dừng sạch, có test |
| **Thanh thu gọn** là cửa sổ riêng `compact` (`create: false`, tạo lần đầu cần), không viền, trong suốt, luôn trên cùng, không hiện ở taskbar; trang `index.html?window=compact` luôn theme tối. Nội dung theo ảnh duyệt (tay kéo, Nghe/Nói bật tắt kèm cặp ngôn ngữ, Bắt đầu; khi chạy: mức âm, đồng hồ, Tạm dừng, Dừng; ba nút công cụ), dữ liệu từ `useEngineMain` của U2. "Bản ghi trực tiếp" không có việc (U6, như ở cửa sổ chính); "Phụ đề" = như menu khay; "Mở cửa sổ chính" = rời thanh nhỏ. Tạm dừng thì nút Tạm dừng thành "Tiếp tục" (Python `update_state`) | Dựng thanh nhỏ trong cửa sổ chính thu nhỏ | Python: `CompactBar` là Toplevel riêng không viền |
| **Vào/ra thanh nhỏ**: nút "Thu gọn thành thanh nhỏ" của cửa sổ chính, mục khay "Thu gọn (thanh nổi)", nút thu nhỏ (–) của cửa sổ chính (`_on_unmap`), và app mở lên khi `compact` = true. Vào: ẩn cửa sổ chính, hiện thanh nhỏ, lưu `compact = true`. Ra ("Mở cửa sổ chính", "Hiện cửa sổ"): lưu `compact = false` và chỗ của thanh (`compact_x`, `compact_y`, góc trên trái của thanh, pixel vật lý), hiện cửa sổ chính. Chỗ mặc định như `place_default`: góc trên phải, cách mép 12 px; chỗ đã lưu bị kẹp vào màn hình. Chỗ kéo được lưu khi thanh rời đi hay app thoát, không lưu theo từng lần kéo | Lưu khi nhả chuột như `_release` | Webview không báo nhả chuột sau `startDragging`; lưu ở các lúc rời là đủ cho lần mở sau (app sập thì mất chỗ kéo: chấp nhận) |
| **Cỡ cửa sổ thanh nhỏ theo nội dung**: webview đo thanh bằng `ResizeObserver` (recurring defect "layout chỉ đo khi React vẽ lại") và gọi `compact_fit(width, height)`; Rust đổi cỡ giữ tâm ngang, kẹp vào màn hình, thêm lề trong suốt cho bóng | Cửa sổ cố định bằng thanh lúc chạy | Thanh lúc chờ hẹp hơn ~110 px: lề trong suốt không được chặn chuột của cuộc họp phía dưới |
| **Một bản chạy** bằng `tauri-plugin-single-instance` 2.5.5 (E5), đăng ký đầu tiên trong builder. Lần mở thứ hai thoát ngay; bản đang chạy đưa lên trước cửa sổ người dùng đang dùng: thanh nhỏ nếu đang hiện, ngoài ra cửa sổ chính (bỏ thu nhỏ, hiện, focus) | Hộp thoại "Meeting Translator đang chạy" của Python | Spec U8: mở lần hai thì đưa cửa sổ đang có lên trước (khác Python, Danh duyệt trong spec) |
| Lệnh Tauri mới: `compact_enter` (cửa sổ chính), `compact_leave`, `compact_fit`, `captions_toggle` (thanh nhỏ); capability mới `compact.json` chỉ gồm lệnh phiên của thanh (không có `session_start`, `session_pause`: thanh dùng `compact_run`), bốn lệnh của nó, nghe và gửi sự kiện, kéo cửa sổ. `Overlays::editing` thêm (chỉ đọc). `Prefs::keep` thêm để lưu khoá app-wide không cho đổi từ webview (`compact`, `compact_x`, `compact_y`) | Mở `settings_set` cho các khoá này | U5 AC-003: `settings_set` từ chối `compact_x` |
| Dependency: `tauri-plugin-single-instance = "2.5.5"` (E5) và feature `tray-icon` của crate `tauri` đã có. Không crate, gói npm hay plugin nào khác. `crates/` không đổi | | E5/Q5, E11 |
| **Sau review vòng 1**: `refresh` đọc trạng thái dưới khoá `inner` (hai lần refresh song song không đặt ảnh cũ sau ảnh mới); bấm menu xoá bộ nhớ đệm để đặt lại mọi mục; `overlay_cancel` gọi `refresh`; vào/ra thanh và `fit` tuần tự bằng khoá `moving` (không lấy trên luồng event loop); tỉ lệ DPI theo màn hình của thanh. Bắt đầu/Tạm dừng của thanh qua lệnh mới `compact_run`: từ chối thì gửi sự kiện `mt-note` cho cửa sổ chính và rời thanh; lỗi khác của thanh (`session_set`, đọc cấu hình) thì webview thanh gửi `mt-note` (`core:event:allow-emit-to`) và rời thanh. Thanh khoá Bắt đầu khi key bị từ chối, nút "Bản ghi trực tiếp" tắt. Sau vòng 2: lần đọc nền của thanh (`mt-settings`) lỗi thì chỉ ghi log, không kéo cửa sổ chính lên khi thanh đang ẩn; thanh không đọc thiết bị (bỏ `allow-session-devices`); mọi việc của menu khay bị từ chối (Tiếp tục, giọng thật, Phụ đề, Chỉnh vị trí) và Phụ đề của thanh bị từ chối đi chung đường báo lý do ở cửa sổ chính | Vẽ trạng thái lỗi mới trên thanh | E9 cấm redesign; cửa sổ chính đã có chỗ hiện lỗi |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** F-54: trạng thái khay đi theo sự kiện phiên như `_overall`: chưa chạy → `off`; Bắt đầu → `starting`; sự kiện `started` → `on`; Tạm dừng → `paused`; Tiếp tục → lại `starting`/`on`; sự kiện `error` → `error`, còn đỏ sau Dừng tới khi đóng lỗi hay chạy lại (như `stopped` của Python giữ "error"); Dừng khi không lỗi → `off`. Mỗi lần đổi, biểu tượng và tooltip (`Meeting Translator: …`) được đặt lại; không đổi thì không đặt lại.
- **AC-002** F-54: biểu tượng khay 32 px của mỗi trạng thái có ô màu đúng `COLORS` của Python, góc ngoài trong suốt, người ở giữa màu trắng.
- **AC-003** Menu khay theo `mt/tray.py`: đúng mục, thứ tự và chữ; "Bắt đầu dịch"/"Dừng dịch" và "Tạm dừng"/"Tiếp tục dịch" theo trạng thái, Tạm dừng chỉ bật khi đang chạy hay tạm dừng; ô đánh dấu giọng thật, phụ đề, chỉnh vị trí theo thiết lập; "Transcript trực tiếp", "Ghi chú" tắt; "Mở thư mục biên bản" tắt ở replay.
- **AC-004** Việc của menu: Bắt đầu/Dừng (tạm dừng thì dừng hẳn), Tạm dừng/Tiếp tục, giọng thật đổi `speak.mode` ↔ `speak.last_mode` và lưu, Phụ đề ẩn/hiện cả hai overlay, Chỉnh vị trí bật/tắt chế độ sửa của overlay, Hiện cửa sổ rời thanh nhỏ và đưa cửa sổ chính lên, Mở thư mục biên bản mở `transcript_dir`.
- **AC-005** Đóng cửa sổ chính khi `close_to_tray` bật và có khay: cửa sổ chính và thanh nhỏ ẩn, không đóng, phiên vẫn chạy; `close_to_tray` tắt hay không có khay: đóng thật.
- **AC-006** Thoát từ menu khay khi đang dịch: mọi chiều dừng, runner đóng, phiên không còn chạy và không chạy lại được, overlay ngừng, chỗ thanh nhỏ được lưu nếu đang hiện, app được bảo thoát đúng một lần.
- **AC-007** Thanh thu gọn: vào thì cửa sổ chính ẩn, thanh hiện ở chỗ đã lưu hay góc trên phải (cách 12 px), kẹp trong màn hình, `compact = true` được lưu; ra thì `compact = false`, `compact_x`, `compact_y` lưu chỗ đã kéo, cửa sổ chính hiện; thu nhỏ cửa sổ chính thì vào thanh; app mở với `compact = true` thì vào thanh; `compact_fit` đổi cỡ giữ tâm ngang và kẹp vào màn hình; replay không ghi file.
- **AC-008** F-55: lần mở thứ hai đưa lên trước thanh nhỏ nếu nó đang hiện, ngoài ra cửa sổ chính (bỏ thu nhỏ, hiện, focus), kể cả khi cửa sổ chính đang ẩn dưới khay.
- **AC-009** Webview: cặp ngôn ngữ của thanh nhỏ (`EN → VI`, nguồn tự động là `Tự động`), nhãn và việc của các nút theo trạng thái chờ, chạy, tạm dừng (module thuần trong `ui/src/engine/live.ts`).
- **AC-010** Cấu hình: cửa sổ `compact` trong `tauri.conf.json` (`create: false`, trong suốt, không viền, luôn trên cùng, không ở taskbar, ẩn); capability `compact.json` tối thiểu; capability cửa sổ chính thêm đúng `compact_enter`; mọi lệnh mới khai trong `build.rs`; dependency mới chỉ `tauri-plugin-single-instance` và feature `tray-icon`.
- **AC-013** Bấm một mục menu khay thì mọi mục được đặt lại theo trạng thái thật, kể cả khi bộ nhớ đệm đã cũ (Esc tắt chế độ sửa mà khay không biết): ô đánh dấu hệ điều hành tự đảo không bị kẹt sai.
- **AC-014** Bắt đầu bị từ chối trên thanh nhỏ (hay từ menu khay), Tiếp tục từ menu khay bị từ chối, hay một nút khác của thanh bị từ chối: cửa sổ chính thế chỗ thanh (`compact = false`) hay hiện lại từ khay và nhận đúng một lời báo lý do; Bắt đầu, Tạm dừng thành công thì thanh vẫn hiện, không báo gì.
- **AC-011** E9 (manual): ảnh thanh thu gọn ở replay, chờ và đang chạy, theme tối, so với ảnh duyệt.
- **AC-012** F-55 (manual): mở app lần hai khi một bản đang chạy (cả khi cửa sổ chính đang ẩn dưới khay): bản thứ hai thoát, cửa sổ của bản đầu lên trước.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/desktop/src-tauri/tests/tray.rs › tray_follows_the_session_events | `cargo test -p mt-desktop --test tray -- --exact tray_follows_the_session_events` |
| AC-002 | apps/desktop/src-tauri/tests/tray.rs › icons_have_the_python_colours | `cargo test -p mt-desktop --test tray -- --exact icons_have_the_python_colours` |
| AC-003 | apps/desktop/src-tauri/tests/tray.rs › menu_is_python_s_menu | `cargo test -p mt-desktop --test tray -- --exact menu_is_python_s_menu` |
| AC-004 | apps/desktop/src-tauri/tests/tray.rs › menu_items_do_what_python_s_do | `cargo test -p mt-desktop --test tray -- --exact menu_items_do_what_python_s_do` |
| AC-005 | apps/desktop/src-tauri/tests/tray.rs › closing_the_window_hides_it_in_the_tray | `cargo test -p mt-desktop --test tray -- --exact closing_the_window_hides_it_in_the_tray` |
| AC-006 | apps/desktop/src-tauri/tests/tray.rs › quit_stops_a_running_session_once | `cargo test -p mt-desktop --test tray -- --exact quit_stops_a_running_session_once` |
| AC-007 | apps/desktop/src-tauri/tests/tray.rs › compact_bar_comes_and_goes_and_keeps_its_place | `cargo test -p mt-desktop --test tray -- --exact compact_bar_comes_and_goes_and_keeps_its_place` |
| AC-008 | apps/desktop/src-tauri/tests/tray.rs › a_second_launch_fronts_the_window_in_use | `cargo test -p mt-desktop --test tray -- --exact a_second_launch_fronts_the_window_in_use` |
| AC-013 | apps/desktop/src-tauri/tests/tray.rs › a_menu_click_sets_every_item_again | `cargo test -p mt-desktop --test tray -- --exact a_menu_click_sets_every_item_again` |
| AC-014 | apps/desktop/src-tauri/tests/tray.rs › a_start_refused_on_the_bar_shows_the_window_with_why | `cargo test -p mt-desktop --test tray -- --exact a_start_refused_on_the_bar_shows_the_window_with_why` |
| AC-009 | ui/tests/compact.test.mjs | `node --test ui/tests/compact.test.mjs` |
| AC-010 | apps/desktop/src-tauri/tests/shell.rs › shell_is_a_workspace_member_with_a_minimal_capability | `cargo test -p mt-desktop --test shell` |
| AC-011 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/compact-bar-{idle,running}-1280-dark.png` |
| AC-012 | manual | chạy `mt-desktop.exe --engine replay` lần hai khi một bản đang chạy; cần người nhìn màn hình nếu script không kiểm được |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md`: đoạn khay, thanh thu gọn, một bản chạy, test `compact.test.mjs`; `docs/user-guide.md` là của bản Python đang ship, không đổi
- [x] Screenshots of every window a UI change touches — `.sdlc/state/2026-12-09-m-compact-tray/ui/` (thanh thu gọn chờ, chạy, tạm dừng; ghép E9; biểu tượng khay năm trạng thái cạnh bản Python); cửa sổ chính chỉ thêm `onClick` cho nút "Thu gọn thành thanh nhỏ" có sẵn
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi dependency, import hay asset của bản Python; dependency mới chỉ ở `apps/desktop` (E5)
- [x] User guide notes any new meeting data sent to a third party — n/a: không gửi dữ liệu nào ra ngoài

## Must never break

- Luôn còn đường thoát app: menu khay "Thoát" luôn có; không có khay thì đóng cửa sổ là thoát.
- Thoát app (mọi đường) khi đang dịch luôn dừng phiên và trả âm lượng, thiết bị của app khác như U2 (Hiến pháp IV).
- Không join hay chờ một luồng mà callback của nó cần khoá hay luồng chính đang giữ (recurring defect "a thread joined … while holding a lock"): cập nhật khay từ luồng khác chỉ gửi việc sang luồng chính, không chờ.
- Không đăng ký phím tắt toàn cục thật, không thu mic, không đổi thiết bị, âm lượng hay định tuyến của Windows trong test hay khi chụp ảnh (E8); test chỉ dùng thư mục tạm, không đọc settings thật hay `.env`; replay không ghi `settings.json`.
- Không mất khoá nào của `settings.json` (chỉ ghi khoá đã đổi qua `save_fields` của U5).
- Tên và payload sự kiện C03 không đổi; `crates/` không đổi; golden không đổi.
- Cửa sổ chính, overlay, Cài đặt và route duyệt thiết kế (`?screen=compact-bar`) hiển thị như trước.
- File cấm: `app.py`, `main.py`, `mt/**`, `build.bat`, `installer.iss`, `MeetingTranslator.spec`, `requirements*.txt`, `.github/**`, `.sdlc/baseline.md`, `.sdlc/config.json`.

## Failure modes

- Khay không tạo được (Explorer chưa chạy, lỗi hệ thống) → app vẫn mở; đóng cửa sổ là thoát (AC-005).
- Chỗ đã lưu của thanh nằm ngoài màn hình hiện tại (màn hình phụ đã rút) → kẹp vào màn hình (AC-007).
- Cỡ do webview gửi (`compact_fit`) âm, quá lớn hay không phải số → kẹp trước khi tính (recurring defect "arithmetic on a number parsed from user input before its range check").
- Thoát khi luồng poll đang cập nhật khay → cập nhật khay không chờ luồng chính (Must never break).
- Lần mở thứ hai khi bản đầu đang thoát → plugin quyết; bản hai thoát (AC-012 manual).

## Out of scope

- Thông báo một lần "App vẫn chạy dưới khay hệ thống" (`tray_hint_shown`): cần plugin `notification`, ngoài E5. Ticket.
- Đăng ký phím tắt toàn cục của app (U5 ghi là U8, nhưng spec U8 không có và E8 cấm đăng ký thật trong đợt): ticket.
- Cửa sổ Transcript trực tiếp (U6) và Ghi chú (U7): mục khay tắt và nút "Bản ghi trực tiếp" của thanh nhỏ tắt tới khi có cửa sổ.
- Trạng thái lỗi trên thanh nhỏ (Python hiện "● Có lỗi"): ảnh duyệt không có; lỗi của phiên làm khay đỏ; lệnh bị từ chối trên thanh thì cửa sổ chính thế chỗ thanh và hiện lý do (AC-014).
- Thanh nhỏ trên màn hình phụ: chỗ và cỡ vẫn kẹp theo màn hình chính như `place_default` của Python (toạ độ âm coi là chưa lưu); chỉ tỉ lệ DPI lấy theo màn hình của thanh. Ticket.

## UI evidence

- Cách chụp: script tạm ngoài repo `capture-u8.mjs` (như U2, U3, U5): `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, chạy `target/debug/mt-desktop.exe --engine replay`, điều khiển WebView2 qua CDP bằng `playwright-core` sẵn có trong `ui/node_modules`; bấm **Thu gọn thành thanh nhỏ** ở cửa sổ chính, rồi **Bắt đầu**, **Tạm dừng** trên thanh; ảnh PNG trong suốt của cả cửa sổ thanh (pixel CSS). Trạng thái cửa sổ đọc bằng `FindWindow`/`IsWindowVisible`/`IsIconic`/`GetForegroundWindow` (PowerShell), đóng và thu nhỏ cửa sổ chính bằng `WM_CLOSE`, `WM_SYSCOMMAND SC_MINIMIZE`. Danh-station, Windows 11.
- Ảnh ở `.sdlc/state/2026-12-09-m-compact-tray/ui/`: `compact-bar-idle-dark.png`, `compact-bar-running-dark.png`, `compact-bar-paused-dark.png` (thanh của app), `e9-compact-bar-{idle,running}.png` (trên: ảnh duyệt; dưới: thanh của app đặt lên cùng nền họp), `tray-icons-rust-vs-python.png` (trên: biểu tượng khay Rust 32 px của năm trạng thái off, starting, on, error, paused; dưới: `icon_image` của `mt/tray.py` tại tag, cùng cỡ).
- So E9 với `compact-bar-{idle,running}-1280-dark.png`: tay kéo, hai nút Nghe/Nói dạng pill với cặp ngôn ngữ, vạch ngăn, Bắt đầu (chờ) hay mức âm, đồng hồ, Tạm dừng, Dừng đỏ (chạy), ba nút công cụ, nền `popover`, bo tròn, cao 48 px: khớp bố cục, màu và thành phần. Lệch do dữ liệu replay: Nghe là "Tự động → VI" (nguồn tự động), Nói đang bật (thiết lập replay của U2), đồng hồ; thanh lúc chạy rộng 691 px thay vì ~660. Lệch do cửa sổ: bóng `shadow-e4` (mờ 64 px) bị cửa sổ cắt ở lề trong suốt 24 px nên được làm mờ dần về mép cửa sổ (mask), trông ngắn và nhạt hơn ảnh duyệt; lề rộng hơn sẽ chặn chuột trên cuộc họp quanh thanh.
- Ảnh chờ duyệt (không có ảnh duyệt; dựng bằng thành phần có sẵn): `compact-bar-paused-dark.png` (tạm dừng: nút Tiếp tục ▶ cạnh Dừng, mức âm tắt, đồng hồ đứng). Sau review vòng 1, nút "Bản ghi trực tiếp" ở trạng thái tắt (mờ) trong cả ba ảnh vì cửa sổ U6 chưa có; ảnh duyệt vẽ nó bật. Đây là trạng thái tắt chưa có ảnh duyệt, không đổi bố cục hay màu của nút khi có việc; chờ duyệt cùng ảnh tạm dừng. Biểu tượng và menu khay là giao diện hệ điều hành, theo Python.
- Kiểm bằng script (AC-012, một phần): lần mở thứ hai thoát mã 0 sau ~30 ms ở cả ba lúc (cửa sổ chính đang hiện; thanh nhỏ đang hiện; cửa sổ chính đã đóng xuống khay) và cửa sổ chính hiện lại, lên trước (`foreground=True`) khi đang ẩn dưới khay; đóng cửa sổ chính thì nó ẩn, app còn chạy; thu nhỏ cửa sổ chính thì thanh nhỏ hiện. Sau review vòng 1 (AC-014 trên app thật): tắt cả Nghe lẫn Nói trên thanh rồi bấm Bắt đầu → thanh ẩn, cửa sổ chính hiện, lên trước và ghi "Hãy bật ít nhất một chiều (Nghe hoặc Nói)."; nút "Bản ghi trực tiếp" của thanh tắt. Chưa kiểm (cần người): bấm menu khay và nhìn màu biểu tượng trong khay hệ thống thật, kéo thanh bằng chuột rồi mở lại app, focus đúng khi bản hai đưa thanh nhỏ lên trước (script chỉ thấy bản hai thoát).

## Review

Kích hoạt: Code (`## Public Surface` có lệnh Tauri, capability, config; diff hơn 5 file nguồn), UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`; đường dẫn mở bằng `explorer` là `transcript_dir` của thiết lập, không từ webview). Chạy cả hai, không hỏi (low risk). Báo cáo ở `.sdlc/.work/findings/2026-12-09-m-compact-tray/`.

Vòng 1: built-in `code-review high --max-findings all` (7 phát hiện, mức do agent này đánh; FAIL vì bug CR-1..CR-6), `sdlc:ui-reviewer` opus (FAIL: UI-1 medium bug; không có high). Vòng 2: `sdlc:code-reviewer` opus (PASS: CR-1, CR-2, CR-3, CR-5, CR-6, CR-7 và phần DPI của CR-4 hết; không deadlock giữa `Tray`, `Live`, `Overlays`, `Prefs`, `moving`; thêm CR2-1, CR2-2 medium bug, CR2-3..CR2-10 low), `sdlc:ui-reviewer` opus (PASS: UI-1, UI-2 hết; thêm UI2-1..UI2-3 low). Bug của vòng 2 sửa trước Ship, test cùng AC-014; `verify.py` PASS sau cùng. Không có phát hiện high.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR-1 | medium, bug | Esc huỷ chế độ sửa, mục khay "Chỉnh vị trí phụ đề" vẫn đánh dấu | Sửa: `overlay_cancel` gọi `tray.refresh()`. Cùng lớp với CR-2, test AC-013 |
| CR-2 | medium, bug | Ô đánh dấu hệ điều hành tự đảo khi bấm; bộ nhớ đệm cũ làm dấu kẹt sai | Sửa: bấm menu xoá bộ nhớ đệm rồi đặt lại mọi mục. Test `a_menu_click_sets_every_item_again` (AC-013) |
| CR-3 | medium, bug | Hai lần `refresh` song song đặt ảnh cũ sau ảnh mới | Sửa: đọc trạng thái dưới khoá `inner`. Kiểm bằng đọc code (review vòng 2 xác nhận thứ tự khoá) |
| CR-4 | medium | Thanh trên màn phụ: tỉ lệ DPI lấy theo màn chính; chỗ kẹp theo màn chính | Sửa phần DPI (`AppDesk::screen` lấy tỉ lệ của cửa sổ thanh). Chỗ kẹp theo màn chính như `place_default` của Python: ticket (kèm CR2-6: thanh trên màn phụ bị kéo về màn chính khi đổi cỡ) |
| CR-5, UI-1 | medium, bug | Lỗi của nút trên thanh không hiện ở đâu | Sửa: lệnh `compact_run` (`Tray::from_bar`), `Tray::refused_on_bar`, sự kiện `mt-note` cho cửa sổ chính, thanh rời chỗ; Bắt đầu của thanh khoá khi key bị từ chối. Test `a_start_refused_on_the_bar_shows_the_window_with_why` (AC-014) và kiểm trên app thật (UI evidence) |
| CR2-1 | medium, bug | Thanh đang ẩn đọc nền lỗi vẫn gọi `compact_leave`, kéo cửa sổ chính lên | Sửa: ở thanh, lỗi đọc nền chỉ ghi log; thanh không đọc thiết bị, bỏ `allow-session-devices` (AC-010) |
| CR2-2 | medium, bug | Tiếp tục, giọng thật, Phụ đề, Chỉnh vị trí từ menu khay bị từ chối thì im lặng; Phụ đề của thanh cũng vậy | Sửa cả lớp: mọi việc của `Tray::menu` trả `Result`, lỗi báo `mt-note` và hiện cửa sổ chính; `captions_toggle` lỗi thì `refused_on_bar`. Test AC-014 |
| CR-6 | low, bug | `enter_compact` không tuần tự, có thể dựng cửa sổ hai lần | Sửa: khoá `moving` quanh vào/ra thanh và `fit` |
| CR-7, UI-2, UI2-1, CR2-8 | low/medium | Nút "Bản ghi trực tiếp" bấm không làm gì | Sửa ở thanh (tắt). Nút cùng tên ở cửa sổ chính (có từ U2): ticket U6 |
| CR2-7, CR2-9, UI2-3 | low | Chú thích của khoá `moving` và `startOff` sai | Sửa |
| CR2-10 | low | Hàng Decisions mới tách khỏi bảng | Sửa |
| CR2-3 | low | `core:event:allow-emit-to` cho thanh rộng hơn cần (gửi được mọi sự kiện tới mọi cửa sổ) | Ticket: thu hẹp bằng scope hay chuyển hẳn sang lệnh Rust |
| CR2-4, CR2-5 | low | Khay có thể đặt ảnh cũ khi việc trên luồng chính còn xếp hàng; `second_instance` không lấy `moving` (chưa xác nhận) | Ticket |
| UI-3..UI-7, UI2-2 | low | Nút Phụ đề thiếu `aria-pressed`; tay kéo chỉ dùng chuột; `toolbar` không có phím mũi tên; `EDGE_FADE` inline; "Transcript trực tiếp" trộn tiếng Anh (giữ theo Python); Bắt đầu tắt không có lý do trên thanh | Ticket |

Đề xuất design system của UI review: không có.

AC-011 (manual): kiểm bằng ảnh (UI evidence) và UI review hai vòng. AC-012 (manual): kiểm một phần bằng script (UI evidence); phần cần người ghi ở đó.
Drift: các deviation trong state file (test-change có lý do, `source.ts`/`useEngineMain`, export ui, quy trình red của AC-013, AC-014).
Lessons filed: None.

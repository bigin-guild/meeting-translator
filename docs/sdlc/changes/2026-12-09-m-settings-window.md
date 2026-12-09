# U5 · Cửa sổ Settings (trừ phần key)

## Why

**Request (verbatim):**

```
Cửa sổ Settings của app desktop với các tab Devices, Voices, Captions, Hotkeys, Profiles và phần không phải key của AI, đọc và ghi qua `mt_core::settings`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U5, E8, E9; F-50, F-51, F-53, F-21–F-23; ảnh đã duyệt của settings (sáu tab, sáng và tối).
Phạm vi: mọi trường bản Python có trong cửa sổ thiết lập tại tag; lưu không làm mất trường nào bản Python giữ (quy tắc của C06); phím tắt: đặt lại và báo trùng qua C29, test bằng bản giả; profile theo F-51.
Bằng chứng: test load rồi save qua lệnh Tauri giữ nguyên mọi trường lạ; ảnh từng tab ở hai theme so theo E9.
Không bao giờ: đăng ký phím tắt thật trong test; đổi thiết bị mặc định của Windows.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U5), `handoff/loi-rust.md` (Quy tắc chung), `product/feature-inventory.md` F-21–F-23, F-50, F-51, F-53; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/settings-*-{1280,960}-{light,dark}.png`. Bản Python tham chiếu: `app.py` tại tag `python-baseline-2026-12-03` (`_tab_devices`, `_tab_voice`, `_tab_captions`, `_tab_settings`, `HotkeyField`, `hotkey_conflict`, `set_hotkey`, `switch_profile`, `save_profile`, `save_profile_as`, `delete_profile`, các hàm `set_*`), `mt/settings.py`.

App desktop có cửa sổ chính (U2) và overlay (U3) nhưng chưa có chỗ đổi thiết lập: lựa chọn trên thẻ không được lưu, giọng, tốc độ, phụ đề, phím tắt và hồ sơ chỉ đổi được bằng bản Python. U5 thêm cửa sổ Cài đặt (sáu mục của ảnh duyệt), mở từ nút Cài đặt của cửa sổ chính, đọc và ghi `settings.json` cùng khoá với bản Python mà không làm mất khoá nào khác trong file.

**The user's words:** chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical tự chọn hướng an toàn nhất và ghi vào Decisions. Ghi chú của coordinator: tái dùng `save_section` và cách ghi tuần tự của U3; phần key AI là U4 (draft PR #58), U5 chỉ chừa chỗ; mọi test dùng thư mục tạm, không đọc settings thật hay `.env`; ảnh chỉ chụp ở replay.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Cửa sổ riêng** `settings` khai trong `tauri.conf.json` (`create: false`, 1280×800, tối thiểu 960×600, `index.html?window=settings`), mở hay đưa lên trước bằng lệnh `settings_open` của nút Cài đặt ở cửa sổ chính. Theme theo Windows như cửa sổ chính. Sáu mục đổi bằng state React (không tải lại trang); `&tab=` trong URL chọn mục đầu | Một route trong cửa sổ chính | Yêu cầu là "cửa sổ"; ảnh duyệt là màn riêng 1280 px |
| **Một bộ điều khiển `Prefs`** (`apps/desktop/src-tauri/src/prefs.rs`) đứng sau mọi lệnh của cửa sổ Cài đặt: đọc từ `Live` (thiết lập trong bộ nhớ của phiên, U2) và `Overlays` (vị trí, cỡ, bố cục của hai khung phụ đề, U3), đổi chúng, rồi ghi file. Thiết lập đang dùng chỉ có một bản: `Live` giữ mọi trường trừ hai overlay, `Overlays` giữ hai overlay | Bản `Settings` thứ ba trong `Prefs` | Hai bản lệch nhau thì lần ghi sau đè giá trị mới bằng giá trị cũ |
| **Ghi chỉ khoá vừa đổi**: hàm mới `mt_core::settings::save_fields(path, fields)` (E11, chỉ thêm) đặt khoá cấp trên (`tts_speed`) hay khoá trong một mục (`listen.input_volume`), giữ mọi khoá khác và trường lạ, ghi tạm rồi đổi tên như `save`; file chưa có thì ghi mặc định cùng khoá đó; file không đọc được hay không phải object thì không ghi đè, báo lỗi. `save_section` giữ nguyên hành vi. Mọi lần ghi file thiết lập của app (cả `Overlays` của U3) đi qua một khoá chung `prefs::file_lock()`, lấy sau khoá `apply` của overlay và không bao giờ giữ khi gọi vào `Live` hay `Overlays` | Ghi lại cả `Settings` như `settings.save` của Python | Python ghi lại cả file và bỏ khoá lạ; quy tắc C06 và ghi chú coordinator: không mất trường nào |
| **Đổi một trường**: lệnh `settings_set(key, value)` chỉ nhận khoá trong danh sách của `prefs::KEYS` (mỗi khoá một kiểu: đúng/sai, số trong khoảng, số nguyên trong khoảng, chữ, một trong danh sách), sai kiểu hay khoá lạ thì từ chối, không ghi. Số ngoài khoảng bị kẹp về khoảng của ô Python (thanh trượt, ô số) và số thực làm tròn 2 chữ số như Python. Khoá overlay (`listen_overlay.font_size`) đi vào `Overlays` (vẽ lại, tính lại cỡ khung như `fit`, ghi cả mục overlay đó); khoá thiết bị (`listen.source`, `speak.device`, `listen.voice_out`, `speak.voice_out`) đi qua `Live::set` như thẻ của cửa sổ chính (khởi động lại chiều đang chạy); khoá còn lại qua `Live::update` | Mỗi trường một lệnh | Một đường kiểm duy nhất cho dữ liệu từ webview |
| **Áp dụng khi đang dịch**, như `app.py`: tốc độ đọc, mỗi người một giọng, giọng theo cao độ, giọng chồng nhau vào giọng đang chạy ngay; giọng thật của bạn (`own_*`) ngay; từ khoá, thuật ngữ, tên giọng, chốt câu nhanh, sửa nghe nhầm, lưu âm thanh: khởi động lại các chiều đang chạy (`restart_later`); `cable_auto`, `mic_auto`: tính lại định tuyến ngay. Âm lượng thu, âm lượng phát và đuổi kịp áp dụng từ lần chạy sau (phiên của mt-engine chưa có hàm đổi khi đang chạy) | Lưu mà không áp dụng | Hành vi Python; phần còn thiếu là ticket |
| **Lưu lựa chọn trên thẻ của cửa sổ chính** (`session_set`) vào `settings.json` sau khi `Live::set` nhận, cùng khoá (`listen.src`…): ticket "lưu lựa chọn vào settings.json (U5)" của U2. Thay đổi ở một cửa sổ báo cửa sổ kia bằng sự kiện `mt-settings` để đọc lại | Để thẻ không lưu | Cửa sổ Cài đặt cũng đổi nguồn, micro: hai chỗ cùng khoá phải cùng lưu |
| **Replay không ghi gì** (như U3): `Prefs` không có đường dẫn file ở replay và trên máy không phải Windows; mọi thay đổi chỉ trong bộ nhớ | Ghi file tạm | E8: không đụng settings thật khi chụp ảnh |
| **Phím tắt (F-53, C29)**: hàng có thể đổi là `run_hotkey`, `pause_hotkey`, `edit_hotkey`, `lang1..3_hotkey`, `transcript_hotkey`, `notes_hotkey`; Ctrl+Alt+V, Ctrl+Alt+C, Ctrl+Alt+↑/↓ cố định (chỉ hiện). Bấm nút sửa rồi nhấn tổ hợp: webview gửi `(mods, vk)`; Esc huỷ, Delete/Backspace tắt phím ("Đã tắt phím “…”."), phím bổ trợ đơn thì chờ phím đi kèm. Rust dựng tên bằng `hotkey_spec`, kiểm như `hotkey_conflict`: `hotkey_problem` (C29), trùng phím cố định ("… đang dùng cho việc khác của app."), trùng phím khác ("… đang dùng cho “<nhãn>”."); trùng thì không lưu, vẫn chờ phím khác. Lưu rồi thử đăng ký một lần qua trait `Hotkeys` (C29) rồi bỏ ngay: bị app khác giữ thì báo "… đang bị app khác (hoặc Windows) dùng: chọn phím khác." (vẫn lưu, như Python). Replay không có `Hotkeys`; test dùng `FakeHotkeys` | Đăng ký phím thật trong app khi đổi | Đăng ký phím toàn cục của app là U8; E8 cấm đăng ký thật trong test và replay. Chữ "(xem tab Mẹo)" của Python bỏ vì app mới không có tab Mẹo: phím cố định hiện ngay trong danh sách |
| **Hồ sơ (F-51)**: danh sách `profiles` xếp theo tên như Python, hồ sơ đang dùng (`current_profile`) có badge "Đang dùng". "Dùng" = `apply_profile` (giữ trường APP_WIDE), đặt `current_profile`, nạp vào `Live` và `Overlays`, ghi mọi khoá của thiết lập mới (từng khoá, không thay cả mục). "Lưu cài đặt hiện tại thành hồ sơ" = `snapshot` (vị trí overlay lấy từ `Overlays`) dưới tên mới, trùng tên thì hỏi ghi đè; menu "…" của mỗi hồ sơ: lưu cài đặt hiện tại vào hồ sơ đó, thôi dùng (hồ sơ đang dùng), xoá (hỏi trước; xoá hồ sơ đang dùng thì `current_profile` thành rỗng, cài đặt giữ nguyên). Dòng mô tả dựng từ hồ sơ: "Nghe EN → VI · Nói tắt · Phụ đề từng dòng" | Python chỉ xoá được hồ sơ đang dùng | Ảnh duyệt có menu trên mỗi hồ sơ |
| **Đổi hồ sơ khi đang dịch bị từ chối** ("Dừng dịch trước khi đổi hồ sơ.") | Nạp lại và khởi động lại mọi chiều như `_load_cfg` | Hướng an toàn: nạp cả thiết lập vào một phiên đang chạy chạm định tuyến và thiết bị của hai chiều cùng lúc; ticket nếu Danh muốn như Python |
| **Trường của bản Python ở sáu mục** (dựng bằng `Card`, `Row`, `Select`, `Slider`, `Switch`, `Input`, `Textarea`, `Segmented`, `Kbd`, `Dialog`, `DropdownMenu` sẵn có): Thiết bị = nguồn, âm lượng thu hai chiều, loa phát giọng dịch, micro, mic ảo (đầu phát của Nói), âm lượng phát hai chiều, `cable_auto` (chỉ khi nguồn là cáp, như Python), `mic_auto`, làm mới danh sách thiết bị. Giọng đọc = `voice_name` (nhiều giọng, dấu phẩy), `speak_voice_name` (một giọng), ba công tắc giọng, `tts_speed`, `speak_tts_speed`, `catch_up`, `own_volume`, `own_auto_level`, `own_reduce_room`, `terms`, `translation_terms`. Phụ đề = chọn khung Nghe/Nói rồi `preset`, `layout`, `font_size`, `rows`, `history`, `opacity`, `show_source`, `source_scale`, `show_speaker` (chỉ Nghe), `typewriter`; `hide_after_s`; nút "Chỉnh vị trí" (lệnh `overlay_edit` của U3); nhóm "Cửa sổ ứng dụng" = `transcript_opacity`, `notes_opacity`, `close_to_tray`. AI = `summary_provider`, `summary_model` (trống = model mặc định của nhà cung cấp), `mishear_ai`, nhóm "Chất lượng dịch (thử nghiệm)" = `fast_finalize`, `debug_log`, `save_audio`. Không có ở đây: các trường của thẻ Họp (cửa sổ chính, U2), `save_transcript`, `transcript_dir` và danh sách biên bản (E3: không làm xem biên bản), nút "Mở thư mục log" (E5 cấm plugin `shell`), thống kê token (E3) | Chỉ các hàng có trong ảnh duyệt | Phạm vi: mọi trường bản Python có trong cửa sổ thiết lập |
| **E9, lệch so với ảnh duyệt** (ảnh chờ duyệt, không tự thiết kế lại): hàng thêm cho trường Python mà ảnh không có dùng đúng `Row`/`Group` của ảnh, đặt sau các hàng của ảnh. Thành phần trong ảnh mà bản Python và lõi không có hành vi nào thì **không dựng** (không có nút giả): nút "Thử" loa, công tắc "Chặn tiếng vọng" (chặn vọng luôn bật, không có trường), thẻ "Giọng nhân bản" (ghi mẫu, nghe thử, xoá: không có ở Python), "Cỡ chữ giao diện", công tắc "Tóm tắt biên bản" (không có trường; tóm tắt là U7), hàng "Mức âm hiện tại" (cửa sổ thiết lập của Python không có; mức âm thật nằm ở thẻ của cửa sổ chính). "Giọng mặc định" là ô chữ thay vì danh sách (trường Python là chữ tự do: tên Soniox, ID giọng clone, danh sách). "Tự chuyển micro và loa" tách thành `mic_auto` (Nói) và `cable_auto` (Nghe, khi nguồn là cáp) | Giữ nút không làm gì | Nút giả là lỗi người dùng thấy; liệt kê cho coordinator |
| **AI, phần key** (nhóm Soniox, ô key của Trợ lý AI) là chỗ chừa (`keySlot`) cho U4: U5 không dựng ô key, không đọc kho bí mật; U4 cắm component của nó vào hai chỗ đó theo plan của U4 (dòng "Settings › AI") | Dựng ô key giả | E7, ghi chú coordinator |
| **Kiểm tên giọng (F-21)** như `set_voice_name`: rỗng thì giữ giá trị cũ; Nói nhiều tên → "Giọng nói chỉ dùng một giọng: hãy nhập một tên hoặc một ID."; tên không có → "Không có giọng “…”. Dùng tên sẵn có (Adrian, …) hoặc ID giọng đã clone." (`check_voice`, `BUILTIN_VOICES[:6]`), không lưu | Lưu rồi để phiên báo lỗi | F-21: báo ngay khi tên giọng sai |
| Lệnh Tauri mới: `settings_open` (cửa sổ chính), `settings_view`, `settings_set`, `settings_hotkey`, `profile_use`, `profile_save`, `profile_delete`, cùng `overlay_edit` và nghe sự kiện cho cửa sổ Cài đặt (capability riêng `settings.json`); `session_devices` thêm danh sách loa `outs` (chỉ thêm trường) | Mở mọi lệnh cho mọi cửa sổ | Capability tối thiểu như U1–U3 |
| Dependency: không crate hay gói mới, không feature mới | | E5/Q5 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** C06, F-50: load rồi save qua lệnh Tauri (`settings_set` với khoá cấp trên, khoá trong `listen`/`speak`, khoá overlay; `settings_hotkey`; `profile_save`; `profile_use`; `session_set`) trên một file có khoá lạ ở mọi tầng: file sau cùng đúng bằng fixture `settings-window-after.json` (mọi khoá lạ và mọi khoá không đổi giữ nguyên giá trị và thứ tự), không lần nào ghi lại cả file từ `Settings`.
- **AC-002** Bản Python (`mt.settings.load`) đọc fixture do Rust ghi và được đúng các giá trị đã đổi; khoá lạ còn trong file.
- **AC-003** `settings_set` từ chối khoá lạ, khoá không cho đổi (`profiles`, `compact_x`…), sai kiểu, chiều hay bố cục lạ, và không ghi; kẹp số về khoảng của bản Python và làm tròn 2 chữ số; giá trị tới `Live` (cấu hình của lần chạy sau, `Plan`) và `Overlays` (view vẽ lại với cỡ chữ, độ đậm, bố cục mới).
- **AC-004** F-21–F-23: tên giọng kiểm như `set_voice_name` (rỗng giữ cũ, Nói một giọng, tên lạ bị từ chối với chữ của Python); khi đang dịch, tốc độ đọc và ba công tắc giọng vào giọng đang chạy ngay, từ khoá và tên giọng khởi động lại chiều đang chạy, khoá thiết bị đi qua `Live::set`.
- **AC-005** F-53, C29: `settings_hotkey` đặt phím bằng `(mods, vk)` qua `hotkey_spec`; Delete/Backspace không bổ trợ thì tắt phím; phím không dùng được, trùng phím cố định hay trùng phím khác thì không lưu và trả chữ của Python; phím bị app khác giữ (bản giả `FakeHotkeys.take`) thì lưu và cảnh báo, đăng ký thử được bỏ ngay; không có `Hotkeys` (replay) thì không đăng ký gì.
- **AC-006** F-51: lưu hồ sơ mới (`snapshot`, không có trường APP_WIDE, vị trí overlay hiện tại), trùng tên thì từ chối khi chưa cho ghi đè; dùng hồ sơ thì thiết lập theo `apply_profile` (APP_WIDE giữ), `current_profile` đổi, cửa sổ chính và overlay theo; đang dịch thì từ chối; hồ sơ hỏng thì báo lỗi, không đổi gì; xoá hồ sơ đang dùng thì `current_profile` rỗng, cài đặt giữ nguyên.
- **AC-007** `session_set` lưu lựa chọn của thẻ vào file; replay (không đường dẫn) không ghi file nào; file thiết lập hỏng thì không ghi đè, lệnh trả lỗi.
- **AC-008** `mt_core::settings::save_fields`: khoá cấp trên và `mục.khoá`, giữ khoá lạ và thứ tự, file chưa có thì ghi mặc định cùng khoá đó, file hỏng hay không phải object thì giữ nguyên và trả lỗi, mục không phải object thì thay bằng object.
- **AC-009** Webview (module thuần `ui/src/engine/settings.ts`): phím nhấn thành `(mods, vk)` (Ctrl 2, Alt 1, Shift 4, Win 8), phím bổ trợ đơn chờ, Esc huỷ, Delete gửi đi; tên phím tách thành nút `Kbd`; dòng mô tả hồ sơ; danh sách loa phát (không phát, mặc định, thiết bị) như `refresh_devices`.
- **AC-010** Cấu hình: cửa sổ `settings` khai trong `tauri.conf.json` (`create: false`); capability `settings.json` chỉ gồm lệnh của Cài đặt, `overlay_edit`, `session_status`, `session_devices` và nghe sự kiện; capability cửa sổ chính thêm đúng `settings_open`; mọi lệnh mới khai trong `build.rs`.
- **AC-011** E9 (manual): ảnh sáu mục ở replay, 1280 và 960, sáng và tối, so với ảnh duyệt cùng mục, cùng theme; lệch liệt kê ở UI evidence.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/desktop/src-tauri/tests/settings.rs › commands_keep_every_unknown_field | `cargo test -p mt-desktop --test settings -- --exact commands_keep_every_unknown_field` |
| AC-002 | tests/app_test.py › test_settings_window_file_written_by_rust_loads | `python -c "import sys; sys.path[:0] = ['tests', '.']; import app_test; app_test.test_settings_window_file_written_by_rust_loads()"` |
| AC-003 | apps/desktop/src-tauri/tests/settings.rs › values_are_checked_clamped_and_applied | `cargo test -p mt-desktop --test settings -- --exact values_are_checked_clamped_and_applied` |
| AC-004 | apps/desktop/src-tauri/tests/settings.rs › voices_are_checked_and_reach_the_running_session | `cargo test -p mt-desktop --test settings -- --exact voices_are_checked_and_reach_the_running_session` |
| AC-005 | apps/desktop/src-tauri/tests/settings.rs › hotkeys_are_set_cleared_and_checked_for_clashes | `cargo test -p mt-desktop --test settings -- --exact hotkeys_are_set_cleared_and_checked_for_clashes` |
| AC-006 | apps/desktop/src-tauri/tests/settings.rs › profiles_are_saved_used_and_deleted_like_python | `cargo test -p mt-desktop --test settings -- --exact profiles_are_saved_used_and_deleted_like_python` |
| AC-007 | apps/desktop/src-tauri/tests/settings.rs › card_choices_are_saved_and_the_replay_saves_nothing | `cargo test -p mt-desktop --test settings -- --exact card_choices_are_saved_and_the_replay_saves_nothing` |
| AC-008 | crates/mt-core/tests/settings_save_fields.rs | `cargo test -p mt-core --test settings_save_fields` |
| AC-009 | ui/tests/settings.test.mjs | `node --test ui/tests/settings.test.mjs` |
| AC-010 | apps/desktop/src-tauri/tests/shell.rs › shell_is_a_workspace_member_with_a_minimal_capability | `cargo test -p mt-desktop --test shell` |
| AC-011 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/settings-*-{1280,960}-{light,dark}.png` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md`: đoạn cửa sổ Cài đặt, test `settings.test.mjs`, "Chỉnh vị trí" trong Cài đặt
- [x] Screenshots of every window a UI change touches — 37 ảnh replay ở `.sdlc/state/2026-12-09-m-settings-window/ui/` (sáu mục, 1280 và 960, sáng và tối); cửa sổ chính chỉ thêm `onClick` cho nút Cài đặt có sẵn, overlay không đổi giao diện
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi dependency, import hay asset của bản Python (chỉ thêm một test trong `tests/app_test.py`)
- [x] User guide notes any new meeting data sent to a third party — n/a: không gửi dữ liệu nào ra ngoài; cửa sổ chỉ đọc và ghi `settings.json` trên máy

## Must never break

- Không làm mất khoá nào của `settings.json`: mọi lần ghi chỉ đặt khoá đã đổi; file không đọc được thì không ghi đè (C06, ghi chú coordinator).
- Không đăng ký phím tắt toàn cục thật trong test hay ở replay; không đổi thiết bị mặc định, âm lượng hay định tuyến của Windows trong test hay khi chụp ảnh (E8); test chỉ dùng thư mục tạm, không đọc settings thật hay `.env`.
- Tên và payload sự kiện C03 không đổi; golden không đổi; `crates/` chỉ thêm `settings::save_fields` (`save`, `save_section` giữ nguyên đầu ra).
- Cửa sổ chính, overlay, route duyệt thiết kế (`?screen=settings`) và ảnh đã duyệt hiển thị như trước.
- File cấm: `app.py`, `main.py`, `mt/**`, `build.bat`, `installer.iss`, `MeetingTranslator.spec`, `requirements*.txt`, `.github/**`, `.sdlc/baseline.md`, `.sdlc/config.json`.

## Failure modes

- File thiết lập hỏng, không phải object, không ghi được → AC-007, AC-008 (không ghi đè, lỗi về lệnh, một dòng stderr).
- Dữ liệu sai từ webview (khoá lạ, kiểu sai, số lớn) → AC-003; số đọc từ webview là `f64`/`i64` kẹp trước khi tính (recurring defect "arithmetic on a number parsed from user input before its range check").
- Hai cửa sổ cùng ghi (overlay kéo xong khi Cài đặt đang ghi) → một khoá file chung, ghi lần lượt; không lần nào đọc trước khi lần kia ghi xong.
- Khoá: `Prefs` không giữ khoá file khi gọi `Live`, `Overlays`; `Live::update` theo thứ tự khoá runner, ops, inner của U2, không join hay chờ dưới khoá (recurring defect "a thread joined … while holding a lock").
- Hồ sơ trong file hỏng (không phải object, kiểu lạ) → AC-006.

## Out of scope

- Nhập, kiểm, lưu key (Soniox và AI): U4.
- Đăng ký phím tắt toàn cục của app và tắt phím khi đang chờ nhấn phím mới (`HotkeyField.listen` tắt hotkey): U8.
- Áp dụng ngay khi đang dịch cho âm lượng thu, âm lượng phát, đuổi kịp; đổi hồ sơ khi đang dịch: ticket.
- Thư mục biên bản, lưu biên bản, xem biên bản, thống kê token (E3), mở thư mục log (E5).
- Thành phần của ảnh duyệt không có hành vi (nút "Thử", "Chặn tiếng vọng", "Giọng nhân bản", "Cỡ chữ giao diện", "Tóm tắt biên bản"): chờ Danh quyết.

## UI evidence

- manual (AC-011): `node capture-u5.mjs` (script tạm ngoài repo như U2, U3: `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, chạy `target/debug/mt-desktop.exe --engine replay`, điều khiển WebView2 qua CDP bằng `playwright-core` sẵn có trong `ui/node_modules`; bấm **Cài đặt** ở cửa sổ chính, lưu hai hồ sơ trong bộ nhớ bằng lệnh (replay không ghi file), đổi mục bằng menu trái, theme bằng `emulateMedia`, cỡ bằng `setViewportSize`), trên danh-station (Windows 11).
- 37 ảnh ở `.sdlc/state/2026-12-09-m-settings-window/ui/`: `settings-<mục>-{1280,960}-{light,dark}.png` (sáu mục, 24 ảnh, cùng tên ảnh duyệt), `settings-<mục>-1280-<theme>-full.png` (cả trang khi dài hơn cửa sổ), `settings-hotkeys-1280-light-clash.png` (đang chờ phím, báo trùng "Ctrl+Alt+S đang dùng cho “Bắt đầu / dừng”.").
- So E9 với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/settings-*`: menu trái, tiêu đề, `Card`/`Row`, `Select`, `Slider`, `Switch`, `Segmented`, `Kbd`, thẻ hồ sơ với badge "Đang dùng", nút "Dùng" và menu "…", khung xem trước phụ đề: khớp bố cục và màu ở hai theme. Lệch do dữ liệu: tên thiết bị, giọng, giá trị thanh trượt, mô tả hồ sơ theo thiết lập replay; trang dài hơn 800 px nên có thanh cuộn (chiều rộng nội dung hẹp đi ~8 px). Lệch thành phần đã liệt kê ở Decisions (E9): không dựng "Thử", "Chặn tiếng vọng", "Mức âm hiện tại", "Giọng nhân bản", "Cỡ chữ giao diện", "Tóm tắt biên bản"; "Giọng mặc định" là hai ô chữ; phần key ở AI là chỗ của U4; hàng thêm cho trường Python dùng `Row` sẵn có.
- Sửa sau lần chụp đầu: thanh cuộn sáng trên theme tối (thêm `color-scheme: dark` cho `.dark` trong `globals.css`, chỉ ảnh hưởng phần tự vẽ của trình duyệt), ô "Micro ảo" cắt tên thiết bị (vòng review 1, UI-05: hàng "Micro ảo" chỉ còn badge như ảnh duyệt, ô chọn sang hàng riêng "Phát giọng dịch vào"), hàng phím cố định thấp hơn hàng có nút (chỗ trống `size-7`), thiếu khung xem trước phụ đề của ảnh duyệt (thêm, theo cỡ chữ, câu gốc, tên người nói đang chọn), mô tả nhóm phím tắt giữ câu của ảnh duyệt.
- Ảnh chờ duyệt (không có ảnh duyệt; dựng từ thành phần và token sẵn có): các hàng thêm (âm lượng, tốc độ chiều Nói, giọng thật, từ khoá, thuật ngữ, số dòng, cỡ câu gốc, gõ từng chữ, vị trí, tự ẩn, nhóm Cửa sổ ứng dụng, Model, nhóm Chất lượng dịch), chọn khung Nghe/Nói ở Phụ đề, trạng thái chờ phím và báo trùng (`settings-hotkeys-1280-light-clash.png`); hộp thoại lưu hồ sơ, xoá hồ sơ, menu "…" chưa chụp.
- Chưa kiểm trên màn (cần người): gõ phím tắt thật bằng bàn phím (CDP gõ Ctrl+Alt+S trong webview, không đăng ký gì vì replay không có `Hotkeys`), kéo thanh trượt bằng chuột, đóng/mở lại cửa sổ Cài đặt, theme đổi theo Windows lúc đang mở.

## Review

Kích hoạt: Code (`## Public Surface` có lệnh Tauri, export, config; diff hơn 5 file nguồn), UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`, không có đầu vào lạ tới shell/đường dẫn/DB: đường dẫn file thiết lập cố định). Chạy cả hai, không hỏi (low risk). Báo cáo ở `.sdlc/.work/findings/2026-12-09-m-settings-window/`.

Vòng 1: built-in `code-review high --max-findings all` (8 phát hiện, mức do agent này đánh; FAIL vì bug CR-1, CR-3..CR-7), `sdlc:ui-reviewer` opus (FAIL: UI-01, UI-02 medium bug; không có high). Vòng 2: `sdlc:code-reviewer` opus (PASS: CR-1..CR-7 hết ở mọi chỗ; khoá apply → state → file, `on_saved` gọi ngoài mutex của nó, mỗi lần ghi overlay một sự kiện; thêm CR2-1, CR2-2 low), `sdlc:ui-reviewer` opus (PASS: UI-01, UI-02 hết; thêm UI-15..UI-18 low). Bug low của vòng 2 sửa trước Ship, test trước khi có thể; `verify.py` PASS sau cùng. Không có phát hiện high.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR-1 | medium, bug | Đổi phụ đề (preset, cỡ chữ…) hay dùng hồ sơ khi overlay đang ở chế độ sửa: Enter coi chỗ mới là chỗ kéo, lưu `custom` | Sửa: `Overlays::configure` và `load` xử lý như `set_layout` (giữ chỗ kéo chưa lưu trừ khi chọn preset, ngoài ra đặt lại `start`). Test `caption_settings_and_edit_mode_keep_each_other` |
| CR2-1 | low, bug | Bản sửa CR-1 đếm lại hàng sau khi đổi: đổi "Số dòng" khi đang kéo không có tác dụng | Sửa: đếm hàng từ chỗ kéo theo cấu hình trước khi đổi rồi áp thay đổi, như `set_layout`. Test cùng tên |
| CR-3 | medium, bug | Kéo khung hay đổi bố cục từ overlay ghi file nhưng không báo `mt-settings`: cửa sổ Cài đặt hiện preset cũ | Sửa: `Overlays::on_saved`, gọi sau mỗi lần ghi của overlay; `Prefs::new` đăng ký `on_change`. Test `every_save_tells_the_windows_and_a_card_takes_effect_when_the_file_cannot_be_written` |
| CR-4 | medium, bug | `session_set`: lưu lỗi thì bỏ qua bật/tắt overlay dù `Live` đã đổi | Sửa: áp vào overlay trước, lưu sau, lỗi lưu vẫn báo. Test cùng tên |
| CR-5 | medium, bug | Đổi chế độ Nói không lưu `speak.last_mode` | Sửa: lưu cùng `speak.mode`. Test cùng tên |
| CR-6, CR-7, UI-01 | low/medium, bug | Thanh trượt và ô chữ giữ bản nháp khi app kẹp, từ chối hay bỏ qua (giọng rỗng) | Sửa cả lớp: `SliderValue`, `TextSetting`, `AreaSetting` đọc lại giá trị app giữ sau mỗi câu trả lời; đổi từ cửa sổ khác không xoá bản nháp đang gõ. Kiểm bằng đọc code và UI review vòng 2 (repo không có test component React) |
| UI-02, UI-16 | medium/low, bug | Lỗi lưu hồ sơ hiện sau hộp thoại; lỗi rồi thì hộp thoại tưởng là ghi đè | Sửa: lỗi trong hộp thoại (`role="alert"`), xoá khi sửa tên, "đã có" tính theo tên lúc mở |
| UI-03, UI-04 | medium | Thông báo ở đầu trang dài bị khuất; lỗi tải lần đầu giống "đang mở" | Sửa: thông báo dính đầu trang; lỗi đầu là `Alert` đỏ với "Thử lại" |
| UI-05, UI-17, UI-18 | medium/low | Ô "Micro ảo" cắt tên; badge in giá trị thô (`speakers`) hay đỏ trước khi có danh sách | Sửa: hàng "Micro ảo" chỉ badge như ảnh duyệt, chỉ khi cài đặt là một thiết bị và đã có danh sách; ô chọn sang hàng "Phát giọng dịch vào" rộng `w-80`; chụp lại |
| UI-06 | medium | "Độ đậm Transcript" trộn tiếng Anh | Sửa: "Độ đậm Bản ghi trực tiếp" |
| CR2-2, UI-15 | low | Đọc lại `settings_view` sau `return` (không chạy) | Sửa: bỏ dòng chết; Rust đã báo `mt-settings` sau mỗi lần đổi |
| CR-2 | medium | Âm lượng thu/phát và đuổi kịp không áp vào phiên đang chạy | Ticket (đã ghi ở Decisions và Out of scope: phiên mt-engine chưa có hàm đổi khi đang chạy) |
| CR-8 | low | Mỗi thay đổi (cả của chính cửa sổ chính, kéo overlay) làm cửa sổ chính đọc lại thiết bị | Ticket (hiệu năng) |
| UI-07 | medium | `aria-label` gõ tay, khác tiêu đề hàng | Ticket: `Row` cấp `id`, điều khiển dùng `aria-labelledby` |
| UI-08..UI-14 | low | Tab bị bắt khi chờ phím, "Nhấn tổ hợp phím…" không được đọc; phím cố định không có nhãn "Cố định"; xem trước phụ đề bỏ độ đậm và cỡ câu gốc, chữ mẫu từ `@/mock`; trùng tên "Giọng dịch"; nguồn hiện id thô trước khi có danh sách; tiêu đề xoá nháy rỗng khi đóng; "60 giây" có thể chật | Ticket |

Đề xuất design system của UI review (chờ duyệt, không tự thêm vào `design-system.md`): công tắc Nghe/Nói trên nhóm Phụ đề, hàng phím tắt có dòng lỗi, khối ô chữ có nhãn trong nhóm, thông báo dính đầu trang.

AC-011 (manual): kiểm bằng ảnh (UI evidence) và UI review hai vòng.
Drift: các deviation trong state file (test-change có lý do, export ui, `live.ts`, `globals.css`, dòng parity).
Lessons filed: None.

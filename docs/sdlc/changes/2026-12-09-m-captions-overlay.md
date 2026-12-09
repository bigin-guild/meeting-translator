# U3 · Overlay phụ đề

## Why

**Request (verbatim):**

```
Overlay phụ đề của app desktop: cửa sổ trong suốt luôn nằm trên, 3 bố cục và chế độ sửa vị trí như ảnh đã duyệt, chữ lấy từ `mt_core::captions`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U3, E9; F-30–F-32; `mt/overlay.py` tại tag; ảnh đã duyệt của overlay (3 bố cục, sửa vị trí, chỉ theme tối).
Phạm vi: cửa sổ Tauri riêng, không viền, trong suốt, luôn nằm trên, bấm xuyên qua khi không ở chế độ sửa (như bản Python); token overlay (tầng chữ, 6 màu người nói); vị trí và bố cục lưu vào settings (C06) cùng khóa với bản Python.
Bằng chứng: test captions đi từ sự kiện tới nội dung overlay; ảnh 3 bố cục và chế độ sửa ở replay, so theo E9; file settings sau khi kéo overlay đọc được bằng bản Python.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U3), `handoff/loi-rust.md` (Quy tắc chung), `product/feature-inventory.md` F-30–F-32; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/captions-overlay-*-1280-dark.png`. Bản Python tham chiếu: `mt/overlay.py` tại tag (`place`, `CaptionOverlay.render`, `_draw_paragraphs`, `_want_visible`, `_release`, `apply`, `_speaker_tag`), `app.py` tại tag (`on_event` phần overlay, `toggle_edit`, `_apply_overlay_flags`).

U2 nối cửa sổ chính vào phiên; phụ đề chưa hiện ở đâu. U3 thêm hai cửa sổ phụ đề (Nghe và Nói, như bản Python có hai `CaptionOverlay`) nằm trên mọi cửa sổ, chữ lấy từ `mt_core::captions` qua cùng sự kiện C03 mà cửa sổ chính nhận, và chế độ sửa vị trí lưu vào `settings.json` cùng khóa `listen_overlay` / `speak_overlay` của bản Python.

**The user's words:** Không hỏi (chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical chọn hướng an toàn nhất và ghi vào Decisions). Ghi chú của coordinator: lưu settings bằng `mt_core::settings`, giữ mọi trường lạ, chỉ ghi các khóa overlay của bản Python; không đọc settings thật của người dùng trong test; "đọc được bằng bản Python" kiểm bằng test Python trên file do Rust ghi, không sửa `mt/**`.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Mô hình ở Rust** (`apps/desktop/src-tauri/src/overlay.rs`): mỗi chiều một `Caption` giữ `Captions` và `Paragraphs` của `mt_core::captions`, giới tính người nói, cấu hình `Overlay`; `view()` dựng các dòng như `CaptionOverlay.render` / `_draw_paragraphs` (chỉ chữ đã chốt, bỏ từ đệm bằng `fillers::live`, tách câu bằng `split_sentences`, nhãn khi đổi người nói, câu mới nhất sáng, lời cùng ngôn ngữ chưa chốt và "…" nhạt). Webview chỉ vẽ `OverlayView` nhận qua sự kiện `mt-overlay` | Dựng dòng ở TypeScript từ `mt-event` | Một chỗ giữ luật của bản Python, test Rust đi từ sự kiện tới nội dung |
| **Cửa sổ**: hai cửa sổ `overlay-listen`, `overlay-speak` khai trong `tauri.conf.json` (trong suốt, không viền, luôn trên, không ở taskbar, không bóng, ẩn lúc mở, không lấy focus). Bấm xuyên qua và không lấy focus như `winutil.overlay_style`: `set_ignore_cursor_events` (tao đặt `WS_EX_TRANSPARENT \| WS_EX_LAYERED`) và `focusable: false` / `set_focusable` (tao đặt `WS_EX_NOACTIVATE`); không ở taskbar qua `skipTaskbar`. Chế độ sửa nhận chuột và cho focus (Enter, Esc cần bàn phím) | Hàm Win32 riêng trong `mt-platform` | Tauri 2.13 có sẵn cả hai, cùng cờ Win32 với bản Python |
| **Toạ độ** là pixel thật như bản Python (`dpi_aware`): `place()` port nguyên công thức của `overlay.place` trên kích thước màn hình chính; cửa sổ rộng hơn khung phụ đề một lề trong suốt 24 px (logic) mỗi phía cho bóng và nút kéo của chế độ sửa, nên `x, y, w, h` trong settings vẫn là khung phụ đề | Lưu kích thước cửa sổ gồm lề | Cùng nghĩa với bản Python |
| **Cỡ chữ**: `font_size` 22 (mặc định) vẽ đúng token `text-caption` (24 px, line-height 1,35), cỡ khác theo tỉ lệ `font_size / 22`; chữ gốc theo `text-caption-sm` nhân `source_scale / 0.6`. Bố cục cuộn (lines, paragraph) cao đúng `rows` hàng: `rows × hàng + đệm` (đệm 32 px, cộng hàng nhãn 18 px ở lines) | Cỡ điểm Tk | Ảnh duyệt dùng token; tỉ lệ giữ ý nghĩa của cài đặt |
| **Độ đục** (`opacity`) là độ đậm nền của khung (`caption-bg` với alpha = `opacity`), chữ luôn đục; hệ thống bật giảm trong suốt (`prefers-reduced-transparency`) thì nền đặc như token đã duyệt | Alpha cả cửa sổ như Tk | Ảnh duyệt và màn Cài đặt duyệt gọi là "Độ đậm nền"; chữ mờ đi khó đọc |
| **Cuộn lên** (`_roll_up`): webview cuộn tới đáy rồi bỏ nguyên hàng bị cắt ở mép trên: phần dư thành lề trên của thứ đầu tiên trong khung (hàng nhãn hay chữ), nên nằm trên nhãn như `pad` của bản Python. Chạy lại mỗi lần vẽ, khi khung đổi cỡ mà không có view mới (`ResizeObserver`: đổi bố cục, kéo góc) và khi font tải xong. Ở `lines`, khi nhãn của người đang ở hàng trên cùng đã trôi mất, ô nhãn trên cùng hiện tên người đó (ý của `_label_top`, đặt vào hàng nhãn của ảnh duyệt thay vì thay chữ đầu hàng) | Cắt nửa hàng | Ảnh duyệt có nhãn trên cùng; không chữ bị cắt ngang |
| **`style=` trong `Overlay.tsx`**: cỡ chữ (`font_px`, `src_px`) và độ đậm nền (`oklch(from var(--caption-bg) … / opacity)`) là giá trị cài đặt của người dùng, không phải token; màu vẫn là token | Thêm token cho từng cỡ | Giá trị đổi theo cài đặt |
| **Ba bố cục theo ảnh duyệt**: `lines` → ảnh "line" (nhãn người nói một dòng riêng phía trên, câu cũ mờ, câu mới sáng), `paragraph` → ảnh "running" (nhãn nằm đầu đoạn dịch), `sentences` → ảnh "sentence" (các câu dịch của một câu gốc rồi câu gốc nhỏ bên dưới; câu dịch rơi sang khối sau mà không có câu gốc riêng vẫn thuộc câu gốc trước). Câu gốc (`show_source`) ở `lines` và `paragraph` nằm trên câu dịch như bản Python (ảnh duyệt của hai màn này không có câu gốc); chỉ `sentences` có ảnh duyệt đặt câu gốc dưới. Bố cục cuộn: chữ đầy từ trên xuống, đầy thì dòng mới nhất nằm đáy, dòng cũ trôi lên và bị cắt | Thứ tự gốc trên dịch như Tk ở `sentences` | E9: bố cục theo ảnh duyệt; nội dung theo bản Python |
| **Chế độ sửa** (ảnh "edit-position"): `overlay_edit(true)` bật cả hai overlay như `toggle_edit`; khung nhận chuột và focus, kéo thân để di chuyển (`startDragging`), kéo góc dưới để đổi cỡ (`startResizeDragging`), **Enter** lưu, **Esc** huỷ (đưa về vị trí cũ); `overlay_edit(false)` cũng lưu (như "Khoá vị trí"). Ở chế độ sửa cửa sổ cao thêm hàng gợi ý (32 px logic, gợi ý một dòng không xuống hàng) về phía dưới, chữ giữ nguyên chỗ nên khung nhìn thấy lúc sửa là khung được lưu; đổi bố cục sau khi kéo giữ chỗ đã kéo; Alt+F4 không đóng được overlay; phần cao thêm không bao giờ vào `x, y, w, h` (`WindowSurface` tự trừ). Vào chế độ sửa thì cửa sổ được focus để Enter, Esc tới ngay. Khung không nhỏ hơn 220×60 như `_resize`. Kéo đổi vị trí thì `preset` thành `custom`; bố cục cuộn làm tròn chiều cao về số hàng (`rows`, giữ cạnh dưới) như `_release` | Lưu ngay khi nhả chuột | Ảnh duyệt ghi "Enter lưu vị trí, Esc huỷ" |
| **Lưu settings**: hàm mới `mt_core::settings::save_section(path, section, fields)` (E11) đọc file, chỉ thay các khóa được nêu trong `listen_overlay` / `speak_overlay` (`preset, x, y, w, h, rows`; `layout` khi đổi bố cục), giữ mọi khóa khác và trường lạ, ghi tạm rồi đổi tên với xuống dòng như `save`; ghi khi còn giữ khoá `apply` (không giữ khoá trạng thái), nên các lần ghi lần lượt theo đúng thứ tự thay đổi. File chưa có: ghi `Settings` mặc định với overlay đó. File không đọc được, không phải JSON object hay có lỗi: không ghi đè, báo lỗi | Ghi lại cả `Settings` (bỏ trường lạ) | Ghi chú coordinator; không mất dữ liệu người dùng |
| **Đường vào**: lệnh `overlay_view`, `overlay_edit`, `overlay_cancel`, `overlay_layout` chỉ cho hai cửa sổ overlay (capability `overlay.json`, cùng `core:event:allow-listen/unlisten`, `core:window:allow-start-dragging`, `core:window:allow-start-resize-dragging`). Cửa sổ chính không thêm nút: ảnh duyệt cửa sổ chính không có; nút "Chỉnh vị trí" và chọn bố cục ở màn Cài đặt là U5, phím Ctrl+Alt+E là U8 | Thêm nút vào cửa sổ chính | Không đổi màn đã duyệt; capability tối thiểu |
| **Nguồn chữ**: sink của cầu sự kiện (`bridge::sink`) đưa mọi sự kiện vào `Overlays::feed` theo chiều, như `app.py on_event`: cả hai chiều `src, dst, same, dst_partial, src_partial, endpoint, fin, speaker`; chỉ Nghe `pause, same_partial, dst_speaker`, giới tính từ `pitch`; `started`, `target` → `new_connection`. `captions` của chiều (công tắc Phụ đề ở cửa sổ chính) bật/tắt overlay; `hide_after_s` từ settings | Nghe `mt-event` ở webview | Real và replay đi cùng đường |
| **Vẽ lại**: `feed` chỉ đánh dấu, một luồng `tick` mỗi 50 ms gửi `mt-overlay` khi có đổi và ẩn/hiện theo `hide_after_s` (như `defer` của Python). Lệnh cửa sổ (hiện, ẩn, đặt chỗ, kiểu chuột) gọi sau khi nhả khoá trạng thái; mọi lệnh overlay là `async` (không chạy trên luồng chính) | Gọi lệnh cửa sổ dưới khoá | Recurring defect "join hay chờ dưới khoá mà callback cần" |
| **Đóng cửa sổ chính thì app thoát** (hai overlay ẩn không giữ app sống) | Giữ như cũ | Không thì app chạy ngầm không còn cửa sổ (khay là U8) |
| Dependency: không crate mới, không feature mới | Crate mới | E5/Q5 |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** F-31, F-32: sự kiện Nghe tới nội dung overlay ở bố cục lines: chỉ câu dịch đã chốt (không phần đang nhận), mỗi câu một dòng, bỏ từ đệm; dòng cuối sáng, dòng trước mờ; nhãn "Người 2" khi đổi người nói, màu theo người (`(n-1) mod 6`, tên không phải số theo tổng mã ký tự); lời cùng ngôn ngữ chưa chốt nhạt ở cuối; câu gốc (show_source) đi cùng câu dịch.
- **AC-002** F-30: bố cục sentences giữ `history + 1` câu mới nhất (câu gốc đi với câu dịch của nó) và "…" nhạt khi còn đang nghe; bố cục paragraph theo `Paragraphs`: mỗi đoạn có nhãn, đoạn mới nhất sáng, phần chưa chốt nhạt, "…" khi chưa có dịch.
- **AC-003** F-32: `pitch` đổi nhãn thành "Nam 2" / "Nữ 2"; `started` và `target` quên người nói (nhãn lại hiện ở câu sau); Nói không nhận `pause`, `same_partial`, `dst_speaker`.
- **AC-004** Overlay ẩn khi chưa có chữ đã chốt, khi công tắc Phụ đề của chiều tắt hay `visible` tắt; hiện khi có chữ; ẩn sau `hide_after_s` không có gì mới; ở chế độ sửa luôn hiện, rỗng thì hiện chữ mẫu.
- **AC-005** Cửa sổ: vị trí theo `place()` của bản Python cho mọi preset; khi hiện thì bấm xuyên qua (không nhận chuột), chế độ sửa nhận chuột và focus, thoát chế độ sửa lại bấm xuyên; lệnh cửa sổ không gọi khi đang giữ khoá trạng thái.
- **AC-006** Kéo rồi Enter (hay tắt chế độ sửa): `preset` `custom`, `x, y, w, h` mới, bố cục cuộn làm tròn `rows` và giữ cạnh dưới; settings chỉ đổi các khóa đó của `listen_overlay` / `speak_overlay`, trường lạ và khóa khác giữ nguyên; không kéo thì không ghi; Esc đưa về vị trí cũ, không ghi.
- **AC-007** `overlay_layout` lưu bố cục hợp lệ (`lines`, `sentences`, `paragraph`) vào settings và vẽ lại; giá trị hay chiều lạ bị từ chối, không ghi.
- **AC-008** File settings chưa có: ghi đủ mặc định cùng overlay đã kéo; file hỏng hay không phải object: không ghi đè, trả lỗi.
- **AC-009** Bản Python (`mt.settings.load` tại code hiện có) đọc file do Rust ghi sau khi kéo và được đúng `preset, x, y, w, h, rows`; trường lạ còn trong file.
- **AC-010** Webview: `OverlayView` ra đúng khối vẽ cho ba bố cục (nhãn riêng dòng hay đầu đoạn dịch, câu gốc dưới các câu dịch của nó ở sentences kể cả câu dịch sang khối sau, mờ/sáng/nhạt, màu người nói 1–6).
- **AC-011** Cấu hình: hai cửa sổ overlay trong suốt, không viền, luôn trên, ẩn, không focus, không taskbar; capability overlay chỉ gồm các lệnh overlay, nghe sự kiện, kéo và đổi cỡ; capability cửa sổ chính không đổi.
- **AC-012** E9: ảnh overlay ở replay (lines, running/paragraph, sentence, sửa vị trí; tối) khớp bố cục, màu, thành phần của ảnh duyệt cùng trạng thái.
- **AC-013** Khung kéo nhỏ hơn 220×60 được lưu ở 220×60 như `_resize` của bản Python, không bao giờ âm hay bằng 0.
- **AC-014** Đổi bố cục khi đang ở chế độ sửa không tính là kéo: Enter không ghi `preset` `custom` nếu khung không bị kéo.
- **AC-015** Đổi bố cục sau khi kéo ở chế độ sửa giữ chỗ vừa kéo (khung không nhảy về chỗ cũ) và Enter vẫn lưu chỗ đó.
- **AC-016** Kéo cao khung bố cục cuộn rồi đổi sang bố cục cuộn khác ở chế độ sửa: số hàng vừa kéo (`rows`) được giữ và lưu, như `_release` của bản Python.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | apps/desktop/src-tauri/tests/overlay.rs › listen_events_become_the_lines_layout | `cargo test -p mt-desktop --test overlay -- --exact listen_events_become_the_lines_layout` |
| AC-002 | apps/desktop/src-tauri/tests/overlay.rs › sentences_and_paragraph_layouts | `cargo test -p mt-desktop --test overlay -- --exact sentences_and_paragraph_layouts` |
| AC-003 | apps/desktop/src-tauri/tests/overlay.rs › speakers_genders_and_new_connections | `cargo test -p mt-desktop --test overlay -- --exact speakers_genders_and_new_connections` |
| AC-004 | apps/desktop/src-tauri/tests/overlay.rs › shown_only_with_text_and_hidden_after_a_silence | `cargo test -p mt-desktop --test overlay -- --exact shown_only_with_text_and_hidden_after_a_silence` |
| AC-005 | apps/desktop/src-tauri/tests/overlay.rs › placed_like_python_and_click_through_unless_editing | `cargo test -p mt-desktop --test overlay -- --exact placed_like_python_and_click_through_unless_editing` |
| AC-006 | apps/desktop/src-tauri/tests/overlay.rs › a_drag_saved_writes_only_the_overlay_keys | `cargo test -p mt-desktop --test overlay -- --exact a_drag_saved_writes_only_the_overlay_keys` |
| AC-007 | apps/desktop/src-tauri/tests/overlay.rs › a_layout_is_saved_and_a_wrong_one_refused | `cargo test -p mt-desktop --test overlay -- --exact a_layout_is_saved_and_a_wrong_one_refused` |
| AC-008 | apps/desktop/src-tauri/tests/overlay.rs › a_missing_file_gets_defaults_and_a_broken_one_is_kept | `cargo test -p mt-desktop --test overlay -- --exact a_missing_file_gets_defaults_and_a_broken_one_is_kept` |
| AC-009 | tests/app_test.py › test_overlay_settings_written_by_rust_load | `python -c "import sys; sys.path[:0] = ['tests', '.']; import app_test; app_test.test_overlay_settings_written_by_rust_load()"` |
| AC-010 | ui/tests/overlay.test.mjs | `node --test ui/tests/overlay.test.mjs` |
| AC-011 | apps/desktop/src-tauri/tests/shell.rs › shell_is_a_workspace_member_with_a_minimal_capability | `cargo test -p mt-desktop --test shell` |
| AC-013 | apps/desktop/src-tauri/tests/overlay.rs › a_box_dragged_too_small_keeps_the_python_floor | `cargo test -p mt-desktop --test overlay -- --exact a_box_dragged_too_small_keeps_the_python_floor` |
| AC-014 | apps/desktop/src-tauri/tests/overlay.rs › a_layout_changed_in_edit_mode_is_not_a_drag | `cargo test -p mt-desktop --test overlay -- --exact a_layout_changed_in_edit_mode_is_not_a_drag` |
| AC-015 | apps/desktop/src-tauri/tests/overlay.rs › a_layout_changed_after_a_drag_keeps_the_drag | `cargo test -p mt-desktop --test overlay -- --exact a_layout_changed_after_a_drag_keeps_the_drag` |
| AC-016 | apps/desktop/src-tauri/tests/overlay.rs › a_box_made_taller_keeps_its_rows_into_another_rolling_layout | `cargo test -p mt-desktop --test overlay -- --exact a_box_made_taller_keeps_its_rows_into_another_rolling_layout` |
| AC-012 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/captions-overlay-*-1280-dark.png` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md` (hai overlay, bố cục, chế độ sửa, khóa settings, replay không ghi settings).
- [x] Screenshots of every window a UI change touches — `.sdlc/state/2026-12-09-m-captions-overlay/ui/` (overlay ba bố cục và chế độ sửa, ở replay); cửa sổ chính không đổi giao diện.
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi Python, import hay asset của bản Python.
- [x] User guide notes any new meeting data sent to a third party — n/a: không gửi dữ liệu mới đi đâu.

## Must never break

- Không chạy phiên thật, không đọc `.env`, không đọc settings thật của người dùng trong test (E8): test dùng thư mục tạm và bề mặt cửa sổ giả; ảnh chỉ chụp ở replay.
- Ghi settings không bao giờ làm mất khóa hay trường lạ của người dùng; file không đọc được thì không ghi đè.
- Overlay không lấy focus khỏi app họp khi hiện; ngoài chế độ sửa luôn bấm xuyên qua.
- Tên và payload sự kiện C03 không đổi; golden không đổi; `crates/` chỉ thêm `settings::save_section` (`save` giữ nguyên đầu ra).
- Cửa sổ chính, route duyệt thiết kế và ảnh đã duyệt hiển thị như trước.
- File cấm: `app.py`, `main.py`, `mt/**`, `build.bat`, `installer.iss`, `MeetingTranslator.spec`, `requirements*.txt`, `.github/**`, `.sdlc/baseline.md`, `.sdlc/config.json`.

## Failure modes

- File settings hỏng, không phải object, không ghi được → AC-008 (không ghi đè, lỗi về lệnh, một dòng stderr).
- Giá trị lệnh từ webview sai (chiều lạ, bố cục lạ) → AC-007.
- Lệnh cửa sổ chạy trên luồng chính chờ khoá mà luồng sự kiện giữ → AC-005 (lệnh ngoài khoá, lệnh `async`).
- Cửa sổ không đọc được vị trí (đã đóng) → giữ vị trí cũ, không ghi.

## Out of scope

- Hiệu ứng máy đánh chữ (`typewriter`): chữ đã chốt hiện ngay như khi tắt typewriter. Ticket.
- Giữ Ctrl để kéo khi không ở chế độ sửa (`_caption_grab`), cuộn chuột đổi cỡ chữ, Ctrl+cuộn đổi độ đục, nhãn người nói ở hàng trên cùng khi cuộn ở bố cục `paragraph` (`_label_top`; `lines` có), khung `sentences` tự cao theo nội dung (`_grow_to_content`; hiện cuộn lên như `lines`): ticket.
- Cổng chặn vọng tiếng cho phụ đề Nói (`speak_gate`): như U2, ticket.
- Nút "Chỉnh vị trí", chọn bố cục, cỡ chữ, độ đục ở màn Cài đặt: U5. Phím Ctrl+Alt+C / Ctrl+Alt+E: U8.
- Theme sáng của overlay (ảnh duyệt chỉ có tối).

## UI evidence

- manual (AC-012): `node capture-u3.mjs` (script tạm ngoài repo như U2: chạy `target/debug/mt-desktop.exe --engine replay` sau `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, điều khiển WebView2 qua CDP bằng `playwright-core` sẵn có trong `ui/node_modules`; bấm Bắt đầu ở cửa sổ chính, chờ 44,8 s của log demo, chụp overlay Nghe trong suốt (`omitBackground`), đổi bố cục bằng `overlay_layout`, bật `overlay_edit`, rồi `overlay_cancel`), trên danh-station (Windows 11, màn 150%).
- Ảnh ở `.sdlc/state/2026-12-09-m-captions-overlay/ui/`: `*-window-1280-dark.png` là cửa sổ overlay thật (trong suốt quanh khung); `captions-overlay-{line,running,sentence,edit-position}-1280-dark.png` ghép cửa sổ đó (ảnh chụp theo pixel CSS, cùng thước với ảnh duyệt 1280 px: màn 1920×1080 ở 150% là 1280×720 pixel CSS; cạnh dưới khung đặt ở chỗ khung của ảnh duyệt) lên khung cuộc họp giả của ảnh duyệt cùng tên, khung phụ đề giả của ảnh duyệt được tô đè bằng hàng ảnh phía trên (nên nền sau khung hơi sọc: không phải của app).
- So E9 với ảnh duyệt cùng màn, trạng thái, theme tối: bố cục, màu và thành phần khớp: nền `caption-bg` bo `rounded-card` bóng `shadow-e3`; `lines` có nhãn người nói một dòng riêng phía trên, câu cũ `caption-old`, câu mới `caption-fg`; `paragraph` nhãn đầu đoạn; `sentences` câu dịch rồi câu gốc `caption-source` nhỏ; chế độ sửa có viền đứt `caption-edge`, nhãn "Kéo để di chuyển", hai núm góc dưới, dòng "Enter lưu vị trí · Esc huỷ · Kéo góc để đổi độ rộng". Lệch do dữ liệu và cài đặt (E9 cho phép): khung cao `rows` = 4 hàng và `show_source` bật (mặc định `listen_overlay` của bản Python) nên có câu gốc và nhiều dòng hơn; `sentences` giữ `history + 1` = 3 câu; độ đậm nền 0,82 (mặc định) thay 0,88; tên "Người 2" thay "Kenji"; khung rộng 900 px thật (600 px CSS, `w` mặc định) nên hẹp hơn khung giả của ảnh duyệt và chữ xuống dòng nhiều hơn; hàng trên cùng có thể là nửa sau của một câu dài đã trôi lên (`lines`: "support team.", `sentences`: "kiểm tra cuối."), như bản Python cuộn; không có phần chữ đang nhận màu `caption-partial` trong câu mới nhất (F-31: chỉ vẽ chữ đã chốt, bản Python cũng vậy). Không tràn, không cắt nửa chữ (vòng review 1: chụp lại sau khi sửa UI-1..UI-4; chế độ sửa hiện cùng chữ như khi khoá, hàng gợi ý thêm bên dưới).
- Ảnh chờ duyệt (chưa có ảnh duyệt; dựng từ thành phần và token sẵn có): `captions-overlay-speak-edit-position-window-1280-dark.png` (overlay Nói ở chế độ sửa, cùng giao diện, có câu Nói cuối của replay); hàng nhạt "…" và lời cùng ngôn ngữ chưa chốt (`caption-partial`), chữ mẫu khi rỗng ở chế độ sửa ("Phụ đề dịch hiện ở đây.") chưa chụp, kiểm bằng AC-001, AC-002, AC-004, AC-010.
- Chưa kiểm trên màn (cần người): focus khi vào chế độ sửa rồi Enter/Esc ngay, overlay không lấy focus của app họp khi hiện ngoài chế độ sửa, Alt+F4 không đóng overlay, kéo góc thật bằng chuột. CDP chỉ gọi lệnh, không gõ phím hay kéo chuột hệ thống.

## Review

Kích hoạt: Code (Public Surface có lệnh Tauri, capability, settings; diff hơn 5 file nguồn), UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`). Chạy cả hai, không hỏi. Báo cáo ở `.sdlc/.work/findings/2026-12-09-m-captions-overlay/`.

Vòng 1: built-in `code-review high --max-findings all` (11 phát hiện, mức do agent này đánh: FAIL vì bug C1, C2, C4), `sdlc:ui-reviewer` opus (FAIL: UI-1, UI-2 high; UI-3, UI-4 medium bug). Trước vòng 2 chạy thêm một lượt built-in để có cái nhìn mới (C12–C19). Vòng 2: `sdlc:code-reviewer` opus (PASS, R2-1..R2-4), `sdlc:ui-reviewer` opus (PASS, UI-10 low bug). Bug không high của vòng 2 sửa trước Ship, test trước.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| UI-1, C8 | high | Cuộn lên chỉ chạy khi React vẽ lại; đổi bố cục, kéo góc, font tải muộn để dòng cuối bị cắt nửa | Sửa: `ResizeObserver` trên khung và `document.fonts.ready` chạy lại; chụp lại |
| UI-2, C13 | high / medium | Chế độ sửa: hàng gợi ý chiếm một hàng chữ (overlay Nói thành khung trống); bản sửa đầu cho cửa sổ cao lên phía trên làm chữ dời 32 px | Sửa: cửa sổ cao thêm hàng gợi ý về phía dưới, chữ giữ chỗ, `x, y, w, h` không gồm hàng gợi ý; chụp lại |
| UI-3 | medium | Dải trống giữa nhãn và chữ | Sửa: phần dư thành lề trên của thứ đầu tiên trong khung (trên nhãn) |
| UI-4 | medium | `sentences`: câu dịch sang khối sau tách khỏi câu gốc | Sửa: nhóm từ câu gốc tới câu gốc kế. Test trong `ui/tests/overlay.test.mjs` (AC-010) |
| UI-5 | medium | `paragraph`: nhãn đứng đầu câu gốc tiếng Anh | Sửa: nhãn sang câu dịch, test (AC-010). Câu gốc trên câu dịch ở `lines`/`paragraph` giữ như Python, ghi ở Decisions |
| UI-6 | medium | Nền bỏ qua `prefers-reduced-transparency` | Sửa: nền đặc theo token |
| UI-7 | low | Ảnh ghép phóng ×1,5, không cùng thước ảnh duyệt | Sửa: ghép theo pixel CSS |
| UI-8, UI-9 | low | `speakerClass` lặp bảng màu; chữ "Kéo góc để đổi độ rộng" | Giữ: module thuần cho `node --test`; chữ là chữ đã duyệt |
| UI-10 | low, bug | Hộp hẹp: hàng gợi ý xuống dòng, cao hơn 32 px | Sửa: hàng gợi ý một dòng (`whitespace-nowrap`, `overflow-hidden`) |
| C1 | medium, bug | Khung kéo nhỏ quá thành âm, lưu vào settings | Sửa: sàn 220×60 như `_resize`. Test AC-013 |
| C2, R2-1 | medium, bug | Vào chế độ sửa không focus overlay, Enter/Esc vào app khác; overlay đang ẩn thì focus trước khi hiện | Sửa: focus khi nhận chuột nếu đang hiện, và sau `show` khi đang sửa. Chưa kiểm trên màn |
| C3, R2-3 | low | Hai lần ghi settings chen nhau, hay xong sai thứ tự | Sửa: ghi khi còn giữ `apply` |
| C4 | low, bug | Đổi bố cục ở chế độ sửa bị coi là kéo | Sửa. Test AC-014 |
| C14, R2-2 | medium / low, bug | Đổi bố cục sau khi kéo bỏ mất chỗ kéo, rồi bỏ mất số hàng vừa kéo | Sửa: giữ chỗ kéo, `rows` tính theo bố cục lúc kéo. Test AC-015, AC-016 |
| C15 | medium, bug | Alt+F4 đóng hẳn overlay | Sửa: chặn `CloseRequested` của hai overlay |
| C11 | low | Real trên máy không phải Windows đọc settings mặc định mà vẫn ghi file thật | Sửa: chỉ ghi khi đã đọc (Windows) |
| C19 | low | Ghi chú `EDIT_ROW` sai chỗ | Sửa cùng C13 |
| C5 | low | `session_set` đổi Live và overlay hai bước, bấm nhanh có thể lệch | Ticket |
| C6 | low | Lưu vị trí lỗi chỉ ghi log, không báo trên overlay | Ticket (cần chữ chưa có trong ảnh duyệt) |
| C7 | low | Không tạo được cửa sổ overlay thì app không mở | Ticket |
| C9 | low | Màn phụ khác DPI: số hàng tính theo màn chính | Ticket (Python cũng vậy) |
| C10, C12 | medium | Khung ở toạ độ âm (màn bên trái/trên) về preset bottom | Ticket: như `place` của Python |
| C16 | low | `lines → sentences → lines` dời khung custom trong bộ nhớ | Ticket: có sẵn ở `apply`/`fit_height` của Python |
| C17 | low | `paragraph` gửi view mỗi 50 ms, không có `PARAGRAPH_REDRAW_S` | Ticket |
| C18 | low | `paragraph` không có chữ mẫu khi rỗng ở chế độ sửa | Ticket |
| R2-4 | low | `show()` có thể lấy focus của app họp (chưa xác nhận) | Kiểm tay; ticket nếu đúng |

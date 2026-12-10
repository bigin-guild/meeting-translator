# U7 · Ghi chú, đọc một dòng ghi chú, tóm tắt bằng AI

## Why

**Request (verbatim):**

```
Cửa sổ Notes của app desktop: ghi chú lưu theo từng phím, đọc một dòng ghi chú vào cuộc họp, tóm tắt biên bản bằng AI có phương án dự phòng. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U7, E8, E9; F-42, F-45; `mt/noteswin.py` tại tag; C32; ảnh đã duyệt của Notes.
Phạm vi: file ghi chú cùng vị trí và định dạng bản Python; tóm tắt gọi qua C32, test bằng server giả; trạng thái đang tóm tắt và lỗi theo E9.
Bằng chứng: test lưu theo phím và đọc lại sau khi mở lại app; test tóm tắt với server giả cả đường dự phòng; ảnh so theo E9.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U7), `product/feature-inventory.md` F-42, F-45; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/notes-default-{960,1280}-{light,dark}.png`. Python tham chiếu tại tag `python-baseline-2026-12-03`: `mt/noteswin.py` (`SAVE_MS`, `save`, `hide`, `note_entry`, `_MARKER`, `HOVER_MS`, `set_status`), `app.py` (`_load_notes`, `_save_notes`, `summarize_selected`, `_summary_done`, `replay_line` với `note_entry`), `mt/summary.py`; test Python `test_notes_window`, đoạn `notes.txt` trong `tests/app_test.py`.

App desktop đã có cửa sổ chính, overlay, Cài đặt, thanh thu gọn, khay, bản ghi trực tiếp (U6) và các hàm AI của C32, nhưng nút "Ghi chú" của cửa sổ chính và mục "Ghi chú" của khay chưa làm gì. U7 thêm cửa sổ Ghi chú theo ảnh đã duyệt: ghi chú của người dùng lưu vào đúng file `notes.txt` của bản Python (đổi qua lại giữa hai bản không mất gì), một dòng ghi chú đọc được vào cuộc họp bằng giọng chiều Nói, và nút "Tóm tắt bằng AI" tóm tắt các câu đã dịch của phiên qua `mt_engine::summary` (C32, gọi Claude với server-side fallback sang model khác).

**The user's words:** chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical tự chọn hướng an toàn nhất và ghi vào Decisions.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **File ghi chú** như Python: `settings::notes_path()` (`notes.txt` cạnh `settings.json`), UTF-8 không BOM, xuống dòng `\r\n` trên Windows (như `Path.write_text` ở chế độ văn bản), đọc thì `\r\n`/`\r` thành `\n` (universal newlines); ghi cả file vào `notes.tmp` rồi đổi tên; chỉ ghi khi khác bản đã ghi | Định dạng riêng, JSON | Hai bản đọc chung một file (F-42) |
| File không đọc được (không phải UTF-8, bị khoá): đổi tên thành `notes.unreadable-YYYYmmdd-HHMMSS.txt` và bắt đầu trống; không đổi tên được thì ghi vào `notes-YYYYmmdd-HHMMSS.txt`; lời báo như `_load_notes` hiện ở cửa sổ | Ghi đè | Không bao giờ ghi đè ghi chú của người dùng (Python) |
| **Lưu theo phím ở Rust** (`apps/desktop/src-tauri/src/notes.rs`, `Notes`): mỗi phím cửa sổ gửi cả văn bản bằng `notes_edit`; Rust ghi 800 ms sau phím cuối (`SAVE_MS`), ngay khi cửa sổ bị đóng (đóng chỉ ẩn) và khi app thoát; ghi lỗi thì giữ là chưa lưu, lần gõ/ẩn/thoát sau thử lại; mỗi lần ghi gửi trạng thái (`mt-notes`) cho dòng "Đã lưu" | Hẹn giờ ở webview | Webview không biết trước khi cửa sổ ẩn hay app thoát; Python lưu khi ẩn và khi thoát |
| **Replay không chạm `notes.txt` của người dùng**: ở `--engine replay` file là `%TEMP%\MeetingTranslator-replay\notes.txt` | Dùng file thật; chỉ giữ trong bộ nhớ | Chụp ảnh và thử ở replay không được sửa dữ liệu thật; vẫn chạy đúng đường lưu |
| **Đọc một dòng ghi chú**: "dòng" là đoạn giữa hai Enter. Chuột trên ô ghi chú hiện **một** nút đọc ở đầu phải hàng dưới chuột (như Python, nhưng một nút theo ngôn ngữ đích chiều Nói như U6, không một nút mỗi ngôn ngữ nhanh); dừng 150 ms thì dịch trước; gõ phím, cuộn hay rời ô thì ẩn. Rust: `Lines::replay_note`/`prefetch_note` dùng chung đường đọc của U6 (`replay_off`, token, bộ nhớ dịch) với một `Entry` như `note_entry` (bỏ dấu đầu dòng `- `, `1. `…, ngôn ngữ chưa biết nên luôn qua AI, AI trả nguyên câu khi đã đúng ngôn ngữ); id của dòng ghi chú từ `NOTE_BASE` (2^52) trở lên, mỗi văn bản một id, nên bản ghi trực tiếp bỏ qua `replayed` của nó và ngược lại (`is_note`) | Nút cố định mỗi dòng | Ảnh duyệt là một ô văn bản; nút cố định sẽ chen vào chữ đang gõ (lý do của Python) |
| Trạng thái đọc (đang chuẩn bị, đang đọc, đã đọc, lỗi) hiện ở một dòng dưới ô ghi chú, chữ như U6; nút đọc tắt kèm lý do dùng `aria-disabled` | Tooltip; `disabled` | Python hiện ở dòng gợi ý cuối cửa sổ; recurring defect về `disabled` |
| **Tóm tắt biên bản**: app desktop không ghi biên bản ra đĩa (quyết định của U6), nên "biên bản" là các câu đã dịch mà `Lines` đang giữ (500 câu mới nhất của phiên, cả hai chiều), viết thành văn bản đúng dạng file `.md` của Python (`# Biên bản dịch họp: dd/mm/yyyy HH:MM`, rồi mỗi câu `**HH:MM:SS · Người nói**  ` / `EN: …  ` / `VI: …`) rồi gửi `summary::summarize` với nhà cung cấp và model trong Cài đặt (`summary_provider` không hợp lệ thì `anthropic`) | Tóm tắt file `.md` mới nhất trong thư mục biên bản | File mới nhất là của bản Python, có thể là cuộc họp khác; không ghi đĩa thì không vi phạm constitution III |
| Kiểm khoá trước như `summarize_selected`: không có biến khoá của nhà cung cấp thì "Chưa có khoá {tên}: nhập ở tab Cài đặt." và không gọi gì; replay có môi trường rỗng nên không bao giờ gọi AI (E8). Được tóm tắt khi phiên đang chạy (Python chỉ cấm vì file đang ghi dở) | Cấm khi đang dịch | Bản trong bộ nhớ không dở dang; tóm tắt giữa buổi có ích |
| **Phương án dự phòng** = server-side fallback của C32 (`anthropic_stream`, beta `server-side-fallback-2026-07-01`, `fallbacks: "default"`): bản tóm tắt dùng chữ của model dự phòng, usage ghi model đã trả lời. Thêm `mt_engine::summary::summarize_now` (chặn, runtime current-thread riêng, feature usage `summary` chỉ đặt khi poll) như `linetrans::translate_now` | Gọi `summarize` từ async runtime của Tauri | E11 cho thêm hàm công khai nhỏ; recurring defect "feature giữ qua `.await`" |
| **Hiện bản tóm tắt theo ảnh duyệt**: Markdown của AI tách theo `## `: "Tóm tắt" thành danh sách có nhãn AI; "Việc cần làm" (bảng Việc / Người phụ trách / Hạn) thành danh sách hộp đánh dấu, nhãn bên phải là người phụ trách (và hạn nếu có, bỏ "?"); mục khác (Quyết định, Câu hỏi còn mở, Điểm cần kiểm tra lại) cùng kiểu tiêu đề và danh sách; không có tiêu đề nào thì cả bài là "Tóm tắt". Đánh dấu việc chỉ trong cửa sổ (không lưu) | Hiện Markdown thô; bỏ các mục khác | Giữ thành phần của ảnh duyệt; không làm mất nội dung AI viết |
| Tiêu đề thẻ: "Biên bản dịch họp" (`TITLE` của biên bản; app không biết tên cuộc họp), dòng phụ "Hôm nay · 10:40–11:05 · 4 người nói" tính từ các câu đã tóm tắt (ngày khác: dd/mm/yyyy; người nói đếm theo chiều và số người nói, "Tôi" là một); chưa tóm tắt thì dòng phụ "Chưa tóm tắt" và mục Tóm tắt có lời mời bấm nút. Không ghi bản tóm tắt ra đĩa (Python ghi `.tomtat.md` cạnh file biên bản, desktop không có file đó); nút sao chép chép cả thẻ (tóm tắt, việc, ghi chú) dạng văn bản | Ghi `.tomtat.md` | Constitution III |
| Đang tóm tắt: nút "Đang tóm tắt…" `aria-disabled`, mục Tóm tắt "Đang gửi biên bản cho AI…"; lỗi: "Tóm tắt lỗi: …" (chữ `destructive`) ở mục Tóm tắt, bản tóm tắt trước (nếu có) vẫn hiện | "Đang gửi biên bản cho {tên nhà cung cấp}…" của Python | Cửa sổ Ghi chú không có quyền đọc Cài đặt (capability tối thiểu); lời lỗi giữ của Python; trạng thái chưa có ảnh duyệt: ảnh chờ duyệt (E9) |
| **Cửa sổ** `notes` (`create: false`, tạo lần đầu mở, đóng là ghi rồi ẩn), 960×640 như ảnh duyệt, tối thiểu 560×400, luôn trên cùng (Python topmost), nút ghim bằng `notes_pin`. Mở từ nút "Ghi chú" của cửa sổ chính và mục "Ghi chú" của khay (bật lên). Capability `notes.json` tối thiểu | Độ mờ, Ctrl+lăn đổi cỡ chữ, lưu vị trí của Python; phím tắt `notes_hotkey` | Ảnh duyệt là cửa sổ thường có nút ghim; app chưa đăng ký phím tắt nào (E8): ticket |
| Thêm `mt_core::text::note_text` (bỏ dấu đầu dòng như `_MARKER`, khoảng trắng theo `str.isspace`, `\d` Unicode như `re` của Python) | Thêm `regex` vào mt-desktop | E5; mt-core đã có `regex` |
| Dependency: không crate, gói hay plugin mới | | E5 |
| `docs/user-guide.md` không đổi (tả bản Python, đã ghi biên bản gửi nhà cung cấp AI khi bấm tóm tắt và dòng gửi AI khi đọc lại); app desktop ghi ở `ui/README.md` | | Như U6 |

## Acceptance criteria

- **AC-001** F-42: chữ gõ vào ghi chú được ghi vào file 800 ms sau phím cuối (chưa ghi trước đó), cả file qua `.tmp` rồi đổi tên, UTF-8 với xuống dòng của Python (`\r\n` trên Windows); một `Notes` mới mở cùng file (mở lại app) đọc lại đúng chữ đó; chữ không đổi thì không ghi lại.
- **AC-002** F-42: `flush` (đóng cửa sổ, thoát app) ghi ngay chữ chưa ghi; ghi lỗi thì trả lời của Python ("Không lưu được ghi chú (…): app sẽ thử lại…"), chữ vẫn là chưa lưu và lần sau thử lại; mỗi lần ghi báo trạng thái đã lưu / lỗi.
- **AC-003** F-42: file không phải UTF-8 được đổi tên `notes.unreadable-<giờ>.txt` (giữ nguyên byte), ghi chú bắt đầu trống kèm lời "Không đọc được ghi chú"; file khoá không đọc, không đổi tên được thì chữ mới ghi vào `notes-<giờ>.txt`, file cũ giữ nguyên.
- **AC-004** E8: ở replay file ghi chú nằm trong thư mục tạm, không phải `notes.txt` cạnh `settings.json`.
- **AC-005** F-42: đọc một dòng ghi chú: bỏ dấu đầu dòng, AI dịch sang ngôn ngữ đích chiều Nói rồi đọc qua chiều Nói với token có id ghi chú (≥ `NOTE_BASE`, cùng văn bản cùng id); dừng chuột trước thì bấm không gọi AI lần hai; chiều Nói không đọc được thì trả lời lý do của Python; AI lỗi thì không đọc gì.
- **AC-006** F-45, C32: tóm tắt gửi các câu `Lines` đang giữ dưới dạng biên bản Python cho nhà cung cấp và model của Cài đặt, trả Markdown cùng giờ đầu, giờ cuối, số người nói; usage ghi feature `summary`; đường dự phòng: server trả khối `fallback` rồi chữ của model khác thì bản tóm tắt là chữ đó và usage ghi model dự phòng.
- **AC-007** F-45: chưa có khoá thì "Chưa có khoá {tên}: nhập ở tab Cài đặt." không gọi mạng; chưa có câu nào thì "Biên bản trống: chưa có câu nào được dịch."; server lỗi thì lời của C32; replay không bao giờ gọi AI.
- **AC-008** Mở cửa sổ: nút "Ghi chú" của cửa sổ chính và mục "Ghi chú" của khay (bật) mở/đưa lên cửa sổ `notes`; cấu hình cửa sổ, capability `notes.json` tối thiểu, lệnh khai trong `build.rs`.
- **AC-009** (webview) Markdown tóm tắt thành mục: "Tóm tắt" là danh sách, "Việc cần làm" từ bảng thành việc kèm người phụ trách/hạn (bỏ "?"), mục khác giữ tiêu đề và dòng, không có tiêu đề thì là "Tóm tắt"; dòng phụ "Hôm nay · HH:MM–HH:MM · N người nói".
- **AC-010** (webview) Đọc một dòng ghi chú kết thúc đúng một lần ở "đã đọc" hay "lỗi": `busy` → `speaking` → `replayed`, `replayed` tới trước câu trả lời của lệnh, câu trả lời của lần bấm cũ hơn, `replayed` của dòng bản ghi trực tiếp bị bỏ qua; bấm lại dòng đang đọc không làm gì.
- **AC-011** (webview) Dòng dưới chuột: vị trí chuột trong ô ra dòng (đoạn giữa hai Enter) và hàng của nó, dòng trống không có nút; chữ trạng thái lưu: "Đã lưu", "Đang lưu…", "Chưa lưu được".
- **AC-012** E9 (manual): ảnh cửa sổ Ghi chú ở replay, 960 và 1280, sáng và tối, so với ảnh duyệt; ảnh đang tóm tắt và lỗi là ảnh chờ duyệt.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | `apps/desktop/src-tauri/tests/notes.rs` › `typed_notes_are_saved_after_the_last_key_and_read_back`, `the_file_is_pythons_format` | `cargo test -p mt-desktop --test notes` |
| AC-002 | `apps/desktop/src-tauri/tests/notes.rs` › `flush_writes_what_is_pending`, `a_failed_write_is_tried_again` | `cargo test -p mt-desktop --test notes` |
| AC-003 | `apps/desktop/src-tauri/tests/notes.rs` › `an_unreadable_file_is_kept_aside`, `a_locked_file_is_never_written_over` | `cargo test -p mt-desktop --test notes` |
| AC-004 | `apps/desktop/src-tauri/tests/notes.rs` › `the_replay_keeps_its_notes_in_the_temp_folder` | `cargo test -p mt-desktop --test notes` |
| AC-005 | `apps/desktop/src-tauri/tests/lines.rs` › `a_note_line_is_translated_then_read`, `hovering_a_note_line_first_translates_once`, `a_note_line_is_refused_with_pythons_reasons` | `cargo test -p mt-desktop --test lines note_line` |
| AC-006 | `apps/desktop/src-tauri/tests/notes.rs` › `the_minutes_are_written_as_pythons_file`, `the_sessions_lines_are_summarized`, `the_summary_takes_the_fallback_models_text` | `cargo test -p mt-desktop --test notes` |
| AC-007 | `apps/desktop/src-tauri/tests/notes.rs` › `summary_errors_are_worded_as_python` | `cargo test -p mt-desktop --test notes` |
| AC-008 | `apps/desktop/src-tauri/tests/notes.rs` › `the_window_its_capability_and_commands` | `cargo test -p mt-desktop --test notes` |
| AC-009 | `ui/tests/notes.test.mjs` › summary sections, meta | `node --test ui/tests/notes.test.mjs` |
| AC-010 | `ui/tests/notes.test.mjs` › reading a note line | `node --test ui/tests/notes.test.mjs` |
| AC-011 | `ui/tests/notes.test.mjs` › the line under the mouse, the save label | `node --test ui/tests/notes.test.mjs` |
| AC-012 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/notes-default-{960,1280}-{light,dark}.png` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md` (đoạn cửa sổ Ghi chú, mục khay, `notes.test.mjs`)
- [x] Screenshots of every window a UI change touches — 26 ảnh ở `.sdlc/state/2026-12-10-m-notes-summary/ui/` (`## UI evidence`)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi Python, dependency hay asset nào của bản Python
- [x] User guide notes any new meeting data sent to a third party — không có loại dữ liệu mới; biên bản gửi cho AI để tóm tắt đã có ở `docs/user-guide.md` mục "Minutes and summary"

## Must never break

- Ghi chú của người dùng không bao giờ bị ghi đè khi không đọc được, không bao giờ còn nửa file (ghi `.tmp` rồi đổi tên), và chữ đã gõ không mất khi đóng cửa sổ hay thoát app.
- `notes.txt` bản Python ghi thì desktop đọc đúng, desktop ghi thì Python đọc đúng.
- Chế độ replay không gọi API thật, không đọc `.env`, không mở thiết bị, không ghi `notes.txt` thật (E8).
- Nội dung họp chỉ tới AI khi người dùng bấm "Tóm tắt bằng AI", bấm hay dừng chuột trên nút đọc dòng; bản tóm tắt không xuống đĩa.
- Bản ghi trực tiếp, cửa sổ chính, overlay, thanh thu gọn và khay giữ nguyên hành vi, trừ nút/mục "Ghi chú" nay mở cửa sổ.

## Failure modes

- Đĩa đầy, file bị khoá khi ghi: báo lỗi, thử lại (AC-002); khi đọc: không ghi đè (AC-003).
- App bị tắt giữa lúc ghi: file cũ còn nguyên vì ghi `.tmp` rồi đổi tên (AC-001).
- Gõ rồi đóng ngay hay thoát app trước 800 ms: `flush` (AC-002).
- `replayed` của bản ghi trực tiếp và của ghi chú đi chung sự kiện (AC-005, AC-010).

## Out of scope

- Độ mờ, Ctrl + lăn đổi cỡ chữ, lưu vị trí và cỡ cửa sổ, phím tắt toàn cục Ghi chú, mục Ghi chú trên thanh thu gọn (không có trong ảnh duyệt): ticket.
- Ghi biên bản `.md` và `.tomtat.md` ra đĩa (F-43), danh sách biên bản cũ để tóm tắt: ticket.
- Lưu trạng thái đánh dấu "Việc cần làm".

## UI evidence

- Cách chụp: script tạm ngoài repo `capture-u7.mjs` (như U2–U8): `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, chạy `target/debug/mt-desktop.exe --engine replay` (file ghi chú replay trong `%TEMP%\MeetingTranslator-replay`, xoá trước khi chạy), điều khiển WebView2 qua CDP bằng `playwright-core` có sẵn trong `ui/node_modules`; mở cửa sổ bằng `notes_open` từ cửa sổ chính; theme bằng `emulateMedia`, cỡ bằng `setViewportSize`. Danh-station, Windows 11.
- 26 ảnh ở `.sdlc/state/2026-12-10-m-notes-summary/ui/` (chụp lại sau vòng sửa review 1).
- **So E9** với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/notes-default-{960,1280}-{light,dark}.png`: ảnh duyệt có bản tóm tắt AI, mà replay không bao giờ gọi AI (E8), nên trạng thái này chụp bằng chính cửa sổ đó trong cùng webview của app với dữ liệu của route thiết kế (`?screen=notes`, cùng `NotesWindow`): `notes-default-{960,1280}-{light,dark}.png`. Tiêu đề, "Đã lưu", nút "Tóm tắt bằng AI", nút chép và ghim, thẻ bo tròn, tiêu đề và dòng phụ, "Tóm tắt" kèm nhãn AI, danh sách, "Việc cần làm" với hộp đánh dấu và nhãn người phụ trách, ô "Ghi chú": khớp bố cục, màu và thành phần ở cả hai cỡ, hai theme (đã so cả bốn cặp). Sửa sau lần chụp đầu: việc thứ ba chưa đánh dấu (dữ liệu giả `done` chưa truyền vào; nay `initialDone`). Ở app thật tiêu đề là "Biên bản dịch họp" (app không biết tên cuộc họp): lệch do dữ liệu.
- **Ảnh chờ duyệt** (chưa có ảnh duyệt; dựng bằng thành phần và token có sẵn): `notes-fresh-*` (chưa tóm tắt: "Chưa tóm tắt", lời mời bấm nút, ô trống có chữ gợi ý; replay), `notes-typed-*` (đã gõ, "Đã lưu"; replay, file ghi `\r\n` đúng chữ), `notes-saving-960-light.png` ("Đang lưu…"), `notes-summary-error-*` ("Tóm tắt lỗi: Chưa có khoá Anthropic (Claude): nhập ở tab Cài đặt."; replay), `notes-summarizing-*` (nút "Đang tóm tắt…", "Đang gửi biên bản cho AI…"; route thiết kế vì ở replay lỗi tới ngay), `notes-read-button-off-960-light.png` và `notes-read-button-960-light.png` (nút đọc ở cuối hàng dưới chuột, tắt khi chiều Nói chưa chạy), `notes-read-error-960-light.png` ("Không đọc được: Chưa có khoá AI nào…", replay không có AI), `notes-read-button-keyboard-960-light.png` (bàn phím: mũi tên đưa nút đọc tới dòng có con trỏ, Tab vào nút, viền focus), `notes-copied-960-light.png` ("Đã chép" sau nút chép).
- Kiểm bằng mắt: không tràn, không cắt chữ; nút trong hàng tiêu đề cùng chiều cao; nút đọc nằm trong ô, đúng hàng dưới chuột. Đã tắt kiểm chính tả của ô ghi chú (gạch đỏ dưới tiếng Việt ở lần chụp đầu).
- Chưa kiểm trên màn (cần người): gõ thật rồi đóng bằng ✕ và mở lại từ khay, thoát app ngay sau khi gõ, ghim/bỏ ghim thật, chép vào clipboard, bản tóm tắt thật từ một nhà cung cấp AI, đọc một dòng thật vào cuộc họp, file `notes.txt` do bản Python mở lại.

## Review

- **Kích hoạt:** Code (Public Surface khác `none`, hơn 5 file nguồn) và UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`). Tự chạy, không hỏi: risk low.
- **Vòng 1:** code bằng skill `code-review high --max-findings all` (tôi tự xếp mức); UI bằng `sdlc:ui-reviewer` (opus). Cả hai FAIL.
  - CR-1 (high): phím đến sai thứ tự làm chữ cũ được ghi ra đĩa. Sửa: cửa sổ đánh số phím, `Notes::edit` bỏ qua phím cũ hơn (test `keys_arriving_out_of_order_keep_the_newest_text`).
  - CR-2 (medium): gõ rồi hoàn tác về chữ đã lưu thì nhãn kẹt "Đang lưu…". Sửa: mỗi lần flush đều báo (test `typing_back_to_the_saved_text_still_says_saved`).
  - CR-3/UI-2 (medium): dấu tick còn sót sang bản tóm tắt mới. Sửa: `ticksFor`, tick gắn với đúng bản tóm tắt.
  - CR-5 (medium): hiện "Chưa lưu được" sau khi file hỏng đã được để riêng. Sửa: nhãn này chỉ hiện khi chưa lưu.
  - CR-6 (low): provider lạ thì dùng Claude với model mặc định của Claude (test `an_unknown_provider_is_claude_with_its_own_model`).
  - CR-7 (low): báo kết quả lưu ngay trong lúc giữ lock.
  - CR-9 (low): chép ra không còn phần rỗng.
  - UI-1 (high): bàn phím không tới được nút đọc. Sửa: phím di chuyển đưa nút tới dòng có con trỏ, Tab vào nút, focus thì prefetch.
  - UI-3 (medium): nút đọc giữ `secondary`, bỏ `hover:bg-transparent`, đã cập nhật UI mapping.
  - UI-4 (medium): nút chép báo "Đã chép" hoặc "Không chép được: …".
- **Vòng 2:** `sdlc:code-reviewer` và `sdlc:ui-reviewer` (opus).
  - UI PASS. Code FAIL vì CR2-1 (high, sinh từ bản sửa CR-1): cửa sổ tải lại thì đếm phím lại từ 1, mọi phím bị bỏ qua.
  - Danh trả lời Review cap: thêm một vòng.
  - Sửa CR2-1: `NotesView.key`, cửa sổ đếm tiếp từ số đó (test `a_reloaded_window_counts_on_from_the_last_key`).
  - Sửa luôn các low: CR2-2/R2-5 (nhãn đỏ chỉ khi "Chưa lưu được", `saveFailed`), CR2-3/R2-2 (nút đang có focus biến mất thì focus về ô ghi chú), R2-1 (gợi ý bàn phím cho trình đọc màn hình).
- **Vòng 3:** code PASS, UI PASS. Không còn lỗi high.
- **Ticket** (không phải lỗi của thay đổi này, hoặc là gia cố):
  - CR-4: `parseSummary` chịu thêm cách đặt tiêu đề khác của AI.
  - CR-8: map `notes` của lines.rs không bao giờ được dọn.
  - CR2-2 phần còn lại: "Đã lưu" khi không có thư mục để lưu.
  - UI-5: style tắt của nút Tóm tắt.
  - UI-6: hằng `BUTTON_PX`.
  - UI-7: lớp CSS của khối mirror chép lại của Textarea.
  - UI-8: chưa thử NVDA.
  - UI-9: nút đọc không nói lý do khi đang đọc.
  - UI-10: tiêu đề "Tóm tắt" rỗng.
  - R2-3: dòng bị xuống dòng thì nút nằm ở đầu dòng.
  - R2-4: lỗi chép là DOMException tiếng Anh.
  - R2-6: PageUp/PageDown làm ẩn nút.
  - R3-1: nhãn nút không nói dòng nào.
  - R3-2: câu gợi ý vẫn đọc khi đang tắt.
- **Drift:** các export của webview và các test-change đều đã ghi trong Deviations.
- **AC-012 (thủ công):** ảnh E9 khớp ở cả 4 cặp (xem `## UI evidence`). Phần cần người trên màn thật vẫn chưa làm.
- **Báo cáo:** `.sdlc/.work/findings/2026-12-10-m-notes-summary/` (code-reviewer-r1..r3, ui-reviewer-r1..r3).

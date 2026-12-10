# U6 · Bản ghi trực tiếp, đọc lại câu, dịch một dòng

## Why

**Request (verbatim):**

```
Cửa sổ transcript trực tiếp của app desktop: hai chiều, dòng đang nói hiện mờ, giữ 500 câu mới nhất; đọc lại một câu vào cuộc họp bằng ngôn ngữ khác; dịch dòng trước khi rê chuột. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U6, E9; F-40, F-41; C37 (replay) và C32 (dịch một dòng); ảnh đã duyệt (trống, dòng đang nói, đang đọc lại).
Phạm vi: danh sách dài 500 câu vẫn mượt (ảo hoá nếu cần, nêu số đo); token đọc lại luôn được trả lời kể cả sau `stopped` (D1 của đợt A2), giao diện chịu được `replayed` tới sau `stopped`.
Bằng chứng: test frontend với chuỗi sự kiện replay; ảnh ba trạng thái so theo E9; số đo thời gian vẽ khi có 500 câu.
```

Spec: `meeting-translator-spec` `handoff/dot-c-ui.md` (E1–E11, change U6), `handoff/dot-a2.md` (D1), `product/feature-inventory.md` F-40, F-41, F-46; ảnh duyệt `.sdlc/state/2026-12-03-l-ui-v2-design/ui/live-transcript-{empty,live,replaying}-{960,1280}-{light,dark}.png`. Python tham chiếu tại tag `python-baseline-2026-12-03`: `mt/transcriptwin.py` (`MAX_ENTRIES`, `add`, `_draw_live`, `HOVER_MS`, `set_status`), `app.py` (`replay_ready`, `_line_translation`, `prefetch_line`, `replay_line`, `_replay_send`, `_replay_done`, `_mishear_fix`, plan `repair=`), `mt/transcript.py`.

App desktop đã có cửa sổ chính (U2), overlay (U3), Cài đặt (U5), thanh thu gọn và khay (U8) và các hàm AI của C32, nhưng chưa có cửa sổ "Bản ghi trực tiếp": nút ở cửa sổ chính, thanh thu gọn và menu khay đều chưa làm gì. U6 thêm cửa sổ đó theo ảnh đã duyệt: mọi câu của hai chiều (bản dịch và câu gốc), dòng đang nói hiện mờ ở cuối, giữ 500 câu mới nhất; nút đọc một câu vào cuộc họp bằng giọng của chiều Nói (dịch bằng AI khi câu chưa ở ngôn ngữ đó, dịch sẵn khi chuột dừng trên nút); nút "Dịch lại bằng AI". U6 cũng nối `mishear::repair` của C32 vào `Plan.repair` (theo công tắc `mishear_ai` đã có), như record C32 đã giao.

**The user's words:** chạy không người theo `handoff/dot-c-ui.md`; chỗ không critical tự chọn hướng an toàn nhất và ghi vào Decisions. Ghi chú của coordinator: nối `mishear::repair` vào `Plan.repair` trong `live.rs`; nút "Bản ghi trực tiếp" của thanh thu gọn bật lên.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Bản ghi ở Rust**: module mới `apps/desktop/src-tauri/src/lines.rs` (`Lines`) giữ một `mt_core::transcript::Transcript` (C08) cho mỗi lần Bắt đầu, cho nó ăn các sự kiện Python cho vào `transcript.feed` (`src`, `dst`, `same`, `src_partial`, `dst_partial`, `endpoint`, `fin`, `pause`, `mishear`, `speaker`, `span`) và `set_langs` theo `config`/`target`; `tick` mỗi 50 ms; đóng (`close`) khi Tạm dừng và Dừng. Giữ 500 dòng mới nhất (`MAX_ENTRIES`) và dòng đang nói của từng chiều; gửi cho cửa sổ bằng sự kiện `mt-lines` (mỗi thay đổi một bản cập nhật có `seq`), cửa sổ mở thì đọc cả danh sách bằng `transcript_view` | Gấp sự kiện ở TypeScript | Một cách gấp câu (C08, đã có golden); cửa sổ mở muộn vẫn có đủ 500 câu |
| Lần chạy mới báo cho `Lines` qua móc `Live::on_run` (gọi khi runner đã mở, đưa `EchoGuard` của phiên để câu của mình bị bỏ khi là tiếng vọng như `partial(is_echo, whole=True)` của Python) và khi Tạm dừng/Dừng. Móc chỉ khoá trạng thái của `Lines`, không bao giờ gọi lại `Live` | `Lines` khoá runner khi nhận sự kiện | Recurring defect "join dưới khoá mà callback cũng lấy": sự kiện tới khi `halt` đang giữ runner |
| **Không ghi biên bản ra đĩa** (`Transcript` không có thư mục) | Ghi `.md` theo `save_transcript` | Ngoài yêu cầu của U6 (F-43 chưa giao cho change nào của đợt C): ticket. Constitution III giữ nguyên: không có nội dung họp nào xuống đĩa |
| Dòng ghi chú của app ("Bắt đầu dịch HH:MM") không hiện | Hiện ở giữa danh sách | Ảnh duyệt không có; thêm sẽ lệch E9 |
| **Đọc lại**: ảnh duyệt có **một** nút đọc mỗi dòng (Python có một nút cho mỗi ngôn ngữ nhanh). Nút đọc dòng bằng **ngôn ngữ đích của chiều Nói** (`speak.dst`, đổi được ở cửa sổ chính bằng ngôn ngữ nhanh 1–3); tiêu đề nút nêu ngôn ngữ | Nhiều nút ngôn ngữ; menu chọn ngôn ngữ | Giữ đúng ảnh duyệt (E9); "bằng ngôn ngữ khác" là ngôn ngữ chiều Nói đang nói vào cuộc họp |
| Luồng đọc như `replay_line`: `replay_ready` (thông điệp của Python: chiều Nói chưa chạy / giọng thật / chưa chọn nơi phát) → token `(n, id, lang)` → câu sẵn có ở ngôn ngữ đó (`linetrans::ready_text`) đọc ngay; không thì dịch bằng AI (`linetrans::translate_line`, `REPLAY_ORDER`, glossary, `reference`), chờ tối đa `TIMEOUT·2+2` s → kiểm `replay_ready` lần nữa → `Session::replay`. Lệnh `transcript_replay` trả lời khi câu đã gửi đi (đang đọc) hay lỗi; `replayed` (đã đọc / lỗi) tới qua `mt-event` | Trả lời ngay rồi gửi kết quả bằng sự kiện riêng | Một đường lỗi (lời lỗi của lệnh); `replayed` vẫn là hợp đồng của C37 |
| **Trạng thái đọc ở webview** (`ui/src/engine/lines.ts`, thuần): mỗi dòng một trạng thái `busy` → `speaking` → `done`/`error`, khoá theo số `n` của token; `replayed` tới trước câu trả lời của lệnh, tới sau `stopped`, tới hai lần, hay cho dòng đã rơi khỏi 500 đều được xử lý; đang `busy`/`speaking` thì bấm lại không làm gì (`_click` của Python) | Trạng thái ở Rust | Spec U6 đòi test frontend với chuỗi sự kiện replay; D1: giao diện chịu `replayed` sau `stopped` |
| `LiveStatus` thêm `replay_off` (lý do chưa đọc được, `null` khi được) và `replay_lang` (`speak.dst`); tính dưới khoá `inner` từ trạng thái chiều Nói (`watch`), không khoá runner. `Live::replay` kiểm lại kèm `runner.running(Speak)` | Cửa sổ tự đoán | Nút đọc tắt kèm lý do như `set_enabled` của Python |
| **Dịch trước khi rê chuột**: chuột dừng 150 ms (`HOVER_MS`) trên nút đọc → `transcript_prefetch` dịch trước (chỉ khi đọc được và câu chưa ở ngôn ngữ đó); kết quả giữ trong bộ nhớ đệm theo `(id, ngôn ngữ)`, tối đa 2000, lỗi thì lần sau dịch lại (`_line_cache`) | Dịch khi rê trên cả dòng | Python đo 2026-11-28: rê cả dòng gọi AI 153 lần cho 1 lần bấm |
| **"Dịch lại bằng AI"** (nút có trong ảnh duyệt, Python không có): dịch lại câu gốc sang ngôn ngữ bản dịch của chính dòng bằng cùng `translate_line`, cùng bộ nhớ đệm; bản AI hiện thay bản dịch của dòng, kèm trạng thái đang dịch / lỗi | Bỏ nút; nút không làm gì | E9 giữ thành phần; chỉ chạy khi người dùng bấm, như dịch một dòng của Python (constitution III: không thêm nơi gửi tự động) |
| **Nút Dừng đọc** (ảnh "đang đọc lại"): lõi không có lệnh cắt câu đang đọc (Python cũng không), và E11 cấm đổi hành vi lõi. Nút giữ đúng hình nhưng `aria-disabled`, tiêu đề "Không dừng được câu đang đọc" | Nút tắt mờ đi (lệch ảnh); bỏ nút | Giữ ảnh duyệt, không hứa điều không làm được; nêu trong báo cáo cho coordinator |
| AI của app: `Ai { env, clock, proxies }` đặt một lần vào `Live` và `Lines` (`set_ai`). Chế độ real: biến môi trường của tiến trình (như khoá Soniox), proxy Windows (U0), đồng hồ thật; **replay: môi trường rỗng**, nên không bao giờ gọi AI thật (E8): dịch báo "Chưa có khoá AI nào…" | Đọc `.env` | E8; F-52 thuộc U4 |
| Đồng hồ thật cho usage: thêm `mt_platform::local_time(epoch)` (Windows: lệch múi giờ từ `GetLocalTime`/`GetSystemTime`; nơi khác: UTC) | Thêm crate thời gian | E5/Q5; E11 cho thêm hàm công khai nhỏ |
| Lời gọi chặn cho dịch một dòng: thêm `mt_engine::linetrans::translate_now` (runtime tokio current-thread riêng, như `mishear::repair`) | Thêm `tokio` vào mt-desktop | Đặt `usage::feature` trên đúng luồng poll (recurring defect "feature giữ qua `.await`"); E11 |
| **Sửa câu nghe nhầm** (C32): `Plan.repair = Repair::new(mishear::repair(ai…), dst, đồng hồ phiên)` khi `mishear_ai` bật, `None` khi tắt; đổi công tắc thì chiều đang chạy khởi động lại (U5 đã có `Then::Restart`) | | Record C32 giao cho U6 |
| **Cửa sổ** `transcript` (`create: false`, tạo lần đầu mở, đóng là ẩn để giữ trạng thái), 960×640 như ảnh duyệt, tối thiểu 560×400, luôn trên cùng (Python topmost); nút ghim bật/tắt `alwaysOnTop` bằng lệnh `transcript_pin`. Mở từ nút "Bản ghi trực tiếp" của cửa sổ chính, của thanh thu gọn và mục "Transcript trực tiếp" của menu khay (bật lên). Capability mới `transcript.json` tối thiểu | Trong suốt, bấm xuyên, Ctrl+lăn đổi độ mờ, lưu vị trí của Python | Ảnh duyệt là cửa sổ thường có nút ghim; phần còn lại: ticket |
| Tìm trong bản ghi: lọc dòng theo chữ (không phân biệt hoa thường, cả bản dịch, câu gốc, người nói). Sao chép: chép các dòng đang hiện (`HH:MM:SS Người nói: bản dịch` rồi câu gốc) bằng `navigator.clipboard` | Plugin clipboard | E5 |
| Trạng thái trống: nút "Bắt đầu nghe" chỉ hiện khi chưa dịch (gọi `session_start`), phím tắt hiện là `run_hotkey` đã lưu (`MainConfig.run_hotkey`); đang dịch mà chưa có câu thì chỉ có lời "Chưa có lời thoại" | Luôn hiện nút | Bấm Bắt đầu khi đang chạy vô nghĩa; trạng thái này chưa có ảnh duyệt: ảnh chờ duyệt |
| **Danh sách dài**: mỗi dòng `React.memo`, `content-visibility: auto` (trình duyệt bỏ qua dàn trang và vẽ dòng ngoài khung nhìn), không thư viện ảo hoá; số đo ở `## Review` | Thư viện ảo hoá | E5 cấm gói mới; đo trước rồi mới quyết |
| Cuộn: đang ở cuối thì giữ ở cuối khi có câu mới, khi cửa sổ đổi cỡ (`ResizeObserver`) và khi font tải xong; đang đọc lên trên thì không kéo xuống | | `_render` của Python (`at_end`); recurring defect "layout chỉ đo khi React vẽ" |
| Test cũ đổi theo hành vi mới: `tests/tray.rs` (mục "Transcript trực tiếp" bật), `tests/shell.rs` (thêm capability `transcript.json`) | | Hành vi U8/U1 đổi có chủ ý |
| Dependency: không crate, gói hay plugin mới. Thêm lệnh vào `build.rs` | | E5 |
| Ngôn ngữ của dòng lấy từ thiết lập của chiều khi chiều đó bắt đầu (`Run::Langs`, như `_start_dir` của Python: Nói luôn là `dst`, chiều không dịch là `orig`); `config` của log replay và `target` vẫn đổi được | Chỉ theo `config` | Engine thật không phát `config` (review vòng 1, CR-1) |
| Tên người nói theo giọng đo được (`pitch` của chiều Nghe → `set_gender`), như phụ đề | | Python làm vậy (CR-2) |
| "Dịch lại bằng AI" hỏi AI mỗi lần bấm, không dùng bộ nhớ của nút đọc lại | Dùng lại bản đã dịch | Người bấm lại vì muốn bản khác (CR-3) |
| Nút đọc tắt vẫn nhận focus và tooltip (`aria-disabled`, lý do qua `aria-describedby`); nút gọi lại hàm cố định để `React.memo` của dòng có tác dụng | `disabled` | `disabled` nuốt tooltip và focus, nên lý do không tới ai (UI-1); hàm mới mỗi lần vẽ làm vẽ lại cả 500 dòng (UI-2) |
| Dưới dòng hiện một trạng thái: đang đọc trước, rồi dịch lại (đang dịch, lỗi), rồi kết quả lần đọc trước | Đọc lại luôn che dịch lại | Review vòng 2 CR2-2 |
| Cửa sổ chưa có trạng thái phiên: không có nút Bắt đầu, nút đọc tắt "Đang đọc trạng thái phiên…"; đọc trạng thái lỗi thì báo lỗi và cho Bắt đầu (`sessionView`) | Chờ mãi | `mt-live` chỉ tới khi phiên đổi (UI2-1) |
| Đóng cửa sổ bản ghi chỉ ẩn nó (`CloseRequested` → `hide`); câu vẫn tới khi ẩn | Đóng hẳn | Như Python ("new sentences keep arriving while hidden"); trạng thái đọc lại nằm ở webview nên không mất |
| `docs/user-guide.md` không đổi: nó tả app Python, và mục "Live transcript" ở đó đã nói câu được gửi cho AI khi bấm hay rê chuột; app desktop ghi ở `ui/README.md` | Thêm mục cho app desktop | Hướng dẫn app desktop chưa có trong user guide; thêm ở đây là ngoài phạm vi |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** F-40: các câu của hai chiều đi qua `mt_core::transcript` thành dòng (id, chiều, người nói, giờ, câu gốc, bản dịch, ngôn ngữ) của `Lines`; mỗi dòng mới là một cập nhật `mt-lines` có `seq` tăng dần, và `transcript_view` trả mọi dòng đang giữ; câu của mình mà bộ chống vọng của phiên nói là tiếng vọng thì không thành dòng.
- **AC-002** F-40: dòng đang nói của mỗi chiều được gửi khi đổi và xoá khi câu đã viết.
- **AC-003** F-40: `Lines` chỉ giữ 500 câu mới nhất.
- **AC-004** F-41: bấm đọc một dòng đã có ở ngôn ngữ đích của chiều Nói thì câu đó (không qua AI) được đọc qua chiều Nói với token `(n, id, ngôn ngữ)`; chiều Nói chưa chạy, đang giọng thật hay chưa chọn nơi phát thì không đọc và trả lời đúng lời của Python; `LiveStatus` mang lý do đó (`replay_off`) và ngôn ngữ (`replay_lang`).
- **AC-005** F-41, C32: dòng chưa ở ngôn ngữ đó được AI dịch (câu gốc, bản dịch của dòng làm tham chiếu) rồi mới đọc; chuột dừng trên nút trước thì bấm không gọi AI lần hai; AI lỗi hay không có khoá thì trả lời lỗi đó và không đọc gì; replay không bao giờ gọi AI.
- **AC-006** D1: engine replay trả lời mỗi token đúng một lần, kể cả khi đã dừng; chiều Nói không chạy thì trả lời lỗi.
- **AC-007** "Dịch lại bằng AI": `transcript_again` dịch câu gốc sang ngôn ngữ bản dịch của dòng và trả bản mới, hỏi AI lại mỗi lần bấm.
- **AC-008** F-46 (C32): `Plan.repair` có khi `mishear_ai` bật và không có khi tắt, ở cả hai chiều.
- **AC-009** Mở cửa sổ: nút "Bản ghi trực tiếp" của cửa sổ chính và thanh thu gọn, mục "Transcript trực tiếp" của menu khay (đã bật) đều mở/đưa lên cửa sổ `transcript`; cấu hình cửa sổ, capability `transcript.json` tối thiểu, lệnh khai trong `build.rs`.
- **AC-012** F-40 (webview): dòng đang nói hiện cuối danh sách, chữ mờ, có dấu "…", không có nút; cập nhật có chữ rỗng xoá nó.
- **AC-013** F-40 (webview): giữ 500 dòng mới nhất; cập nhật cho dòng đã rơi khỏi 500 hay cũ hơn danh sách bị bỏ qua; cửa sổ mở muộn ghép đúng danh sách đọc được với các cập nhật tới trước câu trả lời.
- **AC-014** D1 (webview): mỗi lần bấm đọc kết thúc đúng một lần ở "đã đọc" hay "lỗi": chuỗi `busy` → `speaking` → `replayed`, `replayed` tới trước câu trả lời của lệnh, tới sau `stopped`, tới hai lần, của lần bấm cũ hơn, của dòng không hỏi từ cửa sổ này, và lỗi của lệnh; bấm lại khi đang dịch/đọc không làm gì.
- **AC-015** "Dịch lại bằng AI" (webview): bản mới hiện thay bản dịch, đang dịch và lỗi hiện dưới dòng, kể cả dòng đã đọc vào cuộc họp trước đó.
- **AC-010** (manual) Với 500 câu: thời gian vẽ lần đầu và thời gian thêm một câu được đo trong trình duyệt và ghi ở `## Review`; thêm một câu dưới 16 ms.
- **AC-011** E9 (manual): ảnh ba trạng thái (trống, dòng đang nói, đang đọc lại) ở replay, sáng và tối, so với ảnh duyệt.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | `apps/desktop/src-tauri/tests/lines.rs` › `sentences_of_both_directions_become_rows`, `an_echo_of_the_meeting_is_not_a_row`, `a_rows_languages_come_from_its_directions_start`, `a_language_switch_keeps_an_untranslated_direction_untranslated`, `a_speakers_measured_voice_names_the_rows` | `cargo test -p mt-desktop --test lines` |
| AC-002 | `apps/desktop/src-tauri/tests/lines.rs` › `the_line_being_said_is_sent_then_cleared` | `cargo test -p mt-desktop --test lines` |
| AC-003 | `apps/desktop/src-tauri/tests/lines.rs` › `only_the_500_newest_are_kept` | `cargo test -p mt-desktop --test lines` |
| AC-004 | `apps/desktop/src-tauri/tests/lines.rs` › `a_line_already_in_the_language_is_read_without_ai`, `reading_is_refused_with_pythons_reasons` | `cargo test -p mt-desktop --test lines` |
| AC-005 | `apps/desktop/src-tauri/tests/lines.rs` › `a_line_is_translated_then_read`, `hovering_first_translates_once`, `an_ai_error_reads_nothing`, `the_replay_never_calls_the_ai` | `cargo test -p mt-desktop --test lines` |
| AC-006 | `apps/desktop/src-tauri/tests/lines.rs` › `the_replay_engine_answers_every_request` | `cargo test -p mt-desktop --test lines` |
| AC-007 | `apps/desktop/src-tauri/tests/lines.rs` › `translate_again_shows_the_ai_text`, `translating_again_asks_the_ai_each_time` | `cargo test -p mt-desktop --test lines` |
| AC-008 | `apps/desktop/src-tauri/tests/lines.rs` › `mishear_repair_follows_the_switch` | `cargo test -p mt-desktop --test lines` |
| AC-009 | `apps/desktop/src-tauri/tests/lines.rs` › `the_window_its_capability_and_commands` | `cargo test -p mt-desktop --test lines` |
| AC-012 | `ui/tests/lines.test.mjs` › `the line being said comes last, faint, without buttons` | `node --test ui/tests/lines.test.mjs` |
| AC-013 | `ui/tests/lines.test.mjs` › `500 rows at most`, `a late view merges with earlier updates` | `node --test ui/tests/lines.test.mjs` |
| AC-014 | `ui/tests/lines.test.mjs` › replay sequences | `node --test ui/tests/lines.test.mjs` |
| AC-015 | `ui/tests/lines.test.mjs` › `translated again`, `translating again a row already read` | `node --test ui/tests/lines.test.mjs` |
| AC-010 | manual | đo trong trình duyệt: `TranscriptWindow` với 500 dòng, lần vẽ đầu và thêm một câu |
| AC-011 | manual | ảnh replay bằng `danh-runbook:visual-check`, so với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/live-transcript-{empty,live,replaying}-{960,1280}-{light,dark}.png` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md`: đoạn cửa sổ bản ghi trực tiếp, mục khay; `docs/user-guide.md` tả bản Python đang ship, không đổi
- [x] Screenshots of every window a UI change touches — `.sdlc/state/2026-12-10-m-live-transcript/ui/` (trống, dòng đang nói, đang đọc lại; 960 và 1280; sáng và tối; thêm "đã đọc"); cửa sổ chính chỉ thêm `onClick` cho nút "Bản ghi trực tiếp" có sẵn, thanh thu gọn chỉ bật nút có sẵn
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi dependency, import hay asset của bản Python
- [x] User guide notes any new meeting data sent to a third party — `docs/user-guide.md` đã ghi: câu bị nghe nhầm gửi AI ("Retranslate misheard sentences with AI") và dòng bản ghi gửi AI khi bấm đọc lại hay rê chuột 0,15 s ("Live transcript"); app desktop gửi đúng dữ liệu đó, cùng nhà cung cấp; ghi thêm ở `ui/README.md`

## Must never break

- Mỗi lần bấm đọc được trả lời đúng một lần (đã đọc hoặc lỗi), kể cả khi phiên dừng giữa chừng (D1); cửa sổ không bao giờ kẹt ở "đang đọc".
- Chế độ replay không gọi API thật, không đọc `.env`, không mở thiết bị (E8).
- Nội dung họp chỉ tới AI khi người dùng bấm (đọc, dịch lại), dừng chuột trên nút đọc, hoặc bật `mishear_ai`; không có gì xuống đĩa.
- Không khoá runner hay `Live` khi đang giữ khoá của `Lines`; sự kiện của phiên không bao giờ chờ runner (không treo khi Dừng).
- Cửa sổ chính, overlay, thanh thu gọn và khay giữ nguyên hành vi, trừ nút/mục "Bản ghi trực tiếp" nay mở cửa sổ.

## Failure modes

- Dừng phiên khi đang dịch hay đang đọc: lời trả lời vẫn tới (AC-006, AC-014).
- Rất nhiều câu: 500 dòng, cập nhật từng dòng chứ không gửi lại cả danh sách (AC-003, AC-013, AC-010).
- Cửa sổ mở muộn giữa lúc câu đang tới (AC-013).

## Out of scope

- Ghi biên bản `.md` ra đĩa (F-43), dòng ghi chú của app trong cửa sổ, độ mờ/bấm xuyên/lưu vị trí cửa sổ, phím tắt toàn cục "Bản ghi trực tiếp" (app chưa đăng ký phím tắt nào): ticket.
- Dừng một câu đang đọc giữa chừng (lõi không có lệnh này).
- Notes và tóm tắt (U7).

## UI evidence

- Cách chụp: script tạm ngoài repo `capture-u6.mjs` (như U2, U3, U5, U8): `npm --prefix ui run build && cargo build -p mt-desktop --features custom-protocol`, chạy `target/debug/mt-desktop.exe --engine replay`, điều khiển WebView2 qua CDP bằng `playwright-core` sẵn có trong `ui/node_modules`; mở cửa sổ bằng lệnh `transcript_open` từ cửa sổ chính, chụp trống, gọi `session_start`, chụp khi có ít nhất 4 dòng và một dòng đang nói, bấm nút đọc lại của dòng "Tôi" (đã là tiếng Anh, không cần AI) rồi chụp ngay; theme bằng `emulateMedia`, cỡ bằng `setViewportSize`. Danh-station, Windows 11.
- 13 ảnh ở `.sdlc/state/2026-12-10-m-live-transcript/ui/`: `live-transcript-{empty,live,replaying}-{960,1280}-{light,dark}.png` và `live-transcript-replayed-960-light.png`.
- So E9 với `.sdlc/state/2026-12-03-l-ui-v2-design/ui/live-transcript-*`: tiêu đề, "Đang nghe", ô tìm, nút chép và ghim, thẻ bo tròn, cột giờ, chấm màu người nói, bản dịch trên câu gốc, dòng đang nói mờ có "…", dòng đang đọc nền `accent` với "Đang đọc vào cuộc họp" và hai nút (dịch lại, dừng), trạng thái trống với nút "Bắt đầu nghe" và phím Ctrl Alt S: khớp bố cục, màu và thành phần ở cả hai cỡ, hai theme. Lệch do dữ liệu replay: tên "Người 2/3" thay vì tên giả của mockup, giờ thật, có dòng của chiều Nói ("Tôi", chấm màu chính), dòng đang đọc là dòng thứ tư.
- Chụp lại sau vòng review 1 (cùng script; bộ chọn dòng đang đọc đổi từ `aria-current` sang `data-replaying`). Sửa sau lần chụp đầu: trạng thái trống không nằm giữa thẻ (thẻ `min-h-full` mà khung trống không giãn; nay thẻ là cột flex, khung trống `flex-1`); sự kiện `replayed` của log demo (token `[1, 3, "en"]`) gắn "Đã đọc vào cuộc họp" vào dòng 3 dù cửa sổ không hỏi (nay bỏ qua dòng chưa hỏi, test AC-014); "Đang nghe" hiện cả khi tạm dừng (nay chỉ khi đang dịch).
- Ảnh chờ duyệt (không có ảnh duyệt; dựng bằng thành phần và token có sẵn): `live-transcript-replayed-960-light.png` (dòng "Đã đọc vào cuộc họp (EN): …" dưới câu gốc); chưa chụp: không có dòng nào khớp ô tìm ("Không có dòng nào khớp với “…”"), lời của trạng thái trống khi đang nghe ("Đang nghe. Mỗi câu dịch…", không có nút Bắt đầu), nút đọc mờ khi chưa có trạng thái phiên ("Đang đọc trạng thái phiên…"), lỗi đọc lại (chữ đỏ `destructive`, như "Không đọc được: Chưa có khoá AI nào…" thấy ở lần chụp đầu), "Đang dịch lại bằng AI…", nút đọc lại mờ kèm lý do ở tooltip, trạng thái đang dịch mà chưa có câu (không có nút Bắt đầu), lỗi khi bấm Bắt đầu.
- Số đo AC-010 (Claude Browser trên danh-station, khung 960×640). Bản build (`vite preview`, route `?screen=live-transcript&state=long`, 500 dòng; gõ vào ô tìm rồi đo tới khi React vẽ xong trong microtask và đọc `scrollHeight`): vẽ lại cả danh sách với mảng dòng mới (như khi có câu mới: mọi dòng qua `React.memo`) trung vị 0,5 ms, lớn nhất 3 ms (20 lần); gắn lại đủ 500 dòng trung vị 14,9 ms, lớn nhất 17,8 ms (5 lần). Bản dev (Vite dev, React dev chậm hơn nhiều; `TranscriptWindow` gắn trực tiếp, hàm gọi lại cố định như `useEngineLines`, `flushSync` rồi `offsetHeight`): bỏ câu cũ nhất và thêm một câu trung vị 9,2 ms; thêm câu không bỏ câu nào trung vị 7 ms; đổi dòng đang nói trung vị 3,3 ms; gắn 500 dòng 166 ms. Lần đo đầu (trước review) đã chạy hai bản React trong trang nên số của nó bị bỏ. Kết luận: thêm một câu dưới 16 ms ở bản build; không cần ảo hoá; giữ `React.memo` và `content-visibility: auto`.
- Chưa kiểm trên màn (cần người): rê chuột thật 150 ms rồi bấm (CDP chỉ bấm bằng DOM), ghim/bỏ ghim cửa sổ thật, đóng bằng ✕ rồi mở lại từ khay, chép vào clipboard, cuộn lên đọc khi câu mới tới.
- Quan sát ngoài phạm vi: ở replay, Tạm dừng rồi Tiếp tục thì chiều Nói kẹt ở "đang kết nối" (`ReplayRunner::start` không phát lại `started`), nên nút đọc lại mờ tới hết phiên. Có từ U2/U8; ticket.

## Review

Kích hoạt: Code (`## Public Surface` có lệnh Tauri và export; diff hơn 5 file nguồn), UI (diff chạm `ui/**`, `apps/desktop/**`). Security không kích hoạt (risk low, không chạm `areas.sensitive`; dòng bản ghi gửi AI chỉ khi người bấm hay rê chuột, như Python). Chạy cả hai, không hỏi (low risk). Báo cáo ở `.sdlc/.work/findings/2026-12-10-m-live-transcript/`.

Vòng 1: built-in `code-review high --max-findings all` (8 phát hiện, mức do agent này đánh; FAIL vì CR-1 high và các bug), `sdlc:ui-reviewer` opus (FAIL: UI-1, UI-2 high, UI-3 medium bug). Vòng 2: `sdlc:code-reviewer` opus (FAIL: CR2-1, CR2-2 high; mọi sửa vòng 1 đã hết, không deadlock, D1 và E8 đúng), `sdlc:ui-reviewer` opus (PASS). Cổng Review cap (vòng 2 là vòng cuối theo `review_rounds`): Danh chọn "Thêm một vòng" (qua coordinator, 2026-12-10). Vòng 3: `sdlc:code-reviewer` opus (PASS; CR3-1 medium bug), `sdlc:ui-reviewer` opus (PASS; UI3-1 cùng lỗi với CR3-1). CR3-1 sửa trước Ship, test trước, `verify.py` PASS sau cùng.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| CR-1 | high, bug | Engine thật không phát `config`: dòng không có ngôn ngữ, "Dịch lại" luôn lỗi, dòng đã đúng ngôn ngữ vẫn qua AI | Sửa: `Run::Langs` khi chiều bắt đầu (như `_start_dir`). Test `a_rows_languages_come_from_its_directions_start` (AC-001) |
| CR-2 | medium, bug | Bỏ qua `pitch`: dòng ghi "Người N" trong khi phụ đề ghi Nam/Nữ | Sửa: `set_gender`. Test `a_speakers_measured_voice_names_the_rows` |
| CR-3 | medium, bug | "Dịch lại" lần hai trả bản cũ từ bộ nhớ | Sửa: hỏi AI mỗi lần. Test `translating_again_asks_the_ai_each_time` (AC-007) |
| CR-4 | low, bug | Câu trả lời muộn của lần bấm cũ làm dòng kẹt "Đang đọc" | Sửa: `past`. Test AC-014 |
| CR-6 | low, bug | Chép bản ghi bỏ bản dịch lại đang hiện | Sửa: `copyText(rows, agains)`. Test |
| CR-7, CR-8 | low | `feed` khoá cả với sự kiện bỏ qua; hai lần mở cửa sổ cùng lúc dựng hai lần | Sửa: lọc trước khi khoá; mutex quanh `show_window` |
| CR-5 | low, bug | Sự kiện `replayed` có sẵn trong log replay (token của Python) có thể kết thúc một dòng đang chờ câu trả lời của lệnh | Ticket: chỉ ở replay; sửa tận gốc cần webview cấp số token |
| UI-1 | high, bug | Nút đọc tắt bằng `disabled`: tooltip và focus mất, lý do không tới ai | Sửa: `aria-disabled`, `aria-describedby`, bỏ bấm và đọc trước khi tắt |
| UI-2 | high, bug | Hàm gọi lại mới mỗi lần vẽ: 500 dòng vẽ lại mỗi cập nhật; AC-010 chưa đo trên đường thật | Sửa: hàm cố định, `live` memo; đo lại trên bản build (UI evidence) |
| UI-3, UI-4 | medium | `transcript_view` lỗi thì cửa sổ trống mãi; nút Bắt đầu nháy trước khi có trạng thái | Sửa: báo lỗi và ghép với danh sách rỗng; `sessionView` |
| UI-6, UI-7, UI-10, UI-12 | medium/low | Trạng thái không đọc cho trình đọc màn hình; tìm không khớp không có lời; lời trạng thái trống khi đang nghe; `aria-current` sai chỗ | Sửa |
| CR2-1 | high | Export `mt_platform::now_epoch` không có trong `## Public Surface` | Sửa: thêm, kèm deviation |
| CR2-2 | high, bug | Dòng đã đọc thì "Dịch lại" không hiện đang dịch hay lỗi (AC-015) | Sửa: thứ tự trạng thái. Test AC-015 |
| CR2-3 | low, bug | `target` trên chiều không dịch ghi ngôn ngữ đích thay vì `orig` | Sửa. Test `a_language_switch_keeps_an_untranslated_direction_untranslated` |
| UI2-1, UI2-2, UI2-4 | medium/low, bug | `session_status` lỗi thì không bao giờ có Bắt đầu; hẹn giờ rê chuột vẫn đọc trước khi nút đã tắt; "Đang nghe" khi chưa biết | Sửa: `sessionView` (test), `offNow` |
| CR2-4 | low | `Update::seq` là code chết | Không đúng: test dùng nó (vòng 3 rút lại) |
| CR3-1, UI3-1 | medium, bug | Lỗi "Không dịch lại được" cũ che kết quả của lần đọc sau | Sửa: bấm đọc bỏ lỗi dịch lại của dòng (`readAsked`). Test AC-015 |
| CR3-2, UI3-3 | low | Trạng thái trống nói "Bắt đầu nghe" khi không có nút Bắt đầu (chưa biết trạng thái, đang tạm dừng) | Sửa: lời trung tính |
| UI-8, UI-11, UI-13, UI-14, UI-16, UI2-3, UI2-5, UI2-6, UI2-7, CR2-5, CR3-3, UI3-2 | low | Chép không báo đã chép; nút ẩn của dòng vẫn là điểm Tab; `containIntrinsicSize` không chú thích; nút "Dừng đọc" còn hiệu ứng bấm; lý do giọng thật ghi cứng Ctrl+Alt+V; `role="status"` từng dòng có thể không được đọc; ghi chú lỗi chỉ hiện khi danh sách trống và dùng chung cho hai việc; `span` mô tả nằm trong `<ol>`; nút đọc khi đang bận không mô tả lý do | Ticket |
| UI-9 | low | Màu trạng thái đang/đã đọc khác quy tắc "vàng/xanh" của design system; ảnh duyệt dùng `accent` | Ticket, chờ Danh quyết |
| UI-15 | low | Mục khay "Transcript trực tiếp" (từ Python, có trước) khác tên cửa sổ | Ticket |

Đề xuất design system của UI review (chờ Danh): quy tắc "cửa sổ nổi luôn trên cùng và click-through tới khi giữ Ctrl" khác ảnh duyệt của bản ghi trực tiếp (cửa sổ thường, có ghim); token màu cho trạng thái bận/xong nếu muốn theo quy tắc vàng/xanh.

AC-010 (manual): số đo ở UI evidence, bản build dưới 16 ms; UI review vòng 2, 3 chấp nhận. AC-011 (manual): ảnh E9 ở UI evidence, UI review ba vòng.
Drift: các deviation trong state file (test-change có lý do và red `--at a7df116` cho mỗi lần đổi test; tách AC-012..AC-015; export ui; `now_epoch`).
Lessons filed: three recurring defects in `docs/sdlc/recurring-defects.md` (state taken from a replay-only event; `disabled` hiding the reason; memo rows given fresh callbacks).


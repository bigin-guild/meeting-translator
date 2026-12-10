# C32 · Tóm tắt, dịch lại một dòng, sửa câu nghe nhầm

## Why

**Request (verbatim):** Port mt/summary.py, mt/linetrans.py và mt/mishear.py sang crates/mt-engine. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C32 và mục "Quy tắc chung"; mã F-41 (phần dịch), F-45, F-46 (phần sửa).
Phạm vi: `summarize` và phương án dự phòng; `ready_text`, `source_text`, `reference`, `terms_in`, `pick`, `translate_line`; `mishear.pick`, `prompt`, `fix`, thứ tự nhà cung cấp nhanh; nối `fix` vào `_Mishear` của C10 với giới hạn 2 giây.
Bằng chứng: golden cho mọi hàm dựng prompt (prompt giống từng ký tự) và cho `ready_text`, `source_text`, `pick`; server giả cho đường gọi và dự phòng. Các ca `test_linetrans`, `test_mishear`, `test_mishear_prompt`, `test_mishear_saved_only_when_asked`, `test_summary_*` có mặt.
Lưu ý: constitution mục III: tính năng gửi nội dung cuộc họp cho AI phải có công tắc riêng; change này không thêm nơi gửi mới.
Ngoài phạm vi: nút bấm và cửa sổ.
E1 (Danh chốt 2026-12-09): proxy cài trong Windows đọc bằng crate `windows` đã có, không thêm `windows-registry` hay tính năng `system-proxy` của reqwest; đã làm ở U0 — C32 dùng lại `mt_engine::proxy::Proxies` qua `llm::Ctx`.
E2 (Danh duyệt 2026-12-09): thông báo lỗi giấu URL là lệch có chủ ý vì bảo mật, đã ghi ở "Lệch đã duyệt" của `docs/parity/protocol.md`.

Spec: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (C32, Quy tắc chung, Q5, Q8), `meeting-translator-spec@5e57783:handoff/dot-c-ui.md` (E1, E2, E8, E11; U6 và U7 là nơi gọi), `meeting-translator-spec@5e57783:product/feature-inventory.md` (F-41, F-45, F-46).

C31 (`mt_engine::llm`) đã port cửa gọi nhà cung cấp AI và U0 đã cho nó đi qua proxy của Windows. Ba module Python dùng cửa đó vẫn chưa có bản Rust: tóm tắt biên bản (F-45, nút "Tóm tắt biên bản" của cửa sổ Notes, U7), dịch một dòng transcript sang ngôn ngữ khác trước khi đọc lại vào cuộc họp (F-41, U6) và dịch lại câu mà Soniox nghe nhầm phần đầu thành ngôn ngữ đích (F-46, nối vào `Repair` của C10). Change này port phần logic và lời gọi; cửa sổ và nút bấm là của U6 và U7. Hành vi lấy từ code tại tag `python-baseline-2026-12-03`: `mt/summary.py`, `mt/linetrans.py`, `mt/mishear.py`, cùng hai hàm của `app.py` mà bảng `docs/parity/python-tests.md` giao cho C32 (`_mishear_fix`: chọn nhà cung cấp rồi gọi `fix`; `_mishear_save`: ghi câu nghe nhầm xuống đĩa chỉ khi người dùng bật). Tầng kiểm: 1 (golden) và 3 (server giả), theo `meeting-translator-spec@5e57783:architecture/parity.md`.

Constitution III: change này không thêm nơi gửi nội dung cuộc họp. Ba nơi gửi đã có ở bản Python, mỗi nơi có công tắc hay nút riêng: sửa câu nghe nhầm theo `mishear_ai` (đã có trong settings, C06), tóm tắt và dịch một dòng chỉ chạy khi người dùng bấm. Không có chỗ nào trong app gọi các hàm mới cho tới U6/U7.

**The user's words:** Define chạy không người (đợt C). Không hỏi gì ở Define; các điểm cần Danh quyết nằm trong câu hỏi duyệt plan (risk high). Ngày 2026-12-10 Danh trả lời "Approve plan" là Approve và nhận Q1, Q2 như đề xuất (xem Decisions).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Ba module mới trong mt-engine, cùng tên với Python: `mt_engine::summary` (`SYSTEM`, `MODEL`, `summarize`), `mt_engine::linetrans` (`TIMEOUT`, `REPLAY_ORDER`, `SYSTEM`, `ready_text`, `source_text`, `reference`, `terms_in`, `pick`, `translate_line`), `mt_engine::mishear` (`TIMEOUT`, `FAST_ORDER`, `LANG_EN`, `SYSTEM`, `pick`, `prompt`, `fix`, `repair`, `save`) | Gộp vào `llm` | Một module Python một module Rust, như các change port trước; tra ngược dễ |
| Lời gọi là `async` trên `llm::Ctx` (môi trường, đồng hồ, proxy) như C31; `translate_line` và `fix` đặt `usage::feature("line_replay")` / `("mishear")` trên luồng poll (guard của C09 là theo luồng, nên future không `Send`: người gọi poll trên một luồng, như ticket C7 của C31). `summarize` không đặt feature (app Python đặt `"summary"` ở nơi gọi) | Đặt feature bên trong `summarize` | Giữ đúng chỗ Python đặt; U7 đặt khi gọi |
| Khoá: `pick` và lời gọi đọc khoá từ `ctx.env` (Python đọc `os.environ`), khoá "có" khi biến có giá trị khác rỗng. `summarize` nhận `Option<&ApiKey>`; rỗng coi như không có (Python `api_key or …`) | Đọc thẳng `std::env` | Test không đổi môi trường tiến trình; C31 đã tiêm môi trường qua `Ctx` |
| `ready_text`, `source_text`, `reference` nhận `&mt_core::transcript::Entry` (C08); `.get(k) or ""` của Python ứng với chuỗi rỗng, `repaired` là `bool` | Kiểu dòng mới | Entry là thứ cửa sổ transcript (U6) có trong tay |
| `terms_in` cần `str.casefold()` của Python 3.12 (Unicode 15.0): thêm `mt_core::text::casefold`, từng ký tự lấy bảng gấp của Python (297 ký tự mà `casefold` khác `lower`, sinh từ Python 3.12.10: `ß`→`ss`, `ﬁ`→`fi`, `ς`→`σ`, `µ`, Cherokee, `ẞ`…) và ngoài bảng thì `lower` từng ký tự theo luật Unicode 15 đã có ở `mt_core::fillers` (ký tự mới hơn giữ nguyên; không áp luật sigma cuối như `casefold`) | `to_lowercase()` của Rust; thêm crate unicode | Recurring defect "port từ tài liệu thay vì code"; crate ngoài Q5 phải đỗ. Đổi nhỏ ở `crates/` (thêm hàm công khai, không đổi hành vi): E11 cho phép. Có case golden cho từng lớp |
| Tóm tắt qua Anthropic dùng `llm::anthropic_stream` của C31 (stream, beta `server-side-fallback-2026-07-01`, `fallbacks: "default"`: đây là "phương án dự phòng" của F-45, chuyển model ở phía server); lỗi diễn đạt như `summary._anthropic` (401, 429, lỗi khác `Anthropic API lỗi {code}: {message}`, hết giờ và mất kết nối đều `Không kết nối được Anthropic API (kiểm tra mạng).`), không dùng `llm::anthropic_error` (lời hết giờ khác). `refusal`, nội dung rỗng và `max_tokens` (thêm dòng "bị cắt") như Python. Nhà cung cấp khác qua `llm::chat` (300 s, không `fast`), model mặc định `summary_model` | Tự viết lại lời gọi | C31 đã port và kiểm phần gọi; C32 thêm prompt và cách đọc kết quả |
| `translate_line` và `fix`: Anthropic qua `llm::anthropic_chat`, nhà cung cấp khác qua `llm::chat(..., fast=true)`; timeout 8 s và 2,5 s (connect và mỗi lần đọc, như C31); câu trả lời gộp khoảng trắng theo `str.split()` của Python rồi bỏ `"“”` ở hai đầu; rỗng thì `AI không trả về bản dịch.` | | Hằng số giữ nguyên (Quy tắc chung 5) |
| Nối vào C10: `mishear::repair(env, clock, proxies) -> Arc<RepairFn>` là `_mishear_fix` của app: chọn theo `FAST_ORDER`, không có khoá thì lỗi `chưa có khoá AI nào (tab Cài đặt)`, có thì `fix`. Chạy trên luồng riêng mà `Repair::call` của C10 đã mở, bằng một runtime tokio current-thread của chính nó; `Repair` của C10 vẫn là thứ cắt ở 2 giây (`MISHEAR_TIMEOUT_S`) và giữ bản dịch của Soniox. Lỗi đổi thành `RepairError::Failed(message, hoặc tên lớp khi rỗng)` như `str(e) or type(e).__name__` | Sửa `Repair` hay `Transcriber` | Không đổi hành vi C10 (E11); ticket R2-F3 của C10 (lỗi phải có tên) được đáp ở đây |
| Nối `repair` vào phiên của app desktop (`apps/desktop/src-tauri/src/live.rs`, `Plan.repair` khi `mishear_ai` bật) **không** làm ở đây | Nối luôn | Change `2026-12-09-m-main-window-session` đã giao "Sửa nghe nhầm (C32)" cho U6; nối ở đây đụng `apps/desktop/**` (UI review, E9) và là lúc app bắt đầu gửi câu họp cho AI: để U6 làm cùng công tắc trên giao diện |
| `mishear::save` port `_mishear_save` (bảng python-tests giao cho C32, mt-engine): không bật gì thì không ghi gì và trả payload không có âm thanh; `debug_log` thì chỉ thêm một dòng vào `logs/mishear.log`; `save_audio` thì thêm WAV 16 kHz mono 16-bit `mishear-<listen|speak>-<YYYYmmdd-HHMMSS>-<mmm>.wav` và tên file vào payload. Dòng log giữ nguyên chữ của Python, xuống dòng `\r\n` trên Windows (file mở chế độ text, gotcha "Files in text mode"). Thư mục và thời gian do người gọi đưa vào (Quy tắc chung 7). WAV viết bằng `Wav` của `session::record` (đổi sang `pub(crate)`) | Tự viết header WAV lần nữa | Một cách viết WAV như Python `wave`; constitution III: nội dung họp chỉ xuống đĩa khi người dùng bật |
| Lỗi ghi đĩa của `save`: trả lời `Không lưu được câu bị nghe nhầm: {e}` với `{e}` là lời `io::Error` của Rust, không phải `str(OSError)` của Python (`[Errno 13] …: '<path>'`) | Dựng lại chữ `OSError` | Lệch nhỏ, không phải hợp đồng; ghi ticket Q8 |
| Golden mới `tests/golden/ai_golden.py` (`ai_cases.json` → `ai.json`), đăng ký trong `GOLDEN_MODULES` với hai test của `golden_test.py`. Script chạy hàm Python thật, thay `llm.chat`, `llm.anthropic_chat` và `anthropic.Anthropic` trong tiến trình bằng bản ghi lại (không mạng, không key thật), khoá đặt tạm trong `os.environ` của script. Ghi: nhà cung cấp, model, khoá, system, user và kết quả hoặc lời lỗi. Test Rust `golden_ai.rs` chạy hàm Rust thật với server giả của C31 (`tests/llm_fake`) và so system, user, model, khoá trong yêu cầu, cùng kết quả, từng ký tự | Golden chỉ so chuỗi do hàm Rust dựng sẵn | Chứng minh đúng thứ thật sự gửi đi; golden của module khác không đổi |
| Không ghi lại hay che lời lỗi chứa nội dung trả về của nhà cung cấp (ticket S6 của C31): giữ như Python (Q8); chỗ hiển thị là U6/U7. Không lời lỗi mới nào trích giá trị lấy từ môi trường (recurring defect "ported error text that quotes a configured value"): các giá trị được chèn là tên nhà cung cấp (hằng), mã nhà cung cấp (settings) và model (C31 đã có) | Che key trong lời lỗi | Không đổi hành vi so với Python khi chưa có ai hiển thị |
| Không dependency mới; không feature mới | | Q5, E5 |
| Danh duyệt plan ngày 2026-12-10 (câu hỏi "Approve plan" → Approve, qua coordinator) và nhận hai điểm mở như đề xuất: Q1 lời lỗi ghi đĩa của `save` dùng lời `io::Error` của Rust, ghi ticket Q8; Q2 ticket S5, S6 của C31 giữ như Python ở C32, nơi hiển thị là U6/U7 | | Gate duyệt plan của M risk high |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (F-41, F-45, F-46: prompt) Với mỗi case prompt của `tests/golden/ai.json`, `summarize`, `translate_line` và `fix` của Rust gửi tới server giả đúng system và user mà Python dựng, từng ký tự, cùng nhà cung cấp, model và khoá: tóm tắt (Anthropic và ba nhà cung cấp khác, model mặc định và model chọn), dịch một dòng (tên ngôn ngữ trong `LANG_EN` và mã lạ, glossary chỉ có thuật ngữ của dòng, REFERENCE chỉ khi có chữ và khác ngôn ngữ đích, `chosen`), sửa câu (BEFORE có và không, danh sách ngôn ngữ bỏ trùng giữ thứ tự, bỏ ngôn ngữ đích và mã rỗng, "another language").
- **AC-002** (F-41) `ready_text`, `source_text`, `reference`, `terms_in` và `casefold` cho cùng kết quả với Python trên từng case của golden: bản dịch đã đúng ngôn ngữ, bản gốc đã đúng ngôn ngữ, `auto`, trường thiếu hay `null`, khoảng trắng hai đầu, dòng `repaired`, `orig`, thuật ngữ khác hoa thường và các lớp `casefold` (`ß`, `ẞ`, `ﬁ`, `ς`, `µ`, `İ`, ký hiệu Kelvin, Cherokee, chữ có dấu tiếng Việt dạng tách dấu, ký tự mới hơn Unicode 15).
- **AC-003** (F-41, F-46) `linetrans::pick` và `mishear::pick` chọn đúng như Python với từng tập khoá của golden (không khoá nào, khoá rỗng, một khoá, nhiều khoá), `REPLAY_ORDER`, `FAST_ORDER`, `LANG_EN`, hai timeout và `summary::MODEL` bằng giá trị trong golden.
- **AC-004** `python tests/golden_test.py` thấy `tests/golden/ai.json` khớp đầu ra hiện tại của Python, sinh lại dưới nhãn đã ghi chỉ thêm case, case lệch được nêu tên; corpus có trường lạ, id lặp, thuật ngữ thiếu `target` hay case thiếu kịch bản cần có thì bị từ chối.
- **AC-005** (F-41, F-46) Câu trả lời của AI qua `translate_line` và `fix` được xử lý như Python trên từng case golden: nhiều dòng gộp thành một, khoảng trắng Unicode gộp lại, dấu `"`, `“`, `”` ở hai đầu bị bỏ, rỗng sau khi xử lý là `AI không trả về bản dịch.`; thiếu khoá của nhà cung cấp đã chọn là `Chưa có khoá <tên>.`; không khoá nào là lời `Chưa có khoá AI nào (…) để dịch lại câu: nhập ở tab Cài đặt.`.
- **AC-006** (F-45, `test_summary_request`, `test_summary_other_providers`) `summarize` với server giả: Anthropic stream có `model`, `stream: true`, `fallbacks: "default"`, beta `server-side-fallback-2026-07-01`, trả về văn bản đã ghép và bỏ khoảng trắng hai đầu; `refusal`, rỗng và `max_tokens` cho đúng lời và dòng "bị cắt" của Python; 401, 429, 500, hết giờ và không kết nối được cho đúng lời của `_anthropic`; OpenAI và Gemini có body, header khoá và phần Gemini ghép như Python, 401 của Gemini là `Khoá Google …`; biên bản rỗng hay chỉ khoảng trắng và nhà cung cấp lạ cho đúng lời, không gọi mạng.
- **AC-007** (F-41, F-46) Một dòng usage được ghi cho mỗi lời gọi: dịch một dòng mang feature `line_replay`, sửa câu mang `mishear`, tóm tắt mang feature người gọi đặt; feature cũ của luồng được trả lại sau lời gọi.
- **AC-008** (F-46, `test_mishear`) `Repair` của C10 dựng từ `mishear::repair` với server giả: câu nghe nhầm được thay bằng bản dịch của AI (nhà cung cấp đầu tiên trong `FAST_ORDER` có khoá, body hỏi đúng prompt); không có khoá nào thì sự kiện `mishear` mang lỗi `chưa có khoá AI nào (tab Cài đặt)` và bản dịch của Soniox được giữ; AI trả lỗi thì `error` là lời lỗi đó; AI chậm hơn 2 giây thì `error` là `quá 2 s`, bản dịch của Soniox được giữ và máy không chờ quá giới hạn đó nhiều.
- **AC-009** (F-46, F-57, `test_mishear_saved_only_when_asked`) `mishear::save`: tắt cả hai công tắc thì không tạo file hay thư mục nào và payload không còn âm thanh; chỉ bật log thô thì chỉ có `mishear.log` với đúng một dòng theo định dạng Python (CRLF trên Windows); bật lưu âm thanh thì có thêm WAV 16 kHz mono đúng số mẫu, tên file nằm trong payload và cuối dòng log; không ghi được thì trả lời `Không lưu được câu bị nghe nhầm: …` và không panic.
- **AC-010** (SEC-001, constitution III) Với khoá giả canary và văn bản họp canary, qua tóm tắt, dịch một dòng, sửa câu (thành công, lỗi 401, lỗi 500, hết giờ, không khoá), không bản ghi log nào (mọi target ở `Trace`), không lời lỗi, không `RepairError` và không dòng usage nào chứa khoá; không bản ghi log nào chứa văn bản họp.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/golden_ai.rs › prompts_match_python | `cargo test -p mt-engine --test golden_ai prompts_match_python` |
| AC-002 | crates/mt-engine/tests/golden_ai.rs › line_texts_match_python | `cargo test -p mt-engine --test golden_ai line_texts_match_python` |
| AC-003 | crates/mt-engine/tests/golden_ai.rs › pick_and_constants_match_python | `cargo test -p mt-engine --test golden_ai pick_and_constants_match_python` |
| AC-004 | tests/golden_test.py › test_ai_golden_matches_python_and_only_adds, test_ai_corpus_covers_the_scenarios_and_refuses_bad_ones | `python tests/golden_test.py test_ai_` |
| AC-005 | crates/mt-engine/tests/golden_ai.rs › replies_and_errors_match_python | `cargo test -p mt-engine --test golden_ai replies_and_errors_match_python` |
| AC-006 | crates/mt-engine/tests/ai_python.rs › test_summary_request, test_summary_other_providers, summary_results_and_errors_worded_as_python | `cargo test -p mt-engine --test ai_python summary` |
| AC-007 | crates/mt-engine/tests/ai_python.rs › usage_counts_each_call_under_its_feature | `cargo test -p mt-engine --test ai_python usage_counts_each_call_under_its_feature` |
| AC-008 | crates/mt-engine/tests/ai_python.rs › test_mishear, mishear_gives_up_after_two_seconds | `cargo test -p mt-engine --test ai_python mishear` |
| AC-009 | crates/mt-engine/tests/ai_python.rs › test_mishear_saved_only_when_asked | `cargo test -p mt-engine --test ai_python test_mishear_saved_only_when_asked` |
| AC-010 | crates/mt-engine/tests/ai_key_not_logged.rs › no_key_or_meeting_text_leaks | `cargo test -p mt-engine --test ai_key_not_logged` |

`test_linetrans` và `test_mishear_prompt` có mặt trong `ai_python.rs` như bản chuyển của hai test Python cùng tên; chúng chạy trong lần `cargo test -p mt-engine --test ai_python` đầy đủ và phần hành vi của chúng được AC-001, AC-002, AC-003, AC-005 phủ bằng golden.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — không áp dụng: không gì trong app gọi các hàm mới (nối vào U6/U7), hành vi người dùng thấy không đổi
- [x] Screenshots of every window a UI change touches — không áp dụng: không đụng UI (`apps/`, `ui/` không đổi)
- [x] build.bat still builds when dependencies, imports or assets change — không áp dụng: không dependency, import Python hay asset mới (`Cargo.toml`, `requirements*.txt` không đổi)
- [x] User guide notes any new meeting data sent to a third party — không áp dụng ở C32: chưa có nơi nào gửi nội dung họp mới; U6 nối `mishear::repair` và ghi user guide khi bật

## Must never break

- Không gọi nhà cung cấp thật, không đọc `.env`, không đọc proxy thật của máy trong test (`Proxies::default()`/`fixed`), không key thật (E8).
- Không đổi đầu ra golden của module đã có; `ai.json` dưới nhãn `python-baseline-2026-12-03` chỉ thêm case.
- Hành vi của C10 (`Repair`, `Transcriber`, sự kiện `mishear`) và của C31 (`llm::chat`, `anthropic_chat`, `anthropic_stream`) không đổi; không đổi hợp đồng sự kiện (Q2, E11).
- Không thêm nơi gửi nội dung cuộc họp ra ngoài; không gì trong app gọi các hàm mới trong change này.
- Khoá và văn bản họp không vào log; nội dung họp chỉ xuống đĩa qua `save` khi người dùng bật lưu âm thanh hay log thô.
- Không sửa `mt/**`, `app.py`, `main.py`, `.sdlc/baseline.md`, `.sdlc/config.json`, `requirements*.txt`, `.github/**`; không dependency mới.

## Failure modes

- Dữ liệu ngoài (câu trả lời của AI, lời lỗi của nhà cung cấp): rỗng, nhiều dòng, chỉ dấu ngoặc, khoảng trắng Unicode → AC-005; lỗi HTTP, hết giờ, mất kết nối → AC-006, AC-008.
- Đồng thời: sửa câu chạy trên luồng riêng của `Repair`, mỗi lời gọi một runtime current-thread, nên feature usage của luồng đó đúng và không chặn runtime của phiên; AI treo thì C10 bỏ sau 2 s, lời gọi tự hết ở 2,5 s cho mỗi lần đọc → AC-008.
- Lỗi I/O khi ghi `mishear.log` hay WAV: báo bằng lời, không panic, payload vẫn trả về → AC-009.
- Bí mật: khoá trong header (C31 đã đánh dấu sensitive), lời lỗi, log, usage → AC-010.
- Nội dung có tiếng Việt dạng tách dấu, CJK, emoji: prompt và `casefold` theo Python → AC-001, AC-002.
- Không có migration, không có dữ liệu lưu mới ngoài `mishear.log` và WAV cùng định dạng với Python.

## Out of scope

- Nút bấm, cửa sổ, ghi file `.tomtat.md`, bộ nhớ đệm bản dịch dòng (`_line_cache`), kiểm tra khoá trước khi tóm tắt của `summarize_selected` (U6, U7).
- Nối `mishear::repair` vào `Plan.repair` của app desktop theo `mishear_ai` (U6, theo record `2026-12-09-m-main-window-session`).
- `summary.PROVIDERS` (bảng tên, biến khoá, model mặc định cho ô chọn của Settings): `llm::PROVIDERS` đã có đủ dữ liệu.
- Hạn tổng cho lời tóm tắt khi `retry-after` rất dài (ticket S5 của C31), che khoá bị server dội lại trong lời lỗi (ticket S6): giữ như Python.
- Gọi API thật để so chất lượng bản dịch (cần go-ahead, Quy tắc chung 4).

## Review

**Kích hoạt:** Security (risk high) và Code (có public surface mới, diff lớn, risk high). Coordinator chọn trước security + code thay cho Danh. Có tối đa 2 vòng, reviewer chạy foreground.

**Vòng 1**
- Security: `sdlc:code-reviewer` (opus), kết luận **PASS** (`.sdlc/.work/findings/2026-12-10-m-ai-helpers/security-r1.md`).
  - S-1 (medium, chưa xác nhận): `retry_wait` của C31 theo `Retry-After` tới khoảng 49 ngày. Khi C32 sửa câu qua Anthropic, mỗi câu có thể để lại một luồng treo lâu. Ghi ticket, vì code là của C31 và app chưa gọi `repair` cho tới U6.
  - S-2 (low): test rò rỉ chỉ đặt canary vào biến khoá, chưa đặt vào base URL hay proxy. Ghi ticket.
- Code: skill `code-review high --max-findings all` có sẵn, tôi chấm mức từng điểm, kết luận **FAIL** vì CR-1 và CR-2 (`code-reviewer-r1.md`).
  - CR-1 (medium, bug): guard `usage::feature` theo luồng bị giữ qua `.await`. Hai lời gọi chạy chung một luồng thì đếm usage của nhau và để luồng kẹt ở feature sai, khác `ContextVar` của Python; AC-007 sai khi các lời gọi xen nhau. Đã sửa bằng `mishear::counted`, chỉ đặt feature trong lúc lời gọi được poll. Test `interleaved_calls_keep_their_own_feature` đỏ trước khi sửa (`[mishear, listen, line_replay]`).
  - CR-2 (low, bug): `pick` đọc khoá thô, khác cách `call` đọc. Đã sửa: `first_with_key` đọc qua `llm::api_key`. Test `a_key_that_is_not_unicode_is_passed_over` viết sau khi sửa, chỉ chạy trên Windows.
  - CR-3: thêm test buộc `summary::MODEL` bằng `summary_model` của anthropic.
  - CR-4: giữ `SharedEnv` và ghi deviation public-surface.
  - CR-5: sửa doc comment của các hàm private.

**Vòng 2:** `sdlc:code-reviewer` (opus) xét các bản sửa, kết luận **PASS** (`code-reviewer-r2.md`). Cả năm điểm của vòng 1 đã hết ở mọi chỗ, không bản sửa nào thêm bug.
- R2-1 (low): test của CR-2 chưa từng thấy đỏ, và chỉ chạy trên Windows. Ghi ticket.
- R2-2: dòng gate "Stage 2: pass" có hai lần trong file state. Đó là lịch sử thật (Review gửi về Build một lần), nên giữ nguyên.

**Ngoài review, sửa ở Build:** AC-007 đỏ một lần trong verify. Nguyên nhân: lời gọi bị bỏ lại ở 2 s của `mishear_gives_up_after_two_seconds` ghi usage sau khi test đã xoá thư mục tạm, và Windows dùng lại PID nên tiến trình test sau mở đúng file cũ. Đã sửa bằng cách thêm đồng hồ ns vào tên thư mục tạm, và test chờ dòng usage đó rồi mới kết thúc. Chi tiết trong Deviations.

**Tickets**
- S-1: chặn `Retry-After` ở 60 s như SDK Python, cần xác minh `_calculate_retry_timeout` (C31, `llm/anthropic.rs`).
- S-2: thêm canary không có scheme vào biến base URL và proxy trong `ai_key_not_logged.rs`.
- R2-1: thêm bản Unix cho test khoá không phải Unicode.
- Q8: lời lỗi ghi đĩa của `save` dùng lời `io::Error`, không phải `str(OSError)` (Danh đã duyệt).
- Kế thừa: S5 và S6 của C31 giữ như Python, nơi hiển thị là U6/U7.

**Drift và deviation:** xem `## Deviations` của file state. Có các thay đổi test (cargo fmt, sửa biên dịch, chờ usage, hai test mới), mỗi thay đổi đều chạy lại `red --at 9878657`; có public-surface `SharedEnv`. Không có dependency mới. `crates/` chỉ thêm, không đổi hành vi: `mt_core::text::casefold`, `fillers::newer` thành `pub(crate)`, `record::write_wav`, `session::record` thành `pub(crate)`.

**Manual AC:** không có. `summary` hết giờ được kiểm bằng unit test `a_timeout_is_worded_as_a_lost_connection`, vì server giả không thử nhanh được.

**Lessons filed:**
- `knowledge/gotchas/python-rust-text-parity.md`: `casefold` khác `lower`.
- `docs/sdlc/recurring-defects.md`: guard feature giữ qua `.await`; thư mục tạm của test đặt tên theo PID.

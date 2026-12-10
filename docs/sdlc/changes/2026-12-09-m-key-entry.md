# U4 · Nhập key: màn first run và Settings › AI, lưu vào kho bí mật qua C26

## Why

**Request (verbatim):**

```
Màn first run (nhập key Soniox, kiểm cáp ảo) và phần nhập key của Settings › AI trong app desktop, lưu vào kho bí mật qua C26. Track đề xuất: M, có security review.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U4, E7, E9; F-52, F-60 (phần kiểm cáp); .claude/rules/sensitive.md; ảnh đã duyệt của first run (trống, key sai, sẵn sàng) và Settings › AI.
Phạm vi: key đi từ ô nhập tới kho bí mật mà không vào log, sự kiện, state của frontend sau khi lưu, hay thông báo lỗi; ô hiện key đã lưu chỉ hiện dạng che; kiểm key bằng server giả trong test; thứ tự ưu tiên `.env` rồi kho bí mật giữ như F-52.
Chạy liền: viết plan tới bước duyệt rồi đỗ ở go-ahead (E7).
```

Spec: `meeting-translator-spec@5e57783:handoff/dot-c-ui.md` (U4, E7, E8, E9, E10, E11), `meeting-translator-spec@5e57783:product/feature-inventory.md` (F-52, F-60), [quyết định lưu key](../../../knowledge/decisions/2026-12-credential-storage.md), `.claude/rules/sensitive.md`, constitution mục III. Ảnh đã duyệt: `.sdlc/state/2026-12-03-l-ui-v2-design/ui/first-run-{empty,key-invalid,ready}-{1280,960}-{dark,light}.png` và `settings-ai-{1280,960}-{dark,light}.png`.

App desktop (U1, PR #57) chưa đọc key nào: chế độ real chỉ hiện trạng thái, chưa có lệnh phiên. Người dùng mới mở app lần đầu cần một chỗ dán key Soniox (bắt buộc để dịch) và biết máy đã có cáp ảo cho chiều Nói chưa; người dùng cũ đổi key hay thêm key nhà cung cấp AI trong Settings › AI. Key phải tới Windows Credential Manager qua `WinKeyStore` (C26) đúng mục bản Python đọc, và không để lại dấu vết ở đâu khác. Bản Python không có màn first run và không kiểm key (chỉ lưu, `app.py` `save_keys`); nút "Kiểm tra" và trạng thái "Bị từ chối" là hành vi mới theo thiết kế đã duyệt.

Nhạy cảm (bí mật), nên risk high; theo E7 change này chỉ viết plan rồi đỗ ở go-ahead, chưa build. Trong lúc chờ, các change khác không đọc key qua đường mới nào của U4.

**The user's words:** Không hỏi được (chạy liền đợt C). Coordinator dặn: chỗ không critical thì chọn hướng an toàn nhất và ghi vào Decisions; câu cần Danh ghi vào Open questions của state kèm đề xuất. Các câu đó cũng chép ở **Câu hỏi cho Danh** bên dưới; plan viết theo đề xuất, duyệt plan là duyệt các đề xuất trừ câu nào Danh đổi.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| **Đường đi của key.** Ô nhập (React state cục bộ của một component) → `invoke('key_check', { name, key })` → lệnh Rust bọc ngay thành `ApiKey` (C31/SEC-001: `Debug` che, không `Display`) → kiểm với nhà cung cấp → chỉ khi được nhận mới `KeyStore::put` rồi ghi vào `KeyRing` trong bộ nhớ của app. Lệnh trả về `KeyStatus { name, present, checked }`, không bao giờ trả key hay một phần key | Lưu trước rồi kiểm; trả key về frontend để hiện | Key sai không được ghi đè key đúng đang lưu; frontend không cần biết key sau khi lưu (yêu cầu phạm vi) |
| **Không đổi biến môi trường sau khi app chạy.** Key dùng trong phiên lấy từ `KeyRing` (`Mutex<BTreeMap<tên, ApiKey>>`), dựng ở start-up từ môi trường; lưu key mới chỉ đổi `KeyRing`. `KeyRing` cho U2 hàm `get(name)` (key của phiên Soniox) và một `Env` (`&dyn Fn(&str) -> Option<OsString>`) xem `KeyRing` trước rồi mới tới môi trường, để `mt_engine::llm` (C31) đọc key AI qua `Ctx.env` | `std::env::set_var` như Python `os.environ[key] = value` | Edition 2024: `set_var` là `unsafe` khi đã có thread khác đọc môi trường; app Tauri đã nhiều thread. Hành vi người dùng thấy giữ như Python: key vừa lưu có hiệu lực ngay |
| **Start-up (F-52, giữ thứ tự).** Ở `main.rs`, trước `run()` (lúc còn một thread), chế độ real: đọc `.env` cạnh exe rồi `.env` trong thư mục settings (`%APPDATA%\MeetingTranslator`, hai chỗ như `app.py` `load_env`), mỗi biến chỉ điền khi chưa có; rồi `mt_platform::load_into_env(&WinKeyStore, …)` điền key còn thiếu hay rỗng. Lỗi của kho (gồm `Unsupported`, ticket CR-3 của C26) ghi stderr `[keys] <tên>: …` chỉ có tên, app vẫn chạy. Chế độ replay không đọc `.env` hay kho | Đọc kho mỗi lần cần key | Đúng F-52 và quyết định lưu key; một lần đọc, lúc an toàn để `set_var` |
| **`.env` parser dùng chung (E11).** `apps/cli/src/env.rs` (`parse`, `load`) chuyển sang `mt_core::dotenv`, `mt-cli` gọi lại từ đó; không đổi hành vi (test hiện có của `mt-cli` vẫn chạy nguyên) | Chép parser sang app desktop | Một parser cho cả hai app; `apps/cli` là crate binary, không import được. Nếu U2 đã làm phần start-up trước khi U4 build thì U4 dùng lại cái của U2 và bỏ task này (ghi deviation) |
| **Sau khi lưu, app ưu tiên key vừa lưu trong lần chạy này** (như `save_keys` của Python đặt `os.environ`), dù lúc mở app key đến từ `.env`. Mở lại app thì `.env` lại thắng (F-52) | Bỏ qua key vừa lưu khi `.env` có key | Giữ hành vi Python; ticket: gợi ý trên UI khi `.env` đang che key đã lưu |
| **Kiểm key Soniox:** `GET https://api.soniox.com/v1/models` với `Authorization: Bearer <key>` (header đánh dấu sensitive như C11), timeout 10 s. 2xx → hợp lệ; 401, 403 → bị từ chối; mọi kết quả khác (5xx, 429, lỗi mạng, timeout) → không kiểm được. URL là hằng trong code; hàm nhận URL làm tham số để test trỏ vào server giả. Không thêm biến môi trường mới | Mở WebSocket STT rồi đóng (dùng lại C11); nhận mọi key không rỗng | Lệnh liệt kê model không tính tiền và không gửi âm thanh; WebSocket có thể tính một phiên. Endpoint cần đối chiếu tài liệu Soniox lúc build (câu hỏi 2) |
| **Kiểm key AI** bằng lệnh liệt kê, không tốn token, qua `Provider` của C31 (base URL lấy bằng `Provider::base(env)`, nên biến `*_BASE_URL` và proxy U0 khi đã merge áp dụng như lời gọi thật): OpenAI, DeepSeek `GET <base>/models` Bearer; OpenRouter `GET <base>/key` Bearer (`/models` của OpenRouter không cần key nên không chứng minh gì); Anthropic `GET https://api.anthropic.com/v1/models` với `x-api-key` và `anthropic-version`; Gemini `GET <base>/models` với header `x-goog-api-key` | Gửi một câu chat ngắn; key Gemini trong query `?key=`; chỉ lưu không kiểm | Không tiêu tiền; key không bao giờ nằm trong URL (URL có thể vào log, proxy, thông báo lỗi). Câu hỏi 3: Danh có muốn AI chỉ lưu không kiểm như bản Python |
| **Thông báo lỗi là chữ cố định do code chọn**, không bao giờ `to_string()` của lỗi reqwest hay của kho (có thể chứa URL ghi đè, theo recurring defect "ported error text quotes a configured value"). Stderr chỉ ghi loại lỗi (timeout, kết nối, mã HTTP) và tên key | Chép lỗi gốc | Lỗi đi tới UI và có thể tới log |
| **Kiểm đầu vào trước khi gọi mạng:** cắt khoảng trắng hai đầu; rỗng → "Dán key trước khi kiểm tra."; có NUL hay dài quá 2560 byte (giới hạn blob của Credential Manager) → "Key này không hợp lệ: có ký tự lạ hoặc quá dài." mà không gọi mạng, không ghi kho; tên key ngoài `KEYS` → từ chối | Để kho hay server báo lỗi | Ticket S-004 của C26: màn nhập key phải tự chặn NUL; lỗi kho có mã nhưng không có giá trị, vẫn nên chặn sớm |
| **Dạng che:** frontend chỉ nhận `present: bool`; ô của key đã lưu hiện chuỗi che cố định 12 dấu `•` sinh ở UI, không có ký tự nào của key (không hiện 4 ký tự cuối). Nút mắt "Hiện key" chỉ đổi kiểu ô cho giá trị đang gõ, chưa lưu | Hiện 4 ký tự cuối để người dùng nhận ra key | An toàn nhất; 4 ký tự cuối là một phần bí mật đi qua IPC và nằm trong DOM |
| **State frontend:** giá trị gõ chỉ nằm trong `useState` của component ô key; lưu thành công thì đặt lại `''`; bị từ chối thì giữ (ảnh "key sai" hiện ô còn giá trị để sửa); unmount thì mất. Không đưa vào context, store, URL, `localStorage`, `console.*` hay sự kiện | Giữ key trong state chung của màn | Yêu cầu phạm vi: không còn trong state frontend sau khi lưu |
| **First run hiện khi nào:** chế độ real, sau start-up không có `SONIOX_API_KEY` (từ `.env` hay kho) thì cửa sổ chính mở màn first run thay cho màn chính. "Để sau" sang màn chính (bắt đầu phiên thì U2 báo thiếu key). "Bắt đầu dùng" bật khi key Soniox đã kiểm hợp lệ và đã lưu; cáp ảo không bắt buộc (chữ của bước 2 nói chỉ nghe thì bỏ qua được). Không lưu cờ "đã xong first run" vào settings | Cờ trong settings.json; bắt cài cáp | Không đổi settings (constitution VI); có key là đủ để biết |
| **Kiểm cáp (F-60, phần kiểm):** lệnh `cable_status` đọc danh sách thiết bị (`AudioCapture::devices`, chỉ đọc) và tìm một thiết bị phát là cáp ảo (`device::is_virtual_mic`) có chữ "Input" cùng đầu thu của nó (`device::cable_mic`); có → "Đã tìm thấy" với tên hai đầu, như ảnh "sẵn sàng". Chạy tự động khi bước 1 xong (ảnh "trống" và "key sai" ghi "Chưa kiểm tra"), và lại khi bấm "Kiểm tra lại". Không tìm thấy hay không đọc được thiết bị → trạng thái mới "Chưa có" kèm chữ hướng dẫn tải ở vb-audio.com/Cable (chữ thường, không có link mở trình duyệt: E5 cấm plugin `shell`) | Đọc registry như `installer.iss`; mở trang tải | Dùng lại C24 và quy tắc cáp của bản Python; không đổi gì trên máy (E8) |
| **Settings › AI:** nhóm Soniox: badge "Hợp lệ" khi key đã kiểm hợp lệ trong lần chạy này (như ảnh), "Đã lưu" khi có key nhưng chưa kiểm, "Chưa có" khi không có; "Đổi key" mở ô key dùng chung với first run. Nhóm Trợ lý AI: ô key theo nhà cung cấp đang chọn; có key thì placeholder là chuỗi che và "đã lưu". Chọn nhà cung cấp chỉ đổi ô key; lưu lựa chọn vào settings là U5 | Tự kiểm key khi mở Settings | Không gọi mạng khi người dùng không bấm; câu hỏi 1 |
| **Chế độ replay** (agent chụp ảnh, E8): kho là `FakeKeyStore` trong bộ nhớ, bộ kiểm giả không gọi mạng (từ chối key bắt đầu bằng `not-a-real-key`, giá trị của mock, nhận key khác), danh sách thiết bị giả có cáp. Cờ mới `--first-run` (biến `MT_FIRST_RUN`) chỉ có nghĩa ở replay: mở first run với kho trống; không có cờ thì replay mở màn chính như U1 | Replay luôn mở first run | Không làm đổi luồng chụp của U2, U3 đang làm song song |
| Lệnh Tauri mới khai trong `build.rs` và capability `default.json`: `key_status`, `key_check`, `cable_status` | Không khai | Tauri từ chối lệnh không có trong capability (U1) |
| **Phụ thuộc U2.** U2 (chưa merge) thêm lệnh phiên và có thể thêm đọc key lúc start-up. U4 không sửa lệnh phiên; nó cho U2 `KeyRing::get` và `KeyRing::env`. Ai merge sau thì rebase: nếu U2 đã đọc key bằng `std::env` ở lúc bắt đầu phiên, U4 đổi chỗ đó sang `KeyRing` (một dòng, ghi deviation) | Chờ U2 | Hai change độc lập trừ chỗ này; ghi rõ để người rebase biết |

**Proposals not asked for:** Xoá key từ UI (bản Python xoá khi lưu ô trống): bỏ, không có trong ảnh đã duyệt, thành ticket. Xoá key khỏi bộ nhớ sau dùng (`zeroize`): bỏ, ngoài Q5, Python cũng không làm. Gợi ý ".env đang che key đã lưu": ticket.

### Câu hỏi cho Danh

Plan viết theo đề xuất; duyệt plan là duyệt các đề xuất, trừ câu Danh đổi.

1. **Badge "Hợp lệ" ở Settings › AI** khi chưa kiểm trong lần chạy này. Đề xuất: hiện "Đã lưu" (không gọi mạng tự động), chỉ hiện "Hợp lệ" sau khi bấm kiểm; trạng thái "Đã lưu" là ảnh chờ duyệt theo E9. Phương án khác: tự kiểm một lần khi mở Settings để khớp ảnh.
2. **Endpoint kiểm key Soniox.** Đề xuất: `GET /v1/models` của REST API Soniox, đối chiếu tài liệu Soniox lúc build (không gọi thật; lần gọi thật đầu tiên ở Buổi kiểm, AC-012).
3. **Kiểm key AI hay chỉ lưu.** Đề xuất: kiểm bằng lệnh liệt kê của từng nhà cung cấp (không tốn token), như nút "Kiểm tra" trong ảnh. Phương án khác: giữ như bản Python, chỉ lưu (nút đổi chữ thành "Lưu", lệch ảnh).
4. **Ai làm phần đọc key lúc start-up** (`.env` rồi kho, F-52). Đề xuất: U4 (task 2–3), vì U4 là change nhạy cảm có security review; nếu U2 merge trước với phần này thì U4 dùng lại.

## Acceptance criteria

- **AC-001** (U4, F-52) Kiểm key Soniox với server HTTP giả: request là `GET /v1/models` mang `Authorization: Bearer <key>` và không có key trong URL; trả 200 → hợp lệ; 401 và 403 → bị từ chối; 500, 429, cổng đóng, server không trả lời quá timeout → không kiểm được.
- **AC-002** (U4) Kiểm key AI với server giả cho từng nhà cung cấp: OpenAI và DeepSeek `GET <base>/models` Bearer, OpenRouter `GET <base>/key` Bearer, Anthropic `GET /v1/models` với `x-api-key` và `anthropic-version`, Gemini `GET <base>/models` với `x-goog-api-key`; không request nào có key trong URL; 200 → hợp lệ, 401/403 → bị từ chối.
- **AC-003** (U4) Lệnh `key_check` với kho giả và bộ kiểm giả: key được nhận → kho giữ key mới, `KeyRing::get` trả key mới, kết quả là `{ name, present: true, checked: "valid" }`; key bị từ chối → kho và `KeyRing` giữ nguyên key cũ, kết quả `checked: "rejected"`; không kiểm được → lỗi chữ cố định "Không kết nối được tới Soniox để kiểm tra key. Kiểm tra mạng rồi thử lại." (hay tên nhà cung cấp AI), kho giữ nguyên; kho lỗi khi ghi → lỗi "Không lưu được key vào Windows Credential Manager.", `KeyRing` giữ nguyên.
- **AC-004** (phạm vi U4: không vào log, sự kiện, thông báo lỗi) Với một key canary, ở mọi kết quả của AC-003 và AC-005, canary không có trong: kết quả và lỗi của lệnh (dạng JSON trả cho frontend), mọi sự kiện đi qua sink của cầu, file log JSONL của app (`--log-dir`), `Debug` của `KeyRing` và của dịch vụ key, chữ stderr mà dịch vụ key ghi.
- **AC-005** (U4, ticket S-004 của C26) Key rỗng hay chỉ khoảng trắng → "Dán key trước khi kiểm tra."; key có NUL hay dài hơn 2560 byte → "Key này không hợp lệ: có ký tự lạ hoặc quá dài."; tên key ngoài sáu tên của `KEYS` → từ chối. Ở cả ba, bộ kiểm không được gọi và kho không bị ghi.
- **AC-006** (U4: dạng che) `key_status` trả cho từng tên trong `KEYS` `present` và `checked` (`null` khi chưa kiểm trong lần chạy này), không có giá trị key; key đến từ môi trường (`.env`) tính là `present`.
- **AC-007** (F-52) Dựng `KeyRing` lúc start-up với môi trường giả và kho giả: biến đã có (từ `.env`) thắng kho và kho không được đọc cho tên đó; biến thiếu hay rỗng được điền từ kho; kho lỗi ở một tên → tên đó không có key, tên sau vẫn được thử, stderr chỉ có tên; `.env` trong thư mục settings được đọc sau `.env` cạnh exe và không ghi đè nó.
- **AC-008** (U4, như `save_keys` của Python) Sau `key_check` hợp lệ cho một tên mà lúc start-up đã có giá trị từ môi trường, `KeyRing::get` và `KeyRing::env` trả key vừa lưu.
- **AC-009** (F-60, phần kiểm cáp) `cable_status` với danh sách thiết bị giả: có "CABLE Input (VB-Audio Virtual Cable)" và "CABLE Output (VB-Audio Virtual Cable)" → tìm thấy, trả tên hai đầu; chỉ có đầu phát hay không có cáp → không tìm thấy; đọc danh sách lỗi → trạng thái lỗi chữ cố định. Chỉ `devices()` được gọi, không gì khác trên bản giả.
- **AC-010** (U4: state frontend) Hàm thuần của ô key (`ui/src/engine/keys.ts`): sau khi lưu thành công, state không còn chuỗi canary đã gõ (`JSON.stringify` của state); sau khi bị từ chối, state giữ giá trị gõ và có trạng thái "Bị từ chối" cùng chữ trợ giúp của ảnh; chuỗi che của key đã lưu là 12 dấu `•` cố định.
- **AC-011** (E9, manual) Ở replay với `--first-run`: first run trống → gõ `not-a-real-key-000000` và kiểm → key sai → gõ key khác và kiểm → sẵn sàng; và Settings › AI. Chụp bằng `danh-runbook:visual-check`, so với ảnh đã duyệt cùng màn, trạng thái, theme (1280 và 960, sáng và tối). Trạng thái chưa có ảnh ("Chưa có" cáp, badge "Đã lưu", ô AI có key) liệt kê ở Ảnh chờ duyệt.
- **AC-012** (manual, Buổi kiểm, Danh) App thật: dán key Soniox thật, kiểm hợp lệ, lưu; bản Python đọc được key đó; key sai bị từ chối và key cũ còn nguyên; Credential Manager chỉ có các mục `MeetingTranslator/<TÊN>`; log JSONL và stderr của lần chạy không có key.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-engine/tests/key_check.rs › soniox_key_check_against_a_fake_server | `cargo test -p mt-engine --test key_check` |
| AC-002 | crates/mt-engine/tests/key_check.rs › provider_key_checks_use_each_providers_list_endpoint_and_header | `cargo test -p mt-engine --test key_check` |
| AC-003 | apps/desktop/src-tauri/tests/keys.rs › key_check_saves_only_an_accepted_key | `cargo test -p mt-desktop --test keys` |
| AC-004 | apps/desktop/src-tauri/tests/keys_leak.rs › a_canary_key_never_reaches_results_events_logs_or_debug | `cargo test -p mt-desktop --test keys_leak` |
| AC-005 | apps/desktop/src-tauri/tests/keys.rs › key_check_refuses_bad_input_before_any_call | `cargo test -p mt-desktop --test keys` |
| AC-006 | apps/desktop/src-tauri/tests/keys.rs › key_status_shows_presence_never_the_value | `cargo test -p mt-desktop --test keys` |
| AC-007 | apps/desktop/src-tauri/tests/keys.rs › start_up_keys_follow_env_then_store | `cargo test -p mt-desktop --test keys` |
| AC-008 | apps/desktop/src-tauri/tests/keys.rs › a_saved_key_wins_for_this_run | `cargo test -p mt-desktop --test keys` |
| AC-009 | apps/desktop/src-tauri/tests/cable.rs › cable_status_from_the_device_list | `cargo test -p mt-desktop --test cable` |
| AC-010 | ui/tests/keys.test.mjs › key field state | `node --test ui/tests/keys.test.mjs` |
| AC-011 | manual | Ảnh chụp ở replay so với ảnh đã duyệt (E9) là việc nhìn; skill `danh-runbook:visual-check` chụp, kết quả ghi trong `## Review` |
| AC-012 | manual | Cần key Soniox thật, Credential Manager thật và bản Python trên máy Danh; E8 cấm agent gọi API thật. Nợ ở Buổi kiểm qua UI |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `ui/README.md` (cờ `--first-run`, đoạn API key); `docs/user-guide.md` tả app Python đang phát hành, app Rust chưa đóng gói (E4), nên chưa đổi
- [x] Screenshots of every window a UI change touches — 32 ảnh trong `.sdlc/state/2026-12-09-m-key-entry/ui/` (first run, Settings › AI), xem `## Review`
- [x] build.bat still builds when dependencies, imports or assets change — không áp dụng: không đổi phụ thuộc, import hay asset của bản Python
- [x] User guide notes any new meeting data sent to a third party — không áp dụng: lần kiểm key chỉ gửi key tới chính dịch vụ của nó (lời gọi danh sách), không gửi dữ liệu họp

## Must never break

- Không giá trị key nào (thật hay canary) bị in, ghi log, đưa vào sự kiện, thông báo lỗi, `Debug`, panic, file, ảnh chụp hay URL. Test chỉ dùng giá trị giả.
- Không test nào đọc `.env` thật, gọi API thật, hay đọc, ghi, xoá mục của sáu tên key thật trong Credential Manager; test của U4 chỉ dùng `FakeKeyStore` (test thật của kho là của C26).
- Key bị từ chối hay không kiểm được không bao giờ ghi đè key đang lưu.
- Mục key app ghi là đúng mục `WinKeyStore` (C26) ghi, nên bản Python đọc được; không đổi nơi lưu hay cách lưu.
- Thứ tự F-52 lúc start-up: biến đã có trong môi trường (`.env`) thắng kho.
- Replay không đọc `.env`, kho bí mật thật, thiết bị thật hay mạng (U1, E8).
- App không cài logger nào in payload IPC của Tauri; webview không `console.*` giá trị key.
- `mt-cli` đọc `.env` như trước sau khi parser chuyển sang `mt-core` (test hiện có của `apps/cli` không đổi).
- Không đổi settings.json, hợp đồng sự kiện (Q2) hay golden; không crate hay gói mới (E5, Q5).

## Failure modes

- Bí mật lọt ra (lỗi, log, sự kiện, state frontend) → AC-004, AC-005, AC-010, must-never-break dòng 1.
- Key sai ghi đè key đúng → AC-003, must-never-break dòng 3.
- Mạng hỏng, server chậm, 5xx, 429 → AC-001, AC-003 (không kiểm được, không lưu).
- Đầu vào không tin được (dán NUL, chuỗi rất dài, khoảng trắng) → AC-005.
- URL ghi đè (`*_BASE_URL`) chứa token, lọt vào thông báo lỗi → lỗi chữ cố định, AC-004.
- Hai lệnh `key_check` cùng lúc cho một tên → `KeyRing` và `WinKeyStore` có khoá; lần ghi sau thắng, như hai lần lưu ở Python. Không AC riêng; review kiểm.
- Kho không hỗ trợ hay lỗi lúc start-up → AC-007 (app vẫn chạy, chỉ thiếu key).
- Hai app (Python và Rust) lưu cùng lúc → ticket S-003 của C26, ngoài phạm vi.
- Tắt app giữa lúc ghi → `CredWriteW` ghi nguyên mục; không có gì của U4 ghi dở.

## Out of scope

- Lệnh phiên, ánh xạ lỗi "key bị từ chối" của phiên sang màn chính (U2).
- Lưu lựa chọn nhà cung cấp AI và hai công tắc AI vào settings (U5); cửa sổ Settings riêng trong app (U5).
- Xoá key từ UI; gợi ý `.env` đang che key đã lưu; mở trang tải cáp bằng trình duyệt (cần plugin `shell`, E5 cấm); cài cáp.
- Cáp thứ hai cho Nghe "Qua cáp ảo" (installer kiểm, first run chỉ kiểm cáp của chiều Nói như ảnh).
- Installer, bundle, ký số (E4); macOS.
- Xoá key khỏi bộ nhớ sau dùng (`zeroize`).

## Review

Hai vòng (tối đa 2), opus: Security + Code + UI. Báo cáo trong `.sdlc/.work/findings/2026-12-09-m-key-entry/`.

- Vòng 1: Security PASS (S-1 cao chưa xác nhận: 2xx coi là hợp lệ; S-2, S-3, S-4 thấp). Code FAIL: CR-1 Gemini 400 bị coi là từ chối dù là lỗi vùng; CR-2 key có ký tự không đi được trong header bị báo "dịch vụ không nhận"; CR-3 bước 1 first run không thấy key lưu ở Settings; CR-4 ô AI không báo đã lưu; CR-5 `start_up` lặp `load_into_env`. UI FAIL: M1 câu trả lời của lần kiểm cũ đè lên chữ mới gõ; M2 focus rơi về body; M3 nhãn "API key" lặp; M4 (= CR-4); M5 `role="alert"` thêm cùng lúc với chữ; M6; L1–L5.
- Sửa (test trước: `crates/mt-engine/tests/key_check_review.rs`, `apps/desktop/src-tauri/tests/keys_review.rs`, `ui/tests/keys-review.test.mjs`): CR-1 Gemini 400 chỉ là từ chối khi thân lỗi nói `API_KEY_INVALID`; CR-2 `Keys::check` trả `BAD_KEY` cho mọi key không phải ASCII nhìn thấy được, trước khi gọi mạng; CR-3 `stepDone` và first run đọc lại `key_status` khi được focus; CR-4/M4 chữ "Đã kiểm tra và lưu key vào Windows Credential Manager."; M1 ô key không nhận gõ khi đang kiểm; M2 focus sang "Bắt đầu dùng" / về nút "Đổi key"; M3 nhãn "Key mới"; M5 vùng `aria-live` luôn có; L5 "Nhập key" khi chưa có key; CR-5 ghi lý do trong `knowledge/decisions/2026-12-credential-storage.md`; S-4 test redirect sang host khác không nhận request; S-1 đóng theo tài liệu Soniox (`GET /v1/models` bắt buộc Bearer, 401 khi sai), còn AC-012 bằng tay. L4 ghi ở Deviations.
- Vòng 2: Code + Security PASS, UI PASS; chỉ còn mục thấp.
- Kiểm phụ thuộc: `npm --prefix ui audit --omit=dev` 0 lỗ hổng; `cargo audit` không cài trên máy, chưa chạy. Không crate hay gói mới.

Ticket (thấp, chưa sửa):
- S-2 hai `key_check` cùng tên từ hai cửa sổ lưu theo thứ tự trả lời, không theo thứ tự gửi.
- S-3 desktop nạp mọi biến của hai `.env` (cả biến WebView2 đọc); nên có danh sách cho phép ở `start_up` của desktop.
- UI M6 `key_status` lỗi IPC thì main bỏ qua first run không báo; L1 kiểm cáp tự động không hiện gì khi đang chạy; L2 lỗi IPC `String(e)` có thể là chữ tiếng Anh; L3 chuỗi class "tắt mà focus được" lặp năm chỗ.
- R2-1 kiểm cáp tự động theo view key đọc lại, không theo `stepDone`; R2-2 đọc thân 400 của Gemini không giới hạn cỡ hay tổng thời gian; R2-3 / N2 nhóm Soniox kéo focus về "Đổi key" dù người dùng đã đi chỗ khác; R2-4 `check_soniox`/`check_provider` của engine vẫn trả `Rejected` cho key không vào được header (app không còn tới đường này); N1 badge "Hợp lệ" ở Settings không được đọc lên; N3 vùng polite đọc lại chữ trợ giúp mặc định ở phím đầu sau khi bị từ chối.

E9 (AC-011, ảnh trong `.sdlc/state/2026-12-09-m-key-entry/ui/`, replay, 1280 và 960, sáng và tối):
- First run trống, key sai, sẵn sàng: khớp ảnh đã duyệt (`2026-12-03-l-ui-v2-design`), chỉ khác khử răng cưa chữ trong thẻ; ô key sai có vòng focus.
- Settings › AI: khớp ảnh U5 hiện hành cộng nhóm Soniox và ô API key đúng chỗ ảnh gốc đặt.
- Ảnh chờ duyệt (trạng thái mới, dựng từ component và token có sẵn): `settings-ai-saved-*` (badge "Đã lưu"), `settings-ai-change-key-*` ("Đổi key" mở, nhãn "Key mới"), `settings-ai-key-invalid-*`, `settings-ai-ai-saved-*` (ô AI đã lưu, chữ che và chữ đã lưu).
- Chưa chụp được ở replay: cáp "Chưa có" và lỗi đọc thiết bị, chữ "không kiểm được" (lỗi mạng), trạng thái "Đang kiểm tra…".

Manual chưa làm: AC-012 (Buổi kiểm, Danh: key Soniox thật, Credential Manager thật, bản Python đọc được key).

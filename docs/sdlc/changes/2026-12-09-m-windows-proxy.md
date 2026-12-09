# U0 · Proxy cài trong Windows cho nhà cung cấp AI và client WebSocket

## Why

**Request (verbatim):** Cho các lời gọi HTTPS của `mt_engine::llm` dùng proxy cài trong Windows như `urllib` của bản Python, bằng cách tự đọc registry qua crate `windows`. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-c-ui.md, change U0, E1, E2; handoff/loi-rust.md "Quy tắc chung"; báo cáo đợt A2 mục 10 (finding C1, R2-1).
Phạm vi:
- Đọc `urllib.request.getproxies()` của Python trên Windows (biến môi trường trước, rồi `getproxies_registry`) và `proxy_bypass_registry`; port đúng thứ tự ưu tiên, cách tách `ProxyServer` (một giá trị cho mọi giao thức, hoặc dạng `http=...;https=...`), `ProxyEnable`, và `ProxyOverride` (gồm `<local>`).
- Phần phân tích là hàm thuần nhận giá trị registry và biến môi trường; có golden so với Python cho bảng case (một proxy chung, theo giao thức, có và không có scheme, bypass có ký tự đại diện, `<local>`, proxy tắt, giá trị rỗng).
- Phần đọc registry trên Windows tách riêng sau một trait, test bằng bản giả.
- Client Soniox và OpenAI realtime: đọc bản Python tại tag xem thư viện websocket có dùng proxy không. Python dùng thì port cùng cách; Python bỏ qua thì giữ bỏ qua và ghi ticket Q8.
- E2: ghi điểm lệch "thông báo lỗi giấu URL" của C31 vào danh sách lệch đã duyệt của parity, có ngày và người duyệt.
Bằng chứng: golden phân tích proxy; test với server giả đóng vai proxy cho thấy lời gọi đi qua proxy khi registry giả bật và đi thẳng khi host nằm trong bypass; test SEC-001 vẫn đạt (key không vào log, kể cả header `Proxy-Authorization` nếu có).
Không bao giờ: thêm `windows-registry` hay tính năng `system-proxy`; ghi vào registry thật; gọi API thật.
Dừng và hỏi: nếu proxy có xác thực cần nơi lưu mật khẩu.

Spec: `meeting-translator-spec@5e57783:handoff/dot-c-ui.md` (U0, E1, E2, E8, E11), `meeting-translator-spec@5e57783:handoff/loi-rust.md` (Quy tắc chung, Q5, Q8), `.sdlc/.work/bao-cao-dot-a2.md` mục 10 và `docs/sdlc/changes/2026-12-06-m-llm-providers.md` (finding C1, R2-1).

Người dùng ở công ty thường đi Internet qua proxy cài trong Windows (Settings › Network › Proxy, tức registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`). Bản Python đi qua proxy đó; bản Rust hiện không đọc registry (reqwest chỉ đọc biến môi trường, theo luật của hyper-util chứ không theo `urllib`), nên trên máy như vậy tóm tắt và dịch AI (C32) sẽ không kết nối được. E1: Danh chốt tự đọc registry bằng crate `windows` đã có. Trước C32 vì C32 là change đầu tiên gọi `mt_engine::llm` thật.

**Đọc bản Python tại tag (kết quả Define).** Bản Python có **ba** cách chọn proxy, đều xuất phát từ `urllib.request.getproxies()` (Python 3.12.10, môi trường build của bản phát hành):

1. `mt/llm.py` (OpenAI, Gemini, DeepSeek, OpenRouter) gọi `urllib.request.urlopen`: `ProxyHandler(getproxies())` dựng **một lần** cho cả tiến trình ở lần `urlopen` đầu (`_opener` toàn cục); mỗi yêu cầu xét `proxy_bypass(req.host)` (đọc lại môi trường hoặc registry mỗi lần). Với đích `https`, mọi loại proxy (kể cả `socks4://` sinh từ `socks=` của registry) đều thành tunnel `CONNECT` thường tới `host:port` của proxy; `Proxy-authorization: Basic` chỉ khi URL proxy có cả user lẫn password.
2. Anthropic (`llm.anthropic_chat`, `summary._anthropic`) đi qua SDK `anthropic` 2.15 (httpx2 2.17): `get_environment_proxies()` lấy `getproxies()` rồi dựng mount `http://`, `https://`, `all://` và mount bỏ qua từ khoá `no` (biến `NO_PROXY`), chọn mount theo `URLPattern`. **`ProxyOverride` của registry không được dùng.** `socks4://` làm SDK ném `ValueError` khi dựng client; `socks5://` ném `ImportError` (máy build không có `socksio`).
3. `websockets` 17.4 (`requirements.txt` ghi `websockets>=14`; proxy có từ 15.0) dùng proxy mặc định ở `connect()` mà `mt/soniox.py` (STT, TTS) và `mt/openai_rt.py` gọi: `get_proxy` xét `proxy_bypass("host:port")`, rồi lấy `getproxies()` theo thứ tự `wss`, `socks`, `https` (đích `wss`) hoặc `ws`, `socks`, `https`, `http` (đích `ws`); proxy HTTP thì gửi `CONNECT host:port HTTP/1.1` kèm `Host`, `User-Agent` và `Proxy-Authorization` nếu có, trả lời ngoài 2xx là `proxy rejected connection: HTTP <code>`; proxy SOCKS cần `python-socks` (máy build không có) nên lỗi `ImportError`; scheme lạ là `InvalidProxy`.

Vì Python dùng proxy cho WebSocket, change này port cả phía WebSocket (theo dòng "Python dùng thì port cùng cách" của request); không có ticket Q8 "giữ bỏ qua".

**The user's words:** Define chạy không người (đợt C); ngày 2026-12-09 Danh trả lời câu hỏi "Approve plan" là Approve và xác nhận Q2–Q4. Proxy có xác thực trong bản Python lấy user và password **ngay trong URL proxy** (biến môi trường hay `ProxyServer`); không cần nơi lưu mật khẩu mới, nên "Dừng và hỏi" của request không kích hoạt. Các điểm cần Danh quyết nằm ở `## Open questions` của state và trong câu hỏi duyệt plan.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Phần thuần ở `mt_core::proxy` (module mới): `getproxies_environment`, `getproxies_registry`, `getproxies`, `proxy_bypass_environment`, `proxy_bypass_registry` (gồm `fnmatch` của Windows: không phân biệt hoa thường, `*`, `?`, `[...]`, `[!...]`), `proxy_bypass`, `_parse_proxy` của urllib; `get_proxy` và `parse_proxy` của websockets; `get_environment_proxies` và `URLPattern` của SDK Anthropic. Đầu vào: danh sách biến môi trường (tên, giá trị) và `Option<InternetSettings>` (ba giá trị `ProxyEnable`, `ProxyServer`, `ProxyOverride`, mỗi giá trị có thể thiếu, mang kiểu registry: DWORD, QWORD, SZ/EXPAND_SZ, MULTI_SZ, BINARY) | Đặt trong mt-engine; nhận `HashMap` | mt-core là nơi của logic thuần có golden (C06, C09). Thứ tự chèn của `dict` Python giữ bằng `Vec` theo quy tắc chung 7 |
| Giữ nguyên các chỗ Python dựa vào kiểu và lỗi: `ProxyEnable` xét theo truthiness của giá trị (`"0"` dạng chuỗi là bật); `str()` của giá trị không phải chuỗi (DWORD thành số, MULTI_SZ thành `['a', 'b']`, BINARY thành `b'...'`); một đoạn `ProxyServer` không có `=` làm dừng vòng lặp và trả về các giao thức đã đọc trước nó (bỏ bước `socks`); khoá hay giá trị thiếu thì rỗng. Trên Windows tên biến môi trường là chữ hoa (`os.environ`), nên vòng thứ hai của `getproxies_environment` (biến chữ thường) không bao giờ chạy; `REQUEST_METHOD` có mặt thì bỏ `http` | "Sửa" cho hợp lý | Quy tắc chung 1 và Q8; recurring defect "port từ tài liệu thay vì code" và "từ chối thứ Python nhận" |
| Đọc registry sau trait `mt_platform::ProxySettings` (`fn internet_settings(&self) -> Option<InternetSettings>`): bản Windows `WinProxySettings` mở `HKCU\…\Internet Settings` bằng `RegOpenKeyExW` với `KEY_QUERY_VALUE` và đọc bằng `RegQueryValueExW` (không bao giờ ghi); `NotSupported` trả `None`; bản giả `fake::FakeProxySettings` cho test. Thêm feature `Win32_System_Registry` của crate `windows` ở mt-platform | `windows-registry`; tính năng `system-proxy` của reqwest; `winreg` | E1. Đúng mẫu trait + bản Windows + bản giả của mt-platform |
| Nguồn proxy truyền vào client bằng `mt_engine::proxy::Proxies` (mới): `Proxies::system()` (mặc định: `std::env::vars_os()` đọc lúc gọi, cùng registry thật) hoặc `Proxies::fixed(vars, settings)` cho test. `llm::Ctx` thêm trường `proxies: &Proxies`; `Server` (STT), `TtsServer`, `openai_rt::Server` thêm trường `proxies: Proxies` (mặc định `system()`) | Đọc thẳng `std::env` trong client; biến toàn cục để test thay | Test không đổi được môi trường tiến trình an toàn (edition 2024, test song song); Ctx đã là chỗ tiêm môi trường của llm (C31). `Debug` của `Proxies` không in giá trị biến hay URL proxy |
| Lời gọi urllib (`llm::chat`): bảng proxy đọc **một lần cho cả tiến trình** ở lần gọi đầu khi nguồn là `system()` (như `_opener` của urllib); với `fixed` thì đọc mỗi lần; bypass luôn đọc lại. Proxy được dựng thành `reqwest::Proxy::all("http://<hostport>")` cho đích https (tunnel `CONNECT`, mọi scheme proxy, như `http.client`), forward thường cho đích http với proxy `http`; header `Proxy-Authorization` dựng bằng `custom_http_auth`, đánh dấu sensitive, chỉ khi user và password đều khác rỗng (unquote như Python). Client luôn gọi `.no_proxy()` trước, nên luật của hyper-util không còn chạy | Để reqwest tự đọc môi trường | Đúng `ProxyHandler.proxy_open`; tránh hai luật chồng nhau |
| Lời gọi Anthropic theo luật của SDK, không theo urllib: mount từ `get_environment_proxies()`, mount cụ thể nhất thắng (`URLPattern.priority`), `ProxyOverride` không áp dụng; bảng đọc mỗi lần dựng client (mỗi lời gọi) | Dùng luật urllib cho cả Anthropic | Quy tắc chung 1: hành vi lấy từ bản Python, mà bản Python gọi Anthropic qua SDK. **Danh xác nhận 2026-12-09 (Q2):** luật SDK, giữ hành vi Python (Q8) |
| WebSocket (`soniox::client::open`, dùng chung cho STT, TTS và OpenAI realtime): proxy chọn bằng `get_proxy` của websockets mỗi lần mở; proxy `http://` thì tự mở TCP tới proxy, gửi `CONNECT host:port HTTP/1.1` với `Host` (và `Proxy-Authorization` khi URL có user:password), đọc dòng trạng thái và header, 2xx thì bắt tay WebSocket (và TLS khi `wss`) qua `client_async_tls_with_config` trên tunnel đó, tất cả trong `OPEN_TIMEOUT` 10 s như `open_timeout` của Python. Không gửi `User-Agent` của Python (như C31 bỏ header mô tả client Python) | Thêm crate proxy | Không cần crate mới: tokio và tokio-tungstenite đã có |
| Proxy mà bản Rust chưa làm được thì **lỗi, không bao giờ đi thẳng**: SOCKS ở mọi client (Python cũng lỗi: thiếu `python-socks`/`socksio`, hoặc `socks4://` là scheme lạ); proxy `https://` (TLS tới chính proxy) cho WebSocket. Lỗi mang tên lớp và lời của Python khi Python cũng lỗi; với `https://` cho WebSocket (Python chạy được) là lệch. **Danh xác nhận 2026-12-09 (Q3):** báo lỗi, không bao giờ đi thẳng, không thêm dependency; ghi vào "Lệch đã duyệt" (người duyệt Danh, 2026-12-09) và ticket cho bản port đầy đủ | Đi thẳng khi không dùng được proxy; thêm `native-tls`/`tokio-native-tls` làm dependency trực tiếp | Đi thẳng bỏ qua proxy người dùng đã cài; crate ngoài Q5 phải hỏi |
| Lời lỗi trích URL proxy (urllib `proxy URL with no authority: %r`, websockets `<proxy> isn't a valid proxy: …`, httpx2 `Unknown scheme for proxy URL URL('…')`) giữ phần chữ của Python nhưng **bỏ URL** (có thể chứa password). Cùng lớp với R2-1 mà E2 đã duyệt | Chép nguyên lời Python | Recurring defect "ported error text that quotes a configured value" (high). **Danh xác nhận 2026-12-09 (Q4):** bỏ URL, giữ phần chữ; ghi vào "Lệch đã duyệt" cùng lớp R2-1 (người duyệt Danh, 2026-12-09) |
| E2: tạo mục "Lệch đã duyệt" trong `docs/parity/protocol.md` (chưa có danh sách nào trong repo hay spec), mỗi dòng: điểm lệch, change, người duyệt, ngày. Hai dòng đã có quyết định: không theo chuyển hướng (C31, Danh, 2026-12-06) và lời lỗi giấu URL ghi đè (C31 R2-1, Danh, 2026-12-09, E2). Thêm hai dòng U0 (người duyệt Danh, 2026-12-09): lời lỗi trích URL proxy bỏ URL; proxy `https://` cho WebSocket báo lỗi | Ghi vào spec repo | Spec repo không thuộc change này; `docs/parity/` là nơi bằng chứng parity của repo code |
| Dependency: không crate mới; chỉ thêm feature `Win32_System_Registry` cho `windows` 0.62.2 ở mt-platform. Test khoá lại: `Cargo.lock` không có `windows-registry`, reqwest của mt-engine không bật `system-proxy` (kiểm feature graph bằng `cargo metadata`/`Cargo.lock` như AC-010 của C31) | | E1, Q5 |
| Danh duyệt plan ngày 2026-12-09 (câu hỏi "Approve plan" → Approve) và xác nhận Q2–Q4 như đã chốt: Anthropic theo luật SDK; proxy `https://` cho WebSocket báo lỗi, không thêm dependency; lời lỗi bỏ URL proxy. Q1 đóng | | Gate duyệt plan của M risk high |
| `Proxies::default()` là rỗng (không proxy); `from_env()` và `real_deps` của desktop dùng `Proxies::system()`. Đổi API công khai: `Server`, `TtsServer`, `openai_rt::Server` thêm trường `proxies`, `llm::Ctx` thêm `proxies`; chỗ gọi trong `apps/desktop` đã cập nhật | Mặc định `system()` như plan ghi | Test nào dùng `..Server::default()` cũng không đọc proxy thật của máy |
| urllib, đích http qua proxy không phải http (Python mở lại theo scheme của proxy): bản Rust báo lỗi offline, không đi thẳng. Agent chốt theo hướng an toàn 2026-12-09 (coordinator xác nhận giữ), chờ Danh xác nhận | Đi thẳng | Không bao giờ vượt qua proxy người dùng đặt |
| `CONNECT` tới proxy cho WebSocket không gửi `User-Agent` (Python gửi của `websockets`). Agent chốt theo hướng an toàn 2026-12-09 (coordinator xác nhận giữ), chờ Danh xác nhận | Gửi `User-Agent` giống Python | Bắt tay WebSocket của bản Rust vốn không gửi header mô tả client Python |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** (U0 phạm vi 1–2) Với mỗi case của `tests/golden/proxy_cases.json`, `mt_core::proxy` cho cùng kết quả với Python 3.12 (`tests/golden/proxy.json`) cho `getproxies_environment`, `getproxies_registry`, `getproxies` và `proxy_bypass` của từng host trong case; corpus có: một proxy chung cho mọi giao thức, theo giao thức (`http=…;https=…`), có và không có scheme, `socks=`, đoạn hỏng giữa chừng, `ProxyServer` rỗng, `ProxyEnable` 0/1/chuỗi/thiếu, khoá thiếu, kiểu DWORD/SZ/MULTI_SZ/BINARY, `ProxyOverride` có `*`, `?`, `[...]`, khoảng trắng, chữ hoa, `<local>`, host có cổng, IP, biến môi trường thắng registry, `NO_PROXY` (`*`, hậu tố, dấu chấm đầu), `REQUEST_METHOD`, biến rỗng.
- **AC-002** Cùng golden, `get_proxy` và `parse_proxy` của websockets (đích `wss`/`ws`, `socks` đổi `http://` thành `socks5h://`, scheme lạ, user không password) và `get_environment_proxies` cùng mount được chọn của SDK Anthropic (đích `https`/`http`, `NO_PROXY` dạng IP, `localhost`, `*`, có `://`) khớp Python từng case.
- **AC-003** `python tests/golden_test.py` thấy `tests/golden/proxy.json` khớp đầu ra hiện tại của Python, sinh lại dưới nhãn đã ghi chỉ thêm case; corpus có trường lạ, id lặp hay case không chạy thì bị từ chối.
- **AC-004** `WinProxySettings` đọc ba giá trị của `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` đúng kiểu và nội dung mà `reg.exe query` (chỉ đọc) in ra trên máy chạy test; mở khoá chỉ với quyền đọc; giá trị thiếu là `None`. Ngoài Windows: SKIP.
- **AC-005** Với registry giả bật và `ProxyServer` trỏ tới proxy giả trên 127.0.0.1, `llm::chat` gửi yêu cầu qua proxy giả (forward cho đích http, `CONNECT api.openai.com:443` cho địa chỉ mặc định), và đi thẳng tới server giả khi host khớp `ProxyOverride`; registry tắt thì đi thẳng; biến `HTTPS_PROXY`/`HTTP_PROXY` có mặt thì registry bị bỏ qua như Python.
- **AC-006** `anthropic_chat` và `anthropic_stream` chọn proxy theo luật SDK: đi qua proxy giả khi registry giả bật kể cả host nằm trong `ProxyOverride`, đi thẳng khi host khớp `NO_PROXY`; `socks4://` cho lỗi `ValueError` với lời không chứa URL.
- **AC-007** Mở WebSocket STT, TTS và OpenAI realtime khi registry giả bật: proxy giả nhận `CONNECT host:port HTTP/1.1` với `Host`, trả 200 rồi chuyển tiếp, và phiên chạy như khi đi thẳng; proxy trả 403 cho lỗi `proxy rejected connection: HTTP 403`; host trong `ProxyOverride` thì đi thẳng; proxy SOCKS hay `https://` thì lỗi và server giả không nhận kết nối trực tiếp nào.
- **AC-008** URL proxy có `user:password`: proxy giả nhận `Proxy-Authorization: Basic <base64(user:password)>` (đã unquote) ở `CONNECT` và ở yêu cầu forward; không gửi khi thiếu user hoặc password; server đích không bao giờ nhận header đó.
- **AC-009** SEC-001: với key giả và password proxy giả, qua đi thẳng, qua proxy, proxy từ chối, proxy hỏng và URL proxy sai, không bản ghi log nào (mọi target ở `Trace`), lời lỗi, `Debug` của kiểu công khai (`Proxies`, `InternetSettings`, `Server`, `TtsServer`, `Ctx`) hay dòng usage chứa key hoặc password ở dạng thường, base64 hay hex.
- **AC-010** `Cargo.lock` không có gói `windows-registry`; reqwest của mt-engine không bật `system-proxy`; mt-platform bật `Win32_System_Registry` của `windows`.
- **AC-011** (E2) `docs/parity/protocol.md` có mục "Lệch đã duyệt" liệt kê "lời lỗi giấu URL ghi đè" (C31 R2-1, Danh, 2026-12-09) và "không theo chuyển hướng" (C31, Danh, 2026-12-06), cùng hai dòng U0 "lời lỗi trích URL proxy bỏ URL" và "proxy `https://` cho WebSocket báo lỗi" (Danh, 2026-12-09), mỗi dòng có ngày và người duyệt.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_proxy.rs › urllib_matches_python | `cargo test -p mt-core --test golden_proxy urllib_matches_python` |
| AC-002 | crates/mt-core/tests/golden_proxy.rs › websockets_and_sdk_match_python | `cargo test -p mt-core --test golden_proxy websockets_and_sdk_match_python` |
| AC-003 | tests/golden_test.py › test_proxy_golden_matches_python_and_only_adds, test_proxy_corpus_covers_the_cases_and_refuses_bad_ones | `python tests/golden_test.py proxy` |
| AC-004 | crates/mt-platform/tests/proxy_settings_windows.rs › reads_internet_settings_like_reg_query | `cargo test -p mt-platform --test proxy_settings_windows` |
| AC-005 | crates/mt-engine/tests/llm_proxy.rs › chat_goes_through_the_registry_proxy_unless_bypassed | `cargo test -p mt-engine --test llm_proxy chat_goes_through` |
| AC-006 | crates/mt-engine/tests/llm_proxy.rs › anthropic_follows_the_sdk_rules | `cargo test -p mt-engine --test llm_proxy anthropic_follows` |
| AC-007 | crates/mt-engine/tests/ws_proxy.rs › websockets_tunnel_through_the_proxy | `cargo test -p mt-engine --test ws_proxy` |
| AC-008 | crates/mt-engine/tests/llm_proxy.rs › proxy_credentials_go_only_to_the_proxy | `cargo test -p mt-engine --test llm_proxy proxy_credentials` |
| AC-009 | crates/mt-engine/tests/proxy_key_not_logged.rs › no_key_or_proxy_password_leaks | `cargo test -p mt-engine --test proxy_key_not_logged` |
| AC-010 | crates/mt-engine/tests/proxy_deps.rs › no_windows_registry_or_system_proxy | `cargo test -p mt-engine --test proxy_deps` |
| AC-011 | manual | Tài liệu; kiểm trong Review bằng cách đọc mục "Lệch đã duyệt" |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — `docs/user-guide.md`, Engine details and limitations: một dòng về proxy
- [x] Screenshots of every window a UI change touches — n/a: không màn nào đổi (UI review vòng 1 PASS, chỉ `real_deps` đổi)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: không đổi Python, import hay asset; Rust không thêm crate
- [x] User guide notes any new meeting data sent to a third party — n/a: không có dữ liệu họp mới; proxy do người dùng tự đặt

## Must never break

- Không bao giờ ghi vào registry thật; bản Windows chỉ mở khoá với quyền đọc.
- Key API và password proxy không vào log, lời lỗi, `Debug` hay `usage.jsonl` (SEC-001, A2-3).
- Proxy đã cài mà không dùng được thì lời gọi lỗi, không đi thẳng.
- Không theo chuyển hướng (C31, đã duyệt) vẫn giữ khi đi qua proxy.
- Golden đã merge không đổi đầu ra; `llm.json` và các golden giao thức chạy với nguồn proxy rỗng nên kết quả như trước.
- Máy không cài proxy (registry tắt, không biến `*_PROXY`): mọi client đi thẳng như trước change.

## Failure modes

- Dữ liệu registry hỏng hay kiểu lạ (chuỗi ở `ProxyEnable`, MULTI_SZ, BINARY, đoạn thiếu `=`) → AC-001.
- Đầu vào không tin được (URL proxy có user:password, URL sai) đi vào lời lỗi → AC-009, quyết định "bỏ URL".
- Proxy treo hay từ chối → AC-007 (trong `OPEN_TIMEOUT`), AC-005 (timeout của lời gọi).
- Test chạy song song: nguồn proxy tiêm qua `Proxies::fixed`, không đổi môi trường tiến trình → mọi test mới.
- Máy chạy test có proxy thật cài trong registry: các test giao thức cũ dựng `Server`/`Ctx` với nguồn rỗng → must-never-break.

## Out of scope

- SOCKS cho bất kỳ client nào (bản Python cũng không chạy được trên máy build), PAC/`AutoConfigURL` và WPAD (Python không đọc).
- Proxy `https://` (TLS tới chính proxy) cho WebSocket: báo lỗi, không thêm dependency (chốt hướng an toàn 2026-12-09); ticket cho bản port đầy đủ.
- Đổi hành vi bản Python; lưu mật khẩu proxy ở nơi mới (không cần: nằm trong URL proxy).

## Review

Risk high nên có security review và code review. Diff chạm `apps/desktop/**`, nên UI review cũng chạy. Tất cả reviewer chạy trên opus. Báo cáo ở `.sdlc/.work/findings/2026-12-09-m-windows-proxy/`.

**Vòng 1.**
- Security: FAIL (S1, S2), `security-r1.md`.
- Code: FAIL (H1, M1, M2), `code-r1.md`.
- UI: PASS, không có thay đổi nhìn thấy nên không chụp ảnh, `ui-r1.md`.

| ID | Mức | Nội dung | Xử lý |
|---|---|---|---|
| S1, M3 | high | Lời lỗi trích port hay host, nên lộ một phần mật khẩu proxy khi mật khẩu có `/`, `?`, `#` hoặc URL không có host | Sửa: bỏ giá trị trích (`Port could not be cast to integer value`, `Invalid port`). Golden chuẩn hoá lời của Python theo cùng cách. AC-009 thêm các dạng mật khẩu này |
| S2, H1 | high | `expect("a bracket")` panic khi mật khẩu có `[ ]` | Sửa: `check_bracketed_netloc` làm theo CPython, lời lỗi không trích host. Thêm case vào corpus |
| M1 | medium | Proxy không ghi port: `chat` nối cổng 80, Python nối 443 với đích https | Sửa: `http_client_address` (theo `_get_hostport` của http.client). Golden ghi thêm `connect` |
| M2 | medium | Test CLI đọc proxy thật của máy qua `from_env()` | Sửa: xoá biến `*_PROXY` và đặt `NO_PROXY=*` trong ba harness |
| L1 | low | Đọc trả lời CONNECT lỏng hơn websockets | Sửa: `connect_answer` dùng luật của `Response.parse(proxy=True)`. EOF hay lỗi đọc cho InvalidProxyMessage, TTS coi là Fatal |
| S5, L2 | low | fnmatch chậm theo cấp số mũ | Sửa: matcher lặp. Thêm case nhiều dấu sao |
| S4, L5 | low | Giá trị registry lớn lên giữa hai lần đọc thì bị coi như không có | Sửa: thử lại khi gặp ERROR_MORE_DATA. MULTI_SZ dừng ở chuỗi rỗng đầu tiên, giống CPython |
| L3 | low | Hai lệch chưa ghi (không gửi `User-Agent` khi CONNECT; urllib, đích http qua proxy khác http thì báo offline) | Agent chốt theo hướng an toàn 2026-12-09, coordinator xác nhận giữ, chờ Danh xác nhận. Ghi ở Decisions và `docs/parity/protocol.md` |
| L8 | low | User guide chưa nói về proxy | Sửa: thêm một dòng ở `docs/user-guide.md` |
| S3 | low | Tên user proxy hiện trong `scheme X isn't supported` (lời của Python, mật khẩu không lọt vào) | Ticket |
| L4 | low | `FakeProxySettings` chưa dùng (đây là surface plan đã nêu) | Ticket |
| L6 | low | Các khe nhỏ của parser: IDNA, IPvFuture trong websockets, `;params` | Ticket |
| L7 | low (test gap) | Chưa test wss qua tunnel (cần server TLS giả) | Ticket |

**Vòng 2 (vòng kiểm cuối).**
- Security: PASS (`security-r2.md`).
- Code: PASS (`code-r2.md`). Mọi sửa của vòng 1 đúng. Ba mục mới:
  - **N1 (medium):** dòng trong user guide nói sai về Anthropic. Đã sửa: Anthropic dùng cùng proxy, nhưng không theo danh sách bỏ qua của Windows, chỉ theo `NO_PROXY`.
  - **N2 (low):** dòng Q4 trong "Lệch đã duyệt" chưa liệt kê ba lời đã rút gọn. Đã thêm.
  - **N3 (low):** `http_client_address` coi các port như `" 80"`, `"+80"`, `"8_0"` hay lớn hơn 65535 là offline. Python xử lý khác, nhưng lời gọi đều hỏng và không bao giờ đi thẳng. Chấp nhận, ghi là khe đã biết.

  Sửa kèm: bỏ chỗ nhắc mã quyết định trong comment của `proxy_golden.py`.

# 2026-12-09-m-key-entry
Status: done
Process: 3
Change: docs/sdlc/changes/2026-12-09-m-key-entry.md   (this feature's record for people)
Track: M   (sized up because: —; footprint: 24 files)
Risk: high   (secrets: API keys to Credential Manager)
Top model: opus   (fable only if the user chose it)
Commands: test: `python tests/mock_test.py && python tests/pace_test.py && python tests/app_test.py && python tests/golden_test.py && node --test "ui/tests/*.test.mjs" && npm --prefix ui run build && cargo test --workspace`
Started: 2026-12-09
Base: 324bda9
Owner: danh.nguyen@bigin.vn
Tool: claude-code
Verified: 357389f tree abaa29b57e80ca5aff0d7f409a9dc524c007f9dc
Current: Stage 4 – Ship

## Stages
- [x] 1 Define   — the change file, the plan sections below
- [x] 2 Build
- [x] 3 Review   — the change file's ## Review
- [ ] 4 Ship     — PR: (Learn: knowledge, recurring-defects.md)

## How the build runs
inline, this session; one part

## Handoff
- E7: plan only, parked at go-ahead; nothing built until Danh approves
- U2 (main window, session commands) is in flight on another branch: whoever merges second rebases; U2's session start must read the key from KeyRing::get, not std::env
- C26 tickets to honour: S-004 (key screen refuses NUL itself), CR-3 (Unsupported store at start-up = no keys, not a failure)
- ApiKey (crates/mt-engine/src/api_key.rs) redacts Debug and has no Display; reuse it for every key in transit
- Soniox header pattern: crates/mt-engine/src/soniox/client.rs:584 (HeaderValue set_sensitive); providers and base URLs: crates/mt-engine/src/llm.rs:50-120
- .env parser to move: apps/cli/src/env.rs (parse, load, beside_exe); caller apps/cli/src/main.rs:261
- cable helpers: crates/mt-platform/src/device.rs:142-200 (cable_key, cable_mic, is_virtual_mic); Wasapi devices: crates/mt-platform/src/win.rs:254
- commands must be declared in apps/desktop/src-tauri/build.rs and capabilities/default.json or Tauri refuses them
- mock invalid value is 'not-a-real-key-000000' (ui/src/screens/FirstRun.tsx); replay checker rejects that prefix

## Tasks
1. **Key check client (Soniox and AI providers, list endpoints)** — AC-001 AC-002
   - Files: `crates/mt-engine/src/key_check.rs`, `crates/mt-engine/src/lib.rs`, `crates/mt-engine/tests/key_check.rs`
2. **Shared .env parser moved to mt-core (E11, no behaviour change)** — AC-007
   - Files: `crates/mt-core/src/dotenv.rs`, `crates/mt-core/src/lib.rs`, `apps/cli/src/env.rs`, `apps/cli/src/main.rs`
3. **KeyRing, start-up loading and key commands in the desktop app** — AC-003 AC-004 AC-005 AC-006 AC-007 AC-008
   - Files: `apps/desktop/src-tauri/src/keys.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/main.rs`, `apps/desktop/src-tauri/src/options.rs`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/build.rs`, `apps/desktop/src-tauri/capabilities/default.json`, `apps/desktop/src-tauri/tests/keys.rs`, `apps/desktop/src-tauri/tests/keys_leak.rs`, `apps/desktop/src-tauri/tests/options.rs`
4. **Cable status command** — AC-009
   - Files: `apps/desktop/src-tauri/src/cable.rs`, `apps/desktop/src-tauri/tests/cable.rs`
5. **Key field, first run and Settings AI wired to the commands** — AC-010 AC-011
   - Files: `ui/src/engine/keys.ts`, `ui/src/screens/FirstRun.tsx`, `ui/src/screens/Settings.tsx`, `ui/src/App.tsx`, `ui/tests/keys.test.mjs`
6. **Docs: credential decision (desktop app now loads and saves keys), ui README** — AC-007
   - Files: `knowledge/decisions/2026-12-credential-storage.md`, `ui/README.md`

## Public Surface
- command `key_status` — AC-006
- command `key_check` — AC-003
- command `cable_status` — AC-009
- config `--first-run / MT_FIRST_RUN (replay only)` — AC-011
- export `mt_engine::key_check::{check_soniox, check_provider, Verdict}` — AC-001
- export `mt_core::dotenv::{parse, load}` — AC-007
- export `mt_desktop::keys::KeyRing (get, env) for U2` — AC-008

## UI mapping
- **First run** (`ui/src/screens/FirstRun.tsx`, already built from `Card`, `Badge`, `Button`, `Input`, `Label`, `Icon` and tokens; ảnh `first-run-{empty,key-invalid,ready}`): giữ nguyên bố cục; thay `defaultValue` mock bằng ô key có kiểm soát (component dùng chung), nút "Kiểm tra" gọi `key_check`, badge bước 1 theo kết quả ("Cần nhập" outline, "Bị từ chối" destructive, "Key hợp lệ" success), bước 2 theo `cable_status` ("Chưa kiểm tra" outline, "Đã tìm thấy" success; mới: "Chưa có" outline + chữ hướng dẫn + `Button variant="outline" size="sm"` "Kiểm tra lại"), "Bắt đầu dùng" bật khi key hợp lệ, "Để sau" sang màn chính. Lúc đang kiểm: nút "Kiểm tra" `disabled` với `Icon` loading như các nút khác (không thêm thành phần).
- **Settings › AI** (`ui/src/screens/Settings.tsx` mục `ai`; ảnh `settings-ai`): nhóm Soniox giữ `Row` + `Badge` + `Button` "Đổi key"; badge mới "Đã lưu" (`variant="outline"`) và "Chưa có" (`variant="outline"`, chữ destructive như "Cần nhập"); "Đổi key" mở ô key dùng chung ngay dưới `Row`. Nhóm Trợ lý AI giữ `Pick` + ô key + "Kiểm tra"; placeholder khi có key: chuỗi che 12 `•` + " đã lưu".
- **Ô key dùng chung**: chỉ ghép `Input type=password` + nút mắt `Button ghost icon-sm` + `Button` "Kiểm tra" + `p.text-meta` trợ giúp như FirstRun đang có; không thành phần hay token mới.
- Ảnh chờ duyệt (E9): bước 2 "Chưa có"; badge "Đã lưu" và "Chưa có" ở Settings › AI; ô AI có key đã lưu; lỗi "không kiểm được" (chữ `text-destructive` như key sai).

## Test lock
- `apps/desktop/src-tauri/tests/cable.rs` sha256:21fddd3a878c0ddab21a44d81a471731b3e3fe9d77eb93737f5a40ff733d62d9
- `apps/desktop/src-tauri/tests/keys.rs` sha256:381b712afd71fcd273af22d8a894555a5603182f733a8a4a0e839e53ea12918b
- `apps/desktop/src-tauri/tests/keys_leak.rs` sha256:a61efacf2aa1b53bd73068193a7c9276571ed8a2eedd81d415a49d4021a054f3
- `crates/mt-engine/tests/key_check.rs` sha256:d6a74e69c67a34dc4cc97847a6c2fcc2700a4658b126797aca87bd998f70998c
- `ui/tests/keys.test.mjs` sha256:a40a0d6d3d2c61d85e324530dd9e36e6884b6b7c8545e15580fd0f49fa451a87

## Gate log
- 2026-12-09 Define done; parked at go-ahead (E7, high-risk M): waiting for Danh's Approve plan; nothing built, no test/lint/build run (U2 building on the main checkout)
- 2026-12-10 Stage 1: pass — Danh duyệt plan (Approve, 2026-12-10, qua coordinator): Q1–Q4 theo đề xuất; E7 được Danh bỏ, build U4
- 2026-12-10 Stage 2: pass
- 2026-12-10 review: ran security, code, ui (Risk high; Public Surface not none, >5 source files; diff touches ui/** and apps/desktop/**), headless run: took the recommendation (coordinator brief: security + code + UI, opus)
- 2026-12-10 Stage 3: fail — review r1: fix UI M1-M5, L4, L5; code CR1 (Gemini 400 only with API_KEY_INVALID), CR2, CR3, CR4, CR5 doc; security S-4 test
- 2026-12-10 Stage 2: pass
- 2026-12-10 Stage 3: pass
- 2026-12-10 ship: commit 5df8109 pushed; PR #58 ready, title set; not merged

## Deviations
- 2026-12-10 Base What: 5613d38 → 324bda9 (merge-base với origin/main). Why: merge origin/main ở ac0521d; Danh duyệt qua Trust anchor 2026-12-10. Effect: diff của U4 chỉ còn phần của U4.
- 2026-12-10 test-change crates/mt-engine/tests/key_check.rs What: cổng đóng nhận cả Unreachable(Connect) lẫn Unreachable(Timeout); lần gọi chặn check() chạy bằng spawn_blocking thay vì std::thread. Why: Windows thử lại kết nối bị từ chối khoảng 2 s nên quá timeout 400 ms của test; thread riêng làm runtime current_thread của test đứng nên server giả không trả lời. Effect: AC-001 vẫn đòi 'không kiểm được' cho cổng đóng; không bớt assert nào khác.
- 2026-12-10 task 1 crates/mt-engine/src/key_check.rs, crates/mt-engine/src/llm.rs, crates/mt-engine/src/llm/anthropic.rs What: check_soniox/check_provider nhận Ctx (env, clock, proxies) như các lời gọi AI; thêm hàm chặn check(name, key, ctx) tự dựng runtime như summary, enum Why (timeout, connect, HTTP <mã>, proxy) và hằng SONIOX_MODELS_URL, TIMEOUT. llm.rs tách phần chọn proxy của attempt thành urllib_via (pub(crate)), client/Via/sensitive thành pub(crate); anthropic.rs mở DEFAULT_BASE, VERSION, sdk_proxy cho crate. Anthropic kiểm ở <ANTHROPIC_BASE_URL hoặc https://api.anthropic.com>/v1/models qua proxy kiểu SDK. Gemini 400 cũng là bị từ chối. Why: dùng đúng base URL, proxy U0 (Proxies) và header nhạy cảm như lời gọi thật; Gemini trả 400 API_KEY_INVALID cho key sai. Effect: không đổi hành vi lời gọi AI (attempt chỉ gọi hàm tách ra, test llm/golden giữ nguyên); E11: chỉ thêm hàm và đổi tầm nhìn trong crate.
- 2026-12-10 task 2 crates/mt-core/src/dotenv.rs, apps/cli/src/env.rs, apps/cli/src/main.rs What: thêm mt_core::dotenv::read (đọc file, không có file là rỗng) để app desktop điền môi trường qua closure; load gọi read. apps/cli/src/env.rs giữ beside_exe và pub use mt_core::dotenv::load, nên apps/cli/src/main.rs không phải sửa. Test đơn vị của parser chuyển theo sang mt-core. Why: start_up cần đọc cặp mà không set_var trực tiếp (test với môi trường giả). Effect: mt-cli đọc .env như trước.
- 2026-12-10 task 3 apps/desktop/src-tauri/src/live.rs, apps/desktop/src-tauri/src/lib.rs, apps/desktop/src-tauri/capabilities/settings.json, apps/desktop/src-tauri/tests/commands.rs, apps/desktop/src-tauri/tests/lines.rs, apps/desktop/src-tauri/tests/live.rs What: bỏ live::key_from_env (live.rs:64 đọc std::env); real_deps nhận KeyRing và key của phiên Soniox đọc KeyRing::get lúc Bắt đầu; Ai của app ở real dùng KeyRing::env_over; key_status trả KeysView { first_run, keys }; lib.rs thêm keys_for, real_store, state Cable(audio); replay không có --first-run có sẵn một key Soniox giả trong FakeKeyStore; capability settings cho cửa sổ Cài đặt key_status, key_check; ba file test của U1/U2/U6 chỉ thêm first_run: false vào literal Options. Why: main mới (U2) đọc key bằng std::env lúc bắt đầu phiên; Settings là cửa sổ riêng (U5) có capability riêng; Options có trường mới. Effect: key vừa lưu có hiệu lực ngay cho phiên và AI; không đổi hành vi khác.
- 2026-12-10 task 4 apps/desktop/src-tauri/src/cable.rs What: CableStatus là enum có tag state (found{play,record}, missing, error{message}); lệnh cable_status đọc state Cable giữ AudioCapture của deps. Why: deps bị Live giữ; Cable là bản sao Arc trước khi Live nhận deps. Effect: như plan.
- 2026-12-10 task 5 ui/src/screens/SettingsWindow.tsx, ui/src/engine/source.ts, ui/src/screens/Settings.tsx What: Settings › AI là cửa sổ U5 (SettingsWindow.tsx) chứ không phải route Settings.tsx (không sửa): thêm prop aiKeySlot(provider) đặt ô key AI ngay dưới hàng Nhà cung cấp, keySlot là nhóm Soniox ở đầu trang như ảnh; SonioxKeyGroup và AiKeyField ở SettingsWindow.tsx; KeyInput và useKeyField ở FirstRun.tsx (FirstRunScreen của route vẽ bằng cùng FirstRun); hook useEngineKeys, useEngineCable ở source.ts; cửa sổ Cài đặt đọc lại key_status khi mở trang AI hay khi được focus. Why: main mới (U5) có cửa sổ Cài đặt thật với keySlot; ô key AI trong ảnh nằm trong nhóm Trợ lý AI. Effect: route duyệt giữ nguyên; không thành phần hay token mới.
- 2026-12-10 public surface What: thêm export mt_engine::key_check::{check, Why, TIMEOUT, SONIOX_MODELS_URL}; mt_core::dotenv::read; mt_desktop::keys::{KeyRing (from_env, get, env_over), start_up, Keys, KeysView, KeyStatus, Checked, Checker, NetChecker, ReplayChecker, Warn, EMPTY_KEY, BAD_KEY, STORE_FAILED, MAX_KEY_BYTES, unreachable_text}; mt_desktop::cable::{Cable, CableStatus, status}; mt_desktop::real_store; command key_status trả first_run. Why: test của AC-003–AC-009 và main.rs (start_up trước khi app chạy) cần chúng. Effect: chỉ trong workspace; không crate hay gói mới.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/keys.rs, apps/desktop/src-tauri/tests/keys_leak.rs, apps/desktop/src-tauri/tests/cable.rs, crates/mt-engine/tests/key_check.rs What: keys.rs dòng 374 gọi self::warn() (biến warn che hàm warn, test không biên dịch được); key_check.rs dùng type Case cho bảng ca (clippy type_complexity); cả bốn file qua cargo fmt. Why: lỗi biên dịch của chính test và lint; không đổi ý nghĩa assert. Effect: red --at Base chạy lại cho AC-001–AC-009.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/keys.rs What: sửa sau red: cargo fmt định dạng lại; keys.rs gọi self::warn() (biến warn che hàm); key_check.rs thêm type Case (clippy) và hai sửa đã ghi ở deviation trước. Why: test không biên dịch được hoặc lint đỏ; không đổi ý nghĩa assert. Effect: red --at 324bda9 đã chạy lại, các AC vẫn đỏ không có code.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/keys_leak.rs What: sửa sau red: cargo fmt định dạng lại; keys.rs gọi self::warn() (biến warn che hàm); key_check.rs thêm type Case (clippy) và hai sửa đã ghi ở deviation trước. Why: test không biên dịch được hoặc lint đỏ; không đổi ý nghĩa assert. Effect: red --at 324bda9 đã chạy lại, các AC vẫn đỏ không có code.
- 2026-12-10 test-change apps/desktop/src-tauri/tests/cable.rs What: sửa sau red: cargo fmt định dạng lại; keys.rs gọi self::warn() (biến warn che hàm); key_check.rs thêm type Case (clippy) và hai sửa đã ghi ở deviation trước. Why: test không biên dịch được hoặc lint đỏ; không đổi ý nghĩa assert. Effect: red --at 324bda9 đã chạy lại, các AC vẫn đỏ không có code.
- 2026-12-10 test-change crates/mt-engine/tests/key_check.rs What: sửa sau red: cargo fmt định dạng lại; keys.rs gọi self::warn() (biến warn che hàm); key_check.rs thêm type Case (clippy) và hai sửa đã ghi ở deviation trước. Why: test không biên dịch được hoặc lint đỏ; không đổi ý nghĩa assert. Effect: red --at 324bda9 đã chạy lại, các AC vẫn đỏ không có code.
- 2026-12-10 apps/desktop/src-tauri/tests/shell.rs What: danh sách quyền mong đợi của capability default (thêm allow-cable-status, allow-key-check, allow-key-status) và settings (thêm allow-key-check, allow-key-status). Why: test của U1/U5 khoá đúng danh sách quyền; U4 thêm ba lệnh. Effect: vẫn kiểm không có quyền fs/shell/http.
- 2026-12-10 ui/src/engine/keys.ts What: các export MASK, Phase, Service, SONIOX, aiService, emptyField, typed, checking, answered, failed, help, keyOf, placeholder, sonioxBadge, cableView cùng các type KeyStatus, KeysView, CableStatus, KeyField. Why: module thuần mà node --test (AC-010) nạp và các màn dùng chung. Effect: nội bộ ui/, không API công khai.
- 2026-12-10 2026-12-10 test-change crates/mt-engine/tests/key_check.rs What: server giả trả 400 kèm thân lỗi API_KEY_INVALID như Gemini thật (trước: thân {"models": []}). Why: review r1 CR-1: Gemini trả 400 cả cho lỗi vùng, nên code chỉ coi 400 là key bị từ chối khi thân lỗi nói API_KEY_INVALID; thân giả cũ không giống câu trả lời thật. Effect: AC-002 vẫn đòi Gemini 400 API_KEY_INVALID → bị từ chối; không bớt assert; red --at 324bda9 chạy lại cho AC-001, AC-002.
- 2026-12-10 2026-12-10 review r1 What: (1) Gemini 400 chỉ là bị từ chối khi thân lỗi có API_KEY_INVALID, còn lại không kiểm được (CR-1); (2) Keys::check từ chối mọi key không phải ASCII nhìn thấy được bằng BAD_KEY trước khi gọi bộ kiểm (CR-2, rộng hơn NUL của AC-005); (3) bước 1 của first run xong khi key Soniox đã kiểm và lưu trong lần chạy này ở bất kỳ cửa sổ nào (stepDone), first run đọc lại key_status khi cửa sổ được focus, kiểm cáp chạy khi bước 1 xong (CR-3); (4) ô AI đã lưu ghi 'Đã kiểm tra và lưu key vào Windows Credential Manager.' (CR-4, UI M4); (5) ô key không nhận gõ trong lúc kiểm (UI M1); (6) focus sang 'Bắt đầu dùng' khi ô key first run biến mất, về nút 'Đổi key' khi nhóm Soniox đóng ô (M2); (7) nhãn ô trong 'Đổi key' là 'Key mới' (M3); (8) chữ trợ giúp và trạng thái bước là vùng aria-live luôn có (M5); (9) nút là 'Nhập key' khi chưa có key Soniox (L5). Thêm test: crates/mt-engine/tests/key_check_review.rs (Gemini 400, redirect không theo sang host khác: S-4), apps/desktop/src-tauri/tests/keys_review.rs, ui/tests/keys-review.test.mjs; hàm export mới stepDone và trường Service.saved trong ui/src/engine/keys.ts. Why: review vòng 1 (security, code, UI). Effect: không đổi hợp đồng sự kiện hay lệnh; UI dùng lại component và token có sẵn.
- 2026-12-10 2026-12-10 L4 What: nút 'Kiểm tra' lúc đang kiểm hiện chữ 'Đang kiểm tra…' (aria-disabled) thay vì icon loading plan nêu. Why: theo mẫu 'Đang tóm tắt…' của cửa sổ Ghi chú (U7), không cần component mới. Effect: không có ảnh duyệt cho trạng thái đang kiểm; liệt kê ở ảnh chờ duyệt.

## Open questions
- Q1 Badge Soniox ở Settings › AI khi chưa kiểm trong lần chạy này: đề xuất "Đã lưu", không tự gọi mạng (ảnh chờ duyệt); khác: tự kiểm một lần khi mở Settings để khớp ảnh "Hợp lệ".
- Q2 Endpoint kiểm key Soniox: đề xuất `GET https://api.soniox.com/v1/models` (Bearer), đối chiếu tài liệu Soniox lúc build, không gọi thật; lần gọi thật đầu tiên ở Buổi kiểm (AC-012).
- Q3 Key AI: đề xuất kiểm bằng lệnh liệt kê không tốn token (OpenRouter dùng `/key`, Gemini header `x-goog-api-key`), khớp nút "Kiểm tra" của ảnh; khác: chỉ lưu như Python (lệch ảnh).
- Q4 Đọc key lúc start-up (`.env` cạnh exe, `.env` thư mục settings, rồi kho; F-52): đề xuất U4 làm (task 2–3, có security review); nếu U2 merge trước với phần này thì U4 dùng lại và ghi deviation.

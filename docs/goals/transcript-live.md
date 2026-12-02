# Goal: Khung "Transcript trực tiếp" — phát lại từng câu bằng ngôn ngữ của đường Nói

```text
Goal: Thêm cửa sổ "Transcript trực tiếp" hiện realtime mọi câu đã chốt của cuộc họp ở cả hai hướng
(Nghe: "Người N"; Nói: "Tôi"), mỗi dòng gồm giờ, người nói, lời gốc và bản dịch. Mỗi dòng có một nút
cho mỗi ngôn ngữ đang đặt trong speak.quick_langs (bỏ ô trống). Bấm nút thì câu gốc của dòng đó được
dịch sang ngôn ngữ ấy và đọc vào cuộc họp qua TTS của đường Nói (mic ảo); bản dịch hiện ngay dưới dòng.
Khi đường Nói không chạy (chưa Start, tắt, đang tạm dừng, lỗi), các nút mờ đi và không bấm được, rê chuột
vào thì hiện "Bật đường Nói để phát vào cuộc họp".
Phím tắt transcript_hotkey (mặc định Ctrl+Alt+L, đổi được ở tab Cài đặt) bật/ẩn khung transcript.
Khung luôn nổi trên cùng, bấm nút không lấy focus khỏi ứng dụng họp. Độ mờ chỉnh được từ 0.3 đến 1.0
bằng thanh trượt ở Cài đặt hoặc Ctrl + lăn chuột trên khung; độ mờ, vị trí và kích thước được nhớ giữa
các lần mở.

Context to read first:
- mt/transcript.py: ghép gốc/dịch theo segment, held + ECHO_WAIT_S, _append (điểm phát dòng ra)
- mt/soniox.py:690-931: speak(), hàng đợi q, worker, _TTS.say, cách đổi ngôn ngữ ("lang" item, tts.language)
- mt/mishear.py, mt/llm.py: chọn nhà cung cấp nhanh nhất có khoá (FAST_ORDER), cách gọi và đo usage
- mt/settings.py: speak.quick_langs, translation_terms, *_hotkey, read_popup_opacity, APP_WIDE
- app.py: FIXED_HOTKEYS, HOTKEY_LABELS, _translate_hotkeys, hotkey_conflict, set_hotkey, set_quick_lang,
  poll, speak_running, transcript.feed
- mt/popup.py, mt/historywin.py: mẫu cửa sổ Tk, theme COLORS, áp độ mờ
- mt/winutil.py: overlay_style (không lấy focus), Hotkeys
- tests/app_test.py, tests/mock_test.py: test bằng fake Soniox server
- docs/goals/chat-overlay.md: mẫu goal trước

Allowed changes:
- mt/transcript.py: thêm listeners nhận dòng có cấu trúc (id, time, direction, who, src, dst, lang src/dst)
  khi _append chạy; KHÔNG đổi định dạng file .md
- mt/soniox.py: speak() nhận câu chèn từ ngoài: item ("say", text, lang) đọc sau câu đang đọc,
  bằng giọng chính, đổi tts.language tạm thời rồi trả lại; một hàm/handle an toàn luồng để app gọi vào
- mt/session.py: nối handle chèn câu từ worker ra app (nếu cần)
- mt/linetrans.py (mới): translate_line(text, src_lang, dst_lang) -> str, dùng provider như mishear
  (FAST_ORDER) cùng translation_terms; dùng lại dst sẵn có khi dst_lang trùng ngôn ngữ của dòng
- mt/transcriptwin.py (mới): cửa sổ Tk; tự cuộn xuống trừ khi người dùng đang cuộn lên; nút ngôn ngữ
  mỗi dòng có trạng thái (đang dịch / đã phát / lỗi); cập nhật nút khi quick_langs hoặc trạng thái
  Nói thay đổi; topmost, không lấy focus, Ctrl+lăn chuột chỉnh độ mờ, nhớ vị trí và kích thước;
  khi ẩn vẫn nhận dòng mới, mở lại thì thấy đủ
- mt/settings.py: transcript_hotkey = "Ctrl+Alt+L", transcript_opacity = 0.9, transcript_geometry = ""
  (thêm vào APP_WIDE, có giá trị mặc định nên file cài đặt cũ vẫn đọc được)
- app.py: nút/mục tray mở cửa sổ, đăng ký phím vào HOTKEY_LABELS và ô đặt phím ở tab Cài đặt, thanh trượt
  độ mờ, nối listener, bật/tắt nút theo speak_running, usage.feature("line_replay"), ghi một note vào
  transcript file khi phát lại ("Phát lại EN: …")
- tests/app_test.py, tests/mock_test.py: test mới
- README.md: mục ngắn mô tả tính năng

Must not change:
- Hành vi hiện có của Nghe/Nói, phụ đề overlay, echo guard, mishear, phím Ctrl+Alt+1..3 và ngôn ngữ đích
  hiện tại của đường Nói (phát lại xong phải trả đúng ngôn ngữ cũ)
- Các phím tắt hiện có và FIXED_HOTKEYS
- Định dạng file transcript .md (chỉ thêm note); settings.json chỉ thêm 3 trường trên, có giá trị mặc
  định, không đổi hay xóa trường cũ
- Cách chọn provider/khoá API trong mt/llm.py
- Không mở kết nối TTS hay thiết bị âm thanh riêng ngoài đường Nói

Operating rules:
- Ghi nhật ký tiến độ ngắn trong docs/goals/transcript-live.progress.md.
- Thứ tự: listener trong Transcript + test → cửa sổ chỉ hiển thị → translate_line + test →
  chèn câu vào speak() + test với fake server → nút + trạng thái → phím tắt + độ mờ.
  Mỗi bước chạy được mới sang bước sau.
- Gọi LLM ngoài luồng Tk, đẩy UI về luồng Tk như region_translate.
- Không mở rộng phạm vi khi chưa dừng lại hỏi.

Validation loop:
- During work: `python tests/app_test.py` sau mỗi thay đổi; `python tests/mock_test.py` sau mỗi thay
  đổi ở mt/soniox.py.
- Final proof:
  * mọi test cũ và mới pass; test mới chứng minh: (1) listener nhận dòng của cả hai hướng đúng thứ tự,
    dòng "Tôi" bị echo không xuất hiện; (2) ("say", text, "en") làm fake TTS nhận stream language=en
    rồi câu sau quay lại ngôn ngữ cũ; (3) nút disabled khi Nói không chạy, enabled khi chạy;
    (4) transcript_hotkey trùng phím đã có thì bị hotkey_conflict từ chối; settings roundtrip giữ
    transcript_opacity và transcript_geometry; opacity bị kẹp trong [0.3, 1.0]
  * cuộc họp thật (Teams/Zoom, Soniox): dòng xuất hiện trong cửa sổ ≤1 s sau khi được ghi vào file .md;
    bấm EN trên một dòng Nghe → người khác nghe câu tiếng Anh trong ≤3 s (log có mốc giờ);
    Ctrl+Alt+L bật/ẩn khung khi Teams đang ở trước; bấm nút EN thì Teams vẫn giữ focus;
    Ctrl+lăn chuột đổi độ mờ, khởi động lại app vẫn giữ
  * build.bat đóng gói được, tính năng chạy trong bản dist
- Leave for review: output test, ảnh chụp cửa sổ (nút bật và mờ), đoạn log đo độ trễ, progress log.

Done when:
- Mọi mục Final proof đạt, README cập nhật, progress log ghi kết quả đo và giới hạn đã biết.

Pause if:
- Chèn câu vào worker của speak() buộc phải đổi cách _Relay đổi ngôn ngữ, hoặc làm câu đang nói
  của người dùng bị trễ >1 s.
- Không có khoá cho provider nào trong FAST_ORDER (cần quyết định: dùng provider của Dịch nhanh hay ẩn nút).
- Cửa sổ giật hoặc chậm khi transcript vượt ~500 dòng.
- Người dùng bấm nút trong lúc đang nói: cần quyết định có xếp hàng hay bỏ câu phát lại.
- Cửa sổ không lấy focus (WS_EX_NOACTIVATE) làm các nút Tk không nhận click hoặc không cuộn được.
- Ctrl+Alt+L bị ứng dụng họp hoặc Windows chiếm trên máy thử.
```

Giới hạn đã biết khi lập goal: khung chỉ hiện câu đã chốt (không hiện chữ đang nhận dạng); dòng "Tôi"
đến trễ ~2 s vì chờ kiểm tra echo; câu phát lại dùng giọng chính, không theo giọng từng người nói.

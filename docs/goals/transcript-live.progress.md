# Tiến độ: Transcript trực tiếp

- 2026-11-28: lập goal (docs/goals/transcript-live.md).
- Mốc trước khi sửa: tests/app_test.py chạy 115 test, 1 lỗi có sẵn (`test_portaudio_threads`: "UI thread
  left STA", do môi trường audio của máy); runner gốc dừng ở lỗi đầu tiên nên đã chạy từng test bằng một
  script ngoài repo. tests/mock_test.py pass. tests/smoke_test.py (API thật) lỗi sẵn: gọi `_TTS(...)`
  thiếu tham số `live` — test cũ, không thuộc phạm vi goal này.

## Đã làm
1. mt/transcript.py: `listeners` nhận từng entry (id, time, direction, who, speaker, src, dst, src_lang,
   dst_lang) và note; `Transcript(None)` không ghi file (khung vẫn chạy khi tắt Lưu biên bản);
   `aside()` ghi note không cắt câu đang nói. Định dạng file .md không đổi.
2. mt/transcriptwin.py: khung Tk topmost, WS_EX_NOACTIVATE, nút ngôn ngữ mỗi dòng, trạng thái dưới câu,
   Ctrl+lăn chuột chỉnh độ mờ, nhớ vị trí, giữ 500 câu, ẩn vẫn nhận câu.
3. mt/linetrans.py: dùng lại câu sẵn có ở đúng ngôn ngữ; nếu không thì dịch bằng AI nhanh nhất
   (mishear.FAST_ORDER) kèm thuật ngữ; usage.feature("line_replay").
4. mt/soniox.py: `Live.replayers`; worker của speak() nhận ("say", …): đọc sau câu đang đọc, đổi
   tts.language tạm thời rồi trả lại, câu dở của người dùng vẫn chờ; `replay_once()` cho lúc giữa hai lần
   giữ phím. mt/session.py: `Session.replay()`, sự kiện `replayed`.
5. app.py + mt/settings.py + mt/tray.py: transcript_hotkey (Ctrl+Alt+L), transcript_opacity,
   transcript_geometry (APP_WIDE); nút ở tab Họp, mục khay, ô phím + thanh trượt ở Cài đặt; nút bật/mờ
   theo trạng thái Nói (cả giọng thật / chưa chọn nơi phát).

## Lệch so với spec (cần biết)
- Chế độ "Dịch khi giữ phím": speak() chỉ chạy trong lúc giữ phím, nên khi không giữ, Session mở một
  luồng TTS ngắn trên cùng player của chiều Nói (`replay_once`). Không mở thiết bị âm thanh mới. Nếu bạn
  bấm giữ phím đúng lúc câu phát lại đang đọc, hai giọng có thể chồng nhau.
- Tk vẫn kích hoạt toplevel khi click dù có WS_EX_NOACTIVATE: khung ghi nhớ cửa sổ đang ở trước lúc
  chuột đi vào và trả focus lại ngay sau khi bấm nút.

## Kết quả kiểm tra
- app_test: 121 test, chỉ còn lỗi có sẵn `test_portaudio_threads`. Test mới: test_transcript_listeners,
  test_speak_replay_line, test_session_replay_needs_speak_running, test_transcript_window,
  test_transcript_settings, test_linetrans, và phần mới trong test_gui_smoke (phím, khung, luồng bấm nút
  → session → replayed → note). mock_test: ALL PASSED.
- Click chuột thật (SetCursorPos + mouse_event) vào nút EN: on_replay được gọi, cửa sổ đứng trước vẫn là
  cửa sổ khác. Ctrl + lăn chuột thật: độ mờ 0.9 → 0.75 khi khung không có focus.
- 600 câu: ~9 ms mỗi câu (không chậm dần), giữ đúng 500; đổi trạng thái mọi nút 21 ms.
- PyInstaller (cùng lệnh build.bat, xuất ra thư mục tạm): build xong, gói có mt.transcriptwin, mt.linetrans.

## Chưa làm được ở đây (cần người dùng)
- Cuộc họp thật (Teams/Zoom + Soniox + VB-Cable): độ trễ dòng ≤1 s, câu phát lại nghe được ≤3 s,
  Teams giữ focus khi bấm, Ctrl+Alt+L không bị app khác chiếm.
- Mở bản dist thật (không chạy để khỏi đụng cài đặt và phím tắt đang dùng trên máy).

## 2026-11-28 tối: sau buổi họp thật đầu tiên
- Đo (12 log Nghe, chạy lại qua Transcript): 41% chữ dịch lên khung chậm hơn phụ đề > 2 s, dòng ≥80 ký tự
  chậm trung vị 5,1 s (p90 10,3 s) vì một dòng chỉ được ghi khi cả khối xong. Sửa: dòng tạm cho chiều Nghe
  (Transcript LIVE → {"live": ...}, khung vẽ nhạt ở cuối, dòng chính thức chèn phía trên).
- Phát lại chậm 3–4,5 s: AI 1,5–2,7 s + mở kết nối TTS mới mỗi lần ở chế độ giữ phím (1,4–1,9 s thay vì
  0,6 s). Sửa: Session.replay_tts giữ sẵn kết nối; dừng chuột 0,3 s trên dòng → dịch trước (App._line_cache),
  bấm dùng lại.
- Model: đo 4 model qua OpenRouter trên 10 câu tự viết: Haiku 5.5 1,32 s, $0,000028/câu, đúng cả 10;
  Luna 1,52 s; DeepSeek 1,10 s nhưng chèn thuật ngữ không có trong câu; Gemini 1,89 s, cũng chèn. Đổi sang
  Haiku trước (linetrans.REPLAY_ORDER), câu trả lời giống lời giải thích → hỏi lại model kế tiếp; chỉ gửi
  thuật ngữ có trong câu. Dịch lại câu nghe nhầm giữ Luna (mishear.FAST_ORDER, hạn 2 s).
- Nguồn dịch: AI dịch lời gốc, kèm bản dịch sẵn có làm tham khảo. Thử thật: với câu bị nghe nhầm, Haiku vẫn
  dịch phần nghe sai dù có tham khảo → dòng được AI sửa (sự kiện mishear, entry["repaired"]) thì dịch từ bản
  dịch đã sửa.
- Lỗi cũ tìm ra: id dòng bắt đầu lại từ 1 mỗi buổi họp, khung vẫn giữ dòng buổi trước → trùng id. Sửa: bộ
  đếm chung cho cả phiên chạy app.
- Test: 129 (chỉ lỗi có sẵn test_portaudio_threads), mới: test_transcript_live_line,
  test_transcript_window_live, test_session_replay_warm_connection, linetrans/GUI smoke mở rộng.

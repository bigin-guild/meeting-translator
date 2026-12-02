# Tiến độ: Giọng dịch phát chồng

- 2026-11-28: lập goal (docs/goals/overlap-voices.md), mục tiêu 1 là đo. Ngưỡng do người dùng chọn:
  tiết kiệm ≥1 s ở ≥20% số lần đổi người nói.
- 2026-11-28: mục tiêu 1 xong. tools/measure_overlap.py (chỉ đọc log; không sửa mt/, app.py, tests/).
  * Ghép 4.653/4.742 câu được đọc với bản dịch trong log; 385 lần đổi người nói.
  * Hiệu chỉnh Soniox TTS thật: 40 câu, $0,015.
  * Kiểm tra mô hình: sai lệch trung vị 0,016 s ở câu phải chờ (ngưỡng dừng 0,5 s).
  * Kết quả: 36% lần đổi người tiết kiệm ≥1 s → **đạt ngưỡng**. Chờ lúc đổi người: trung vị 1,16 s → 0,49 s.
  * Độ nhạy: nếu độ dài âm thanh thật ngắn hơn 25% thì còn 24% (vẫn đạt, sát ngưỡng). Đây là nguồn bất
    định lớn nhất vì Player không ghi log.
  * Chạy lại từ hệ số trong báo cáo cho ra kết quả giống hệt.
  * Báo cáo: docs/goals/overlap-voices.report.md.
- 2026-11-28: mục tiêu 2 làm rõ (tách trái/phải + giảm giọng cũ; chặn nhãn mới ≥2 câu) và triển khai:
  * mt/audio.py: Player nhiều track (_Track): một giọng + công tắc tắt → ghi từng mẩu như cũ (pace_test,
    test cũ pass); trộn theo khối 20 ms, PAN {0: (1, .35), 1: (.35, 1)}, DUCK 0.6, pace riêng từng
    track, echo_ref nhận âm thanh đã trộn (mono), on_played.
  * mt/soniox.py: Live.overlap, _Tracks (OVERLAP_VOICES 2, OVERLAP_MIN_SENTENCES 2), track trên 0 gắn
    (track, payload) cho audio/tts_start/tts_end; công tắc tắt → worker đọc ngay như cũ.
  * mt/session.py: chuyển track cho Player, Player.overlap theo Live, sự kiện "played" (log thô).
  * mt/settings.py overlap_voices; app.py công tắc ở tab Họp → Âm thanh; README.
  * tools/measure_overlap.py: lệnh `real` đọc "played" (kiểm bằng log giả: 0,785 s đúng như tính tay).
  * Lỗi tìm ra khi test: "giữ slot khi đang đọc dở" ban đầu xét slot bận (vì câu của người KHÁC) nên B bị
    giữ sau A → đổi sang đếm câu còn lại của chính người đó, kèm thế hệ kết nối khi đổi ngôn ngữ.
- Kiểm tra: app_test 126 test, chỉ lỗi có sẵn test_portaudio_threads; mock_test, pace_test pass. Test mới:
  test_player_tracks_mix, test_player_one_voice_unchanged, test_overlap_tracks_choice,
  test_speak_overlap_voices (chạy 5 lần không chập chờn), test_speak_overlap_switch_and_stop.
  Thiết bị thật: "Speakers (2- BOYA CM30)" 2 kênh 48 kHz (tách trái/phải dùng được). Trộn trên CABLE Input,
  thu lại CABLE Output: tiếng liên tục 4,26 s, 0 khoảng vấp; CPU ~0,02 s cho 3 s âm thanh.
- Chưa làm được ở đây (cần người dùng): cuộc họp thật ≥2 người nói, bật Ghi log thô + công tắc, rồi
  `tools/measure_overlap.py real --calib calib.json --since <ngày>`; nghe thử tai nghe (trái/phải, rè).
  Chưa kiểm: khử tiếng vọng khi chiều Nghe thu loopback đúng thiết bị đang phát và hai giọng chồng
  (echo_ref nhận đúng âm thanh đã trộn theo test, nhưng chưa đo trên loa thật).
- 2026-11-28 21:41–21:49, họp thật đầu tiên (log listen-20261128-214152/214310/214610, công tắc bật,
  chế độ Nói "giữ phím"): không lỗi/cảnh báo; 21 câu phát trên track 1. Đổi người (15 lần có phát chồng):
  chờ thật trung vị 1,07 s, p90 2,15 s. Mô hình cho đúng các lần đó: lần lượt 1,58 s; phát chồng có chặn
  2 câu 0,62 s (p90 2,95 s). Nguyên nhân chậm hơn mô hình: câu đầu trên track 1 mỗi lần chạy chờ bắt tay
  kết nối TTS (1,48 s so với 0,5–0,7 s các câu sau); 4/15 lần là người mới chưa đủ 2 câu (chờ 1,0–2,6 s,
  đúng thiết kế); 1 lần chờ câu trước của chính người đó. Mẫu còn nhỏ (16 lần đổi người).
  Từ tạo giọng đến phát khi track rảnh: 0,62 s trên log thật (hiệu chỉnh đo 0,49 s chỉ tính đến lúc nhận
  âm thanh đầu).
- Sửa sau buổi họp đó: (1) mở sẵn kết nối TTS của track 1 khi công tắc bật (_Tracks.warm; đổi ngôn ngữ áp
  cho cả kết nối mở sẵn); (2) "played" của phát lại câu ở chế độ giữ phím có chữ câu (Session.playing dùng
  chung); (3) tools/measure_overlap.py real: mô hình có quy tắc chặn (--min-sentences 2) và độ trễ phát lấy
  từ log; `measure` trên đúng 140 log cũ cho kết quả giống hệt.
- Soniox TTS thật, 2 kết nối cùng lúc: chạy được, không chậm đi (âm thanh đầu 0,65 / 0,76 s, tạo xong
  1,31 / 1,02 s; một mình: 0,62 / 1,33 s). Chi phí < $0,001. Rủi ro cần chốt: Soniox tách nhầm một
  người thành hai, nghe hiểu hai giọng cùng lúc (tách trái/phải, công tắc mặc định tắt).
- Trạng thái (2026-12-01): mục tiêu 2 **chưa xong**. Tiêu chí họp thật ("trung vị chờ thấp hơn rõ so với
  1,16 s") chưa đạt: buổi 2026-11-28 đo 1,07 s trên 16 lần đổi người, mẫu nhỏ, đo trước bản sửa mở sẵn
  kết nối TTS của track 1; cần một buổi họp thật nữa sau bản sửa rồi chạy lại
  `tools/measure_overlap.py real`. Còn mở: nghe thử tai nghe (trái/phải, rè) và khử tiếng vọng với hai
  giọng chồng trên loa thật. Công tắc giữ mặc định tắt đến khi các mục này đạt.

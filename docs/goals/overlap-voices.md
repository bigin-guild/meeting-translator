# Goal: Giọng dịch phát chồng khi hai người nói nối nhau — mục tiêu 1: đo trước

Bối cảnh: chiều Nghe đọc giọng dịch lần lượt (một hàng đợi TTS, một `Player`). Khi B nói ngay sau A, giọng
dịch của B phải chờ giọng của A phát xong (hoặc bị đọc nhanh / bỏ câu theo mt/pace.py). Ý tưởng: cho hai
giọng phát chồng nhau. Phân tích: docs/soniox-pipeline.md (mục 1–3) và câu trả lời ngày 2026-11-28.

Mục tiêu sau (chỉ làm khi mục tiêu 1 đạt ngưỡng, sẽ làm rõ riêng): (2) giọng dịch phát chồng — mỗi người nói
một hàng đợi và một kết nối TTS (tối đa 2), `Player` trộn nhiều track, tách trái/phải theo người nói, công
tắc mặc định tắt, chỉ chiều Nghe.

```text
Goal: Đo, từ log thô của các cuộc họp thật, giọng dịch của người vừa bắt đầu nói đến sớm hơn bao nhiêu nếu
được phát chồng thay vì chờ giọng của người trước, và kết luận có đạt ngưỡng làm mục tiêu 2 không:
ít nhất 20% số lần đổi người nói (có giọng dịch) tiết kiệm được từ 1 giây trở lên.
Không sửa code app.

Context to read first:
- docs/soniox-pipeline.md: workflow, bước 6–8 (gom câu, TTS, Player), mục 3 (Soniox cắt đoạn ở chỗ đổi người)
- mt/soniox.py: speak() worker (SentenceBuffer, end_flush 0.2 / burst_flush 0.15 / idle_flush 1.2,
  min_chunk 12), _TTS.say (chờ tạo giọng xong cả câu mới sang câu sau), sự kiện "speaking" = tts_start
- mt/audio.py: Player (một hàng đợi, phát nối đuôi), mt/pace.py: decide() / stretch()
- app.py: on_event / _raw_write (log thô ghi mọi sự kiện trừ "level"; "t" = giây từ lúc mở log, lúc sự
  kiện ĐẾN app, không phải lúc lời được nói), plan() (catch_up, tts_speed lấy từ cài đặt)
- %APPDATA%\MeetingTranslator\logs\listen-*.jsonl: 59 file có cả nhiều người nói và giọng dịch
  (kiểm tra 2026-11-28); sự kiện dùng: config, speaker, src, same, dst, endpoint, fin, speaking, target

Allowed changes:
- tools/measure_overlap.py (mới): chỉ đọc log, không gọi gì ngoài Soniox TTS ở bước hiệu chỉnh
- docs/goals/overlap-voices.report.md (mới): kết quả đo
- docs/goals/overlap-voices.progress.md: nhật ký

Must not change:
- Mọi file trong mt/, app.py, tests/, settings, log gốc (chỉ đọc)
- Không đưa nội dung cuộc họp (câu gốc, bản dịch, tên) vào báo cáo hay output được lưu; chỉ số liệu.
  Output in ra màn hình khi chạy có thể có, nhưng không ghi vào file trong repo

Operating rules:
- Ghi nhật ký ngắn trong docs/goals/overlap-voices.progress.md.
- Thứ tự: dựng dòng thời gian từ log → kiểm tra mô hình với thời điểm "speaking" thật → hiệu chỉnh độ dài
  câu → mô phỏng hai cách phát → báo cáo.
- Mô hình (mọi giả định ghi rõ trong báo cáo):
  * câu sẵn sàng (ready) = lúc sự kiện dst cuối cùng của câu đến + thời gian chờ gom câu của worker;
  * tuần tự (như hiện tại): tạo giọng câu i bắt đầu = max(ready_i, tạo giọng câu i-1 xong); phát bắt đầu
    = max(có âm thanh đầu tiên, câu trước phát xong); đọc nhanh / bỏ câu theo đúng pace.decide();
  * phát chồng: mỗi người nói một track (tối đa 2 cùng lúc, người thứ 3 xếp hàng), tạo giọng song song;
  * độ dài câu = số ký tự / tốc độ đọc theo ngôn ngữ / tts_speed; thời gian tạo giọng và độ trễ âm thanh
    đầu tiên: hiệu chỉnh bằng Soniox TTS thật trên khoảng 40 câu lấy mẫu từ log;
  * catch_up và tts_speed: log không ghi, dùng giá trị trong settings.json hiện tại và ghi rõ là giả định.
- Không mở rộng phạm vi khi chưa dừng lại hỏi.

Validation loop:
- During work: chạy `python tools/measure_overlap.py` trên 1–2 file log, xem dòng thời gian dựng lại có
  hợp lý không (ready ≤ speaking thật, không âm).
- Final proof:
  * kiểm tra mô hình: thời điểm bắt đầu tạo giọng mô phỏng theo cách tuần tự so với "speaking" thật trong
    log — báo trung vị và p90 sai lệch
  * hiệu chỉnh: tốc độ đọc (ký tự/giây) theo ngôn ngữ, độ trễ âm thanh đầu tiên, sai số dự đoán độ dài
    trên mẫu; chi phí thật của bước này
  * kết quả: số lần đổi người nói được tính; phân bố thời gian tiết kiệm (trung vị, p75, p90); tỷ lệ
    lần đổi người tiết kiệm ≥1 s; bao nhiêu câu bị bỏ / đọc nhanh ở mỗi cách; thời gian hai giọng chồng nhau
  * kết luận đạt / không đạt ngưỡng (≥1 s ở ≥20% lần đổi người)
- Leave for review: docs/goals/overlap-voices.report.md, lệnh chạy lại được, progress log.

Done when:
- Báo cáo có đủ các mục Final proof và kết luận; chạy lại tools/measure_overlap.py cho ra cùng số liệu
  (trừ bước hiệu chỉnh, có thể dùng lại hệ số đã lưu trong báo cáo).

Pause if:
- Sai lệch trung vị giữa mô hình tuần tự và "speaking" thật > 0,5 s (dựng lại dòng thời gian không tin được:
  cần quyết định có thêm log vào Player — tức là sửa code — hay chấp nhận sai số).
- Ít hơn 100 lần đổi người nói có giọng dịch để tính.
- Không có khoá Soniox, hoặc bước hiệu chỉnh tốn quá 0,20 USD.
- Kết quả nằm sát ngưỡng (trong khoảng 15–25%): báo số, để người dùng quyết.
```

## Mục tiêu 2: phát chồng thật (đã làm rõ 2026-11-28, sau khi mục tiêu 1 đạt ngưỡng)

Kết quả đo: docs/goals/overlap-voices.report.md (36% lần đổi người tiết kiệm ≥1 s; còn 30% khi chỉ cho
phát chồng với người đã nói ≥2 câu). Người dùng chọn: tách trái/phải + giảm giọng cũ; chặn nhãn mới ≥2 câu.

```text
Goal: Thêm công tắc "Cho phép 2 giọng dịch cùng lúc khi đổi người nói" cho chiều Nghe (mặc định tắt).
Khi bật: mỗi người nói có hàng đợi câu và luồng TTS riêng, nên giọng dịch của người mới vào phát ngay mà
không chờ giọng của người trước đọc xong. Tối đa 2 giọng cùng lúc; người thứ 3 chờ một giọng đọc xong.
Hai giọng tách trái/phải trên thiết bị stereo (người được giao track đầu lệch trái, track sau lệch phải);
khi giọng mới vào, giọng đang đọc dở giảm còn khoảng 60% âm lượng cho đến hết câu đó. Chỉ phát chồng với
người đã có ít nhất 2 câu được đọc trong kết nối hiện tại; nhãn mới hơn thì xếp hàng như bây giờ.
Khi tắt: hành vi giống hệt hiện tại.

Context to read first:
- docs/goals/overlap-voices.report.md, docs/soniox-pipeline.md (bước 6–8)
- mt/soniox.py: speak() (worker, SentenceBuffer, pick/Voices, Live, _TTS, _Relay switched()), _replay
- mt/audio.py: Player (hàng đợi, _run, _play, pace, echo_ref, start/end_sentence), Resampler
- mt/pace.py: decide()/stretch(); mt/echo.py: Reference (nhận đúng âm thanh đã phát)
- mt/session.py: _run() emit (audio/tts_start/tts_end → player), Plan.live
- app.py: self.live (Live per direction), _direction_card / tab Họp, plan(), on_event
- tests/app_test.py: test_speak_switch_language, test_speak_replay_line, test_voice_per_speaker (mẫu fake
  STT/TTS server); test player/pace hiện có
- tools/measure_overlap.py (mô hình để so với đo thật)

Allowed changes:
- mt/soniox.py: Live.overlap (đọc trực tiếp lúc chạy); khi bật, worker chia câu theo người nói vào tối đa
  2 track, mỗi track một _TTS; sự kiện audio/tts_start/tts_end mang thêm số track (khi tắt: như cũ)
- mt/audio.py: Player trộn nhiều track (cộng PCM, chặn tràn), pan trái/phải khi thiết bị ≥2 kênh, giảm
  giọng cũ, pace riêng từng track; echo_ref nhận âm thanh đã trộn (mono)
- mt/session.py: chuyển số track từ emit sang Player; sự kiện log "played" (track, lúc bắt đầu/kết thúc
  phát mỗi câu, tempo) để đo thật
- mt/settings.py: listen_overlap_voices: bool = False
- app.py: công tắc ở tab Họp (thẻ Âm thanh hoặc thẻ Nghe), Live.overlap đổi ngay không cần khởi động lại
- tests/app_test.py: test mới
- tools/measure_overlap.py: đọc sự kiện "played" để tính độ chờ thật lúc đổi người
- README.md: một mục ngắn

Must not change:
- Hành vi khi công tắc tắt (mọi test cũ pass, không đổi thứ tự/âm thanh phát)
- Chiều Nói (mic ảo mono, một giọng), Transcript trực tiếp / phát lại dòng, echo guard, mishear
- Thuật toán mt/pace.py, cách chọn giọng (Voices, theo giới tính)
- Không thêm thư viện mới

Operating rules:
- Ghi nhật ký trong docs/goals/overlap-voices.progress.md.
- Thứ tự: Player nhiều track + test (pan, giảm giọng cũ, pace từng track, echo_ref) → worker nhiều track
  + test với fake server → log "played" → công tắc trong app → đo trên cuộc họp thật.
- Hằng số (MAX_VOICES = 2, MIN_SENTENCES = 2, DUCK = 0.6, độ lệch pan) đặt tên rõ, ghi lý do và số đo.
- Không mở rộng phạm vi khi chưa dừng lại hỏi.

Validation loop:
- During work: `python tests/app_test.py` (qua script chạy tiếp khi lỗi; lỗi có sẵn: test_portaudio_threads)
  và `python tests/mock_test.py` sau mỗi thay đổi ở soniox/audio/session.
- Final proof:
  * test mới chứng minh: (1) tắt công tắc → chuỗi sự kiện/âm thanh giống hệt bản cũ; (2) bật: câu của B
    bắt đầu tạo giọng trước khi câu của A tạo xong (fake TTS chậm), mỗi track đúng giọng của người đó;
    (3) người thứ 3 chờ; (4) nhãn mới chưa đủ 2 câu thì xếp hàng; (5) Player: hai track trộn đúng, kênh
    trái/phải đúng track, giọng cũ còn ~60% khi giọng mới vào, không tràn biên độ; (6) echo_ref nhận đúng
    âm thanh đã trộn; (7) đổi ngôn ngữ (_Relay) và dừng giữa chừng không treo
  * cuộc họp thật có ≥2 người nói, bật Ghi log thô: tools/measure_overlap.py đọc "played" cho ra độ chờ
    lúc đổi người; trung vị thấp hơn rõ so với 1,16 s (báo cáo mục tiêu 1) và cùng chiều với mô hình
  * nghe thử bằng tai nghe: trái/phải đúng, không rè/vấp tiếng khi hai giọng chồng
- Leave for review: output test, số đo "played" từ cuộc họp thật, progress log.

Done when:
- Mọi mục Final proof đạt; README cập nhật; progress log ghi số đo thật và giới hạn đã biết.

Pause if:
- Soniox TTS từ chối hoặc chậm hẳn khi mở 2 kết nối cùng lúc.
- Trộn tiếng gây vấp/rè (buffer underrun) hoặc tốn CPU rõ rệt.
- Khử tiếng vọng (loopback cùng thiết bị) kém đi khi hai giọng chồng.
- Thiết bị phát chỉ có 1 kênh (pan không có tác dụng): báo, vẫn giữ giảm giọng cũ.
- Cần đổi hành vi khi tắt công tắc, hoặc cần đụng tới chiều Nói, để làm được.
```

**Vì sao goal này an toàn để chạy:** công tắc mặc định tắt và test (1) khoá hành vi cũ; lợi ích đã đo trước
(mục tiêu 1); rủi ro chính (Soniox tách nhầm người, khó nghe hai giọng) được giảm bằng chặn nhãn mới ≥2 câu,
tách trái/phải và giảm giọng cũ, và được kiểm lại bằng đo thật qua sự kiện "played".

---

**Vì sao goal mục tiêu 1 an toàn để chạy:** chỉ đọc log và thêm một công cụ đo, không đụng code app. Kết quả kiểm chứng được bằng cách so mô hình với thời điểm `speaking` thật. Rủi ro chính là ước lượng sai độ dài câu hoặc thời điểm câu sẵn sàng; rủi ro này được kiểm soát bằng bước hiệu chỉnh và điều kiện dừng về sai lệch.

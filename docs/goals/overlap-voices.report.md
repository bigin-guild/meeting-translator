# Báo cáo đo: giọng dịch phát chồng khi đổi người nói (mục tiêu 1)

Goal: docs/goals/overlap-voices.md. Đo ngày 2026-11-28, chỉ đọc log, không sửa code app.
Báo cáo chỉ có số liệu, không có nội dung cuộc họp.

## Kết luận

**Đạt ngưỡng.** Với phát chồng (tối đa 2 giọng), **36%** số lần đổi người nói có giọng dịch của người mới
đến sớm hơn từ 1 giây trở lên (ngưỡng: ≥20%).

- Lúc đổi người, giọng của người mới phải chờ (từ khi câu sẵn sàng đến khi bắt đầu phát):
  trung vị **1,16 s → 0,49 s**, p90 **3,6 s → 1,1 s**.
- Thời gian tiết kiệm mỗi lần đổi người: trung vị 0,50 s, p75 1,47 s, p90 2,70 s, tối đa 5,7 s.
- Tính trên mọi câu (không chỉ lúc đổi người) thì cải thiện nhỏ: độ trễ trung vị 0,85 s → 0,73 s, p90
  2,61 s → 2,39 s. Lợi ích tập trung ở lúc hai người nói nối nhau.
- Hai giọng cùng phát tổng cộng khoảng **125 s** trên khoảng 7.300 s có giọng dịch (≈1,7%).

**Độ chắc của kết luận:** ở trường hợp xấu nhất còn hợp lý (độ dài âm thanh thật ngắn hơn ước lượng 25%),
tỷ lệ còn **24%**: vẫn đạt nhưng sát ngưỡng. Xem mục Độ nhạy.

## Dữ liệu

- 140 log chiều Nghe, 82 lần chạy có giọng dịch, 4.742 câu được đọc; ghép được 4.653 câu (98%) với bản
  dịch trong log, 89 câu không ghép được (bỏ qua).
- 385 lần đổi người nói giữa hai câu được đọc liền nhau.
- Cài đặt dùng cho mô phỏng (log không ghi, lấy từ settings.json hiện tại — **giả định**): `catch_up` 1,5,
  `tts_speed` 1,3, giọng "Adrian, Nina", mỗi người một giọng theo giới tính.

## Mô hình

- **Câu sẵn sàng** = lúc mảnh bản dịch cuối của câu đến app + thời gian chờ gom câu của worker, đo từ log
  ở các câu không phải chờ: trung vị **0,165 s** (1.981 câu).
- **Tuần tự (hiện tại):** một luồng TTS; tạo giọng câu i bắt đầu = max(sẵn sàng, câu trước tạo xong);
  phát nối đuôi; câu đã tạo xong mà phải chờ thì đọc nhanh theo `mt.pace.decide` (max_speed = catch_up,
  không bỏ câu: `Player` được tạo với max_lag 0).
- **Phát chồng:** mỗi người nói một luồng TTS và một track; tối đa 2 giọng cùng lúc; cùng quy tắc đọc nhanh
  trong từng track.
- **Hiệu chỉnh bằng Soniox TTS thật** (40 câu lấy ngẫu nhiên từ log, tiếng Việt, tốc độ 1,3, giọng Adrian/
  Nina; chi phí **$0,015**):

  | Hệ số | Giá trị |
  |---|---|
  | độ dài âm thanh | 0,519 + 0,03874 × số ký tự (s) |
  | thời gian tạo giọng (đến khi xong) | 0,448 + 0,02990 × số ký tự (s) |
  | âm thanh đầu tiên | 0,488 s (trung vị) |
  | sai số độ dài âm thanh theo ký tự | trung vị 22%, p90 70% (tương đối) |

## Kiểm tra mô hình với log thật

So thời điểm bắt đầu tạo giọng mô phỏng (tuần tự) với sự kiện `speaking` thật:

| | Trung vị | Trung vị trị tuyệt đối | p90 trị tuyệt đối |
|---|---|---|---|
| mọi câu (4.653) | 0,00 s | 0,12 s | 0,72 s |
| câu phải chờ câu trước (1.905) | 0,016 s | 0,29 s | 0,95 s |

Mô hình đoán 1.905 câu phải chờ, log thật có 1.759. Ngưỡng dừng (sai lệch trung vị > 0,5 s) không chạm.

## Độ nhạy

| Thay đổi | ≥1 s ở bao nhiêu % lần đổi người | Tiết kiệm trung vị | Sai lệch mô hình (câu chờ) |
|---|---|---|---|
| **gốc** | **36%** | 0,50 s | 0,02 s |
| độ dài âm thanh ×0,75 (giữ thời gian tạo giọng) | 24% | 0,13 s | 0,02 s |
| độ dài âm thanh ×0,90 | 30% | 0,31 s | 0,02 s |
| độ dài âm thanh ×1,10 | 42% | 0,72 s | 0,02 s |
| độ dài âm thanh ×1,25 | 52% | 1,08 s | 0,02 s |
| âm thanh và tạo giọng ×0,75 | 12% | 0,00 s | −0,50 s (log bác bỏ) |
| âm thanh và tạo giọng ×1,25 | 65% | 1,81 s | +1,03 s (log bác bỏ) |
| catch_up 1,0 (không đọc nhanh) | 51% | 1,08 s | 0,02 s |
| catch_up 2,0 | 33% | 0,36 s | 0,02 s |
| tối đa 3 giọng | 37% | 0,50 s | 0,02 s |

- Log chỉ kiểm chứng được thời gian **tạo giọng**, không kiểm chứng được độ dài âm thanh **phát ra**
  (Player không ghi log). Độ dài âm thanh dựa vào 40 câu hiệu chỉnh. Đây là nguồn bất định lớn nhất.
- 2 giọng là đủ: cho phép 3 giọng gần như không thêm lợi ích.

## Giới hạn và rủi ro cho mục tiêu 2

- **Tách người nói sai:** nếu Soniox gán nhầm một người thành hai nhãn, phát chồng sẽ làm câu của cùng một
  người chồng lên nhau. Log không có đáp án đúng để đo tỷ lệ này.
- **Nghe hiểu hai giọng cùng lúc:** không đo được từ log. Nên tách trái/phải trên tai nghe và để công tắc
  mặc định tắt, như ý tưởng ban đầu.
- Thời gian `t` trong log là lúc sự kiện đến app (qua hàng đợi Tk, ~50 ms), không phải lúc lời được nói.
- Mọi log đều tắt "Chốt câu nhanh"; chưa đo khi bật.

## Chạy lại

```powershell
# hiệu chỉnh (gọi Soniox TTS thật, ~$0,015) — hoặc tạo calib.json từ bảng hệ số ở trên
.venv\Scripts\python tools\measure_overlap.py calibrate --out calib.json --n 40
.venv\Scripts\python tools\measure_overlap.py measure --calib calib.json [--catch-up 1.5] [--max-tracks 2]
```

calib.json tương ứng với số liệu trong báo cáo:
`{"audio_a": 0.5192545559203241, "audio_b": 0.03874224339146441, "synth_a": 0.44799178088023717,
"synth_b": 0.02989761252168612, "first_s": 0.488268799999787}`

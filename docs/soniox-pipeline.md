# Soniox: từ người nói đến giọng dịch, và chuyện nhiều người nói cùng lúc

Ghi lại ngày 2026-11-28, đọc từ code trên nhánh `feat/speaker-voices`. Số dòng có thể lệch khi code đổi:
tìm theo tên hàm.

## 1. Workflow chiều Nghe (người khác nói → bạn nghe giọng dịch)

```
Người nói ─► Teams/Zoom trộn tiếng ─► [1] Thu âm ─► [2] Xử lý trước ─► [3] WebSocket Soniox STT
     ─► [4] Token: chữ gốc + người nói + thời gian + bản dịch ─► [5] Tách sự kiện
     ─► [6] Gom câu ─► [7] TTS Soniox ─► [8] Player ─► tai nghe của bạn
                    └─► phụ đề / biên bản / khung Transcript (song song)
```

**1. Thu âm** (`Session._run` trong `mt/session.py`)
- Thu tiếng **đã trộn sẵn** của ứng dụng họp: thu riêng tiếng của Teams/Zoom (`proc_capture`); nếu app
  không cho thì thu toàn bộ loa (loopback).
- Âm thanh là PCM 16 bit, mono, 16 kHz (`soniox.IN_RATE`).
- Teams/Zoom đã trộn mọi người thành **một kênh** trước khi app nhận, nên không tách được giọng chồng.

**2. Xử lý trước khi gửi** (`mt/session.py`)
- `amplified`: bù âm lượng, vì app tự giảm tiếng gốc của Teams khi đang đọc giọng dịch.
- `echo.cancel_echo` (`mt/echo.py`): khi giọng dịch phát ra đúng loa đang thu, trừ giọng đó khỏi tiếng thu.
- `finalize_on_pause`: thấy người nói ngừng 0,3 giây (`FINALIZE_PAUSE` trong `app.py`) thì gửi lệnh
  `finalize` để Soniox chốt cụm từ sớm. Độ trễ phụ đề giảm từ khoảng 4 giây còn khoảng 2 giây.

**3. Gửi lên Soniox STT** (`translate()` trong `mt/soniox.py`)
- Mở WebSocket `stt-rt-v6` (`STT_URL`), gửi cấu hình một lần:
  - `language_hints` và `enable_language_identification`: Soniox tự nhận ngôn ngữ của từng từ.
  - `translation: {type: one_way, target_language}`: Soniox **dịch ngay trong cùng kết nối**, không cần
    gọi AI riêng.
  - `enable_speaker_diarization`: gắn nhãn người nói (chỉ bật ở chiều Nghe).
  - `enable_endpoint_detection`: Soniox tự đoán lúc người nói dừng (`max_endpoint_delay_ms` = 1500,
    biến `ENDPOINT_DELAY_MS`).
  - `context.terms` / `context.translation_terms`: từ khoá và thuật ngữ dịch của người dùng.
- Sau đó stream từng khúc âm thanh lên liên tục; khung chữ rỗng `""` báo hết âm thanh.

**4. Soniox trả về token**
- Mỗi tin nhắn trả về là một loạt token. Mỗi token gồm:
  - `text`: một từ hoặc mảnh từ.
  - `is_final`: chữ đã chốt hay còn tạm.
  - `translation_status`: `original`, `translation`, hoặc `none` (lời nói đã ở ngôn ngữ đích nên không dịch).
  - `speaker`: "1", "2"…, **mỗi token chỉ có một người**; số thứ tự chỉ ổn định trong một kết nối.
  - `language`.
  - `start_ms` / `end_ms`: thời điểm từ đó được nói (chỉ có ở chữ gốc), tính từ đầu kết nối.
- Thứ tự trả về: chữ gốc của một đoạn, rồi bản dịch đoạn đó, rồi chữ gốc đoạn tiếp theo.
- Token đặc biệt: `<end>` là Soniox nghe thấy người nói dừng, `<fin>` là phản hồi cho lệnh `finalize`.

**5. Tách thành sự kiện** (`_transcribe()` trong `mt/soniox.py`)
- `src` / `dst`: chữ gốc hoặc bản dịch đã chốt.
- `src_partial` / `dst_partial`: phần chưa chốt, Soniox còn sửa liên tục; dùng để hiện phụ đề ngay.
- `same`: lời nói đã ở ngôn ngữ đích, hiện nguyên văn.
- `speaker` / `dst_speaker`: phát ra khi người nói của chữ gốc / của bản dịch đổi.
- `language`: ngôn ngữ nghe được đổi (chỉ để ghi log thô).
- `endpoint` / `fin`: ranh giới câu.
- `on_tokens(finals, heard)` và `on_speech(speaker, start_ms, end_ms)`: thời gian từng từ, dùng cho echo
  guard và đo cao độ giọng.
- `_Mishear` (bật "Dịch lại bằng AI câu bị nghe nhầm ngôn ngữ"): khi đầu câu bị nghe nhầm thành ngôn ngữ
  đích, giữ bản dịch lại tối đa 2 giây (`MISHEAR_TIMEOUT_S`) để AI dịch lại cả câu (`mt/mishear.py`).
- Các sự kiện rẽ sang **hai nhánh song song**:
  - **Nhánh hiển thị** (luồng Tk, `App.on_event` trong `app.py`): phụ đề (`mt/captions.py`,
    `mt/overlay.py`), biên bản và khung Transcript (`mt/transcript.py`, `mt/transcriptwin.py`). Biên bản
    ghép chữ gốc với bản dịch theo đoạn và tách dòng khi `speaker` đổi.
  - **Nhánh giọng đọc**: bước 6 đến 8.

**6. Gom thành câu để đọc** (`worker()` trong `speak()`, `mt/soniox.py`)
- Chỉ **bản dịch đã chốt** mới được đọc, vì giọng nói không sửa lại được như phụ đề.
- `SentenceBuffer` gom chữ và nhả ra đọc khi:
  - gặp dấu kết câu, sau 0,2 giây (`end_flush`);
  - một loạt bản dịch dừng 0,15 giây (`burst_flush`) và đã đủ 12 ký tự (`min_chunk`);
  - bản dịch im 1,2 giây (`idle_flush`);
  - gặp `endpoint`.
- Bỏ tiếng đệm "ờ", "um" và từ lặp do lắp bắp (`fillers.clean`).
- Chọn giọng: nếu bật mỗi người một giọng thì theo nhãn `speaker` (`Voices`); nếu chọn theo giới tính thì
  đo cao độ giọng gốc (`mt/pitch.py`) để chọn giọng nam hay nữ.

**7. TTS Soniox** (`_TTS` trong `mt/soniox.py`)
- Một WebSocket `tts-rt-v2` (`TTS_URL`) được mở sẵn và giữ sống (`keep_alive` mỗi 25 giây), nên câu đầu
  không phải chờ bắt tay kết nối.
- Mỗi câu là một stream riêng (ngôn ngữ, giọng, tốc độ). Âm thanh trả về là PCM 24 kHz, từng khúc.

**8. Phát ra** (`Player` trong `mt/audio.py`)
- Phát ra tai nghe hoặc loa của bạn.
- Nếu giọng dịch bị dồn ứ thì đọc nhanh lên (tối đa `catch_up`) hoặc bỏ câu cũ (`mt/pace.py`), để không
  trễ dần.
- Trong lúc đọc, app giảm tiếng gốc của Teams (`volume.OriginalVolume`).

### Chiều Nói khác ở mấy điểm
- Nguồn vào là **mic** của bạn, không có bước tách người nói.
- Echo guard (`mt/echoguard.py`) bỏ những câu mà mic thu lại từ tiếng cuộc họp phát ra loa.
- Lời bạn đã nói sẵn bằng ngôn ngữ đích (`same`) vẫn được đọc (`Live.speak_same`).
- Giọng dịch phát vào **mic ảo** (CABLE Input) để người trong cuộc họp nghe.
- Ở chế độ "Dịch khi giữ phím", mỗi lần giữ phím mở một kết nối mới (`on_demand` trong `mt/session.py`).
- Đổi ngôn ngữ đích bằng `Ctrl+Alt+1/2/3` không cần dừng: `_Relay` mở kết nối mới ở ngôn ngữ mới, câu
  nói trước đó vẫn được đọc bằng ngôn ngữ cũ.
- Khung Transcript trực tiếp có thể chèn một câu cần đọc lại vào hàng đợi đọc (`Live.replayers`,
  `Session.replay`); xem `docs/goals/transcript-live.md`.

## 2. Hỏi đáp: app có biết 1 hay 2 người đang nói cùng lúc không?

**Trả lời ngắn:** app biết **ai** đang nói, nhưng không biết khi **hai người nói cùng lúc**.

**App đang làm được:** chiều Nghe bật tách người nói (`diarize=name == "listen"` trong `App.plan()`).
Soniox gắn nhãn người nói cho từng từ. Khi nhãn đổi, app tách thành dòng mới "Người 1", "Người 2" trong
phụ đề, biên bản và khung Transcript. Nếu hai người nói **lần lượt**, kể cả xen ngang nhanh, app tách được.

**Khi hai người nói chồng lên nhau:**
- App nhận **một luồng âm thanh đã trộn sẵn** (bước 1).
- Soniox không tách được hai giọng chồng nhau. Mỗi từ chỉ mang **một** nhãn người nói. Thường thì Soniox
  chỉ chép người nói to hơn, hoặc chép lẫn từ của cả hai vào một câu, có khi gắn sai người.
- Trong code không có chỗ nào báo "đang có 2 người nói cùng lúc".
- Nhận xét về cách Soniox xử lý giọng chồng là theo hiểu biết chung về diarization, **chưa đo** trên bản
  ghi thật.

## 3. Hỏi đáp: Soniox phân biệt Người 1, 2 thế nào, và có dịch riêng từng người không?

Đo trên 69 log chiều Nghe thật (`%APPDATA%\MeetingTranslator\logs\listen-*.jsonl`, ngày 21–28/11/2026,
đều tắt "Chốt câu nhanh": `finalize_pause=0.0`), gồm 994 lần đổi người nói và 3.439 đoạn dịch.

**Phân biệt người nói:**
- Theo đặc điểm giọng nói, không theo nội dung. Soniox không công bố thuật toán; thường các hệ tách người
  nói so "dấu vân tay giọng" (âm sắc, cao độ…) của từng đoạn âm thanh rồi gom các đoạn giống nhau.
- Nhãn gắn cho từng token, không cho cả câu, nên về lý thuyết có thể đổi giữa câu.
- Nhãn chỉ ổn định trong một kết nối: kết nối lại (đổi ngôn ngữ, tạm dừng rồi tiếp tục) thì đếm lại từ đầu.
- Thực tế: 993/994 lần đổi người có `<end>` của Soniox ngay trước khi đổi nhãn, kể cả 190 lần hai người
  nói nối nhau chưa tới 0,5 giây. Chỉ 1 lần nhãn đổi giữa chừng một đoạn gốc.

**Dịch riêng từng người:**
- Có, gần như luôn luôn: Soniox kết thúc đoạn ở chỗ đổi người, nên thứ tự là lời gốc A → bản dịch A →
  `<end>` → nhãn B → lời gốc B. Chỉ 1/3.439 đoạn dịch gộp lời của hai người.
- Token bản dịch cũng mang `speaker` riêng; app dùng nó để chọn giọng đọc (`dst_speaker` trong
  `_transcribe`), vì bản dịch của A có thể đến sau khi B đã bắt đầu nói.

**Giới hạn của số liệu:**
- Đây là nói lần lượt. Nói chồng lên nhau thì như mục 2: một kênh trộn sẵn, mỗi từ một nhãn.
- Thời gian trong log là lúc sự kiện đến app (`t`), không phải lúc lời được nói; "dưới 0,5 giây" là ước lượng.
- Khi bật "Chốt câu nhanh", app tự gửi `finalize` lúc người nói ngừng 0,3 giây, nên sẽ có thêm ranh giới
  `<fin>`; chưa đo lại trong cấu hình đó.

## 4. Hướng làm (chưa làm): đánh dấu "nói chồng"
- Dữ liệu đã có sẵn ở bước 4: `speaker` cùng `start_ms`/`end_ms` của từng từ gốc. App đang chuyển đúng các
  dữ liệu này cho phần đo cao độ giọng qua `on_speech` (lưu ý: thời gian đã được cộng thêm `base_ms` khi
  `_Relay` đổi kết nối).
- Cách đoán: khi từ của "Người 1" và từ của "Người 2" có khoảng thời gian **trùng nhau**, đánh dấu dòng
  đó là "⚠ nói chồng" ở phụ đề, biên bản và khung Transcript. Không cần gọi thêm API nào.
- Chỉ là phát hiện: không khôi phục được lời của người bị át tiếng. Muốn tách hẳn từng giọng thì phải có
  âm thanh riêng của từng người, mà Teams/Zoom trên máy không cung cấp.
- Trước khi làm nên làm rõ thành goal (như `docs/goals/transcript-live.md`): ngưỡng trùng bao nhiêu ms thì
  tính là chồng, hiện ở đâu, và đo trên một bản ghi thật có người nói chồng (bật "Lưu file âm thanh" và
  "Ghi log thô" để có `logs/listen-*.jsonl` và `.wav`).

## 5. Lời đã ở ngôn ngữ đích được Soniox chốt muộn (phụ đề trễ hơn Transcript)

Ghi lại 2026-11-28, đo trên log `listen-20261128-224418.jsonl` (5 người; Người 4 nói tiếng Việt khi đích là
tiếng Việt, mọi người khác nói tiếng Anh; "Chốt câu nhanh" tắt).

- Lời đã ở ngôn ngữ đích không được dịch: token có `translation_status: "none"`, app nhận là `same`
  (đã chốt) và phần chưa chốt nằm trong `dst_partial` (cùng với phần chưa chốt của bản dịch).
- Soniox chốt loại lời này **rất muộn**: đo theo cụm 3 từ đầu của từng đợt, một cụm hiện ở dạng chưa chốt
  sớm hơn lúc được chốt **trung vị 5,4 s** (42 đợt, 2,1–5,9 s). Chữ chốt đến theo nhịp đều ~2 s một đợt
  8–18 từ. Lời tiếng Anh (được dịch) trong cùng buổi: chốt sau **~1,0 s** (95 đợt, p90 2,1 s), bản dịch đã
  chốt sau ~1,1 s. Đây là suy luận từ dữ liệu; chưa thấy tài liệu Soniox nói về hành vi này.
- Hệ quả trước khi sửa: phụ đề chỉ vẽ chữ đã chốt (để chữ trên màn hình không bao giờ bị sửa) rồi hiện dần
  7–20 từ/s → lời tiếng Việt lên phụ đề trễ ~5,5–6 s so với giọng; khung Transcript (dòng tạm có cả phần
  chưa chốt) gần như cùng lúc với giọng.
- Đã sửa: Soniox `_transcribe` phát thêm `same_partial` (chỉ phần chưa chốt của lời đã ở ngôn ngữ đích,
  khi có dịch); phụ đề chiều Nghe vẽ nó bằng chữ nhạt sau chữ đã chốt (`Captions.same_tail`), phần chưa chốt
  của bản dịch vẫn không vẽ. Chiều Nói không đổi (lời bạn còn qua kiểm tra tiếng vọng).
- Cách khác chưa thử: bật "Chốt câu nhanh" (app gửi `finalize` khi ngừng 0,3 s, ảnh hưởng mọi người nói);
  hoặc chỉ gửi `finalize` khi lời ở ngôn ngữ đích còn chưa chốt quá ~1,5 s.

## 6. Vì sao một dòng Transcript dài cả đoạn hội thoại (và cách ngắt theo khoảng ngừng)

Ghi lại 2026-11-28, log `listen-20261128-230005.jsonl` (1 người nói tiếng Việt 178 s, đích tiếng Việt).

- Cả buổi thành **một** dòng Transcript 2.702 ký tự. Một dòng chỉ kết thúc khi: đổi người nói; Soniox gửi
  `<end>` (cần im lặng ~1,5 s, `max_endpoint_delay_ms` 1500); hết câu đúng lúc một đoạn gốc mới bắt đầu (chỉ
  với lời được dịch); hoặc `fin` khi bật "Chốt câu nhanh" (đang tắt). Buổi này không có cái nào: trong âm
  thanh có 82 lần ngừng ≥0,3 s, 38 lần ≥0,5 s, nhưng lâu nhất 1,1 s, nên không có `<end>` nào; lời đã ở
  ngôn ngữ đích không có ranh giới đoạn. Giới hạn 800 ký tự (`MAX_BLOCK`) cũng không áp dụng cho loại lời này.
- Đã sửa: `_transcribe` phát `pause` (khoảng lặng ms) khi hai từ gốc đã chốt cách nhau ≥ `PAUSE_BREAK_MS`
  (600 ms, theo `start_ms`/`end_ms` của token), ngay trước từ sau khoảng lặng. Transcript và phụ đề kiểu
  "Đoạn liền" ngắt đoạn ở `pause` nếu đoạn đã hết câu (và đã có bản dịch của đoạn gốc đang nói); lời đã ở
  ngôn ngữ đích còn bị cắt ở chỗ hết câu sau `MAX_BLOCK`.
- Ngưỡng 600 ms chọn theo phân bố khoảng ngừng của buổi này, chưa kiểm chứng trên log có sự kiện `pause`;
  log raw cũ không có thời gian từng từ nên chưa mô phỏng lại được.

# Meeting translator PoC

So sánh hai engine dịch họp real-time trên Windows, dùng chung cho Teams và Zoom vì bắt audio ở tầng hệ điều hành.

| Lệnh | Luồng | Soniox | OpenAI |
|---|---|---|---|
| `listen` | Audio hệ thống (EN) → phụ đề VI | STT + dịch trong một WebSocket | `gpt-realtime-translate`, bỏ phần audio trả về |
| `speak` | Mic (VI) → giọng EN ra mic ảo | STT + dịch → TTS theo từng câu (cascade) | `gpt-realtime-translate`, speech-to-speech |

## Trạng thái kiểm thử

- **Đã test:** luồng message của cả hai engine với server giả lập (`python tests/mock_test.py`): config, đóng khung audio, kết thúc stream, parse event, nối sang TTS, downmix và resample.
- **Chưa test:** gọi API thật (chưa có key) và audio trên Windows (loopback, mic, mic ảo). Lần chạy đầu với key thật có thể cần chỉnh nhỏ nếu API khác tài liệu.

## Cài đặt

```powershell
cd F:\code\AI\meeting-translator
py -m venv .venv; .venv\Scripts\activate
pip install -r requirements.txt
copy .env.example .env    # điền SONIOX_API_KEY và/hoặc OPENAI_API_KEY
```

Nếu `pip` không tìm được wheel cho PyAudioWPatch, dùng Python 3.12.

Chiều nói cần mic ảo: cài [VB-Audio Virtual Cable](https://vb-audio.com/Cable/). PoC phát giọng dịch vào `CABLE Input`; trong Teams/Zoom chọn microphone là `CABLE Output`, và hạ noise suppression xuống mức thấp để giọng TTS không bị méo.

## App máy tính

```powershell
start.bat                 # chạy từ mã nguồn, không hiện console (hoặc: python app.py)
build.bat                 # đóng gói: dist\MeetingTranslator\MeetingTranslator.exe
                          #   và file cài dist\MeetingTranslator-Setup-<phiên bản>.exe
```

Bản đóng gói là một thư mục (khoảng 80 MB). Chép cả thư mục sang máy khác là dùng được, không cần cài Python. Máy đó vẫn cần VB-Cable cho chiều Nói. Chỉ dùng engine Soniox.

File cài (khoảng 30 MB, cần [Inno Setup 6](https://jrsoftware.org/isinfo.php): `winget install JRSoftware.InnoSetup`; không có thì `build.bat` bỏ qua bước này) cài cho người dùng hiện tại vào `%LOCALAPPDATA%\Programs\MeetingTranslator`, không cần quyền admin, có lối tắt Start Menu và trình gỡ trong *Apps*. Đặt phiên bản: `set APP_VERSION=1.2.0` rồi chạy `build.bat`. Gỡ app không xoá cài đặt (`%APPDATA%\MeetingTranslator`) và khoá API.

File cài kiểm tra máy đã có cáp âm thanh ảo chưa (dò thiết bị phát của Windows theo tên driver): *VB-Audio Virtual Cable* cho chiều Nói, và một cáp thứ hai (*VB-Audio Hi-Fi Cable* hoặc *VB-Cable A+B*) cho Nghe "Qua cáp ảo". Thiếu cái nào thì có một trang giải thích, và trang cuối có ô mở trang tải của VB-Audio (ô của VB-Cable tích sẵn, ô cáp thứ hai thì không vì không bắt buộc). Các cáp là driver donationware của VB-Audio nên không được đóng gói kèm (phân phối cần giấy phép của VB-Audio): người dùng tự tải, chạy `VBCABLE_Setup_x64.exe` bằng quyền admin rồi khởi động lại máy. App vẫn cài và chạy khi chưa có cáp.

- **Hai chiều độc lập:** *Nghe* (người khác nói → phụ đề và/hoặc giọng cho bạn) và *Nói* (bạn nói → giọng dịch vào mic ảo, phụ đề để tự kiểm tra). Chiều Nghe có công tắc Bật / Dịch / Phụ đề / Giọng dịch; chiều Nói có Bật / Phụ đề, còn việc cuộc họp nghe giọng dịch hay giọng thật do *Chế độ* quyết định. Đổi được khi đang chạy.
- **Ngôn ngữ nguồn `auto`** (mặc định cho chiều Nghe): Soniox tự nhận biết người nói dùng tiếng gì. Ai nói tiếng khác thì được dịch sang ngôn ngữ đích; ai nói sẵn ngôn ngữ đích thì hiện nguyên văn (Soniox trả `translation_status: "none"` cho phần này). Ở chiều Nói, phần bạn nói sẵn ngôn ngữ đích được đọc lại vào cuộc họp, vì cuộc họp chỉ nghe được mic ảo.
- **Thanh mức âm** cạnh mỗi chiều cho biết app có đang nghe thấy âm thanh không. Chạy 12 giây mà im lặng hoàn toàn thì app báo nên kiểm tra ở đâu.
- **Nghe từ** (thẻ Chiều Nghe, tab Thiết bị): *Tất cả âm thanh của máy, trừ giọng dịch của app* (mặc định), *Chỉ một ứng dụng họp* (Teams, Zoom, Chrome/Edge cho Meet…), hoặc *Qua cáp ảo*. Cách nghe một thiết bị phát (loopback) chỉ còn trên Windows không thu được theo tiến trình; lựa chọn đó lưu từ bản cũ được chuyển thành *Toàn bộ âm thanh của máy*. Hai cách đầu dùng tính năng thu âm theo tiến trình của Windows (cần Windows 10 build 20348 / Windows 11 trở lên), nên phát giọng dịch ra cùng loa cũng không bị dịch lại. Khi Windows không cho thu theo tiến trình (cuộc gọi Teams), app tự chuyển sang nghe loa và giọng dịch có thể lọt vào; khi đó dùng *Qua cáp ảo*.
- **Qua cáp ảo** (ô *Nghe từ*): cài thêm [VB-CABLE A+B](https://vb-audio.com/Cable/) (cáp VB-Cable thường đang làm micro cho chiều Nói, không dùng chung được). Trong Teams (Cài đặt → Thiết bị → Loa) hoặc Bộ trộn âm lượng của Windows cho trình duyệt, chọn đầu ra là `CABLE-A Input`; ở app chọn *Qua cáp ảo: CABLE-A Output*. Ứng dụng đó không phát ra loa nữa: app thu cáp ở mức đầy đủ cho Soniox và tự phát lại âm thanh gốc (giữ stereo, trễ thêm ~30 ms) ra nơi phát giọng dịch (hoặc loa mặc định), với mức *Giọng gốc* của riêng nó, không vặn âm lượng Windows. Giọng dịch không bao giờ đi vào cáp nên không thể bị nghe lại. Cáp miễn phí dùng được: VB-Audio *Hi-Fi Cable* (`Hi-Fi Cable Input` / `Hi-Fi Cable Output`). Với công tắc *Tự chuyển âm thanh các ứng dụng vào cáp khi dịch* (bật sẵn), khi bắt đầu dịch app tự đặt đầu ra của các ứng dụng đang phát tiếng, và của Teams, Zoom, trình duyệt đang chạy (trước khi chúng phát), vào cáp, qua thiết lập "âm lượng và thiết bị theo ứng dụng" của Windows (API không công bố, như EarTrumpet); dừng, tạm dừng, đổi nguồn hay thoát app thì trả lại thiết bị mỗi ứng dụng có trước đó. Mọi thay đổi được ghi vào `route_restore.json` trước khi làm, nên app bị tắt đột ngột thì lần mở sau tự trả lại (ứng dụng chưa chạy lúc đó: trả lại khi nó chạy). Windows chỉ chuyển luồng âm thanh mở *sau* khi đổi: video đang phát dở cần tạm dừng rồi phát lại (hoặc tải lại trang); ứng dụng đã chọn loa riêng trong cài đặt của nó (Teams: Thiết bị → Loa) phải chọn *Mặc định* hoặc cáp; Teams mới không có mục *Mặc định*, nên chọn hẳn cáp. Teams chỉ cho share màn hình kèm âm thanh khi loa của nó là thiết bị mặc định của Windows: khi cần share có tiếng, tạm chọn tai nghe ở mũi tên cạnh nút Mic của Teams, share xong chọn lại cáp. Khi chiều Nghe không chạy (chưa bắt đầu, tạm dừng, dừng) mà app vẫn mở, app tiếp tục phát cáp ra loa để vẫn nghe được cuộc họp; thoát hẳn app thì phải chọn lại loa thật trong Teams. Không chuyển được (Windows đổi API): app báo và hướng dẫn tự đặt. Tắt công tắc hoặc tự đặt thì khi tắt app phải đặt lại đầu ra về loa thật, nếu không sẽ không nghe thấy gì. Giọng dịch phát vào chính cáp đang thu (vd. loa mặc định của Windows là cáp) bị từ chối với thông báo. Cáp im lặng trong khi máy đang phát tiếng ở chỗ khác: app nhắc đặt đầu ra.
  - Teams mới không cho cách này thu âm thanh cuộc gọi (Volume Mixer vẫn thấy Teams đang kêu nhưng thu được im lặng). App tự phát hiện sau khoảng 2 giây và chuyển sang nghe từ loa mặc định của Windows. Giọng dịch phát ra cùng loa/tai nghe vẫn được: app biết chính xác mình vừa phát gì nên trừ nó khỏi âm thanh nghe được (`mt/echo.py`), cuộc họp vẫn được nghe trọn trong lúc giọng dịch đang đọc.
  - Độ trễ (đo trên bài nói 57 giây, tiếng Anh → Việt): phụ đề trễ trung bình ~2 s, chậm nhất ~2,8 s. App tự chốt câu khi người nói ngừng 0,3 s, nếu không Soniox chờ lâu hơn và câu dài trễ tới ~4,7 s. Giọng dịch trễ ~4–5 s: nó chỉ đọc được một cụm sau khi cụm đó đã nói xong và dịch xong, rồi đọc lại cụm tiếng Việt cũng mất chừng ấy thời gian. Giọng dịch đọc từng cụm Soniox vừa dịch xong, không chờ hết câu.
  - Kiểm tra app nghe thấy gì: `.venv\Scripts\python tools\probe_app_audio.py 60 ms-teams.exe` rồi bấm *Make a test call* trong Teams.
- **Chế độ** (chiều Nói), luôn có ba lựa chọn. Trong ứng dụng họp chọn micro là CABLE Output, và "Phát giọng dịch vào" là CABLE Input:
  - *Giọng thật (không dịch)*: giọng micro đi thẳng vào cuộc họp (chất lượng đầy đủ, trễ khoảng 30 ms). Không dùng Soniox, không tính phí.
  - *Dịch khi giữ phím* (Ctrl phải, Alt phải, F8, F9, Pause, nút chuột bên): bình thường cuộc họp nghe giọng thật. Giữ phím thì giọng thật tắt dần (không có tiếng tách) và app dịch ngay trong lúc bạn nói: mỗi đoạn Soniox dịch xong là được đọc vào cuộc họp, không phải chờ thả phím. Thả phím nghĩa là ngừng dịch: phần chưa dịch được chốt câu, dịch và đọc nốt. Giọng thật chỉ bật lại khi giọng dịch đã đọc xong (tối đa chờ 10 giây nếu Soniox không trả lời), nên cuộc họp không bao giờ nghe hai giọng chồng nhau. App chỉ mở kết nối Soniox khi bạn bấm phím (giữ sẵn 0,3 giây âm thanh trước lúc bấm để không mất chữ đầu) và đóng lại sau khi đọc xong, nên lúc không giữ phím không tính phí. Các lần bấm liên tiếp được dịch lần lượt theo thứ tự.
  - *Luôn sẵn sàng dịch*: mọi lời bạn nói đều được dịch, kết nối Soniox suốt lúc chạy.
  - **Tự chuyển micro** (tab Thiết bị, thẻ Chiều Nói, công tắc *Tự chuyển micro của Teams, Zoom, trình duyệt sang cáp ảo khi dịch*, bật sẵn): khi "Phát giọng dịch vào" là micro ảo (vd `CABLE Input`) và chiều Nói bật, lúc bắt đầu dịch app tự đặt micro của Teams, Zoom và các trình duyệt là đầu kia của cáp (`CABLE Output`), qua cùng thiết lập "âm lượng và thiết bị theo ứng dụng" của Windows như *Qua cáp ảo*. Chỉ ứng dụng họp được chuyển; chính app và phần mềm ghi âm (OBS…) vẫn dùng micro thật. Tạm dừng vẫn giữ micro trên cáp (giọng thật của bạn đi vào cáp lúc đó), dừng hẳn, tắt chiều Nói hay thoát app thì trả lại micro mỗi ứng dụng có trước đó. Mọi thay đổi được ghi vào `mic_route_restore.json` trước khi làm, nên app bị tắt đột ngột thì lần mở sau tự trả lại. Ứng dụng đã chọn micro riêng trong cài đặt của nó phải chọn *Mặc định* hoặc `CABLE Output` (Teams mới: chọn hẳn `CABLE Output`); cuộc gọi đang diễn ra có thể cần tắt rồi bật lại micro.
  - **Khi chiều Nói không chạy** (chưa bấm Bắt đầu dịch, tắt Nói, hoặc chiều Nói bị lỗi) mà app vẫn đang mở, kể cả khi thu gọn hay chạy nền dưới khay, giọng micro được tự chuyển vào cáp: cuộc họp nghe giọng thật thay vì im lặng. Chỉ áp dụng khi "Phát giọng dịch vào" là micro ảo (tên có CABLE, Virtual, VB-Audio hoặc Voicemeeter), để không phát giọng bạn ra loa. Thoát hẳn app thì cuộc họp không nghe thấy bạn nữa: khi không dùng app, đổi micro trong ứng dụng họp về micro thật.
- **Tốc độ:** *Tốc độ đọc* (0,7–1,3, tab Họp: mỗi chiều Nghe / Nói một thanh riêng) và *Đuổi kịp* (1,0–1,5, tab Giọng dịch), đổi khi đang chạy; Ctrl+Alt+↑/↓ đổi tốc độ chiều Nghe.
- **Âm lượng:**
  - *Giọng gốc* (10–100%, tab Họp, thẻ Nghe) chỉnh âm lượng của ứng dụng họp trong Volume Mixer. Mặc định chỉ giảm trong lúc đang đọc giọng dịch rồi tự trả lại; bỏ tích ô đó để giảm suốt buổi. App khuếch đại lại phần âm thanh thu được để nhận dạng không bị ảnh hưởng. Âm lượng gốc được trả lại khi dừng hoặc thoát, kể cả lần mở sau nếu app bị tắt đột ngột.
  - *Dịch cho bạn* và *Dịch vào họp* (0–200%, tab Giọng dịch) chỉnh âm lượng giọng dịch của từng chiều.
  - *Giọng thật của bạn* (tab Giọng dịch): giọng micro đi thẳng vào cuộc họp (chế độ Giọng thật, lúc không giữ phím dịch, khi chiều Nói không chạy). *Tự cân âm lượng* kéo micro nhỏ lên ngang giọng dịch (tối đa +20 dB, không làm vỡ tiếng); *Giảm tiếng xung quanh* hạ những gì nhỏ hơn giọng bạn hơn 14 dB (người nói xa, TV, loa trong phòng) khi bạn không nói; *Âm lượng* 0–200% cộng thêm sau đó. Đổi được khi đang chạy.
- **Giọng đọc** (tab Giọng dịch): *Giọng dịch* đọc bản dịch cuộc họp cho bạn (chiều Nghe), *Giọng nói* là giọng của bạn phát vào cuộc họp (chiều Nói, luôn một giọng). Nhập tên giọng Soniox (Adrian, Maya, Daniel…) hoặc ID của giọng bạn đã clone trong Soniox Console (Project → Voices); tên sai bị báo ngay khi nhấn Enter.
  - *Mỗi người một giọng* (chiều Nghe): mỗi người trong cuộc họp được đọc bằng một giọng riêng. Ô *Giọng dịch* nhận nhiều giọng cách nhau bằng dấu phẩy theo thứ tự người nói (`Daniel, Maya, Owen`); hết danh sách thì app lấy thêm giọng khác. Dựa vào việc Soniox phân biệt người nói, nên có thể nhầm khi hai người nói chen nhau hay giọng giống nhau; số thứ tự người nói bắt đầu lại khi chiều Nghe khởi động lại.
  - *Tự chọn giọng nam/nữ theo người nói*: app đo cao độ giọng (`mt/pitch.py`) và đọc bằng giọng cùng loại, ưu tiên các giọng trong ô *Giọng dịch*. Mỗi câu được xét theo cao độ của chính câu gốc của nó (Soniox gửi bản dịch ngay sau từng đoạn gốc, nên app biết câu dịch ứng với đoạn âm thanh nào): dưới 150 Hz là nam, trên 175 Hz là nữ. Câu quá ngắn hoặc lưng chừng thì theo kết luận chung của người nói đó (dưới 160 Hz là nam). Nhờ vậy khi Soniox gộp một người nam và một người nữ vào cùng *Người N*, câu của ai vẫn được đọc đúng loại giọng; câu rất ngắn của người bị gộp vẫn có thể sai. Trẻ em được xếp là nữ. Log `%APPDATA%\MeetingTranslator\logs\pitch-<ngày>-<giờ>.log` ghi cao độ từng người (khi đổi từ 5 Hz) và từng câu được đọc: của ai, cao độ câu, giới tính theo câu hay theo người nói, giọng đọc (giữ 20 file gần nhất).
  - *Tên người nói*: khi app đã đo được giọng (bật *Tự chọn giọng nam/nữ theo người nói*), phụ đề và Transcript ghi **Nam 2** / **Nữ 3** thay cho *Người 2* (số là số Soniox đánh, đếm lại khi chiều Nghe kết nối lại; đo trên họp thật: biết sau 0,1–1,6 s người đó bắt đầu nói). Phụ đề ghi tên cả khi mới có một người nói (bật/tắt bằng *Hiện người nói*). Ở kiểu *Theo dòng* và *Đoạn liền*, khi một người nói lâu và tên ở đầu lời đã cuộn khỏi khung, dòng trên cùng bắt đầu lại bằng tên đó ("Nam 2: …", thay cho vài chữ cũ nhất) để lúc nào cũng biết ai đang nói.
  - *Cho phép 2 giọng dịch cùng lúc khi đổi người nói* (tab Họp, thẻ Nghe; mặc định tắt, đổi ngay khi đang chạy): khi một người nói ngay sau người khác, giọng dịch của người mới đọc luôn, không chờ giọng của người trước đọc xong. Đo trên log các cuộc họp thật: lúc đổi người, giọng của người mới chờ trung vị 1,2 s → 0,5 s, p90 3,6 s → 1,1 s (`docs/goals/overlap-voices.report.md`; đó là ước lượng, số đo thật xem bên dưới). Tối đa 2 giọng cùng lúc, người thứ 3 chờ một giọng đọc xong. Trên tai nghe (thiết bị 2 kênh) giọng thứ nhất lệch trái, giọng thứ hai lệch phải, không lệch hẳn nên một giọng một mình vẫn nghe cả hai tai; khi giọng mới vào, giọng đang đọc dở nhỏ lại còn 60% đến hết câu đó. Một người chỉ được giọng riêng sau khi đã có 2 câu được đọc (nhãn người nói Soniox tạo nhầm thoáng qua thì vẫn đọc lần lượt như cũ). Mỗi giọng một kết nối TTS riêng, không tốn thêm (TTS tính theo số chữ). Khi bật *Ghi log thô*, sự kiện `played` ghi lúc mỗi câu thật sự bắt đầu phát; đo độ chờ thật: `.venv\Scripts\python tools\measure_overlap.py real --calib calib.json` (calib.json: xem báo cáo).
- **Phụ đề:** vị trí có sẵn hoặc kéo tự do, cỡ chữ, độ đậm nền, câu gốc, tự ẩn khi im lặng. Chỉ hiện chữ đã chốt, nên chữ đã hiện không bao giờ bị sửa; riêng lời người khác nói sẵn bằng ngôn ngữ đích (vd. người Việt nói tiếng Việt khi bạn dịch sang tiếng Việt) thì hiện cả phần chưa chốt, chữ nhạt, có thể còn đổi: Soniox chốt loại lời này rất muộn (đo trên họp thật: ~5,4 s, so với ~1 s với lời được dịch), chờ chữ chốt thì phụ đề trễ hẳn so với giọng nói. Ba cách *Hiển thị*:
  - *Theo dòng* (mặc định, kiểu phụ đề truyền hình trực tiếp): khung cao đúng *Số dòng* (1–12; kéo khung cao/thấp cũng đổi số dòng). Chữ đi từ dòng trên cùng xuống; khung đầy thì chữ mới luôn ở dòng cuối và cả khối đẩy lên từng dòng.
  - *Đoạn liền (như Transcript)*: mỗi lượt nói là một đoạn bản dịch chảy liền (không chia cặp gốc/dịch theo từng câu), câu gốc nếu bật là một đoạn nhỏ riêng phía trên; đoạn mới khi đổi người nói, khi người nói dừng, hoặc khi ngừng ≥0,6 s đúng chỗ hết câu; tên người nói chỉ ghi khi đổi người; chữ hiện ngay (không hiện dần từng từ); khung cao đúng *Số dòng*, chữ mới ở dòng dưới cùng như *Theo dòng*.
  - *Theo câu*: *Giữ câu trước* (0–10 câu đã nói xong, cộng câu đang nói); câu cũ chỉ rời khung khi bản dịch câu mới bắt đầu hiện; khung tự cao thêm cho câu dài.

  Phụ đề chiều Nghe ghi *Người 1:*, *Người 2:*… (mỗi người một màu) ở câu mỗi khi đổi người nói, cả khi mới có một người nói; tắt bằng *Hiện người nói*.

  Bình thường chuột bấm xuyên qua phụ đề; giữ Ctrl để kéo phụ đề đi chỗ khác, Ctrl+Alt+E để kéo và đổi cỡ khung.
- **Biên bản và tóm tắt:** mỗi lần dịch ghi một file Markdown hai chiều vào `Documents\MeetingTranslator`. Tab *Biên bản* → *Tóm tắt bằng Claude* (model `claude-opus-5-5`, có fallback khi bị từ chối) tạo file `.tomtat.md` gồm tóm tắt, quyết định, việc cần làm, câu hỏi còn mở.
  - Người khác trong cuộc họp được tách theo giọng: *Người 1*, *Người 2*… (Soniox tự phân biệt, có thể nhầm; số thứ tự bắt đầu lại khi chiều Nghe khởi động lại). Câu gốc và bản dịch luôn nằm chung một mục, cắt theo đoạn Soniox trả về. Từ đệm (um, uh, mm-hmm, ờ, ừm) và chỗ nói lắp ("I, I, I think", "tôi sẽ tôi sẽ") được bỏ khi ghi biên bản và khi đọc giọng dịch; phụ đề bỏ từ đệm ngay khi hiện nhưng giữ chỗ nói lắp (cần các chữ phía sau mới biết). "Kiểu như," dùng làm từ đệm (bản dịch của "like,", nằm giữa hai dấu phẩy hoặc mở đầu câu) cũng được bỏ; "kiểu như Python" thì giữ. Mục chỉ có tiếng ậm ừ thì không ghi, không đọc. "Yeah", "Okay", "Ừ" được giữ trong phụ đề và biên bản vì là câu trả lời, nhưng giọng dịch không đọc một câu chỉ có "Ừ.", "Ờ.", "À." hay "Vâng.". Log thô (*Ghi log thô*) vẫn giữ nguyên văn.
  - **Micro nghe thấy loa** (không đeo tai nghe): câu mà chiều Nghe vừa nhận dạng, nếu micro thu lại, thì không được đọc vào cuộc họp, không ghi thành lời của *Tôi* và không hiện trên phụ đề chiều Nói (khi cuộc họp vừa có người nói, phụ đề chiều Nói hiện chậm khoảng 1 giây để kịp so). App so khớp chữ và thời điểm nói (`mt/echoguard.py`): một câu chỉ bị bỏ khi nó được nói đúng lúc phía cuộc họp đang nói (theo mốc âm thanh của Soniox), nên câu bạn trả lời ngay sau câu hỏi, dù lặp lại từ của câu hỏi, vẫn được giữ. App không khử âm, nên câu bị nhận dạng quá méo vẫn có thể lọt (thử trên một buổi họp thật: 88 mục *Tôi* còn 20, không mất câu nào bạn thật sự nói). App báo một lần mỗi buổi khi gặp trường hợp này; đeo tai nghe vẫn là cách chắc chắn nhất.
- **Hồ sơ:** lưu ngôn ngữ, từ khoá, thiết bị, phụ đề, tốc độ thành hồ sơ theo khách hàng hay loại họp; đổi bằng ô *Hồ sơ* ở đầu cửa sổ.
- **Không dịch** (chiều Nghe): tắt công tắc *Dịch* thì app không gửi yêu cầu dịch cho Soniox, chỉ nhận dạng giọng nói và hiện câu gốc làm phụ đề (biên bản ghi là *Gốc*). Dùng khi bạn chỉ cần phụ đề cùng ngôn ngữ và không muốn trả phí phần dịch. Chiều Nói luôn dịch.
- **Chất lượng dịch (thử nghiệm)** (tab Cài đặt): *Chốt câu nhanh* (chiều Nghe chốt câu mỗi khi người nói ngừng 0,3 giây; tắt thì chậm hơn ~1–2 giây nhưng Soniox dịch cả câu), *Ghi log thô*: mỗi lần dịch ghi mọi sự kiện Soniox, kể cả bản tạm và lúc chốt câu, vào `%APPDATA%\MeetingTranslator\logs\<listen|speak>-<ngày>-<giờ>.jsonl` (dòng đầu là cấu hình; sự kiện `language` ghi ngôn ngữ Soniox nhận ra mỗi khi nó đổi, để biết câu nào bị nghe nhầm sang ngôn ngữ đích nên không được dịch), và *Lưu file âm thanh*: ghi đúng phần âm thanh gửi cho Soniox (WAV 16 kHz mono, khoảng 115 MB/giờ) vào file `.wav` cùng tên, để chạy lại qua dịch vụ khác mà so sánh; và giọng dịch app đã đọc vào `<listen|speak>-voice-<ngày>-<giờ>.wav` (16 kHz mono, các giọng chồng nhau được trộn như lúc phát, đã tăng tốc nếu phải đuổi kịp, chưa áp âm lượng; chỗ app không đọc là im lặng nên khớp giờ với file âm thanh nghe được). Chỉ có file giọng dịch khi chiều đó có phát giọng dịch (*Giọng thật* thì không). Log và file âm thanh có nội dung cuộc họp, xoá khi không cần.

**Câu bị nghe nhầm ngôn ngữ.** Khi người nói đổi ngôn ngữ (ví dụ nói tiếng Hàn ngay sau tiếng Việt), Soniox có thể nghe vài chữ đầu câu thành ngôn ngữ đích. Chữ thuộc ngôn ngữ đích thì không được dịch, nên phần đó bị mất (`아침에 메일` thành "À, chị mê mấy"). App nhận ra trường hợp này khi trong cùng một câu của cùng một người, tối đa 5 chữ ngôn ngữ đích đứng ngay trước lời gốc tiếng khác. Khi đó app giữ bản dịch phần sau đến hết câu đầu tiên, rồi nhờ AI dịch lại cả câu, đoán phần đầu theo cách đọc. AI chậm quá 2 giây hoặc lỗi thì dùng bản dịch của Soniox như cũ. Câu đó được gửi cho nhà cung cấp AI; tắt ở tab Cài đặt, mục *Dịch lại bằng AI câu bị nghe nhầm ngôn ngữ* (mặc định bật), khi đó không câu họp nào được gửi cho AI. App chọn AI nhanh nhất trong các nhà cung cấp đã nhập khoá (đo qua OpenRouter trên câu thật: GPT-5.6 Luna, khoảng 1,5 giây; nên OpenAI hoặc OpenRouter được ưu tiên). Khi bật *Ghi log thô* hoặc *Lưu file âm thanh*, mỗi câu dịch lại được ghi một dòng vào `logs\mishear.log` (câu gốc, bản dịch của AI và của Soniox); khi bật *Lưu file âm thanh* thì kèm đoạn âm thanh `logs\mishear-<chiều>-<giờ>.wav` để nghe kiểm. Tắt cả hai thì không có gì được ghi ra đĩa. Câu bị nghe nhầm hoàn toàn, không có chữ tiếng khác nào, thì không nhận ra được.
- **Transcript trực tiếp (Ctrl+Alt+L):** khung nổi hiện từng câu đã chốt của cuộc họp ở cả hai chiều (giờ, *Người N* hoặc *Tôi*, lời gốc và bản dịch), có cả khi tắt *Lưu biên bản*. Mở bằng phím (đổi được ở tab Cài đặt, mục "Phím tắt cuộc họp"), nút *Transcript trực tiếp* ở tab Họp hoặc menu khay; bấm lại phím hoặc ✕ để ẩn, câu mới vẫn được nhận khi ẩn. Mỗi dòng có một nút cho mỗi ngôn ngữ gán cho phím Ctrl+Alt+1/2/3 ở thẻ Nói: bấm thì câu đó được đọc vào cuộc họp bằng giọng dịch của chiều Nói, bằng ngôn ngữ ấy (vd. người Mỹ lỡ câu tiếng Hàn: bấm EN), sau câu đang đọc dở; ngôn ngữ đích của chiều Nói không đổi. Câu đã có sẵn ở ngôn ngữ đó (bản dịch hoặc lời gốc) thì đọc luôn; nếu không, AI dịch **lời gốc** (bản dịch sẵn có gửi kèm để tham khảo chỗ bị nghe sai; câu bị nghe nhầm ngôn ngữ đã được AI sửa thì dịch từ bản dịch đã sửa), chỉ kèm những *Thuật ngữ dịch* có trong câu. AI: Claude Haiku 5.5 trước (đo qua OpenRouter: ~1,3 s, ~$0,00003 một câu; bản dịch nhiều dòng của một đoạn dài được đọc liền), rồi các AI nhanh khác có khoá. Dừng chuột trên một nút ngôn ngữ ~0,15 s là app dịch trước dòng đó sang ngôn ngữ của nút (chỉ khi chiều Nói đang chạy; lướt qua thì không), nên bấm là đọc sớm hơn. Ở chế độ *Dịch khi giữ phím*, câu phát lại đi qua một kết nối TTS giữ sẵn (không tốn phí), không phải mở mới mỗi lần. Tiến trình hiện ngay dưới câu (*đang dịch…*, *đang đọc…*, *đã đọc*, lỗi), và biên bản có thêm dòng *Phát lại EN: …*. Nút mờ khi chiều Nói không chạy, đang dùng giọng thật hoặc chưa chọn nơi phát giọng dịch (rê chuột để xem lý do). Khung luôn nổi trên cùng, không lấy focus khỏi app họp, và như khung phụ đề, chuột xuyên qua khung xuống cửa sổ bên dưới cho đến khi giữ Ctrl (giữ Ctrl để bấm nút ngôn ngữ, kéo, đổi cỡ khung; Ctrl + Shift + lăn để cuộn); Ctrl + lăn chuột trên khung (hoặc *Độ đậm Transcript* ở tab Cài đặt) chỉnh độ mờ 30–100%; vị trí, cỡ và độ mờ được nhớ. Một dòng kết thúc khi đổi người nói, khi Soniox thấy người nói dừng (~1,5 s im lặng), hoặc khi người nói ngừng ≥0,6 s đúng chỗ hết câu; lời đã ở ngôn ngữ đích nói liền không ngừng thì cắt ở chỗ hết câu sau ~800 ký tự. Giữ 500 câu gần nhất (file biên bản giữ đủ). Câu người khác đang nói hiện ngay ở cuối khung (chữ nhạt, *đang nói…*, chưa có nút) và cập nhật như phụ đề; một dòng chỉ được chốt khi cả đoạn xong, nên trước đây đoạn dài hiện chậm hơn phụ đề trung vị 5 s. Câu của bạn hiện trễ ~2 giây (chờ kiểm tra tiếng vọng), không có dòng tạm; câu phát lại dùng giọng chính, không theo giọng từng người.
- **Ghi chú (Ctrl+Alt+N):** khung nổi để bạn ghi và xem ghi chú trong lúc họp (chương trình họp, tên người, số liệu, ý cần nói). Mở bằng phím (đổi được ở tab Cài đặt, mục "Phím tắt cuộc họp"), nút *Ghi chú* ở tab Họp hoặc menu khay; bấm lại phím hoặc ✕ để ẩn. Gõ thẳng vào khung; app tự lưu sau mỗi lần gõ vào `%APPDATA%\MeetingTranslator\notes.txt`, ghi chú còn nguyên khi mở lại app. Khung luôn nổi trên cùng; kéo thanh tiêu đề để di chuyển, kéo cạnh hoặc góc để đổi cỡ. Ctrl + lăn chuột trên khung (hoặc *Độ đậm Ghi chú* ở tab Cài đặt) chỉnh độ mờ 30–100%, Ctrl + Shift + lăn đổi cỡ chữ; vị trí, cỡ khung, cỡ chữ và độ mờ được nhớ. Khác Transcript trực tiếp, khung này nhận chuột và bàn phím như cửa sổ thường: bấm vào là con trỏ gõ chữ chuyển sang khung, bấm lại cửa sổ họp để gõ ở đó.
  - **Đọc một dòng ghi chú vào cuộc họp:** mỗi câu là một dòng, kết thúc ở chỗ bấm Enter (dòng dài tự xuống hàng vẫn là một câu). Rê chuột lên một dòng thì ở mép phải hàng đó hiện một nút cho mỗi ngôn ngữ gán cho phím Ctrl+Alt+1/2/3 ở thẻ Nói, như trong Transcript trực tiếp. Bấm thì AI dịch cả dòng sang ngôn ngữ ấy và giọng dịch của chiều Nói đọc vào cuộc họp, sau câu đang đọc dở. Dấu đầu dòng (`-`, `•`, `1.`, `2)`) không được đọc. Dừng chuột trên nút ~0,15 s là app dịch trước. Tiến trình (*đang dịch…*, *đang đọc…*, *đã đọc*, lỗi) hiện ở dòng dưới đáy khung, và biên bản có thêm dòng *Phát lại EN (ghi chú): …*. Nút mờ khi chiều Nói không chạy, đang dùng giọng thật hoặc chưa chọn nơi phát giọng dịch.
- **Thu gọn:** nút *Thu gọn* ở đầu cửa sổ (hoặc *Thu gọn* trong menu khay) đổi app thành một thanh nổi nhỏ, mặc định ở góc trên bên phải màn hình: bấm *Bắt đầu / Dừng* để dịch, *Mở rộng* để về cửa sổ đầy đủ. Kéo thanh đến chỗ khác thì app nhớ vị trí; lần sau mở app vẫn ở chế độ bạn đang dùng.
- **Khay hệ thống:** biểu tượng đổi màu theo trạng thái (xám tắt, vàng đang kết nối, xanh đang dịch, đỏ lỗi). Menu chuột phải: bắt đầu/dừng, dùng giọng thật (như Ctrl+Alt+V), phụ đề, chỉnh vị trí, Transcript trực tiếp, Ghi chú, mở biên bản, thoát. Đóng cửa sổ thì app thu nhỏ xuống khay.
- **Khoá API** (tab Cài đặt): lưu trong Windows Credential Manager, không ghi ra file. File `.env` cạnh app vẫn được đọc và được ưu tiên.
- **Phím tắt toàn cục:** Ctrl+Alt+S bắt đầu/dừng, Ctrl+Alt+P tạm dừng/tiếp tục (vẫn ghi vào cùng biên bản, đồng hồ chạy tiếp, không tính phí lúc dừng; hai phím này đổi được ở tab Cài đặt, mục "Phím tắt cuộc họp"), Ctrl+Alt+V chuyển giữa giọng thật và chế độ dịch (chiều Nói), Ctrl+Alt+1/2/3 dịch lời bạn sang ngôn ngữ gán cho phím đó, đổi ngay không cần kết nối lại (họp với người nhiều nước, vd. Hàn và Mỹ; gán ngôn ngữ và đổi phím ở thẻ Nói), Ctrl+Alt+C ẩn/hiện phụ đề, Ctrl+Alt+E chỉnh vị trí (đổi được ở tab Cài đặt), Ctrl+Alt+↑/↓ tốc độ đọc.
- **Tự đặt phím tắt:** ở tab Cài đặt (mục *Phím tắt cuộc họp*) và thẻ Nói (*Phím đổi ngôn ngữ*) bấm vào ô phím rồi bấm tổ hợp mới (Esc giữ phím cũ, Delete tắt). Có thể dùng một phím đơn F1–F24, Pause, Scroll Lock, Insert. App không nhận phím trùng với phím tắt khác, và báo khi phím đang bị app khác dùng.
- Cài đặt lưu ở `%APPDATA%\MeetingTranslator\settings.json`. Mỗi máy chỉ chạy được một bản app cùng lúc.

## Kiểm tra key trước (không cần mic hay loa)

```powershell
python tests/smoke_test.py
```

Script dùng Soniox TTS tạo câu nói mẫu tiếng Anh và tiếng Việt (có số liệu), stream qua STT + dịch như một cuộc họp thật, rồi in ra lời nhận dạng, bản dịch và độ trễ. Audio được lưu trong `smoke_out/`. Tốn khoảng $0,01. Audio TTS rất sạch nên kết quả là trường hợp tốt nhất; chất lượng thật phải đánh giá bằng bản ghi âm thật.

## Chạy

```powershell
python main.py devices                       # xem danh sách thiết bị

# Chiều nghe: mở cuộc họp hoặc một video tiếng Anh rồi chạy
python main.py listen --engine soniox
python main.py listen --engine openai

# Chiều nói
python main.py speak --engine soniox --out speakers     # thử trước, nghe trực tiếp qua loa
python main.py speak --engine soniox                    # phát vào mic ảo (CABLE Input)
python main.py speak --engine openai

# Nghe video tiếng Anh bằng giọng Việt: trong Volume mixer đặt output của trình duyệt là CABLE Input
python main.py speak --engine soniox --src en --dst vi --mic "CABLE Output" --out speakers --max-speed 1.2
```

Dừng bằng `Ctrl+C`. Tuỳ chọn thường dùng:

- `--terms "BigIn, corBase, sprint"`: glossary cho Soniox. OpenAI không hỗ trợ glossary.
- `--voice Adrian`: giọng TTS của Soniox.
- `--device`, `--mic`, `--out`: chọn thiết bị bằng số thứ tự hoặc một phần tên.
- `--log run.jsonl`: ghi mọi event kèm thời gian (giây tính từ lúc bắt đầu).
- `--save-wav out.wav`: lưu giọng dịch (bản chưa tăng tốc hay bỏ câu).
- `--tts-speed 1.1`: tốc độ đọc của Soniox TTS (0,7–1,3), mặc định 1,1 vì bản dịch tiếng Việt thường dài hơn câu gốc.
- `--max-speed 1.2`: câu nào đã tổng hợp xong mà vẫn phải chờ tới lượt thì được đọc nhanh hơn, tối đa 1,2 lần (cộng thêm vào `--tts-speed`), giữ nguyên cao độ. Câu đang tổng hợp dở vẫn phát ngay ở tốc độ thường. Mặc định 1.0 là tắt. Chỉ có ở Soniox.
- `--max-lag 5`: khi giọng dịch chậm quá 5 giây, bỏ câu cũ, nhảy tới câu mới; câu mới nhất không bao giờ bị bỏ. Mặc định 0 là tắt. Chỉ có ở Soniox. Không nên bật khi họp, vì người nghe sẽ mất câu.

## Phép thử so sánh

Thu khoảng 10 phút anh nói tiếng Việt theo kiểu họp thật (có chen thuật ngữ tiếng Anh), lưu WAV 16-bit:

```powershell
ffmpeg -i ghi-am.m4a -ac 1 -ar 16000 -c:a pcm_s16le vi.wav

python main.py speak --engine soniox --file vi.wav --out none --log soniox.jsonl --save-wav soniox.wav
python main.py speak --engine openai --file vi.wav --out none --log openai.jsonl --save-wav openai.wav
```

File được stream theo tốc độ thật, nên 10 phút audio chạy mất 10 phút. Trong log:

- `src`: lời gốc nhận dạng được. `dst`: bản dịch. `endpoint`: hết một lượt nói.
- `audio_start`: thời điểm giọng dịch bắt đầu phát sau một khoảng lặng.

Hai chỉ số cần so: tỉ lệ câu `dst` sai nghĩa (đọc tay), và độ trễ từ `src` tới `audio_start` kế tiếp. Làm tương tự cho chiều nghe với một bản ghi họp tiếng Anh và lệnh `listen --file`.

Chi phí cho 10 phút: Soniox khoảng $0,03 cho STT + dịch (chưa tính TTS), OpenAI khoảng $0,34.

## Khác biệt thiết kế giữa hai engine

| | Soniox (cascade) | OpenAI (một khối) |
|---|---|---|
| Kiểm soát câu trước khi phát | Có: chỉ đọc text đã chốt, từng câu | Không |
| Glossary | Có (`context.terms`) | Không |
| Giọng | Chọn được voice | Tự bám theo giọng người nói, không chọn được |
| Trộn Việt–Anh trong một câu | `language_hints: [vi, en]` | Tài liệu cảnh báo có thể bị giật, hoặc im với đoạn đã là tiếng Anh |
| Độ trễ | Chờ hết câu rồi mới TTS | Phát dần khi đủ ngữ cảnh |

## Giới hạn của PoC

- Soniox `speak` đọc một câu 0,2 giây sau dấu chấm câu (`end_flush`), hoặc sau 1,2 giây không có chữ dịch mới nếu câu chưa có dấu kết thúc (`idle_flush` trong `mt/soniox.py`). Nói ngập ngừng giữa câu có thể bị đọc thành hai mẩu.
- Kết nối TTS được mở sẵn và giữ bằng `keep_alive` mỗi 25 giây. Nhận dạng dùng `max_endpoint_delay_ms` 1500 (đổi bằng biến môi trường `SONIOX_ENDPOINT_DELAY_MS`).
- Giọng dịch chỉ bắt đầu sau khi nghe xong câu gốc, nên một câu dài 4 giây sẽ trễ ít nhất khoảng 4 giây so với lúc người nói bắt đầu câu.
- Chưa có push-to-talk: mic luôn mở, tiếng ồn nền cũng được gửi đi.
- Phụ đề hiện ở console, chưa có cửa sổ overlay.
- Giọng dịch chỉ phát vào mic ảo, anh không nghe lại được; theo dõi qua dòng text `EN`.
- Không tự kết nối lại khi rớt mạng. Soniox giới hạn 300 phút mỗi stream.
- Audio của cuộc họp được gửi tới bên thứ ba. Kiểm tra NDA với khách hàng trước khi dùng cho họp thật.

## Cấu trúc

```
app.py             app máy tính (Tkinter)
build.bat          đóng gói PyInstaller; tools/make_icon.py tạo icon
installer.iss      file cài Inno Setup (build.bat gọi)
mt/proc_capture.py thu âm theo tiến trình (WASAPI process loopback, ctypes)
mt/transcript.py   ghi biên bản hai chiều
mt/transcriptwin.py khung Transcript trực tiếp, nút đọc lại câu bằng ngôn ngữ khác
mt/noteswin.py     khung Ghi chú nổi trên cuộc họp
mt/linetrans.py    dịch một câu của biên bản để đọc lại vào cuộc họp
mt/echoguard.py    nhận ra tiếng cuộc họp micro thu lại từ loa (so với chữ chiều Nghe)
mt/fillers.py      bỏ từ đệm và chỗ nói lắp khỏi biên bản
mt/summary.py      tóm tắt biên bản bằng Claude hoặc nhà cung cấp khác
mt/llm.py          danh sách nhà cung cấp AI (Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter), gọi API qua HTTPS
mt/toast.py        thông báo nhỏ cạnh con trỏ chuột (tạm dừng, phím đổi ngôn ngữ; không lấy focus)
mt/keystore.py     lưu khoá API trong Windows Credential Manager
mt/tray.py         biểu tượng khay hệ thống
main.py            CLI, ghi log, điều phối
mt/session.py      chạy hai chiều Nghe/Nói nền cho app
mt/overlay.py      khung phụ đề nổi
mt/captions.py     gom sự kiện thành dòng phụ đề
mt/settings.py     cài đặt app (JSON)
mt/winutil.py      phím tắt toàn cục, cửa sổ click xuyên qua (ctypes)
mt/pace.py         đuổi kịp: tăng tốc câu bị xếp hàng
mt/audio.py        WASAPI loopback / mic / phát ra thiết bị, đọc WAV, resample
mt/soniox.py       STT + dịch, TTS
mt/openai_rt.py    gpt-realtime-translate
mt/text.py         cắt câu, hiển thị console
tests/mock_test.py test luồng message với server giả lập
tests/pace_test.py test đuổi kịp
tests/app_test.py  test cài đặt, phụ đề, session, giữ phím để nói, biên bản, hồ sơ, khoá,
                   tóm tắt (server giả), thu âm theo tiến trình (thật), giao diện
```

Model mặc định: `stt-rt-v6`, `tts-rt-v2`, `gpt-realtime-translate`, `gpt-realtime-whisper` (transcript nguồn). Đổi qua biến môi trường, xem đầu mỗi file engine.

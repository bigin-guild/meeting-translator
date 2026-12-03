// Fake data for the design screens: an invented product-release meeting, no real people, content or keys.
// It is the first draft of what the engine will send over IPC.

export type SpeakerId = 1 | 2 | 3 | 4 | 5 | 6

export interface Speaker {
  id: SpeakerId
  name: string
}

export interface Line {
  time: string
  speaker: SpeakerId
  translation: string
  source: string
}

export const SPEAKERS: Speaker[] = [
  { id: 1, name: 'An' },
  { id: 2, name: 'Kenji' },
  { id: 3, name: 'Sarah' },
  { id: 4, name: 'Bình' },
]

export const speakerName = (id: SpeakerId) => SPEAKERS.find((s) => s.id === id)?.name ?? `Người nói ${id}`

export const LINES: Line[] = [
  { time: '10:41:52', speaker: 2, translation: 'Chào mọi người, hôm nay mình chốt kế hoạch phát hành bản 2.4.', source: "Hi everyone, today let's lock the release plan for version 2.4." },
  { time: '10:42:05', speaker: 3, translation: 'Bản dựng thử đã qua kiểm thử hồi quy tối qua.', source: 'The beta build passed regression testing last night.' },
  { time: '10:42:19', speaker: 2, translation: 'Còn hai lỗi nhỏ ở màn hình cài đặt, nhóm giao diện sẽ sửa trong tuần.', source: 'Two small bugs remain on the settings screen; the UI team will fix them this week.' },
  { time: '10:42:37', speaker: 3, translation: 'Mình đề xuất phát hành vào thứ Sáu, sau buổi kiểm tra cuối.', source: 'I suggest we release on Friday, after the final check.' },
  { time: '10:42:58', speaker: 2, translation: 'Đồng ý. Phần dịch phụ đề cần thêm một vòng kiểm thử với nhóm hỗ trợ.', source: 'Agreed. The caption translation needs one more test round with the support team.' },
]

/** The newest words, still being recognised: shown in --caption-partial. */
export const PARTIAL = { speaker: 3 as SpeakerId, translation: 'Mình sẽ gửi lịch kiểm thử', source: "I'll send the test schedule" }

export const LANGUAGES = [
  { value: 'auto', label: 'Tự nhận diện' },
  { value: 'vi', label: 'Tiếng Việt' },
  { value: 'en', label: 'English' },
  { value: 'ja', label: '日本語' },
  { value: 'ko', label: '한국어' },
  { value: 'zh', label: '中文' },
]

export const LISTEN_SOURCES = [
  { value: 'system', label: 'Toàn bộ âm thanh hệ thống' },
  { value: 'app-teams', label: 'Ứng dụng: Microsoft Teams' },
  { value: 'app-zoom', label: 'Ứng dụng: Zoom' },
  { value: 'cable', label: 'Cable: CABLE-A Output' },
]

export const MICS = [
  { value: 'mic-default', label: 'Micro (Realtek Audio)' },
  { value: 'mic-headset', label: 'Tai nghe USB' },
]

export const OUTPUTS = [
  { value: 'speakers', label: 'Loa (Realtek Audio)' },
  { value: 'headset', label: 'Tai nghe USB' },
]

export const VOICES = [
  { value: 'soniox-f1', label: 'Nữ, trầm · Soniox' },
  { value: 'soniox-f2', label: 'Nữ, sáng · Soniox' },
  { value: 'soniox-m1', label: 'Nam, ấm · Soniox' },
  { value: 'clone-1', label: 'Giọng nhân bản 1' },
]

export const AI_PROVIDERS = [
  { value: 'openai', label: 'OpenAI' },
  { value: 'anthropic', label: 'Anthropic' },
  { value: 'gemini', label: 'Gemini' },
  { value: 'deepseek', label: 'DeepSeek' },
  { value: 'openrouter', label: 'OpenRouter' },
]

export const HOTKEYS = [
  { action: 'Bắt đầu / dừng', keys: ['Ctrl', 'Alt', 'S'] },
  { action: 'Tạm dừng / tiếp tục', keys: ['Ctrl', 'Alt', 'P'] },
  { action: 'Chuyển giọng thật / giọng dịch', keys: ['Ctrl', 'Alt', 'V'] },
  { action: 'Đổi ngôn ngữ nói 1 / 2 / 3', keys: ['Ctrl', 'Alt', '1–3'] },
  { action: 'Hiện / ẩn phụ đề', keys: ['Ctrl', 'Alt', 'C'] },
  { action: 'Chỉnh vị trí phụ đề', keys: ['Ctrl', 'Alt', 'E'] },
  { action: 'Tốc độ đọc nhanh / chậm', keys: ['Ctrl', 'Alt', '↑ ↓'] },
  { action: 'Bản ghi trực tiếp', keys: ['Ctrl', 'Alt', 'L'] },
  { action: 'Ghi chú', keys: ['Ctrl', 'Alt', 'N'] },
]

export const PROFILES = [
  { id: 'internal', name: 'Họp nội bộ', detail: 'Nghe EN → VI · Nói tắt · Phụ đề từng dòng', active: true },
  { id: 'client-jp', name: 'Khách hàng Nhật', detail: 'Nghe JA → VI · Nói VI → JA · Giọng nữ trầm', active: false },
  { id: 'webinar', name: 'Hội thảo trực tuyến', detail: 'Nghe tự nhận diện → VI · Chỉ phụ đề, chạy liên tục', active: false },
]

export const NOTES = {
  title: 'Kế hoạch phát hành 2.4',
  meta: 'Hôm nay · 10:40–11:05 · 4 người nói',
  summary: [
    'Bản dựng thử 2.4 đã qua kiểm thử hồi quy.',
    'Dự kiến phát hành thứ Sáu, sau buổi kiểm tra cuối.',
    'Phần dịch phụ đề cần thêm một vòng kiểm thử với nhóm hỗ trợ.',
  ],
  todos: [
    { text: 'Sửa hai lỗi ở màn hình cài đặt', owner: 'Nhóm giao diện', done: false },
    { text: 'Gửi lịch kiểm thử phụ đề cho nhóm hỗ trợ', owner: 'Sarah', done: false },
    { text: 'Chuẩn bị ghi chú phát hành', owner: 'An', done: true },
  ],
  body: 'Nhóm hỗ trợ muốn thử phụ đề với cả tiếng Nhật và tiếng Hàn trước khi phát hành. Nếu kiểm tra cuối có lỗi chặn, lùi ngày phát hành sang thứ Hai.',
}

/** Deterministic level-meter bars (0..1), so screenshots are stable. */
export const LEVELS = [0.35, 0.6, 0.85, 0.5, 0.95, 0.7, 0.4, 0.8, 0.55, 0.3, 0.65, 0.9, 0.45, 0.75, 0.5, 0.35]

// The API key fields (first run, Settings › AI) and the cable step: the state of a field while a key is typed and
// checked, and the words the design shows. Pure, so node --test can load it. A key typed lives only in a field's
// state, and leaves it once saved: the app never sends a saved key back.

/** What stands for a saved key: no character of it. */
export const MASK = '•'.repeat(12)

export type Checked = 'valid' | 'rejected' | null

/** `key_status` and `key_check`'s answer for one key. */
export interface KeyStatus {
  name: string
  present: boolean
  /** Checked in this run of the app. */
  checked: Checked
}

export interface KeysView {
  first_run: boolean
  keys: KeyStatus[]
}

/** `cable_status`'s answer. */
export type CableStatus =
  | { state: 'found'; play: string; record: string }
  | { state: 'missing' }
  | { state: 'error'; message: string }

export type Phase = 'idle' | 'checking' | 'valid' | 'rejected' | 'error'

export interface KeyField {
  draft: string
  phase: Phase
  /** The app's message when the check failed. */
  error: string | null
}

/** A key's service, as its field words it. */
export interface Service {
  /** The key's name in the store and the environment. */
  name: string
  placeholder: string
  help: string
  /** Under the field once its key is checked and saved. */
  saved: string
  rejected: string
}

export const SONIOX: Service = {
  name: 'SONIOX_API_KEY',
  placeholder: 'Dán key từ console.soniox.com',
  help: 'Key được lưu trong Windows Credential Manager, không lưu vào tệp.',
  saved: 'Key được lưu trong Windows Credential Manager, không lưu vào tệp.',
  rejected: 'Soniox không nhận key này. Kiểm tra key còn hạn trong console.soniox.com rồi dán lại.',
}

/** The AI provider's key, by the provider's id as `settings_view` lists it. */
export function aiService(provider: { id: string; name: string }): Service {
  return {
    name: `${provider.id.toUpperCase()}_API_KEY`,
    placeholder: 'Dán key của nhà cung cấp',
    help: 'Không bắt buộc. Thiếu key thì các tính năng AI tắt, phần dịch vẫn chạy.',
    saved: 'Đã kiểm tra và lưu key vào Windows Credential Manager.',
    rejected: `${provider.name} không nhận key này. Kiểm tra key rồi dán lại.`,
  }
}

export const emptyField = (): KeyField => ({ draft: '', phase: 'idle', error: null })

/** What is typed; nothing while a key is being checked, so the answer cannot land on another key. */
export const typed = (f: KeyField, text: string): KeyField =>
  f.phase === 'checking' ? f : { draft: text, phase: 'idle', error: null }

export const checking = (f: KeyField): KeyField => ({ ...f, phase: 'checking', error: null })

/** The check's answer: an accepted key is saved, so the field lets it go; a refused one stays to be corrected. */
export function answered(f: KeyField, s: KeyStatus): KeyField {
  if (s.checked === 'valid') return { draft: '', phase: 'valid', error: null }
  return { ...f, phase: 'rejected', error: null }
}

export const failed = (f: KeyField, message: string): KeyField => ({ ...f, phase: 'error', error: message })

export function help(f: KeyField, service: Service): { text: string; error: boolean } {
  if (f.phase === 'rejected') return { text: service.rejected, error: true }
  if (f.phase === 'error' && f.error) return { text: f.error, error: true }
  if (f.phase === 'valid') return { text: service.saved, error: false }
  return { text: service.help, error: false }
}

/** The first run's key step: a key checked and saved in this run, in this field or in Settings › AI. */
export const stepDone = (f: KeyField, s: KeyStatus | undefined): boolean =>
  f.phase === 'valid' || (!!s?.present && s.checked === 'valid')

export const keyOf = (view: KeysView | null, name: string): KeyStatus | undefined =>
  view?.keys.find((k) => k.name === name)

/** A saved key shows as the mask, an empty field as the service's hint. */
export const placeholder = (s: KeyStatus | undefined, service: Service): string =>
  s?.present ? `${MASK} đã lưu` : service.placeholder

/** Settings › AI's Soniox badge: valid only once checked in this run (the window never asks the network itself). */
export function sonioxBadge(s: KeyStatus | undefined): { label: string; tone: 'success' | 'outline' | 'missing' } {
  if (s?.present && s.checked === 'valid') return { label: 'Hợp lệ', tone: 'success' }
  if (s?.present) return { label: 'Đã lưu', tone: 'outline' }
  return { label: 'Chưa có', tone: 'missing' }
}

/** A device without its driver's name: "CABLE Input (VB-Audio Virtual Cable)" is "CABLE Input". */
const short = (name: string) => name.replace(/\s*\([^)]*\)\s*$/, '')

/** The first run's cable step: `null` before the check. */
export function cableView(c: CableStatus | null): { label: string; found: boolean; text: string; retry: boolean } {
  if (!c) return { label: 'Chưa kiểm tra', found: false, text: 'Cần cho chiều Nói. Chỉ nghe và xem phụ đề thì có thể bỏ qua.', retry: false }
  if (c.state === 'found') {
    const [play, record] = [short(c.play), short(c.record)]
    return {
      label: 'Đã tìm thấy', found: true, retry: false,
      text: `${play} và ${record} có sẵn. Trong Teams hoặc Zoom, chọn ${record} làm micro.`,
    }
  }
  if (c.state === 'error') return { label: 'Chưa có', found: false, text: c.message, retry: true }
  return {
    label: 'Chưa có', found: false, retry: true,
    text: 'Chưa thấy cable ảo. Tải VB-Audio Virtual Cable ở vb-audio.com/Cable, cài xong bấm Kiểm tra lại. Chỉ nghe và xem phụ đề thì có thể bỏ qua.',
  }
}

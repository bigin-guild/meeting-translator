// The main window from the session's status and choices (the `session_*` commands, the `mt-live` event). Pure, so
// node --test can load it.

import type { MainControls, MainView, Option } from './session.ts'

export type DirName = 'listen' | 'speak'
export type DirState = 'off' | 'starting' | 'on' | 'error'

export interface Problem {
  kind: 'key' | 'connection' | 'other' | 'no_audio'
  dir: DirName | ''
  text: string
}

export interface LiveStatus {
  mode: 'real' | 'replay'
  active: boolean
  paused: boolean
  listen: DirState
  speak: DirState
  elapsed_s: number
  error: Problem | null
  /** Listen's silence hint; Speak's mic without signal. */
  no_audio: Problem | null
  no_signal: Problem | null
  note: { text: string; error: boolean } | null
  /** Why a transcript line cannot be read into the meeting now; `null`: it can. */
  replay_off?: string | null
  /** The language a line is read in (the Speak direction's). */
  replay_lang?: string
  /** Grows with each status the app sends. */
  seq: number
}

/** Whether `next` may replace `prev`: a command's answer overtaken by a newer event is dropped. */
export function newer(prev: LiveStatus | null, next: LiveStatus): boolean {
  return !prev || next.seq >= prev.seq
}

export interface DirConfig {
  enabled: boolean
  src: string
  dst: string
  source: string
  device: string
  mode: string
  captions: boolean
  voice: boolean
  voice_out: string
  quick_langs: string[]
}

export interface MainConfig {
  listen: DirConfig
  speak: DirConfig
  ptt_label: string
  profile: string
  /** The Start hotkey as saved (`Ctrl+Alt+S`). */
  run_hotkey?: string
}

export interface DeviceList {
  sources: Option[]
  mics: Option[]
  /** The outputs a translated voice can play into. */
  outs: Option[]
  voice_out_found: boolean
}

/** Radix Select takes no empty value: Windows' default mic is shown under this one. */
export const DEFAULT_MIC = 'default'

const LANG_LABELS: Record<string, string> = {
  auto: 'Tự nhận diện',
  vi: 'Tiếng Việt',
  en: 'English',
  ja: '日本語',
  ko: '한국어',
  zh: '中文',
  fr: 'Français',
  de: 'Deutsch',
  es: 'Español',
  th: 'ไทย',
  id: 'Bahasa Indonesia',
}
// app.py's LANGS, in its order
const LANGS = ['vi', 'en', 'ja', 'ko', 'zh', 'fr', 'de', 'es', 'th', 'id']
export const langLabel = (code: string) => LANG_LABELS[code] ?? code
const langOptions = (codes: string[]) => codes.map((value) => ({ value, label: langLabel(value) }))

const DIR_LABEL: Record<DirName, string> = { listen: 'Nghe', speak: 'Nói' }

/** Seconds as hh:mm:ss. */
export function formatSeconds(s: number): string {
  const total = Math.max(0, Math.floor(s))
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(Math.floor(total / 3600))}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`
}

/** The status's view; `sinceMs` is how long ago it arrived, so the timer runs between two statuses. */
export function liveView(status: LiveStatus, sinceMs: number): Omit<MainView, 'lastLine'> {
  const keyRejected = status.error?.kind === 'key' && !status.active
  const other = status.error && status.error.kind !== 'key' ? status.error : null
  const quiet = status.no_audio
  const silentMic = status.no_signal
  return {
    running: status.active,
    paused: status.paused,
    keyRejected,
    noAudio: quiet !== null,
    noAudioText: quiet?.text ?? null,
    speakNoAudio: silentMic?.text ?? null,
    speakOn: status.speak === 'on' || status.speak === 'starting',
    elapsed: formatSeconds(status.elapsed_s + (status.active ? sinceMs / 1000 : 0)),
    problem: other ? problemOf(other) : null,
    info: status.note,
  }
}

// The engine's own words (often English, from the network) go under a sentence of the window's
function problemOf(p: Problem): { title: string; text: string; detail: string } {
  const dir = DIR_LABEL[p.dir || 'listen']
  return p.kind === 'connection'
    ? { title: 'Mất kết nối với dịch vụ dịch', text: `Chiều ${dir} không nối được với Soniox.`, detail: p.text }
    : { title: `Chiều ${dir} gặp lỗi`, text: `Chiều ${dir} báo lỗi từ dịch vụ dịch.`, detail: p.text }
}

function sourceShort(source: string, sources: Option[]): string {
  if (source.startsWith('cable:')) return 'cáp ảo'
  if (source.startsWith('app:')) {
    const label = sources.find((o) => o.value === source)?.label ?? source.slice(4)
    return label.replace(/^Ứng dụng: /, '')
  }
  return 'máy tính'
}

/** The cards' choices and what they say now. */
export function liveControls(config: MainConfig, devices: DeviceList | null, status: LiveStatus | null): MainControls {
  const { listen, speak } = config
  const running = status?.active ?? false
  const sources = devices?.sources ?? [{ value: listen.source, label: listen.source }]
  const mics = (devices?.mics ?? [{ value: speak.device, label: speak.device || 'Mặc định của Windows' }])
    .map((o) => ({ value: o.value || DEFAULT_MIC, label: o.label }))
  const targets = speak.quick_langs
    .map((code, i) => ({ code, i }))
    .filter((t) => t.code)
    .map(({ code, i }) => ({ value: code, label: `${i + 1} · ${langLabel(code)}` }))
  if (!targets.some((t) => t.value === speak.dst)) targets.push({ value: speak.dst, label: langLabel(speak.dst) })
  const listenLabel = !listen.enabled ? 'Đang tắt'
    : running && status?.listen === 'on' ? `Đang nghe ${sourceShort(listen.source, sources)}`
      : 'Chưa nghe'
  const speakLabel = !speak.enabled ? 'Đang tắt'
    : running && status?.speak === 'on'
      ? (speak.mode === 'key' ? `Giữ ${config.ptt_label} để dịch` : speak.mode === 'real' ? 'Giọng thật vào cuộc họp' : 'Đang nghe micro')
      : 'Chưa nói'
  const out = speak.voice_out
  const cable = out === 'none' ? { ready: false, label: 'Chưa chọn nơi phát' }
    : devices?.voice_out_found ? { ready: true, label: `${out} sẵn sàng` }
      : { ready: false, label: `Chưa thấy ${out}` }
  const onOff = (on: boolean) => (on ? 'bật' : 'tắt')
  return {
    listen: { enabled: listen.enabled, source: listen.source, from: listen.src, to: listen.dst, captions: listen.captions, voice: listen.voice, meterLabel: listenLabel, pair: pairLabel(listen.src, listen.dst) },
    speak: { enabled: speak.enabled, mic: speak.device || DEFAULT_MIC, mode: speak.mode, to: speak.dst, meterLabel: speakLabel, cable, pair: pairLabel(speak.src, speak.dst) },
    sources,
    mics,
    fromLangs: langOptions(['auto', ...LANGS]),
    toLangs: langOptions(LANGS),
    speakTargets: targets,
    profile: config.profile || null,
    idleHint: `Nghe đang ${onOff(listen.enabled)}, Nói đang ${onOff(speak.enabled)}. Bấm Bắt đầu khi cuộc họp có tiếng.`,
  }
}

/** A direction's languages as the compact bar writes them: `EN → VI`. */
export function pairLabel(from: string, to: string): string {
  const code = (c: string) => (c === 'auto' ? 'Tự động' : c.toUpperCase())
  return `${code(from)} → ${code(to)}`
}

/** What the compact bar shows besides its directions: Start alone, or the run's controls (`CompactBar.update_state`). */
export function compactBar(view: { running: boolean; paused?: boolean }): {
  live: boolean
  pause: { icon: 'pause' | 'play'; label: string } | null
} {
  const paused = view.paused ?? false
  if (!view.running && !paused) return { live: false, pause: null }
  return { live: true, pause: paused ? { icon: 'play', label: 'Tiếp tục' } : { icon: 'pause', label: 'Tạm dừng' } }
}

/** A card's choice as the `session_set` command takes it. */
export function changeOf(dir: DirName, key: string, value: string | boolean): { dir: DirName; key: string; value: string | boolean } {
  return { dir, key, value: key === 'device' && value === DEFAULT_MIC ? '' : value }
}

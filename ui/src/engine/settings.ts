// The settings window's data (the `settings_*` and `profile_*` commands) and the pure helpers its screen uses. Pure, so
// node --test can load it.

import type { Option } from './session.ts'

export interface HotkeyRow {
  /** The setting; empty for a fixed key. */
  key: string
  label: string
  /** Empty: turned off. */
  spec: string
  fixed: boolean
}

export interface ProfileRow {
  name: string
  active: boolean
  data: unknown
}

export interface SettingsView {
  mode: 'real' | 'replay'
  /** Every setting under its settings.json key. */
  settings: Record<string, any>
  voices: string[]
  providers: { id: string; name: string; model: string }[]
  hotkeys: HotkeyRow[]
  profiles: ProfileRow[]
}

export interface HotkeyAnswer {
  saved: boolean
  error: boolean
  message: string
  view: SettingsView
}

/** The `MOD_*` flags of `RegisterHotKey`, as `winutil.hotkey_spec` takes them. */
const MOD_ALT = 1
const MOD_CONTROL = 2
const MOD_SHIFT = 4
const MOD_WIN = 8
// Shift, Ctrl, Alt, the Windows keys: wait for the key they go with
const MODIFIER_VKS = new Set([0x10, 0x11, 0x12, 0x5b, 0x5c, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5])

export interface KeyPress {
  keyCode: number
  ctrlKey: boolean
  altKey: boolean
  shiftKey: boolean
  metaKey: boolean
}

export type HotkeyPress = { kind: 'wait' } | { kind: 'cancel' } | { kind: 'send'; mods: number; vk: number }

/** A key pressed while a hotkey is being picked (`HotkeyField._key`): Esc alone cancels, a modifier alone waits. */
export function hotkeyPress(e: KeyPress): HotkeyPress {
  if (MODIFIER_VKS.has(e.keyCode)) return { kind: 'wait' }
  const mods = (e.altKey ? MOD_ALT : 0) | (e.ctrlKey ? MOD_CONTROL : 0) | (e.shiftKey ? MOD_SHIFT : 0) | (e.metaKey ? MOD_WIN : 0)
  if (e.keyCode === 0x1b && mods === 0) return { kind: 'cancel' }
  return { kind: 'send', mods, vk: e.keyCode }
}

/** `"Ctrl+Alt+S"` → the keys shown one by one. */
export function keysOf(spec: string): string[] {
  if (!spec) return []
  return spec.replace(/Up \/ Down$/, '↑ ↓').split('+')
}

const LAYOUT_TEXT: Record<string, string> = { lines: 'từng dòng', sentences: 'từng câu', paragraph: 'chạy liên tục' }
export const LAYOUTS: Option[] = [
  { value: 'lines', label: 'Từng dòng' },
  { value: 'paragraph', label: 'Chạy liên tục' },
  { value: 'sentences', label: 'Từng câu' },
]

const obj = (v: unknown): Record<string, any> => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, any>) : {})
const lang = (code: unknown) => (code === 'auto' ? 'tự nhận diện' : String(code ?? '').toUpperCase())

/** A profile in one line: its directions and its caption layout. Missing keys read as the defaults. */
export function profileDetail(data: unknown): string {
  if (!data || typeof data !== 'object' || Array.isArray(data)) return 'Hồ sơ không đọc được'
  const p = obj(data)
  const dir = (name: string, title: string, on: boolean) => {
    const d = obj(p[name])
    return (d.enabled ?? on) ? `${title} ${lang(d.src)} → ${lang(d.dst)}` : `${title} tắt`
  }
  const layout = LAYOUT_TEXT[obj(p.listen_overlay).layout ?? 'lines'] ?? 'từng dòng'
  return [dir('listen', 'Nghe', true), dir('speak', 'Nói', false), `Phụ đề ${layout}`].join(' · ')
}

/** The outputs a translated voice can go to (`refresh_devices`): none, Windows' default, each device; a saved one not
 * found now stays shown. `saved`: the setting ("none", "speakers" or "", a device name or part of it). */
export function outputChoices(outs: Option[], saved: string): { value: string; options: Option[] } {
  const options: Option[] = [{ value: 'none', label: 'Không phát' }, { value: 'speakers', label: 'Mặc định của Windows' }, ...outs]
  if (saved === 'none') return { value: 'none', options }
  if (!saved || saved === 'speakers') return { value: 'speakers', options }
  const s = saved.toLowerCase()
  const names = outs.map((o) => o.value.toLowerCase())
  for (const test of [(n: string) => n === s, (n: string) => n.startsWith(s), (n: string) => n.includes(s)]) {
    const i = names.findIndex(test)
    if (i >= 0) return { value: outs[i].value, options }
  }
  return { value: saved, options: [...options, { value: saved, label: `${saved} (chưa thấy)` }] }
}

// The core's events as the webview receives them on `mt-event` (apps/desktop/src-tauri/src/bridge.rs): names and
// payloads of docs/parity/events.md, unchanged. No Tauri or alias imports, so node --test can load this file.

export type Dir = 'listen' | 'speak'

export interface Mishear {
  before: string
  head: string
  rest: string
  langs: string[]
  /** null: Soniox's translation kept. */
  translation: string | null
  soniox: string
  error: string | null
  speaker: string | null
  start_ms: number | null
  end_ms: number | null
  ms: number
  /** The WAV the app saved the sentence's audio to. */
  audio?: string
}

export interface Pitch {
  speaker: string
  hz: number | null
  frames: number
  gender: string | null
  voice: string | null
}

export interface VoicePick {
  speaker: string | null
  gender: string | null
  voice: string | null
  hz: number | null
  frames: number
  from: string
  by: string
  text: string
}

export interface Played {
  track: number
  tempo: number
  text: string
  delay: number
}

/** (count, transcript entry id, language), as the app passed it to `replay`. */
export type ReplayToken = [number, number, string]

export type Replayed = { token: ReplayToken; text: string; lang: string } | { token: ReplayToken; error: string }

export interface TranslationTerm {
  source: string
  target: string
}

export interface Config {
  src: string
  dst: string
  translate: boolean
  capture: string
  device: string | null
  finalize_pause: number
  ptt: boolean
  terms: string[] | null
  translation_terms: TranslationTerm[] | null
}

/** Every kind the bridge sends (`audio` never reaches the interface), with its payload. */
export interface Payloads {
  src: string
  dst: string
  same: string
  src_partial: string
  dst_partial: string
  same_partial: string
  same_echo: string
  speaker: string
  dst_speaker: string
  language: string
  pause: number
  endpoint: ''
  fin: ''
  mishear: Mishear
  echo: string
  pitch: Pitch
  voice_pick: VoicePick
  target: [string, string]
  replayed: Replayed
  tts_start: string
  tts_end: ''
  error: string
  speaking: string
  played: Played
  span: [number, number]
  level: number
  connect: ''
  finalize: ''
  started: string
  stopped: ''
  warning: string
  config: Config
  audio_start: ''
}

export type Kind = keyof Payloads

export type EngineEvent = { [K in Kind]: { dir: Dir; kind: K; track: number; text: Payloads[K] } }[Kind]

type Check = (v: unknown) => boolean

const str: Check = (v) => typeof v === 'string'
const num: Check = (v) => typeof v === 'number' && Number.isFinite(v)
const bool: Check = (v) => typeof v === 'boolean'
const empty: Check = (v) => v === ''
const orNull = (c: Check): Check => (v) => v === null || c(v)
const list = (c: Check): Check => (v) => Array.isArray(v) && v.every(c)
const tuple = (...cs: Check[]): Check => (v) => Array.isArray(v) && v.length === cs.length && cs.every((c, i) => c(v[i]))
const object = (fields: Record<string, Check>, optional: Record<string, Check> = {}): Check => (v) => {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) return false
  const o = v as Record<string, unknown>
  return Object.keys(o).every((k) => k in fields || (k in optional && optional[k](o[k])))
    && Object.entries(fields).every(([k, c]) => k in o && c(o[k]))
}

const token = tuple(num, num, str)

const PAYLOAD: Record<Kind, Check> = {
  src: str,
  dst: str,
  same: str,
  src_partial: str,
  dst_partial: str,
  same_partial: str,
  same_echo: str,
  speaker: str,
  dst_speaker: str,
  language: str,
  pause: num,
  endpoint: empty,
  fin: empty,
  mishear: object({
    before: str, head: str, rest: str, langs: list(str), translation: orNull(str), soniox: str, error: orNull(str),
    speaker: orNull(str), start_ms: orNull(num), end_ms: orNull(num), ms: num,
  }, { audio: str }),
  echo: str,
  pitch: object({ speaker: str, hz: orNull(num), frames: num, gender: orNull(str), voice: orNull(str) }),
  voice_pick: object({
    speaker: orNull(str), gender: orNull(str), voice: orNull(str), hz: orNull(num), frames: num, from: str, by: str,
    text: str,
  }),
  target: tuple(str, str),
  replayed: (v) => object({ token, text: str, lang: str })(v) || object({ token, error: str })(v),
  tts_start: str,
  tts_end: empty,
  error: str,
  speaking: str,
  played: object({ track: num, tempo: num, text: str, delay: num }),
  span: tuple(num, num),
  level: num,
  connect: empty,
  finalize: empty,
  started: str,
  stopped: empty,
  warning: str,
  config: object({
    src: str, dst: str, translate: bool, capture: str, device: orNull(str), finalize_pause: num, ptt: bool,
    terms: orNull(list(str)), translation_terms: orNull(list(object({ source: str, target: str }))),
  }),
  audio_start: empty,
}

/** The event of one `mt-event` payload; throws, naming the kind, when it breaks the contract. */
export function decodeEnvelope(raw: unknown): EngineEvent {
  if (raw === null || typeof raw !== 'object') throw new Error('mt-event: not an envelope')
  const { dir, kind, track, text } = raw as Record<string, unknown>
  if (typeof kind !== 'string' || !Object.hasOwn(PAYLOAD, kind)) throw new Error(`mt-event: unknown kind ${String(kind)}`)
  const ok = (dir === 'listen' || dir === 'speak') && Number.isInteger(track) && (track as number) >= 0
    && PAYLOAD[kind as Kind](text)
  if (!ok) throw new Error(`mt-event: ${kind} does not match the contract`)
  return { dir, kind, track, text } as EngineEvent
}

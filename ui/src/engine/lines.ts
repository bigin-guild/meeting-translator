// The live transcript window's state: the app's rows (`mt-lines`, `transcript_view`), and each row's reading into the
// meeting and its translation again, folded from the commands' answers and the `replayed` events. Pure, so node --test
// can load it.

import type { SpeakerId } from '../mock/index.ts'
import type { Dir, EngineEvent, ReplayToken } from './events.ts'
import type { LiveStatus } from './live.ts'

/** Older rows leave the window (`transcriptwin.MAX_ENTRIES`). */
export const MAX_ROWS = 500
/** Resting this long on a row's read button translates it ahead (`TranscriptWindow.HOVER_MS`). */
export const HOVER_MS = 150

/** A written sentence (`mt_core::transcript::Entry`). */
export interface Entry {
  direction: Dir
  who: string
  speaker: string | null
  /** Seconds since the epoch. */
  time: number
  src: string
  dst: string
  src_lang: string
  dst_lang: string
  repaired: boolean
  id: number
}

/** A direction's sentence still being said; empty texts: none. */
export interface LiveLine {
  live: Dir
  who: string
  src: string
  dst: string
  time: number
}

export interface LinesView {
  seq: number
  rows: Entry[]
  live: LiveLine[]
}

export type Update = { kind: 'row'; seq: number; row: Entry } | { kind: 'live'; seq: number; line: LiveLine }

export const empty: LinesView = { seq: 0, rows: [], live: [] }

/** One update on the view; one older than the view is dropped, as is a row already gone from the 500. */
export function apply(v: LinesView, u: Update): LinesView {
  if (u.seq <= v.seq) return v
  if (u.kind === 'live') {
    const live = v.live.filter((l) => l.live !== u.line.live)
    if (u.line.src || u.line.dst) live.push(u.line)
    live.sort((a, b) => (a.live === b.live ? 0 : a.live === 'listen' ? -1 : 1))
    return { ...v, seq: u.seq, live }
  }
  const at = v.rows.findIndex((r) => r.id === u.row.id)
  if (at >= 0) {
    const rows = v.rows.slice()
    rows[at] = u.row
    return { ...v, seq: u.seq, rows }
  }
  const last = v.rows[v.rows.length - 1]
  if (last && u.row.id < last.id) return { ...v, seq: u.seq }
  const rows = [...v.rows, u.row]
  return { ...v, seq: u.seq, rows: rows.length > MAX_ROWS ? rows.slice(rows.length - MAX_ROWS) : rows }
}

/** The app's answer to `transcript_view`, with the updates that came while it was asked for. */
export function merge(view: LinesView, pending: Update[]): LinesView {
  return pending.reduce(apply, view)
}

// ---- reading a row into the meeting

export type ReplayState = 'busy' | 'speaking' | 'done' | 'error'

export interface ReplayStatus {
  /** The request's number (the token's first item); `null` until the app answered. */
  n: number | null
  state: ReplayState
  lang: string
  /** What was read, or why not. */
  text: string
  /** The newest of the row's earlier requests: their late answers are not this one's. */
  past?: number
}

/** By row id. */
export type Statuses = Record<number, ReplayStatus>

const ended = (s: ReplayStatus) => s.state === 'done' || s.state === 'error'

/** The read button clicked; `null` while that row is already on its way (`_click`). */
export function asked(s: Statuses, id: number, lang: string): Statuses | null {
  const cur = s[id]
  if (cur && !ended(cur)) return null
  const past = Math.max(cur?.past ?? 0, cur?.n ?? 0)
  return { ...s, [id]: { n: null, state: 'busy', lang, text: '', past } }
}

// An answer for request `n` of row `id`: an older request's never replaces a newer one, and the first end is kept.
function answer(s: Statuses, n: number, id: number, next: ReplayStatus): Statuses {
  const cur = s[id]
  if (cur && cur.n !== null && (cur.n > n || (cur.n === n && ended(cur)))) return s
  if (cur && cur.n === null && n <= (cur.past ?? 0)) return s
  return { ...s, [id]: { ...next, past: cur?.past } }
}

/** `transcript_replay` answered: the voice has the line. */
export function sent(s: Statuses, token: ReplayToken, text: string): Statuses {
  const [n, id, lang] = token
  return answer(s, n, id, { n, state: 'speaking', lang, text })
}

/** `transcript_replay` refused (Speak not running, the AI failed…): nothing will be read. */
export function refused(s: Statuses, id: number, error: string): Statuses {
  const cur = s[id]
  if (cur && cur.n !== null) return s
  return { ...s, [id]: { n: null, state: 'error', lang: cur?.lang ?? '', text: error, past: cur?.past } }
}

/** An engine event: `replayed` ends a request of this window, even after `stopped` (every request is answered). */
export function onEvent(s: Statuses, e: EngineEvent): Statuses {
  if (e.kind !== 'replayed') return s
  const [n, id, lang] = e.text.token
  // another window's request (the notes) or a log's: not one of this window's rows
  if (!s[id]) return s
  return 'error' in e.text
    ? answer(s, n, id, { n, state: 'error', lang, text: e.text.error })
    : answer(s, n, id, { n, state: 'done', lang: e.text.lang || lang, text: e.text.text })
}

// ---- translating a row again

export interface Again {
  state: 'busy' | 'done' | 'error'
  text: string
}

export const again = {
  busy: (): Again => ({ state: 'busy', text: '' }),
  done: (text: string): Again => ({ state: 'done', text }),
  error: (text: string): Again => ({ state: 'error', text }),
}

/** The row is read again: a failed translating again of it is dropped, so the reading's end shows. */
export function readAsked(agains: Record<number, Again>, id: number): Record<number, Again> {
  if (agains[id]?.state !== 'error') return agains
  const { [id]: _failed, ...rest } = agains
  return rest
}

// ---- what a row shows

export interface RowView {
  id: number
  clock: string
  who: string
  /** The speaker's colour (1–6), `self` for your own words, `null` when unknown. */
  dot: SpeakerId | 'self' | null
  text: string
  /** The original under it; `null` when it says the same. */
  source: string | null
  faint: boolean
  /** Read into the meeting now. */
  replaying: boolean
  status: { text: string; error: boolean; busy: boolean } | null
}

const pad = (n: number) => String(n).padStart(2, '0')

/** `HH:MM:SS` in local time. */
export function clockOf(time: number): string {
  const d = new Date(time * 1000)
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

function dotOf(direction: Dir, speaker: string | null): RowView['dot'] {
  if (direction === 'speak') return 'self'
  const n = Number.parseInt(speaker ?? '', 10)
  return Number.isInteger(n) && n >= 1 ? ((((n - 1) % 6) + 1) as SpeakerId) : null
}

// A reading under way shows first, then translating again, then how the last reading ended.
function statusOf(replay: ReplayStatus | null, redo: Again | null): RowView['status'] {
  if (replay?.state === 'busy') return { text: 'Đang chuẩn bị đọc vào cuộc họp…', error: false, busy: true }
  if (replay?.state === 'speaking') return { text: 'Đang đọc vào cuộc họp', error: false, busy: true }
  if (redo?.state === 'busy') return { text: 'Đang dịch lại bằng AI…', error: false, busy: true }
  if (redo?.state === 'error') return { text: `Không dịch lại được: ${redo.text}`, error: true, busy: false }
  if (replay?.state === 'done') {
    return { text: `Đã đọc vào cuộc họp (${replay.lang.toUpperCase()}): ${replay.text}`, error: false, busy: false }
  }
  if (replay?.state === 'error') return { text: `Không đọc được: ${replay.text}`, error: true, busy: false }
  return null
}

/** A written row: its translation (the AI's when translated again) over its original. */
export function rowView(e: Entry, replay: ReplayStatus | null = null, redo: Again | null = null): RowView {
  const src = e.src.trim()
  const dst = redo?.state === 'done' ? redo.text : e.dst.trim()
  const text = dst || src
  return {
    id: e.id,
    clock: clockOf(e.time),
    who: e.who,
    dot: dotOf(e.direction, e.speaker),
    text,
    source: src && src !== text ? src : null,
    faint: false,
    replaying: replay?.state === 'speaking',
    status: statusOf(replay, redo),
  }
}

/** The line being said: faint, its words so far with "…" (`_draw_live`). */
export function liveRow(l: LiveLine): RowView {
  const n = /(\d+)\s*$/.exec(l.who)
  return {
    id: -1,
    clock: clockOf(l.time),
    who: l.who,
    dot: l.live === 'speak' ? 'self' : n ? dotOf('listen', n[1]) : null,
    text: `${(l.dst || l.src).trim()}…`,
    source: null,
    faint: true,
    replaying: false,
    status: null,
  }
}

/** What the window shows of the session. */
export interface SessionView {
  /** "Bắt đầu nghe" in the empty state. */
  startable: boolean
  /** "Đang nghe" in the header. */
  listening: boolean
  /** Why a line cannot be read now; `null`: it can. */
  replayOff: string | null
  replayLang: string
}

/** The app's status, or none yet (`failed`: it could not be read): no Start offered while it may be running. */
export function sessionView(
  status: Pick<LiveStatus, 'active' | 'paused' | 'replay_off' | 'replay_lang'> | null,
  failed: boolean,
): SessionView {
  if (!status) {
    return {
      startable: failed,
      listening: false,
      replayOff: failed ? 'Không đọc được trạng thái phiên' : 'Đang đọc trạng thái phiên…',
      replayLang: '',
    }
  }
  return {
    startable: !status.active && !status.paused,
    listening: status.active && !status.paused,
    replayOff: status.replay_off ?? null,
    replayLang: status.replay_lang ?? '',
  }
}

/** The rows whose words or speaker hold `query` (any case). */
export function filterRows(rows: Entry[], query: string): Entry[] {
  const q = query.trim().toLocaleLowerCase()
  if (!q) return rows
  return rows.filter((r) => [r.src, r.dst, r.who].some((t) => t.toLocaleLowerCase().includes(q)))
}

/** The rows as copied, as shown: `HH:MM:SS Người nói: translation`, then the original. */
export function copyText(rows: Entry[], agains: Record<number, Again> = {}): string {
  return rows
    .map((r) => {
      const v = rowView(r, null, agains[r.id] ?? null)
      return `${v.clock} ${v.who}: ${v.text}${v.source ? `\n${v.source}` : ''}`
    })
    .join('\n\n')
}

// The notes window's state: what the save says, the AI's minutes as the approved card shows them, a line of the notes
// read into the meeting (folded from the command's answer and the `replayed` events), the line under the mouse. Pure,
// so node --test can load it.

import type { EngineEvent, ReplayToken } from './events.ts'

/** The ids of the notes' lines start here (`lines::NOTE_BASE`): the transcript's rows are below. */
export const NOTE_BASE = 2 ** 52
/** Resting this long on the read button translates the line ahead (`noteswin.HOVER_MS`). */
export const HOVER_MS = 150
/** The app writes the notes this long after the last key (`notes::SAVE_MS`). */
export const SAVE_MS = 800

export const isNote = (id: number) => id >= NOTE_BASE

// ---- the save

export interface SaveState {
  /** Typed since the app last said how a write went. */
  pending: boolean
  saved: boolean
  error: string | null
}

/** The last write failed and nothing newer is on its way: the label says so, in red. */
export const saveFailed = (s: SaveState) => !!s.error && !s.pending && !s.saved

export function saveLabel(s: SaveState): string {
  if (saveFailed(s)) return 'Chưa lưu được'
  return s.pending || !s.saved ? 'Đang lưu…' : 'Đã lưu'
}

// ---- the AI's minutes

export interface Todo {
  text: string
  /** Who does it, and by when; `null`: the minutes do not say. */
  owner: string | null
}

export interface Section {
  title: string
  items: string[]
}

export interface SummaryView {
  summary: string[]
  todos: Todo[]
  /** Text in the to-dos' section that is no to-do ("Không có"). */
  todoNotes: string[]
  others: Section[]
}

const SUMMARY = 'Tóm tắt'
const TODOS = 'Việc cần làm'
const UNKNOWN = new Set(['', '?', '-', '—'])

// The Markdown that a plain line of text shows without: bold, italics, code.
const plain = (s: string) => s.replace(/\*\*|__|`/g, '').replace(/^_(.*)_$/, '$1').replace(/^\*(.*)\*$/, '$1').trim()

const LIST = /^\s*(?:[-*•+]|\d{1,3}[.)])\s+/

/** The minutes by their `## ` sections: the summary, the to-dos (a table or a list), the rest; no heading at all: all
 * of it is the summary. */
export function parseSummary(md: string): SummaryView {
  const v: SummaryView = { summary: [], todos: [], todoNotes: [], others: [] }
  let title = SUMMARY
  let other: Section | null = null
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trim()
    const heading = /^#{1,6}\s+(.*)$/.exec(line)
    if (heading) {
      title = plain(heading[1])
      other = null
      if (title !== SUMMARY && title !== TODOS) {
        other = { title, items: [] }
        v.others.push(other)
      }
      continue
    }
    if (!line) continue
    const table = line.startsWith('|')
    if (table) {
      const cells = line.replace(/^\||\|$/g, '').split('|').map((c) => plain(c))
      // the header and the line under it
      if (cells.every((c) => /^:?-+:?$/.test(c)) || cells[0] === 'Việc') continue
      if (title === TODOS) {
        const [text, who = '', due = ''] = cells
        const owner = [who, due].filter((c) => !UNKNOWN.has(c)).join(' · ')
        v.todos.push({ text, owner: owner || null })
        continue
      }
    }
    const item = plain(table ? line.replace(/^\||\|$/g, '').split('|').map((c) => c.trim()).join(' · ') : line.replace(LIST, ''))
    if (!item) continue
    if (title === TODOS) {
      if (LIST.test(line)) v.todos.push({ text: item, owner: null })
      else v.todoNotes.push(item)
    } else if (other) other.items.push(item)
    else v.summary.push(item)
  }
  return v
}

const pad = (n: number) => String(n).padStart(2, '0')
const hm = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`

/** "Hôm nay · 10:40–11:05 · 4 người nói" (another day: its date). */
export function metaOf(from: number, to: number, speakers: number, now: Date = new Date()): string {
  const a = new Date(from * 1000)
  const b = new Date(to * 1000)
  const day = a.toDateString() === now.toDateString()
    ? 'Hôm nay'
    : `${pad(a.getDate())}/${pad(a.getMonth() + 1)}/${a.getFullYear()}`
  return `${day} · ${hm(a)}–${hm(b)} · ${speakers} người nói`
}

// ---- a line read into the meeting

export type ReadState = 'busy' | 'speaking' | 'done' | 'error'

export interface NoteRead {
  line: string
  /** This window's click number: an older click's answer is not this one's. */
  ask: number
  /** The request's number (the token's first item); `null` until the app answered. */
  n: number | null
  state: ReadState
  lang: string
  /** What was read, or why not. */
  text: string
}

type End = { state: 'done' | 'error'; lang: string; text: string }

export interface Reads {
  cur: NoteRead | null
  /** Ends of the notes' requests that came before the command answered, by request number. */
  early: Record<number, End>
}

export const noReads: Reads = { cur: null, early: {} }

const ended = (r: NoteRead) => r.state === 'done' || r.state === 'error'
const MAX_EARLY = 20

/** The read button clicked; `null` while that line is already on its way (`_click`). */
export function readAsked(r: Reads, line: string, lang: string): Reads | null {
  const cur = r.cur
  if (cur && cur.line === line && !ended(cur)) return null
  return { cur: { line, ask: (cur?.ask ?? 0) + 1, n: null, state: 'busy', lang, text: '' }, early: {} }
}

/** `notes_replay` answered: the voice has the line, unless its end already came. */
export function readSent(r: Reads, ask: number, token: ReplayToken, text: string): Reads {
  const cur = r.cur
  if (!cur || cur.ask !== ask || cur.n !== null) return r
  const [n, , lang] = token
  const end = r.early[n]
  return { cur: { ...cur, n, ...(end ?? { state: 'speaking', lang, text }) }, early: {} }
}

/** `notes_replay` refused (Speak not running, the AI failed…): nothing will be read. */
export function readRefused(r: Reads, ask: number, error: string): Reads {
  const cur = r.cur
  if (!cur || cur.ask !== ask || cur.n !== null) return r
  return { ...r, cur: { ...cur, state: 'error', text: error } }
}

/** An engine event: `replayed` of a notes line ends this window's request, once. */
export function readEvent(r: Reads, e: EngineEvent): Reads {
  if (e.kind !== 'replayed') return r
  const [n, id, lang] = e.text.token
  if (!isNote(id) || !r.cur) return r
  const end: End = 'error' in e.text
    ? { state: 'error', lang, text: e.text.error }
    : { state: 'done', lang: e.text.lang || lang, text: e.text.text }
  const cur = r.cur
  if (cur.n === null && !ended(cur)) {
    const keys = Object.keys(r.early).map(Number).sort((a, b) => a - b)
    const early = { ...r.early, [n]: end }
    for (const k of keys.slice(0, Math.max(0, keys.length + 1 - MAX_EARLY))) delete early[k]
    return { ...r, early }
  }
  if (cur.n !== n || ended(cur)) return r
  return { ...r, cur: { ...cur, ...end } }
}

/** The line under the text box: a reading under way, or how the last one ended. */
export function readStatus(r: NoteRead | null): { text: string; error: boolean; busy: boolean } | null {
  if (!r) return null
  switch (r.state) {
    case 'busy': return { text: 'Đang chuẩn bị đọc vào cuộc họp…', error: false, busy: true }
    case 'speaking': return { text: 'Đang đọc vào cuộc họp', error: false, busy: true }
    case 'done': return { text: `Đã đọc vào cuộc họp (${r.lang.toUpperCase()}): ${r.text}`, error: false, busy: false }
    case 'error': return { text: `Không đọc được: ${r.text}`, error: true, busy: false }
  }
}

// ---- the line under the mouse

/** The notes' lines: what is between two Enters, however many rows each wraps to. */
export const lineTexts = (text: string) => text.split('\n')

/** The line the caret at `pos` is on: the keyboard's way to the read button. */
export const caretLine = (text: string, pos: number) => text.slice(0, pos).split('\n').length - 1

/** To-dos ticked on the summary `of`. */
export interface Ticks {
  of: SummaryView | null
  done: Set<number>
}

/** The ticks of `summary`: none on a new summary, whose to-dos are others at the same places. */
export const ticksFor = (t: Ticks, summary: SummaryView | null): Set<number> =>
  summary !== null && t.of === summary ? t.done : new Set()

export interface LineBox {
  top: number
  height: number
}

/** The line at `y` (in the text's own coordinates, scrolled) and the top of its row there; `null` outside them. */
export function lineAt(boxes: LineBox[], y: number, rowHeight: number): { index: number; rowTop: number } | null {
  const index = boxes.findIndex((b) => y >= b.top && y < b.top + b.height)
  if (index < 0) return null
  const b = boxes[index]
  const row = rowHeight > 0 ? Math.floor((y - b.top) / rowHeight) : 0
  return { index, rowTop: b.top + row * rowHeight }
}

// ---- copying the card

export function copyText(title: string, meta: string, v: SummaryView | null, done: Set<number>, notes: string): string {
  const parts = meta ? [title, meta] : [title]
  if (v) {
    if (v.summary.length) parts.push(`${SUMMARY}\n${v.summary.map((s) => `- ${s}`).join('\n')}`)
    for (const s of v.others) parts.push(`${s.title}\n${s.items.map((i) => `- ${i}`).join('\n')}`)
    if (v.todos.length || v.todoNotes.length) {
      const todos = v.todos.map((t, i) => `- [${done.has(i) ? 'x' : ' '}] ${t.text}${t.owner ? ` (${t.owner})` : ''}`)
      parts.push(`${TODOS}\n${[...todos, ...v.todoNotes].join('\n')}`)
    }
  }
  if (notes.trim()) parts.push(`Ghi chú\n${notes.trim()}`)
  return parts.join('\n\n')
}

import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '@/components/icon'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Textarea } from '@/components/ui/textarea'
import { langLabel } from '@/engine/live'
import {
  HOVER_MS, caretLine, copyText, lineAt, lineTexts, readStatus, ticksFor, type NoteRead, type SummaryView, type Ticks,
} from '@/engine/notes'
import { cn } from '@/lib/utils'
import { NOTES } from '@/mock'

/** The minutes' title (`transcript.TITLE`): the app does not know the meeting's name. */
export const NOTES_TITLE = 'Biên bản dịch họp'

export interface NotesWindowProps {
  text: string
  /** "Đã lưu", "Đang lưu…", "Chưa lưu được". */
  saveLabel: string
  /** The label says the notes were not saved: shown in red. */
  saveFailed?: boolean
  /** Why the notes were not read or written. */
  saveError?: string | null
  title?: string
  /** The line under the title; `null`: nothing summarized yet. */
  meta: string | null
  summary: SummaryView | null
  summarizing: boolean
  summaryError?: string | null
  read: NoteRead | null
  /** Why a line cannot be read into the meeting now; `null`: it can. */
  readOff: string | null
  readLang: string
  onText?: (text: string) => void
  onSummarize?: () => void
  onReplay?: (line: string) => void
  onPrefetch?: (line: string) => void
  onPin?: (on: boolean) => void
  /** To-dos ticked when it opens (the design route). */
  initialDone?: number[]
}

/** The notes window: the AI's summary of the session over the user's own notes, a line read into the meeting. */
export function NotesWindow(p: NotesWindowProps) {
  const [pinned, setPinned] = useState(true)
  const [ticks, setTicks] = useState<Ticks>(() => ({ of: p.summary, done: new Set(p.initialDone) }))
  const done = ticksFor(ticks, p.summary)
  const [copied, setCopied] = useState<{ text: string; error: boolean } | null>(null)
  const copiedTimer = useRef<number | null>(null)
  const title = p.title ?? NOTES_TITLE
  const pin = () => {
    setPinned(!pinned)
    p.onPin?.(!pinned)
  }
  const toggle = (i: number, on: boolean) => {
    const next = new Set(done)
    if (on) next.add(i)
    else next.delete(i)
    setTicks({ of: p.summary, done: next })
  }
  const told = (c: { text: string; error: boolean }) => {
    setCopied(c)
    if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current)
    copiedTimer.current = window.setTimeout(() => setCopied(null), COPIED_MS)
  }
  const copy = () => void navigator.clipboard
    .writeText(copyText(title, p.meta ?? '', p.summary, done, p.text))
    .then(() => told({ text: 'Đã chép', error: false }), (e) => told({ text: `Không chép được: ${e}`, error: true }))
  const status = readStatus(p.read)

  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <h1 className="text-heading">Ghi chú</h1>
        <span className={cn('text-meta', p.saveFailed ? 'text-destructive' : 'text-muted-foreground')}>{p.saveLabel}</span>
        <span role="status" className={cn('text-meta', copied?.error ? 'text-destructive' : 'text-muted-foreground')}>{copied?.text}</span>
        <div className="ml-auto flex items-center gap-1">
          <Button variant="outline" aria-disabled={p.summarizing || undefined}
            className={cn(p.summarizing && 'cursor-default opacity-50 active:translate-y-0')}
            onClick={() => !p.summarizing && p.onSummarize?.()}>
            <Icon name="left-to-right-list-bullet" className={cn('size-4 text-primary', p.summarizing && 'motion-safe:animate-pulse')} />
            {p.summarizing ? 'Đang tóm tắt…' : 'Tóm tắt bằng AI'}
          </Button>
          <Button variant="ghost" size="icon" aria-label="Sao chép ghi chú" title="Sao chép ghi chú" className="text-muted-foreground" onClick={copy}>
            <Icon name="copy-01" className="size-5" />
          </Button>
          <Button variant="ghost" size="icon" aria-label="Luôn ở trên cùng" title="Luôn ở trên cùng" aria-pressed={pinned}
            className={pinned ? 'text-primary' : 'text-muted-foreground'} onClick={pin}>
            <Icon name="pin" active={pinned} className="size-5" />
          </Button>
        </div>
      </header>

      <main className="min-h-0 flex-1 overflow-auto px-6 pb-6">
        <article className="mx-auto max-w-2xl rounded-card bg-card px-10 py-8 shadow-e1">
          <h2 className="text-title">{title}</h2>
          <p className="mt-1 text-meta text-muted-foreground">{p.meta ?? 'Chưa tóm tắt'}</p>

          <section className="mt-6" aria-labelledby="notes-summary" aria-busy={p.summarizing || undefined}>
            <h3 id="notes-summary" className="flex items-center gap-2 text-heading">
              Tóm tắt<Badge>AI</Badge>
            </h3>
            {p.summarizing && <p className="mt-2 text-body text-muted-foreground" role="status">Đang gửi biên bản cho AI…</p>}
            {p.summaryError && <p className="mt-2 text-meta text-destructive" role="alert">Tóm tắt lỗi: {p.summaryError}</p>}
            {p.summary && p.summary.summary.length > 0 && (
              <ul className="mt-2 grid list-disc gap-1 pl-5 text-body marker:text-muted-foreground">
                {p.summary.summary.map((s, i) => <li key={i}>{s}</li>)}
              </ul>
            )}
            {!p.summary && !p.summarizing && !p.summaryError && (
              <p className="mt-2 text-body text-muted-foreground">
                Bấm “Tóm tắt bằng AI” để AI tóm tắt các câu đã dịch của phiên này: ý chính, quyết định, việc cần làm.
              </p>
            )}
          </section>

          {p.summary?.others.map((s, i) => (
            <section key={s.title + i} className="mt-6" aria-labelledby={`notes-other-${i}`}>
              <h3 id={`notes-other-${i}`} className="text-heading">{s.title}</h3>
              <ul className="mt-2 grid list-disc gap-1 pl-5 text-body marker:text-muted-foreground">
                {s.items.map((item, j) => <li key={j}>{item}</li>)}
              </ul>
            </section>
          ))}

          {p.summary && (p.summary.todos.length > 0 || p.summary.todoNotes.length > 0) && (
            <section className="mt-6" aria-labelledby="notes-todos">
              <h3 id="notes-todos" className="text-heading">Việc cần làm</h3>
              <ul className="mt-2 grid gap-2">
                {p.summary.todos.map((t, i) => (
                  <li key={i} className="flex items-start gap-3">
                    <Checkbox id={`todo-${i}`} checked={done.has(i)} onCheckedChange={(on) => toggle(i, on === true)} className="mt-0.5" />
                    <label htmlFor={`todo-${i}`} className={cn('flex-1 text-body', done.has(i) && 'text-muted-foreground line-through')}>
                      {t.text}
                    </label>
                    {t.owner && <Badge variant="secondary">{t.owner}</Badge>}
                  </li>
                ))}
              </ul>
              {p.summary.todoNotes.map((n, i) => <p key={i} className="mt-2 text-body text-muted-foreground">{n}</p>)}
            </section>
          )}

          <section className="mt-6" aria-labelledby="notes-free">
            <h3 id="notes-free" className="text-heading">Ghi chú</h3>
            <NotesText text={p.text} read={p.read} readOff={p.readOff} readLang={p.readLang}
              onText={p.onText} onReplay={p.onReplay} onPrefetch={p.onPrefetch} />
            {status && (
              <p className={cn('mt-2 flex items-center gap-1.5 text-meta', status.error ? 'text-destructive' : status.busy ? 'font-medium text-accent-foreground' : 'text-muted-foreground')}
                role={status.error ? 'alert' : 'status'}>
                {p.read?.state === 'speaking' && <Icon name="volume-high" active className="size-4 motion-safe:animate-pulse" />}
                {status.text}
              </p>
            )}
            {p.saveError && <p className="mt-2 text-meta text-destructive" role="alert">{p.saveError}</p>}
          </section>
        </article>
      </main>
    </div>
  )
}

const OFF_REASON = 'note-read-off-reason'
const KEYS_HINT = 'note-read-keys'
const OFF = 'cursor-default opacity-50 active:translate-y-0'
const HIDE_MS = 250
const COPIED_MS = 2000
/** The `icon-sm` button's side, to centre it on the row. */
const BUTTON_PX = 28
/** Keys that move the caret: the read button follows it to the line it lands on. */
const MOVES = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown'])

/** The notes' text box; the mouse over a line shows its read button at the end of the row under it (`noteswin._moved`):
 * one that moves with the mouse, since buttons fixed in the text would be typed around. From the keyboard, moving the
 * caret shows it on the caret's line and Tab goes to it. */
function NotesText({ text, read, readOff, readLang, onText, onReplay, onPrefetch }: {
  text: string
  read: NoteRead | null
  readOff: string | null
  readLang: string
  onText?: (text: string) => void
  onReplay?: (line: string) => void
  onPrefetch?: (line: string) => void
}) {
  const box = useRef<HTMLTextAreaElement>(null)
  const mirror = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const [at, setAt] = useState<{ line: string; top: number } | null>(null)
  const hide = useRef<number | null>(null)
  const hover = useRef<number | null>(null)
  const lines = useMemo(() => lineTexts(text), [text])
  const rowHeight = useRef(0)
  useLayoutEffect(() => {
    if (box.current) rowHeight.current = Number.parseFloat(getComputedStyle(box.current).lineHeight) || 0
  })

  const clear = (t: { current: number | null }) => {
    if (t.current !== null) window.clearTimeout(t.current)
    t.current = null
  }
  const away = () => {
    clear(hide)
    clear(hover)
    // the focused button going away would drop focus to the page: it goes back to the text
    if (button.current && document.activeElement === button.current) box.current?.focus()
    setAt(null)
  }
  const later = () => {
    clear(hide)
    hide.current = window.setTimeout(away, HIDE_MS)
  }
  const moved = (e: React.PointerEvent<HTMLTextAreaElement>) => {
    const el = box.current
    const m = mirror.current
    if (!el || !m) return
    const y = e.clientY - el.getBoundingClientRect().top + el.scrollTop
    const boxes = Array.from(m.children as HTMLCollectionOf<HTMLElement>).map((c) => ({ top: c.offsetTop, height: c.offsetHeight }))
    const hit = lineAt(boxes, y, rowHeight.current)
    const line = hit ? lines[hit.index]?.trim() : ''
    if (!hit || !line) {
      away()
      return
    }
    clear(hide)
    setAt({ line, top: hit.rowTop - el.scrollTop + (rowHeight.current - BUTTON_PX) / 2 })
  }
  const caret = () => {
    const el = box.current
    const i = el ? caretLine(text, el.selectionStart) : -1
    const row = mirror.current?.children[i] as HTMLElement | undefined
    const line = lines[i]?.trim()
    if (!el || !row || !line) {
      away()
      return
    }
    clear(hide)
    setAt({ line, top: row.offsetTop - el.scrollTop + (rowHeight.current - BUTTON_PX) / 2 })
  }

  const busy = read !== null && read.line.trim() === at?.line && (read.state === 'busy' || read.state === 'speaking')
  const off = readOff !== null || busy
  const offNow = useRef(off)
  offNow.current = off
  const title = readOff ?? `Đọc dòng này vào cuộc họp bằng ${langLabel(readLang)}`
  const arm = () => {
    clear(hide)
    clear(hover)
    if (off || !at) return
    const line = at.line
    hover.current = window.setTimeout(() => {
      hover.current = null
      if (!offNow.current) onPrefetch?.(line)
    }, HOVER_MS)
  }

  return (
    <div className="relative mt-2">
      <Textarea ref={box} aria-labelledby="notes-free" aria-describedby={KEYS_HINT} value={text} placeholder="Gõ ghi chú ở đây" className="min-h-24" spellCheck={false}
        onChange={(e) => onText?.(e.target.value)}
        onPointerMove={moved} onPointerLeave={later}
        onKeyDown={(e) => {
          if (e.key === 'Tab' && !e.shiftKey && at) return
          away()
        }}
        onKeyUp={(e) => MOVES.has(e.key) && caret()}
        onScroll={away} />
      {/* the text laid out as the box lays it out, one block per line, to find the line under the mouse */}
      <div ref={mirror} aria-hidden className="pointer-events-none invisible absolute inset-0 overflow-hidden border border-transparent px-2.5 py-2 text-body break-words whitespace-pre-wrap">
        {lines.map((l, i) => <div key={i}>{l || '​'}</div>)}
      </div>
      <span id={KEYS_HINT} className="sr-only">Phím mũi tên tới một dòng rồi Tab để đọc dòng đó vào cuộc họp.</span>
      {readOff && <span id={OFF_REASON} className="sr-only">{readOff}</span>}
      {at && (
        <Button ref={button} variant="secondary" size="icon-sm" aria-label="Đọc dòng này vào cuộc họp" title={title}
          className={cn('absolute right-1 text-muted-foreground shadow-e1', off && OFF)} style={{ top: Math.max(0, at.top) }}
          aria-disabled={off || undefined} aria-describedby={readOff !== null ? OFF_REASON : undefined}
          onPointerEnter={arm} onFocus={arm}
          onPointerLeave={() => {
            clear(hover)
            later()
          }}
          onBlur={(e) => {
            if (e.relatedTarget === box.current) return
            clear(hover)
            later()
          }}
          onClick={() => !off && onReplay?.(at.line)}>
          <Icon name="replay" className="size-4" />
        </Button>
      )}
    </div>
  )
}

// ---- the design route: the approved screenshot's fake data

const MOCK_SUMMARY: SummaryView = {
  summary: NOTES.summary,
  todos: NOTES.todos.map((t) => ({ text: t.text, owner: t.owner })),
  todoNotes: [],
  others: [],
}

/** `summarizing`, `error`, `empty`: the states the approved screenshot does not show. */
export function NotesScreen({ state }: { state: string }) {
  const [text, setText] = useState(NOTES.body)
  const summarized = state === '' || state === 'default' || state === 'error'
  return (
    <NotesWindow text={state === 'empty' ? '' : text} saveLabel="Đã lưu" title={NOTES.title}
      meta={summarized ? NOTES.meta : null} summary={summarized ? MOCK_SUMMARY : null}
      summarizing={state === 'summarizing'}
      summaryError={state === 'error' ? 'Không kết nối được Anthropic API (kiểm tra mạng).' : null}
      read={null} readOff={null} readLang="en" onText={setText}
      initialDone={NOTES.todos.flatMap((t, i) => (t.done ? [i] : []))} />
  )
}

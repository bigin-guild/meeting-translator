import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '@/components/icon'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { langLabel } from '@/engine/live'
import {
  HOVER_MS, copyText, filterRows, liveRow, rowView, type Again, type Entry, type ReplayStatus, type RowView, type Statuses,
} from '@/engine/lines'
import { cn } from '@/lib/utils'
import { LINES, PARTIAL, speakerName } from '@/mock'
import { Kbd, speakerBg } from './shared'

export interface TranscriptWindowProps {
  rows: Entry[]
  live: RowView[]
  statuses: Statuses
  agains: Record<number, Again>
  /** Translating, paused too, or not known yet: no Start in the empty state. */
  running: boolean
  /** Translating now: "Đang nghe"; the same as `running` when not given. */
  listening?: boolean
  /** Why a line cannot be read into the meeting now; `null`: it can. */
  replayOff: string | null
  replayLang: string
  startKeys: string[]
  note?: string | null
  onStart?: () => void
  onReplay?: (id: number) => void
  onPrefetch?: (id: number) => void
  onAgain?: (id: number) => void
  onPin?: (on: boolean) => void
}

/** The live transcript window: both directions' sentences, the line being said last, each line read into the meeting. */
export function TranscriptWindow(p: TranscriptWindowProps) {
  const [query, setQuery] = useState('')
  const [pinned, setPinned] = useState(true)
  const shown = useMemo(() => filterRows(p.rows, query), [p.rows, query])
  const empty = p.rows.length === 0 && p.live.length === 0
  const list = useRef<HTMLElement>(null)
  const atEnd = useRef(true)

  // at the end, it stays at the end: new lines, a resized window, a late font
  const follow = useCallback(() => {
    const el = list.current
    if (el && atEnd.current) el.scrollTop = el.scrollHeight
  }, [])
  useLayoutEffect(follow, [shown, p.live, p.statuses, follow])
  useLayoutEffect(() => {
    const el = list.current
    if (!el) return
    const watch = new ResizeObserver(follow)
    watch.observe(el)
    if (el.firstElementChild) watch.observe(el.firstElementChild)
    void document.fonts.ready.then(follow)
    return () => watch.disconnect()
  }, [empty, follow])

  const copy = () => void navigator.clipboard.writeText(copyText(shown, p.agains)).catch(console.error)
  const pin = () => {
    setPinned(!pinned)
    p.onPin?.(!pinned)
  }

  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <h1 className="text-heading">Bản ghi trực tiếp</h1>
        {(p.listening ?? p.running) && (
          <span className="flex items-center gap-1.5 text-meta text-muted-foreground">
            <span className="size-1.5 rounded-full bg-primary motion-safe:animate-pulse" />Đang nghe
          </span>
        )}
        <div className="relative ml-auto w-64">
          <Icon name="search-01" className="pointer-events-none absolute top-2 left-2.5 size-4 text-muted-foreground" />
          <Input placeholder="Tìm trong bản ghi" aria-label="Tìm trong bản ghi" className="pl-8" disabled={empty}
            value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        <Button variant="ghost" size="icon" aria-label="Sao chép bản ghi" title="Sao chép bản ghi" className="text-muted-foreground"
          disabled={empty} onClick={copy}>
          <Icon name="copy-01" className="size-5" />
        </Button>
        <Button variant="ghost" size="icon" aria-label="Luôn ở trên cùng" title="Luôn ở trên cùng" aria-pressed={pinned}
          className={pinned ? 'text-primary' : 'text-muted-foreground'} onClick={pin}>
          <Icon name="pin" active={pinned} className="size-5" />
        </Button>
      </header>

      <main ref={list} className="min-h-0 flex-1 overflow-auto px-6 pb-6"
        onScroll={(e) => {
          const el = e.currentTarget
          atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 8
        }}>
        <div className="flex min-h-full flex-col rounded-card bg-card shadow-e1">
          {empty ? <Empty running={p.running} listening={p.listening ?? p.running} startKeys={p.startKeys} note={p.note ?? null} onStart={p.onStart} /> : (
            <ol className="grid gap-0.5 p-2">
              {/* one description for every read button that is off, so the reason reaches a screen reader */}
              {p.replayOff && <span id={OFF_REASON} className="sr-only">{p.replayOff}</span>}
              {query && shown.length === 0 && (
                <li className="px-3 py-8 text-center text-body text-muted-foreground">Không có dòng nào khớp với “{query.trim()}”</li>
              )}
              {shown.map((e) => (
                <Row key={e.id} entry={e} replay={p.statuses[e.id] ?? null} redo={p.agains[e.id] ?? null}
                  replayOff={p.replayOff} replayLang={p.replayLang}
                  onReplay={p.onReplay} onPrefetch={p.onPrefetch} onAgain={p.onAgain} />
              ))}
              {!query && p.live.map((l) => <LiveRow key={l.who + l.dot} line={l} />)}
            </ol>
          )}
        </div>
      </main>
    </div>
  )
}

function SpeakerLabel({ who, dot }: { who: string; dot: RowView['dot'] }) {
  const bg = dot === 'self' ? 'bg-primary' : dot === null ? 'bg-muted-foreground' : speakerBg(dot)
  return (
    <span className="flex w-24 shrink-0 items-center gap-2 self-start pt-0.5 text-label">
      <span className={cn('size-2 shrink-0 rounded-full', bg)} /><span className="truncate">{who}</span>
    </span>
  )
}

const OFF_REASON = 'replay-off-reason'
/** A button that is off but still focusable, with its tooltip. */
const OFF = 'cursor-default opacity-50 hover:bg-transparent active:translate-y-0'

// Rows the browser skips laying out and painting until they scroll into view: 500 of them stay cheap.
const OFFSCREEN = { contentVisibility: 'auto', containIntrinsicSize: 'auto 64px' } as const

function LiveRow({ line }: { line: RowView }) {
  return (
    <li className="flex gap-3 rounded-item px-3 py-2.5" aria-live="off">
      <span className="w-16 shrink-0 pt-0.5 text-meta tabular-nums text-muted-foreground">{line.clock}</span>
      <SpeakerLabel who={line.who} dot={line.dot} />
      <p className="min-w-0 flex-1 text-body text-muted-foreground">{line.text}</p>
    </li>
  )
}

interface RowProps {
  entry: Entry
  replay: ReplayStatus | null
  redo: Again | null
  replayOff: string | null
  replayLang: string
  onReplay?: (id: number) => void
  onPrefetch?: (id: number) => void
  onAgain?: (id: number) => void
}

const Row = memo(function Row({ entry, replay, redo, replayOff, replayLang, onReplay, onPrefetch, onAgain }: RowProps) {
  const line = rowView(entry, replay, redo)
  const { replaying, status } = line
  const hover = useRef<number | null>(null)
  const rest = () => {
    if (hover.current !== null) window.clearTimeout(hover.current)
    hover.current = null
  }
  const readTitle = replayOff ?? `Đọc vào cuộc họp bằng ${langLabel(replayLang)}`
  const off = replayOff !== null || (status?.busy ?? false)
  const offNow = useRef(off)
  offNow.current = off
  return (
    <li className={cn('group flex gap-3 rounded-item px-3 py-2.5', replaying ? 'bg-accent' : 'hover:bg-muted/60')}
      style={OFFSCREEN} data-replaying={replaying || undefined}>
      <span className="w-16 shrink-0 pt-0.5 text-meta tabular-nums text-muted-foreground">{line.clock}</span>
      <SpeakerLabel who={line.who} dot={line.dot} />
      <div className="min-w-0 flex-1">
        <p className={cn('text-body', replaying && 'text-accent-foreground')}>{line.text}</p>
        {line.source && <p className="text-meta text-muted-foreground">{line.source}</p>}
        {replaying ? (
          <p className="mt-1 flex items-center gap-1.5 text-meta font-medium text-accent-foreground">
            <Icon name="volume-high" active className="size-4 motion-safe:animate-pulse" />{status?.text}
          </p>
        ) : status && (
          <p className={cn('mt-1 text-meta', status.error ? 'text-destructive' : 'text-muted-foreground')} role={status.error ? 'alert' : 'status'}>
            {status.text}
          </p>
        )}
      </div>
      <div className={cn('flex items-start gap-1', !replaying && 'opacity-0 group-hover:opacity-100 group-focus-within:opacity-100')}>
        <Button variant="ghost" size="icon-sm" aria-label="Dịch lại bằng AI" title="Dịch lại bằng AI"
          className={cn('text-muted-foreground', redo?.state === 'busy' && OFF)} aria-disabled={redo?.state === 'busy' || undefined}
          onClick={() => redo?.state !== 'busy' && onAgain?.(entry.id)}>
          <Icon name="refresh" className="size-4" />
        </Button>
        {replaying ? (
          // the core cannot cut a line being read: shown as approved, but not offered
          <Button variant="secondary" size="icon-sm" aria-label="Dừng đọc" aria-disabled title="Không dừng được câu đang đọc"
            className="cursor-default text-primary">
            <Icon name="stop" active className="size-4" />
          </Button>
        ) : (
          // off, it keeps the focus and its tooltip: the reason is what the user needs
          <Button variant="ghost" size="icon-sm" aria-label="Đọc dòng này vào cuộc họp" title={readTitle}
            className={cn('text-muted-foreground', off && OFF)} aria-disabled={off || undefined}
            aria-describedby={replayOff !== null ? OFF_REASON : undefined}
            onClick={() => !off && onReplay?.(entry.id)}
            onPointerEnter={() => {
              rest()
              if (off) return
              hover.current = window.setTimeout(() => {
                hover.current = null
                // it may have turned off while the mouse rested
                if (!offNow.current) onPrefetch?.(entry.id)
              }, HOVER_MS)
            }}
            onPointerLeave={rest}>
            <Icon name="replay" className="size-4" />
          </Button>
        )}
      </div>
    </li>
  )
})

function Empty({ running, listening, startKeys, note, onStart }: {
  running: boolean
  listening: boolean
  startKeys: string[]
  note: string | null
  onStart?: () => void
}) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center">
      <span className="flex size-12 items-center justify-center rounded-tile bg-muted text-muted-foreground">
        <Icon name="subtitle" className="size-6" />
      </span>
      <p className="text-heading">Chưa có lời thoại</p>
      <p className="max-w-sm text-body text-muted-foreground">
        {listening
          ? 'Đang nghe. Mỗi câu dịch sẽ hiện ở đây kèm câu gốc; nút đọc lại ở mỗi dòng phát câu đó vào cuộc họp.'
          : running
            ? 'Mỗi câu dịch sẽ hiện ở đây kèm câu gốc. Nút đọc lại ở mỗi dòng phát câu đó vào cuộc họp.'
            : 'Bắt đầu nghe, mỗi câu dịch sẽ hiện ở đây kèm câu gốc. Nút đọc lại ở mỗi dòng phát câu đó vào cuộc họp.'}
      </p>
      {!running && (
        <>
          <Button className="mt-2" onClick={onStart}><Icon name="play" active className="size-4" />Bắt đầu nghe</Button>
          {startKeys.length > 0 && <span className="text-meta text-muted-foreground"><Kbd keys={startKeys} /></span>}
        </>
      )}
      {note && <p className="max-w-sm text-meta text-destructive" role="alert">{note}</p>}
    </div>
  )
}

// ---- the design route: the approved screenshots' fake data

/** Today's local time `hh:mm:ss` as seconds since the epoch, so the rows show the mock's clock. */
function at(clock: string): number {
  const [h, m, s] = clock.split(':').map(Number)
  const d = new Date()
  d.setHours(h, m, s, 0)
  return d.getTime() / 1000
}

const mockEntry = (l: (typeof LINES)[number], id: number): Entry => ({
  direction: 'listen', who: speakerName(l.speaker), speaker: String(l.speaker), time: at(l.time), src: l.source,
  dst: l.translation, src_lang: 'en', dst_lang: 'vi', repaired: false, id,
})

/** `long`: 500 rows, to measure drawing them. */
function mockRows(state: string): Entry[] {
  if (state === 'empty') return []
  if (state !== 'long') return LINES.map((l, i) => mockEntry(l, i + 1))
  return Array.from({ length: 500 }, (_, i) => mockEntry(LINES[i % LINES.length], i + 1))
}

export function LiveTranscriptScreen({ state }: { state: string }) {
  const rows = useMemo(() => mockRows(state), [state])
  const statuses: Statuses = state === 'replaying'
    ? { 3: { n: 1, state: 'speaking', lang: 'en', text: LINES[2].source } }
    : {}
  const live: RowView[] = state === 'live'
    ? [{ ...liveRow({ live: 'listen', who: speakerName(PARTIAL.speaker), src: PARTIAL.source, dst: PARTIAL.translation, time: at('10:43:11') }), dot: PARTIAL.speaker }]
    : []
  return (
    <TranscriptWindow rows={rows} live={live} statuses={statuses} agains={{}} running={state !== 'empty'}
      replayOff={null} replayLang="en" startKeys={['Ctrl', 'Alt', 'S']} />
  )
}

import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { cn } from '@/lib/utils'
import { overlayLines, speakerClass, type Line, type OverlayView, type Tone, type Who } from '@/engine/overlay'
import { EditChrome } from './CaptionsOverlay'

const TONE: Record<Tone, string> = {
  now: 'text-caption-fg',
  old: 'text-caption-old',
  partial: 'text-caption-partial',
  source: 'text-caption-source',
}
const GAP = { lines: 'gap-0.5', sentences: 'gap-1', paragraph: 'gap-2' }

function Label({ who, inline }: { who: Who; inline?: boolean }) {
  return (
    <span data-label className={cn('text-meta font-medium', inline && 'mr-2 align-middle', speakerClass(who.color))}>
      {who.name}
    </span>
  )
}

function LineView({ line, view }: { line: Line; view: OverlayView }) {
  return (
    <div className="grid gap-0.5">
      {line.label && !line.inline && <Label who={line.label} />}
      <p className={line.source ? 'text-caption-sm text-caption-source' : 'text-caption'}
        style={{ fontSize: `${line.source ? view.src_px : view.font_px}px` }}>
        {line.label && line.inline && <Label who={line.label} inline />}
        {line.parts.map((p, i) => <span key={i} className={TONE[p.tone]}>{p.text}</span>)}
      </p>
    </div>
  )
}

/** Rolls the text up: the newest row on the bottom edge, the row cut at the top left out whole, its room moved above
 *  the box's text (`_roll_up`). Returns the index of the topmost line shown and whether its own label is shown. */
function rollUp(el: HTMLDivElement): { top: number; labelled: boolean } {
  // the first thing in the box (the label row, or the text): a margin over it takes the room from the text's top
  const first = (el.previousElementSibling as HTMLElement | null) ?? el
  first.style.marginTop = ''
  el.style.marginTop = ''
  el.scrollTop = el.scrollHeight
  const s = el.scrollTop
  let clip = 0
  let top = 0
  let labelled = false
  const children = Array.from(el.children) as HTMLElement[]
  for (const [i, child] of children.entries()) {
    if (child.offsetTop + child.offsetHeight <= s) continue
    top = i
    for (const row of Array.from(child.children) as HTMLElement[]) {
      if (row.offsetTop + row.offsetHeight <= s) continue
      const lh = parseFloat(getComputedStyle(row).lineHeight) || row.offsetHeight
      const cut = row.offsetTop < s ? row.offsetTop + Math.ceil((s - row.offsetTop) / lh - 0.01) * lh : row.offsetTop
      clip = Math.max(0, cut - s)
      labelled = row.hasAttribute('data-label') || row.querySelector('[data-label]') !== null
      break
    }
    break
  }
  if (clip > 0.5) {
    first.style.marginTop = `${clip}px`
    el.scrollTop = el.scrollHeight
  }
  return { top, labelled }
}

/** A caption overlay window: the box, its see-through edge (`overlay::MARGIN`) around it; in edit mode the box
 *  moves when dragged, resizes by its bottom corners, Enter saves and Esc puts it back. */
export function OverlayWindow({ view }: { view: OverlayView }) {
  const text = useRef<HTMLDivElement>(null)
  const lines = overlayLines(view)
  const speakers: (Who | null)[] = []
  for (const line of lines) speakers.push(line.label ?? speakers[speakers.length - 1] ?? null)
  // the lines layout: the speaker of the topmost row on the row above it, once their own label rolled away
  const [topLabel, setTopLabel] = useState<Who | null>(null)
  const roll = useRef(() => {})
  roll.current = () => {
    const el = text.current
    if (!el) return
    const { top, labelled } = rollUp(el)
    const who = view.layout === 'lines' && !labelled ? speakers[top] ?? null : null
    setTopLabel((prev) => (prev?.name === who?.name && prev?.color === who?.color ? prev : who))
  }
  useLayoutEffect(() => roll.current())
  // the box also changes size with no new view (a layout's new height, a resize in edit mode) and when the font loads
  const box = useRef<HTMLElement>(null)
  useEffect(() => {
    const observer = new ResizeObserver(() => roll.current())
    if (box.current) observer.observe(box.current)
    document.fonts.ready.then(() => roll.current()).catch(console.error)
    return () => observer.disconnect()
  }, [])
  const solid = matchMedia('(prefers-reduced-transparency: reduce)').matches
  useEffect(() => {
    if (!view.editing) return
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Enter') invoke('overlay_edit', { on: false }).catch(console.error)
      else if (e.key === 'Escape') invoke('overlay_cancel').catch(console.error)
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [view.editing])
  const drag = (e: MouseEvent) => {
    if (view.editing && e.button === 0) getCurrentWindow().startDragging().catch(console.error)
  }
  return (
    <div className="h-screen w-screen p-6">
      <section
        ref={box}
        aria-label="Phụ đề"
        aria-live="polite"
        onMouseDown={drag}
        className={cn(
          'relative flex h-full w-full flex-col rounded-card px-6 py-4 font-caption shadow-e3',
          view.editing && 'cursor-move outline-2 outline-caption-edge outline-dashed',
        )}
        // the settings' opacity, unless the system asks for no transparency (`--caption-bg` is then opaque)
        style={{ backgroundColor: solid ? 'var(--caption-bg)' : `oklch(from var(--caption-bg) l c h / ${view.opacity})` }}
      >
        {view.layout === 'lines' && <div className="mb-0.5 h-4 leading-4">{topLabel && <Label who={topLabel} />}</div>}
        <div ref={text} className={cn('relative grid min-h-0 flex-1 content-start overflow-hidden', GAP[view.layout])}>
          {lines.map((line, i) => <LineView key={i} line={line} view={view} />)}
        </div>
        {view.editing && (
          <EditChrome onResize={(corner) => getCurrentWindow().startResizeDragging(corner).catch(console.error)} />
        )}
      </section>
    </div>
  )
}

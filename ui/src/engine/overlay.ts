// A caption overlay window from the app's view of it (`mt-overlay`, `overlay_view`). Pure, so node --test can load it.

export interface Who {
  name: string
  /** The speaker token, 1 to 6. */
  color: number
}

export interface OverlayRow {
  kind: 'src' | 'src_live' | 'dst' | 'tail'
  text: string
  block: number
  now: boolean
  who: Who | null
  join: boolean
}

export interface OverlayView {
  dir: 'listen' | 'speak'
  layout: 'lines' | 'sentences' | 'paragraph'
  editing: boolean
  font_px: number
  src_px: number
  opacity: number
  rows: OverlayRow[]
}

export type Tone = 'now' | 'old' | 'partial' | 'source'

export interface Part {
  text: string
  tone: Tone
}

/** One drawn line: a translation (with any faint words after it) or an original, smaller. */
export interface Line {
  source: boolean
  label: Who | null
  /** The label starts the line (paragraph layout) instead of sitting on a row above it. */
  inline: boolean
  parts: Part[]
}

const SPEAKER = ['text-speaker-1', 'text-speaker-2', 'text-speaker-3', 'text-speaker-4', 'text-speaker-5', 'text-speaker-6']

export const speakerClass = (color: number) => SPEAKER[color - 1] ?? SPEAKER[0]

function tone(row: OverlayRow): Tone {
  if (row.kind === 'dst') return row.now ? 'now' : 'old'
  if (row.kind === 'tail') return 'partial'
  return 'source'
}

/** The rows as lines: joined rows go on at the end of the line before; the sentences layout puts each original under
 *  its translation, as the approved screen does. */
export function overlayLines(view: OverlayView): Line[] {
  const inline = view.layout === 'paragraph'
  const lines: Line[] = []
  for (const row of view.rows) {
    const last = lines[lines.length - 1]
    if (row.join && last) {
      const before = last.parts.map((p) => p.text).join('')
      const text = before && !row.text.startsWith(' ') ? ` ${row.text}` : row.text
      last.parts.push({ text, tone: tone(row) })
      continue
    }
    const parts = row.text ? [{ text: row.text, tone: tone(row) }] : []
    lines.push({ source: row.kind !== 'dst' && row.kind !== 'tail', label: row.who, inline, parts })
  }
  if (view.layout === 'paragraph') {
    // the label starts the translated paragraph, as the approved screen has it
    for (const [i, line] of lines.entries()) {
      const next = lines[i + 1]
      if (line.source && line.label && next && !next.source && !next.label) [next.label, line.label] = [line.label, null]
    }
  }
  if (view.layout !== 'sentences') return lines
  // a group: an original and every translation after it, up to the next original (a translation can carry on into
  // the next block without one of its own)
  const out: Line[] = []
  for (let i = 0; i < lines.length; ) {
    let j = i + 1
    let translated = !lines[i].source
    for (; j < lines.length && !(lines[j].source && translated); j++) if (!lines[j].source) translated = true
    const group = lines.slice(i, j)
    const label = group.find((l) => l.label)?.label ?? null
    const ordered = [...group.filter((l) => !l.source), ...group.filter((l) => l.source)]
      .map((l, k) => ({ ...l, label: k === 0 ? label : null }))
    out.push(...ordered)
    i = j
  }
  return out
}

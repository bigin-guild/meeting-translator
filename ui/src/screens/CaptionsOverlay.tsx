import type { MouseEvent } from 'react'
import { Icon } from '@/components/icon'
import { cn } from '@/lib/utils'
import { LINES, speakerName } from '@/mock'
import { Kbd, MeetingFrame, speakerText } from './shared'

const last = LINES[LINES.length - 1]
// The newest words of the last line are still being recognised.
const cut = last.translation.indexOf('một vòng')
const settled = last.translation.slice(0, cut)
const partial = last.translation.slice(cut)

/** The click-through caption panel over the meeting, in its three layouts and position-edit mode. Always dark. */
export function CaptionsOverlayScreen({ state }: { state: string }) {
  const edit = state === 'edit-position'
  return (
    <MeetingFrame>
      <div className="absolute inset-x-0 bottom-20 flex justify-center px-8">
        <section
          aria-label="Phụ đề"
          aria-live="polite"
          className={cn(
            'relative w-full max-w-4xl rounded-card bg-caption-bg px-6 py-4 font-caption shadow-e3',
            edit && 'outline-2 outline-caption-edge outline-dashed',
          )}
        >
          {state === 'running' ? <Running /> : state === 'sentence' ? <Sentence /> : <Lines />}
          {edit && <EditChrome />}
        </section>
      </div>
    </MeetingFrame>
  )
}

function Speaker({ id }: { id: (typeof LINES)[number]['speaker'] }) {
  return <span className={cn('text-meta font-medium', speakerText(id))}>{speakerName(id)}</span>
}

/** Line by line: a fixed number of rows rolling up; older rows dim, the newest words are partial. */
function Lines() {
  return (
    <div className="grid gap-0.5">
      <Speaker id={last.speaker} />
      <p className="text-caption text-caption-old">{LINES[2].translation}</p>
      <p className="text-caption text-caption-fg">
        {settled}<span className="text-caption-partial">{partial}</span>
      </p>
    </div>
  )
}

/** Running text: each turn of speech one flowing paragraph, the speaker's name inline. */
function Running() {
  return (
    <div className="grid gap-2">
      {LINES.slice(2).map((l, i, arr) => (
        <p key={l.time} className={cn('text-caption', i < arr.length - 1 ? 'text-caption-old' : 'text-caption-fg')}>
          <span className={cn('mr-2 align-middle text-meta font-medium', speakerText(l.speaker))}>{speakerName(l.speaker)}</span>
          {i < arr.length - 1 ? l.translation : <>{settled}<span className="text-caption-partial">{partial}</span></>}
        </p>
      ))}
    </div>
  )
}

/** Sentence by sentence: one finished sentence at a time, the source line under it. */
function Sentence() {
  return (
    <div className="grid gap-1">
      <Speaker id={last.speaker} />
      <p className="text-caption text-caption-fg">{last.translation}</p>
      <p className="text-caption-sm text-caption-source">{last.source}</p>
    </div>
  )
}

type Corner = 'SouthWest' | 'SouthEast'

/** Edit mode's handles and hints; `onResize`: the bottom corners resize the box when dragged. */
export function EditChrome({ onResize }: { onResize?: (corner: Corner) => void }) {
  const grip = (corner: Corner) =>
    onResize && ((e: MouseEvent) => {
      e.stopPropagation()
      onResize(corner)
    })
  return (
    <>
      <span className="absolute -top-4 left-1/2 flex h-8 -translate-x-1/2 items-center gap-1.5 rounded-full bg-caption-edge px-3 text-label text-primary-foreground shadow-e2">
        <Icon name="drag-drop" className="size-4" />Kéo để di chuyển
      </span>
      <span aria-hidden onMouseDown={grip('SouthEast')}
        className={cn('absolute -right-1.5 -bottom-1.5 size-3 rounded-sm bg-caption-edge', onResize && 'cursor-nwse-resize')} />
      <span aria-hidden onMouseDown={grip('SouthWest')}
        className={cn('absolute -bottom-1.5 -left-1.5 size-3 rounded-sm bg-caption-edge', onResize && 'cursor-nesw-resize')} />
      <p className="mt-3 flex items-center gap-3 overflow-hidden text-meta whitespace-nowrap text-caption-source">
        <span><Kbd keys={['Enter']} /> lưu vị trí</span>
        <span><Kbd keys={['Esc']} /> huỷ</span>
        <span>Kéo góc để đổi độ rộng</span>
      </p>
    </>
  )
}

import { forwardRef, type MouseEvent } from 'react'
import { Icon, type IconName } from '@/components/icon'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import { Toggle } from '@/components/ui/toggle'
import { compactBar } from '@/engine/live'
import { cn } from '@/lib/utils'
import { LevelMeter, MeetingFrame } from './shared'

type Tool = 'transcript' | 'captions' | 'expand'

const TOOLS: { id: Tool; icon: IconName; label: string }[] = [
  { id: 'transcript', icon: 'subtitle', label: 'Bản ghi trực tiếp' },
  { id: 'captions', icon: 'closed-caption', label: 'Phụ đề' },
  { id: 'expand', icon: 'expand', label: 'Mở cửa sổ chính' },
]

export interface CompactDir {
  on: boolean
  pair: string
}

export interface CompactProps {
  running: boolean
  paused?: boolean
  elapsed: string
  listen: CompactDir
  speak: CompactDir
  /** Bắt đầu greyed out: the key was refused. */
  startOff?: boolean
  /** Tools greyed out: their window is not made yet. */
  toolsOff?: Tool[]
  onStart?: () => void
  onStop?: () => void
  onPause?: () => void
  onDirection?: (dir: 'listen' | 'speak', on: boolean) => void
  onTool?: (tool: Tool) => void
  /** The handle pressed: the window is dragged. */
  onDrag?: () => void
}

/** The always-on-top bar used instead of the main window. Always dark. */
export const CompactBar = forwardRef<HTMLDivElement, CompactProps>(function CompactBar(p, ref) {
  const bar = compactBar(p)
  const active = p.running && !p.paused
  const drag = (e: MouseEvent) => {
    if (e.button === 0) p.onDrag?.()
  }
  return (
    <div ref={ref} role="toolbar" aria-label="Meeting Translator" className="flex h-12 w-max items-center gap-1 rounded-full bg-popover px-2 text-popover-foreground shadow-e4">
      <span aria-hidden onMouseDown={drag} className="flex size-8 cursor-grab items-center justify-center text-muted-foreground">
        <Icon name="drag-drop" className="size-5" />
      </span>
      <Direction icon="headphones" label="Nghe" pair={p.listen.pair} on={p.listen.on} running={active}
        onChange={(on) => p.onDirection?.('listen', on)} />
      <Direction icon="mic-01" label="Nói" pair={p.speak.pair} on={p.speak.on} running={active}
        onChange={(on) => p.onDirection?.('speak', on)} />
      <Separator orientation="vertical" className="mx-1 h-6!" />
      {bar.pause ? (
        <>
          <LevelMeter active={active} bars={10} className="px-1" />
          <span className="w-16 text-center text-label tabular-nums">{p.elapsed}</span>
          <Button variant="ghost" size="icon" aria-label={bar.pause.label} title={bar.pause.label} className="rounded-full" onClick={p.onPause}>
            <Icon name={bar.pause.icon} className="size-5" />
          </Button>
          <Button variant="destructive" size="icon" aria-label="Dừng" title="Dừng" className="rounded-full" onClick={p.onStop}>
            <Icon name="stop" active className="size-5" />
          </Button>
        </>
      ) : (
        <Button size="sm" className="rounded-full px-3" disabled={p.startOff} onClick={p.onStart}><Icon name="play" active className="size-4" />Bắt đầu</Button>
      )}
      <Separator orientation="vertical" className="mx-1 h-6!" />
      {TOOLS.map((t) => (
        <Button key={t.id} variant="ghost" size="icon" aria-label={t.label} title={t.label} className="rounded-full text-muted-foreground"
          disabled={p.toolsOff?.includes(t.id)} onClick={() => p.onTool?.(t.id)}>
          <Icon name={t.icon} className="size-6" />
        </Button>
      ))}
    </div>
  )
})

/** The design route: the bar over a meeting, as approved. */
export function CompactBarScreen({ state }: { state: string }) {
  const running = state === 'running'
  return (
    <MeetingFrame>
      <div className="absolute inset-x-0 top-4 flex justify-center">
        <CompactBar running={running} elapsed="00:12:43" listen={{ on: true, pair: 'EN → VI' }} speak={{ on: false, pair: 'VI → EN' }} />
      </div>
    </MeetingFrame>
  )
}

function Direction({ icon, label, pair, on, running, onChange }: {
  icon: IconName; label: string; pair: string; on: boolean; running: boolean; onChange: (on: boolean) => void
}) {
  return (
    <Toggle variant="pill" size="lg" pressed={on} onPressedChange={onChange} className="gap-2">
      <Icon name={icon} active={on && running} className={cn('size-5', on && 'text-primary')} />
      <span>{label}</span>
      <span className={cn('tabular-nums', on ? 'text-accent-foreground/80' : 'text-muted-foreground')}>{pair}</span>
    </Toggle>
  )
}

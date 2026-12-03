import { Icon, type IconName } from '@/components/icon'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import { Toggle } from '@/components/ui/toggle'
import { cn } from '@/lib/utils'
import { LevelMeter, MeetingFrame } from './shared'

const TOOLS: { icon: IconName; label: string }[] = [
  { icon: 'subtitle', label: 'Bản ghi trực tiếp' },
  { icon: 'closed-caption', label: 'Phụ đề' },
  { icon: 'expand', label: 'Mở cửa sổ chính' },
]

/** The always-on-top bar used instead of the main window. Always dark. */
export function CompactBarScreen({ state }: { state: string }) {
  const running = state === 'running'
  return (
    <MeetingFrame>
      <div className="absolute inset-x-0 top-4 flex justify-center">
        <div role="toolbar" aria-label="Meeting Translator" className="flex h-12 items-center gap-1 rounded-full bg-popover px-2 text-popover-foreground shadow-e4">
          <span aria-hidden className="flex size-8 cursor-grab items-center justify-center text-muted-foreground">
            <Icon name="drag-drop" className="size-5" />
          </span>
          <Direction icon="headphones" label="Nghe" pair="EN → VI" on running={running} />
          <Direction icon="mic-01" label="Nói" pair="VI → EN" on={false} running={running} />
          <Separator orientation="vertical" className="mx-1 h-6!" />
          {running ? (
            <>
              <LevelMeter active bars={10} className="px-1" />
              <span className="w-16 text-center text-label tabular-nums">00:12:43</span>
              <Button variant="ghost" size="icon" aria-label="Tạm dừng" className="rounded-full"><Icon name="pause" className="size-5" /></Button>
              <Button variant="destructive" size="icon" aria-label="Dừng" className="rounded-full"><Icon name="stop" active className="size-5" /></Button>
            </>
          ) : (
            <Button size="sm" className="rounded-full px-3"><Icon name="play" active className="size-4" />Bắt đầu</Button>
          )}
          <Separator orientation="vertical" className="mx-1 h-6!" />
          {TOOLS.map((t) => (
            <Button key={t.icon} variant="ghost" size="icon" aria-label={t.label} title={t.label} className="rounded-full text-muted-foreground">
              <Icon name={t.icon} className="size-6" />
            </Button>
          ))}
        </div>
      </div>
    </MeetingFrame>
  )
}

function Direction({ icon, label, pair, on, running }: { icon: IconName; label: string; pair: string; on: boolean; running: boolean }) {
  return (
    <Toggle variant="pill" size="lg" defaultPressed={on} className="gap-2">
      <Icon name={icon} active={on && running} className={cn('size-5', on && 'text-primary')} />
      <span>{label}</span>
      <span className={cn('tabular-nums', on ? 'text-accent-foreground/80' : 'text-muted-foreground')}>{pair}</span>
    </Toggle>
  )
}

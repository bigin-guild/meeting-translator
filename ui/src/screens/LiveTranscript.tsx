import { Icon } from '@/components/icon'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import { LINES, PARTIAL, speakerName, type Line } from '@/mock'
import { Kbd, speakerBg } from './shared'

export function LiveTranscriptScreen({ state }: { state: string }) {
  const empty = state === 'empty'
  const replaying = state === 'replaying' ? LINES[2].time : null
  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <h1 className="text-heading">Bản ghi trực tiếp</h1>
        {!empty && (
          <span className="flex items-center gap-1.5 text-meta text-muted-foreground">
            <span className="size-1.5 rounded-full bg-primary motion-safe:animate-pulse" />Đang nghe
          </span>
        )}
        <div className="relative ml-auto w-64">
          <Icon name="search-01" className="pointer-events-none absolute top-2 left-2.5 size-4 text-muted-foreground" />
          <Input placeholder="Tìm trong bản ghi" aria-label="Tìm trong bản ghi" className="pl-8" disabled={empty} />
        </div>
        <Button variant="ghost" size="icon" aria-label="Sao chép bản ghi" className="text-muted-foreground" disabled={empty}>
          <Icon name="copy-01" className="size-5" />
        </Button>
        <Button variant="ghost" size="icon" aria-label="Luôn ở trên cùng" aria-pressed className="text-primary">
          <Icon name="pin" active className="size-5" />
        </Button>
      </header>

      <main className="min-h-0 flex-1 overflow-auto px-6 pb-6">
        <div className="h-full rounded-card bg-card shadow-e1">
          {empty ? <Empty /> : (
            <ol className="grid gap-0.5 p-2">
              {LINES.map((l) => <Row key={l.time} line={l} replaying={l.time === replaying} />)}
              {state === 'live' && (
                <li className="flex gap-3 rounded-item px-3 py-2.5">
                  <span className="w-16 shrink-0 pt-0.5 text-meta tabular-nums text-muted-foreground">10:43:11</span>
                  <SpeakerLabel id={PARTIAL.speaker} />
                  <p className="min-w-0 flex-1 text-body text-muted-foreground">{PARTIAL.translation}…</p>
                </li>
              )}
            </ol>
          )}
        </div>
      </main>
    </div>
  )
}

function SpeakerLabel({ id }: { id: Line['speaker'] }) {
  return (
    <span className="flex w-24 shrink-0 items-center gap-2 self-start pt-0.5 text-label">
      <span className={cn('size-2 shrink-0 rounded-full', speakerBg(id))} />{speakerName(id)}
    </span>
  )
}

function Row({ line, replaying }: { line: Line; replaying: boolean }) {
  return (
    <li className={cn('group flex gap-3 rounded-item px-3 py-2.5',
      replaying ? 'bg-accent' : 'hover:bg-muted/60')}
      aria-current={replaying || undefined}>
      <span className="w-16 shrink-0 pt-0.5 text-meta tabular-nums text-muted-foreground">{line.time}</span>
      <SpeakerLabel id={line.speaker} />
      <div className="min-w-0 flex-1">
        <p className={cn('text-body', replaying && 'text-accent-foreground')}>{line.translation}</p>
        <p className="text-meta text-muted-foreground">{line.source}</p>
        {replaying && (
          <p className="mt-1 flex items-center gap-1.5 text-meta font-medium text-accent-foreground">
            <Icon name="volume-high" active className="size-4 motion-safe:animate-pulse" />Đang đọc vào cuộc họp
          </p>
        )}
      </div>
      <div className={cn('flex items-start gap-1', !replaying && 'opacity-0 group-hover:opacity-100 group-focus-within:opacity-100')}>
        <Button variant="ghost" size="icon-sm" aria-label="Dịch lại bằng AI" className="text-muted-foreground">
          <Icon name="refresh" className="size-4" />
        </Button>
        <Button variant={replaying ? 'secondary' : 'ghost'} size="icon-sm" aria-label={replaying ? 'Dừng đọc' : 'Đọc dòng này vào cuộc họp'}
          className={replaying ? 'text-primary' : 'text-muted-foreground'}>
          <Icon name={replaying ? 'stop' : 'replay'} active={replaying} className="size-4" />
        </Button>
      </div>
    </li>
  )
}

function Empty() {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center">
      <span className="flex size-12 items-center justify-center rounded-tile bg-muted text-muted-foreground">
        <Icon name="subtitle" className="size-6" />
      </span>
      <p className="text-heading">Chưa có lời thoại</p>
      <p className="max-w-sm text-body text-muted-foreground">Bắt đầu nghe, mỗi câu dịch sẽ hiện ở đây kèm câu gốc. Nút đọc lại ở mỗi dòng phát câu đó vào cuộc họp.</p>
      <Button className="mt-2"><Icon name="play" active className="size-4" />Bắt đầu nghe</Button>
      <span className="text-meta text-muted-foreground"><Kbd keys={['Ctrl', 'Alt', 'S']} /></span>
    </div>
  )
}

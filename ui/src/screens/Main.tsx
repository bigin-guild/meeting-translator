import { Icon, type IconName } from '@/components/icon'
import { Alert, AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'
import type { MainView } from '@/engine/session'
import { LANGUAGES, LINES, LISTEN_SOURCES, MICS, PROFILES, speakerName } from '@/mock'
import { Kbd, LevelMeter, Segmented, SelectField, speakerBg } from './shared'

const TOOLS: { icon: IconName; label: string }[] = [
  { icon: 'subtitle', label: 'Bản ghi trực tiếp' },
  { icon: 'closed-caption', label: 'Phụ đề' },
  { icon: 'note-01', label: 'Ghi chú' },
  { icon: 'picture-in-picture-on', label: 'Thu gọn thành thanh nhỏ' },
  { icon: 'settings-01', label: 'Cài đặt' },
]

export function MainScreen({ state }: { state: string }) {
  return <MainWindow view={mockMainView(state)} />
}

/** The design route's view: the approved screenshots' fake data. */
function mockMainView(state: string): MainView {
  const line = LINES[LINES.length - 1]
  return {
    running: state === 'running' || state === 'error-no-audio',
    keyRejected: state === 'error-key',
    noAudio: state === 'error-no-audio',
    speakOn: state === 'running' || state === 'error-no-audio',
    elapsed: '00:12:43',
    lastLine: { speaker: line.speaker, name: speakerName(line.speaker), text: line.translation },
  }
}

export function MainWindow({ view, canStart = true, onStart, onStop }: {
  view: MainView
  canStart?: boolean
  onStart?: () => void
  onStop?: () => void
}) {
  const { running, keyRejected, noAudio } = view

  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <span className="flex size-8 items-center justify-center rounded-tile bg-primary text-primary-foreground">
          <Icon name="translate" className="size-5" />
        </span>
        <h1 className="text-heading">Meeting Translator</h1>
        <SessionStatus running={running} stopped={keyRejected} elapsed={view.elapsed} />
        <div className="ml-auto flex items-center gap-1">
          <Badge variant="secondary" className="mr-2 h-7 gap-1.5 px-2.5">
            <Icon name="user-group" className="size-4" />
            {PROFILES[0].name}
          </Badge>
          {TOOLS.map((t) => (
            <Button key={t.icon} variant="ghost" size="icon" aria-label={t.label} title={t.label} className="text-muted-foreground">
              <Icon name={t.icon} className="size-5" />
            </Button>
          ))}
        </div>
      </header>

      <main className="flex min-h-0 flex-1 flex-col gap-4 overflow-auto px-6 pb-4">
        {keyRejected && (
          <Alert variant="destructive">
            <Icon name="alert-diamond" />
            <AlertTitle>Soniox từ chối API key</AlertTitle>
            <AlertDescription>Key có thể đã hết hạn hoặc bị thu hồi, nên phiên dịch đã dừng. Dán key mới để tiếp tục.</AlertDescription>
            <AlertAction><Button size="sm">Nhập lại key</Button></AlertAction>
          </Alert>
        )}
        <div className="grid grid-cols-2 items-start gap-4">
          <ListenCard running={running} noAudio={noAudio} />
          <SpeakCard running={running} on={view.speakOn} />
        </div>
      </main>

      <footer className="flex h-16 shrink-0 items-center gap-4 bg-card px-6 shadow-e2">
        {running ? <LastLine line={view.lastLine} /> : (
          <p className="min-w-0 flex-1 truncate text-body text-muted-foreground">
            {view.note ?? (keyRejected ? 'Phiên dịch đã dừng.' : 'Nghe đang bật, Nói đang tắt. Bấm Bắt đầu khi cuộc họp có tiếng.')}
          </p>
        )}
        <span className="hidden text-meta text-muted-foreground lg:inline"><Kbd keys={['Ctrl', 'Alt', 'S']} /></span>
        {running ? (
          <div className="flex gap-2">
            <Button variant="outline" size="lg"><Icon name="pause" className="size-4" />Tạm dừng</Button>
            <Button variant="destructive" size="lg" onClick={onStop}><Icon name="stop" className="size-4" />Dừng</Button>
          </div>
        ) : (
          <Button size="lg" disabled={keyRejected || !canStart} onClick={onStart} className="px-4"><Icon name="play" active className="size-4" />Bắt đầu</Button>
        )}
      </footer>
    </div>
  )
}

function SessionStatus({ running, stopped, elapsed }: { running: boolean; stopped: boolean; elapsed: string }) {
  if (stopped) return <Badge variant="destructive">Đã dừng</Badge>
  if (!running) return <Badge variant="outline">Sẵn sàng</Badge>
  return (
    <Badge className="gap-1.5">
      <span className="size-1.5 rounded-full bg-primary motion-safe:animate-pulse" />
      Đang dịch · <span className="tabular-nums">{elapsed}</span>
    </Badge>
  )
}

function DirectionHeader({ icon, title, description, on, running }: {
  icon: IconName; title: string; description: string; on: boolean; running: boolean
}) {
  return (
    <CardHeader>
      <div className="flex items-center gap-3">
        <span className={cn('flex size-9 items-center justify-center rounded-tile',
          on ? 'bg-accent text-primary' : 'bg-muted text-muted-foreground')}>
          <Icon name={icon} active={on && running} className="size-5" />
        </span>
        <div className="min-w-0">
          <CardTitle>{title}</CardTitle>
          <CardDescription className="truncate">{description}</CardDescription>
        </div>
      </div>
      <CardAction><Switch key={String(on)} defaultChecked={on} aria-label={`Bật ${title}`} /></CardAction>
    </CardHeader>
  )
}

function LanguagePair({ id, from, to }: { id: string; from: string; to: string }) {
  return (
    <div className="flex items-end gap-2">
      <SelectField id={`${id}-from`} label="Từ" value={from} options={LANGUAGES} className="flex-1" />
      <Icon name="arrow-right-01" className="mb-2 size-4 shrink-0 text-muted-foreground" />
      <SelectField id={`${id}-to`} label="Sang" value={to} options={LANGUAGES.slice(1)} className="flex-1" />
    </div>
  )
}

function ListenCard({ running, noAudio }: { running: boolean; noAudio: boolean }) {
  return (
    <Card className="min-w-0">
      <DirectionHeader icon="headphones" title="Nghe" description="Người khác nói → phụ đề và giọng dịch cho bạn" on running={running} />
      <CardContent className="grid gap-4">
        <SelectField id="listen-source" label="Nguồn âm thanh" value="app-teams" options={LISTEN_SOURCES} />
        <LanguagePair id="listen" from="auto" to="vi" />
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Đầu ra</span>
          <div className="flex flex-wrap gap-x-6 gap-y-2">
            <label className="flex items-center gap-2 text-body"><Switch size="sm" defaultChecked />Phụ đề</label>
            <label className="flex items-center gap-2 text-body"><Switch size="sm" />Giọng dịch</label>
          </div>
        </div>
        {noAudio ? (
          <Alert variant="destructive">
            <Icon name="alert-02" />
            <AlertTitle>Không nhận được âm thanh</AlertTitle>
            <AlertDescription>Teams chưa phát tiếng nào trong 20 giây. Kiểm tra cuộc họp đang có tiếng, hoặc đổi nguồn.</AlertDescription>
            <AlertAction><Button size="sm" variant="outline">Đổi nguồn</Button></AlertAction>
          </Alert>
        ) : (
          <MeterRow running={running} label={running ? 'Đang nghe Teams' : 'Chưa nghe'} />
        )}
      </CardContent>
    </Card>
  )
}

function SpeakCard({ running, on }: { running: boolean; on: boolean }) {
  return (
    <Card className="min-w-0">
      <DirectionHeader icon="mic-01" title="Nói" description="Bạn nói → giọng dịch vào cuộc họp qua micro ảo" on={on} running={running} />
      <CardContent className="grid gap-4">
        <SelectField id="speak-mic" label="Micro" value="mic-headset" options={MICS} />
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Chế độ</span>
          <Segmented label="Chế độ nói" value="hold" options={[
            { value: 'real', label: 'Giọng thật' },
            { value: 'hold', label: 'Giữ phím để dịch' },
            { value: 'always', label: 'Luôn dịch' },
          ]} />
        </div>
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Dịch sang (Ctrl+Alt+1/2/3)</span>
          <Segmented label="Ngôn ngữ đích" value="en" options={[
            { value: 'en', label: '1 · English' },
            { value: 'ja', label: '2 · 日本語' },
            { value: 'ko', label: '3 · 한국어' },
          ]} />
        </div>
        <div className="flex items-center justify-between gap-3">
          <MeterRow running={running && on} label={running && on ? 'Giữ Ctrl+Alt+V để nói' : 'Đang tắt'} />
          <Badge variant="success" className="shrink-0">
            <Icon name="checkmark-circle-02" className="size-3.5" />CABLE Input sẵn sàng
          </Badge>
        </div>
      </CardContent>
    </Card>
  )
}

function MeterRow({ running, label }: { running: boolean; label: string }) {
  return (
    <div className="flex min-w-0 items-center gap-3">
      <LevelMeter active={running} />
      <span className={cn('truncate text-meta', running ? 'text-foreground' : 'text-muted-foreground')}>{label}</span>
    </div>
  )
}

function LastLine({ line }: { line: MainView['lastLine'] }) {
  if (!line) return <p className="min-w-0 flex-1 truncate text-body text-muted-foreground">Đang chờ câu dịch đầu tiên…</p>
  return (
    <div className="flex min-w-0 flex-1 items-center gap-3">
      <span className={cn('size-2 shrink-0 rounded-full', speakerBg(line.speaker))} />
      <span className="shrink-0 text-label">{line.name}</span>
      <span className="truncate text-body text-muted-foreground">{line.text}</span>
    </div>
  )
}

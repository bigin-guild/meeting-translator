import { Icon, type IconName } from '@/components/icon'
import { Alert, AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'
import type { MainControls, MainView } from '@/engine/session'
import { LANGUAGES, LINES, LISTEN_SOURCES, MICS, PROFILES, speakerName } from '@/mock'
import { Kbd, LevelMeter, Segmented, SelectField, speakerBg } from './shared'

type Dir = 'listen' | 'speak'
type OnChange = (dir: Dir, key: string, value: string | boolean) => void

const TOOLS: { icon: IconName; label: string }[] = [
  { icon: 'subtitle', label: 'Bản ghi trực tiếp' },
  { icon: 'closed-caption', label: 'Phụ đề' },
  { icon: 'note-01', label: 'Ghi chú' },
  { icon: 'picture-in-picture-on', label: 'Thu gọn thành thanh nhỏ' },
  { icon: 'settings-01', label: 'Cài đặt' },
]

const MODES = [
  { value: 'real', label: 'Giọng thật' },
  { value: 'key', label: 'Giữ phím để dịch' },
  { value: 'always', label: 'Luôn dịch' },
]

export function MainScreen({ state }: { state: string }) {
  const view = mockMainView(state)
  return <MainWindow view={view} controls={mockControls(view)} />
}

/** The design route's view: the approved screenshots' fake data. */
function mockMainView(state: string): MainView {
  const line = LINES[LINES.length - 1]
  return {
    running: state === 'running' || state === 'error-no-audio',
    keyRejected: state === 'error-key',
    noAudio: state === 'error-no-audio',
    noAudioText: 'Teams chưa phát tiếng nào trong 20 giây. Kiểm tra cuộc họp đang có tiếng, hoặc đổi nguồn.',
    speakOn: state === 'running' || state === 'error-no-audio',
    elapsed: '00:12:43',
    lastLine: { speaker: line.speaker, name: speakerName(line.speaker), text: line.translation },
  }
}

function mockControls(view: MainView): MainControls {
  return {
    listen: {
      enabled: true, source: 'app-teams', from: 'auto', to: 'vi', captions: true, voice: false,
      meterLabel: view.running ? 'Đang nghe Teams' : 'Chưa nghe', pair: 'EN → VI',
    },
    speak: {
      enabled: view.speakOn, mic: 'mic-headset', mode: 'key', to: 'en',
      meterLabel: view.running && view.speakOn ? 'Giữ Ctrl+Alt+V để nói' : 'Đang tắt',
      cable: { ready: true, label: 'CABLE Input sẵn sàng' }, pair: 'VI → EN',
    },
    sources: LISTEN_SOURCES,
    mics: MICS,
    fromLangs: LANGUAGES,
    toLangs: LANGUAGES.slice(1),
    speakTargets: [
      { value: 'en', label: '1 · English' },
      { value: 'ja', label: '2 · 日本語' },
      { value: 'ko', label: '3 · 한국어' },
    ],
    profile: PROFILES[0].name,
    idleHint: 'Nghe đang bật, Nói đang tắt. Bấm Bắt đầu khi cuộc họp có tiếng.',
  }
}

export function MainWindow({ view, controls, canStart = true, onStart, onStop, onPause, onDismiss, onChange, onSettings, onCompact, onTranscript, onNotes }: {
  view: MainView
  controls: MainControls
  canStart?: boolean
  onStart?: () => void
  onStop?: () => void
  onPause?: () => void
  onDismiss?: () => void
  onChange?: OnChange
  onSettings?: () => void
  onCompact?: () => void
  onTranscript?: () => void
  onNotes?: () => void
}) {
  const { running, keyRejected, noAudio } = view
  const paused = view.paused ?? false

  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <span className="flex size-8 items-center justify-center rounded-tile bg-primary text-primary-foreground">
          <Icon name="translate" className="size-5" />
        </span>
        <h1 className="text-heading">Meeting Translator</h1>
        <SessionStatus running={running} paused={paused} stopped={keyRejected} elapsed={view.elapsed} />
        <div className="ml-auto flex items-center gap-1">
          {controls.profile && (
            <Badge variant="secondary" className="mr-2 h-7 gap-1.5 px-2.5">
              <Icon name="user-group" className="size-4" />
              {controls.profile}
            </Badge>
          )}
          {TOOLS.map((t) => (
            <Button key={t.icon} variant="ghost" size="icon" aria-label={t.label} title={t.label} className="text-muted-foreground"
              onClick={t.icon === 'settings-01' ? onSettings : t.icon === 'picture-in-picture-on' ? onCompact : t.icon === 'subtitle' ? onTranscript : t.icon === 'note-01' ? onNotes : undefined}>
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
            <AlertAction><Button size="sm" onClick={onDismiss}>Nhập lại key</Button></AlertAction>
          </Alert>
        )}
        {view.note && (
          <Alert variant="destructive">
            <Icon name="alert-02" />
            <AlertTitle>Chưa làm được</AlertTitle>
            <AlertDescription>{view.note}</AlertDescription>
          </Alert>
        )}
        {view.problem && (
          <Alert variant="destructive">
            <Icon name="alert-02" />
            <AlertTitle>{view.problem.title}</AlertTitle>
            <AlertDescription>
              <p>{view.problem.text}</p>
              <p className="text-meta opacity-80">{view.problem.detail}</p>
            </AlertDescription>
            <AlertAction><Button size="sm" variant="outline" onClick={onDismiss}>Đóng</Button></AlertAction>
          </Alert>
        )}
        <div className="grid grid-cols-2 items-start gap-4">
          <ListenCard view={view} controls={controls} noAudio={noAudio} onChange={onChange} />
          <SpeakCard view={view} controls={controls} onChange={onChange} />
        </div>
        {view.info && (
          <Alert variant={view.info.error ? 'destructive' : 'default'}>
            <Icon name={view.info.error ? 'alert-02' : 'information-circle'} />
            <AlertDescription>{view.info.text}</AlertDescription>
          </Alert>
        )}
      </main>

      <footer className="flex h-16 shrink-0 items-center gap-4 bg-card px-6 shadow-e2">
        {running ? <LastLine line={view.lastLine} /> : (
          <p className="min-w-0 flex-1 truncate text-body text-muted-foreground">
            {(keyRejected ? 'Phiên dịch đã dừng.'
              : paused ? 'Đã tạm dừng: không dịch, không tính phí. Bấm Tiếp tục để dịch tiếp.' : controls.idleHint)}
          </p>
        )}
        <span className="hidden text-meta text-muted-foreground lg:inline"><Kbd keys={['Ctrl', 'Alt', 'S']} /></span>
        {running || paused ? (
          <div className="flex gap-2">
            <Button variant="outline" size="lg" onClick={onPause}>
              <Icon name={paused ? 'play' : 'pause'} className="size-4" />{paused ? 'Tiếp tục' : 'Tạm dừng'}
            </Button>
            <Button variant="destructive" size="lg" onClick={onStop}><Icon name="stop" className="size-4" />Dừng</Button>
          </div>
        ) : (
          <Button size="lg" disabled={keyRejected || !canStart} onClick={onStart} className="px-4"><Icon name="play" active className="size-4" />Bắt đầu</Button>
        )}
      </footer>
    </div>
  )
}

function SessionStatus({ running, paused, stopped, elapsed }: { running: boolean; paused: boolean; stopped: boolean; elapsed: string }) {
  if (stopped) return <Badge variant="destructive">Đã dừng</Badge>
  if (paused) return <Badge variant="secondary">Tạm dừng · <span className="tabular-nums">{elapsed}</span></Badge>
  if (!running) return <Badge variant="outline">Sẵn sàng</Badge>
  return (
    <Badge className="gap-1.5">
      <span className="size-1.5 rounded-full bg-primary motion-safe:animate-pulse" />
      Đang dịch · <span className="tabular-nums">{elapsed}</span>
    </Badge>
  )
}

function DirectionHeader({ icon, title, description, on, running, onToggle }: {
  icon: IconName; title: string; description: string; on: boolean; running: boolean; onToggle?: (on: boolean) => void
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
      <CardAction>
        {onToggle
          ? <Switch checked={on} onCheckedChange={onToggle} aria-label={`Bật ${title}`} />
          : <Switch key={String(on)} defaultChecked={on} aria-label={`Bật ${title}`} />}
      </CardAction>
    </CardHeader>
  )
}

function Toggle({ label, on, onToggle }: { label: string; on: boolean; onToggle?: (on: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 text-body">
      {onToggle ? <Switch size="sm" checked={on} onCheckedChange={onToggle} /> : <Switch size="sm" defaultChecked={on} />}
      {label}
    </label>
  )
}

function ListenCard({ view, controls, noAudio, onChange }: {
  view: MainView; controls: MainControls; noAudio: boolean; onChange?: OnChange
}) {
  const c = controls.listen
  const set = onChange && ((key: string) => (v: string | boolean) => onChange('listen', key, v))
  return (
    <Card className="min-w-0">
      <DirectionHeader icon="headphones" title="Nghe" description="Người khác nói → phụ đề và giọng dịch cho bạn"
        on={c.enabled} running={view.running} onToggle={set?.('enabled')} />
      <CardContent className="grid gap-4">
        <SelectField id="listen-source" label="Nguồn âm thanh" value={c.source} options={controls.sources}
          onChange={set?.('source')} />
        <div className="flex items-end gap-2">
          <SelectField id="listen-from" label="Từ" value={c.from} options={controls.fromLangs} className="flex-1"
            onChange={set?.('src')} />
          <Icon name="arrow-right-01" className="mb-2 size-4 shrink-0 text-muted-foreground" />
          <SelectField id="listen-to" label="Sang" value={c.to} options={controls.toLangs} className="flex-1"
            onChange={set?.('dst')} />
        </div>
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Đầu ra</span>
          <div className="flex flex-wrap gap-x-6 gap-y-2">
            <Toggle label="Phụ đề" on={c.captions} onToggle={set?.('captions')} />
            <Toggle label="Giọng dịch" on={c.voice} onToggle={set?.('voice')} />
          </div>
        </div>
        {noAudio ? (
          <Alert variant="destructive">
            <Icon name="alert-02" />
            <AlertTitle>Không nhận được âm thanh</AlertTitle>
            <AlertDescription>{view.noAudioText}</AlertDescription>
            <AlertAction>
              <Button size="sm" variant="outline" onClick={() => document.getElementById('listen-source')?.focus({ focusVisible: true } as FocusOptions)}>Đổi nguồn</Button>
            </AlertAction>
          </Alert>
        ) : (
          <MeterRow running={view.running && c.enabled} label={c.meterLabel} />
        )}
      </CardContent>
    </Card>
  )
}

function SpeakCard({ view, controls, onChange }: { view: MainView; controls: MainControls; onChange?: OnChange }) {
  const c = controls.speak
  const set = onChange && ((key: string) => (v: string | boolean) => onChange('speak', key, v))
  const on = view.running && view.speakOn
  return (
    <Card className="min-w-0">
      <DirectionHeader icon="mic-01" title="Nói" description="Bạn nói → giọng dịch vào cuộc họp qua micro ảo"
        on={c.enabled} running={view.running} onToggle={set?.('enabled')} />
      <CardContent className="grid gap-4">
        <SelectField id="speak-mic" label="Micro" value={c.mic} options={controls.mics}
          onChange={set?.('device')} />
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Chế độ</span>
          <Segmented label="Chế độ nói" value={c.mode} options={MODES} onChange={set?.('mode')} />
        </div>
        <div className="grid gap-1.5">
          <span className="text-label text-muted-foreground">Dịch sang (Ctrl+Alt+1/2/3)</span>
          <Segmented label="Ngôn ngữ đích" value={c.to} options={controls.speakTargets}
            onChange={set?.('dst')} />
        </div>
        {view.speakNoAudio ? (
          <Alert variant="destructive">
            <Icon name="alert-02" />
            <AlertTitle>Micro không có tín hiệu</AlertTitle>
            <AlertDescription>{view.speakNoAudio}</AlertDescription>
          </Alert>
        ) : (
          <div className="flex items-center justify-between gap-3">
            <MeterRow running={on} label={c.meterLabel} />
            <Badge variant={c.cable.ready ? 'success' : 'outline'} className="shrink-0">
              <Icon name={c.cable.ready ? 'checkmark-circle-02' : 'alert-02'} className="size-3.5" />{c.cable.label}
            </Badge>
          </div>
        )}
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

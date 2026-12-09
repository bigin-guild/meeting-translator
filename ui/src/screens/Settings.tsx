import { useEffect, useState, type ReactNode } from 'react'
import { Icon, type IconName } from '@/components/icon'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Slider } from '@/components/ui/slider'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/utils'
import { AI_PROVIDERS, HOTKEYS, LINES, LISTEN_SOURCES, MICS, OUTPUTS, PROFILES, VOICES, speakerName } from '@/mock'
import { Kbd, LevelMeter, Row, Segmented, speakerText } from './shared'

export const SECTIONS: { id: string; label: string; icon: IconName }[] = [
  { id: 'devices', label: 'Thiết bị', icon: 'headphones' },
  { id: 'voices', label: 'Giọng đọc', icon: 'voice' },
  { id: 'captions', label: 'Phụ đề', icon: 'closed-caption' },
  { id: 'ai', label: 'AI', icon: 'plug-socket' },
  { id: 'hotkeys', label: 'Phím tắt', icon: 'keyboard' },
  { id: 'profiles', label: 'Hồ sơ', icon: 'user-group' },
]

export function SettingsScreen({ state }: { state: string }) {
  const current = SECTIONS.find((s) => s.id === state) ?? SECTIONS[0]
  return <SettingsShell current={current.id} href={sectionHref}>{PAGES[current.id]}</SettingsShell>
}

/** The settings layout: the sections on the left, the current one's page on the right. `onPick`: the section changes
 * in place (the app's window); without, each link loads its page (the design routes). */
export function SettingsShell({ current, href, onPick, children }: {
  current: string
  href: (id: string) => string
  onPick?: (id: string) => void
  children: ReactNode
}) {
  const section = SECTIONS.find((s) => s.id === current) ?? SECTIONS[0]
  return (
    <div className="flex h-screen bg-background text-foreground">
      <nav aria-label="Mục cài đặt" className="flex w-56 shrink-0 flex-col gap-0.5 p-3">
        <h1 className="px-3 pt-2 pb-3 text-title">Cài đặt</h1>
        {SECTIONS.map((s) => {
          const active = s.id === section.id
          return (
            <a key={s.id} href={href(s.id)} aria-current={active ? 'page' : undefined}
              onClick={onPick && ((e) => { e.preventDefault(); onPick(s.id) })}
              className={cn('flex h-9 items-center gap-3 rounded-item px-3 text-label',
                active ? 'bg-card text-foreground shadow-e1' : 'text-muted-foreground hover:bg-card/60 hover:text-foreground')}>
              <Icon name={s.icon} active={active} className={cn('size-5', active && 'text-primary')} />
              {s.label}
            </a>
          )
        })}
      </nav>
      <main className="min-w-0 flex-1 overflow-auto p-6 pl-3">
        <div className="mx-auto grid max-w-3xl gap-4">
          <h2 className="text-title">{section.label}</h2>
          {children}
        </div>
      </main>
    </div>
  )
}

/** Keeps the other query parameters (theme) when switching section. */
function sectionHref(id: string) {
  const q = new URLSearchParams(location.search)
  q.set('screen', 'settings')
  q.set('state', id)
  return `?${q}`
}

export function Group({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return (
    <Card>
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        {description && <CardDescription>{description}</CardDescription>}
      </CardHeader>
      <CardContent className="divide-y divide-muted">{children}</CardContent>
    </Card>
  )
}

/** With `onChange` the box shows `value` and reports each pick; without, it starts at `value` (design routes). */
export function Pick({ label, value, options, width = 'w-60', disabled, onChange }: {
  label: string
  value: string
  options: { value: string; label: string }[]
  width?: string
  disabled?: boolean
  onChange?: (value: string) => void
}) {
  const bound = onChange ? { value, onValueChange: onChange } : { defaultValue: value }
  return (
    <Select {...bound} disabled={disabled}>
      <SelectTrigger className={width} aria-label={label}><SelectValue /></SelectTrigger>
      <SelectContent>{options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}</SelectContent>
    </Select>
  )
}

/** With `onCommit` the slider follows `value` and reports where it was let go, then shows the value the app kept;
 * `format` writes the value shown. */
export function SliderValue({ value, min, max, step = 1, unit = '', label, format, onCommit }: {
  value: number
  min: number
  max: number
  step?: number
  unit?: string
  label: string
  format?: (value: number) => string
  onCommit?: (value: number) => Promise<void> | void
}) {
  const [shown, setShown] = useState(value)
  // bumped when a commit was answered: the value kept may be the old one (clamped, refused)
  const [answered, setAnswered] = useState(0)
  useEffect(() => setShown(value), [value, answered])
  const commit = (v: number) => void Promise.resolve(onCommit?.(v)).then(() => setAnswered((n) => n + 1))
  const bound = onCommit
    ? { value: [shown], onValueChange: (v: number[]) => setShown(v[0]), onValueCommit: (v: number[]) => commit(v[0]) }
    : { defaultValue: [value] }
  return (
    <div className="flex w-60 items-center gap-3">
      <Slider {...bound} min={min} max={max} step={step} aria-label={label} className="flex-1" />
      <span className="w-12 text-right text-label tabular-nums text-muted-foreground">{format ? format(shown) : `${shown}${unit}`}</span>
    </div>
  )
}

const PAGES: Record<string, ReactNode> = {
  devices: (
    <>
      <Group title="Nghe" description="Âm thanh của cuộc họp mà app dịch cho bạn.">
        <Row title="Nguồn" description="Một ứng dụng họp, toàn bộ hệ thống, hoặc một cable ảo">
          <Pick label="Nguồn nghe" value="app-teams" options={LISTEN_SOURCES} />
        </Row>
        <Row title="Mức âm hiện tại"><LevelMeter active /></Row>
        <Row title="Loa phát giọng dịch" description="Bạn nghe giọng dịch qua thiết bị này">
          <Button variant="outline" size="sm"><Icon name="volume-high" className="size-4" />Thử</Button>
          <Pick label="Loa phát giọng dịch" value="headset" options={OUTPUTS} width="w-48" />
        </Row>
      </Group>
      <Group title="Nói" description="Giọng dịch của bạn đi vào cuộc họp qua micro ảo.">
        <Row title="Micro"><Pick label="Micro" value="mic-headset" options={MICS} /></Row>
        <Row title="Micro ảo" description="Trong ứng dụng họp, chọn CABLE Output làm micro">
          <Badge variant="success"><Icon name="checkmark-circle-02" className="size-3.5" />CABLE Input sẵn sàng</Badge>
        </Row>
        <Row title="Tự chuyển micro và loa của ứng dụng họp" description="Chuyển sang cable khi bắt đầu, trả lại khi dừng">
          <Switch defaultChecked aria-label="Tự chuyển micro và loa" />
        </Row>
        <Row title="Chặn tiếng vọng" description="Không đọc lại tiếng từ loa mà micro thu được">
          <Switch defaultChecked aria-label="Chặn tiếng vọng" />
        </Row>
      </Group>
    </>
  ),
  voices: (
    <>
      <Group title="Giọng dịch">
        <Row title="Giọng mặc định"><Pick label="Giọng mặc định" value="soniox-f1" options={VOICES} /></Row>
        <Row title="Mỗi người nói một giọng" description="Giữ giọng cố định cho từng người trong cuộc họp">
          <Switch defaultChecked aria-label="Mỗi người nói một giọng" />
        </Row>
        <Row title="Chọn giọng nam, nữ theo cao độ" description="Đoán từ cao độ của người nói">
          <Switch defaultChecked aria-label="Chọn giọng theo cao độ" />
        </Row>
        <Row title="Cho phép giọng chồng nhau" description="Khi hai người nói cùng lúc">
          <Switch aria-label="Cho phép giọng chồng nhau" />
        </Row>
      </Group>
      <Group title="Tốc độ" description="Giọng dịch đọc nhanh hơn khi bị chậm so với người nói.">
        <Row title="Tốc độ đọc"><SliderValue value={1.0} min={0.8} max={1.4} step={0.05} unit="×" label="Tốc độ đọc" /></Row>
        <Row title="Tốc độ tối đa khi đuổi kịp"><SliderValue value={1.4} min={1} max={2} step={0.05} unit="×" label="Tốc độ tối đa" /></Row>
      </Group>
      <Group title="Giọng nhân bản" description="Giọng tạo từ mẫu ghi âm của chính bạn.">
        <Row title="Giọng nhân bản 1" description="Tạo ngày 12/11 · 30 giây mẫu">
          <Button variant="ghost" size="sm"><Icon name="play" className="size-4" />Nghe thử</Button>
          <Button variant="outline" size="sm">Xoá</Button>
        </Row>
        <Row title="Thêm giọng"><Button variant="outline" size="sm"><Icon name="mic-01" className="size-4" />Ghi mẫu mới</Button></Row>
      </Group>
    </>
  ),
  captions: (
    <>
      <Group title="Hiển thị">
        <Row title="Bố cục">
          <Segmented label="Bố cục phụ đề" value="lines" className="w-72" options={[
            { value: 'lines', label: 'Từng dòng' },
            { value: 'running', label: 'Chạy liên tục' },
            { value: 'sentence', label: 'Từng câu' },
          ]} />
        </Row>
        <Row title="Cỡ chữ"><SliderValue value={24} min={18} max={40} unit="px" label="Cỡ chữ phụ đề" /></Row>
        <Row title="Độ đậm nền"><SliderValue value={88} min={40} max={100} unit="%" label="Độ đậm nền phụ đề" /></Row>
        <Row title="Hiện câu gốc" description="Dòng nhỏ dưới bản dịch"><Switch defaultChecked aria-label="Hiện câu gốc" /></Row>
        <Row title="Tên người nói" description="Mỗi người một màu"><Switch defaultChecked aria-label="Tên người nói" /></Row>
        <Row title="Vị trí" description="Kéo khung phụ đề tới chỗ bạn muốn (Ctrl+Alt+E)">
          <Button variant="outline" size="sm"><Icon name="move" className="size-4" />Chỉnh vị trí</Button>
        </Row>
      </Group>
      <div role="figure" className="rounded-card bg-caption-bg p-4 font-caption" aria-label="Xem trước phụ đề">
        <p className={cn('text-meta font-medium', speakerText(LINES[4].speaker))}>{speakerName(LINES[4].speaker)}</p>
        <p className="text-caption text-caption-fg">{LINES[4].translation}</p>
        <p className="text-caption-sm text-caption-source">{LINES[4].source}</p>
      </div>
      <Group title="Cửa sổ ứng dụng">
        <Row title="Cỡ chữ giao diện" description="Phóng to mọi chữ trong các cửa sổ (Ctrl + / Ctrl −)">
          <SliderValue value={100} min={100} max={200} step={10} unit="%" label="Cỡ chữ giao diện" />
        </Row>
      </Group>
    </>
  ),
  ai: (
    <>
      <Group title="Soniox" description="Nhận dạng giọng nói, dịch và đọc.">
        <Row title="API key" description="Lưu trong Windows Credential Manager">
          <Badge variant="success"><Icon name="checkmark-circle-02" className="size-3.5" />Hợp lệ</Badge>
          <Button variant="outline" size="sm">Đổi key</Button>
        </Row>
      </Group>
      <Group title="Trợ lý AI" description="Dịch lại một dòng, sửa ngôn ngữ nghe nhầm và tóm tắt biên bản.">
        <Row title="Nhà cung cấp"><Pick label="Nhà cung cấp AI" value="anthropic" options={AI_PROVIDERS} width="w-48" /></Row>
        <div className="grid gap-1.5 py-3">
          <Label htmlFor="ai-key">API key</Label>
          <div className="flex gap-2">
            <Input id="ai-key" type="password" placeholder="Dán key của nhà cung cấp" className="flex-1" />
            <Button variant="outline">Kiểm tra</Button>
          </div>
          <p className="text-meta text-muted-foreground">Không bắt buộc. Thiếu key thì các tính năng AI tắt, phần dịch vẫn chạy.</p>
        </div>
        <Row title="Sửa câu nghe nhầm ngôn ngữ" description="AI dịch lại câu mà Soniox nhận sai ngôn ngữ">
          <Switch defaultChecked aria-label="Sửa câu nghe nhầm ngôn ngữ" />
        </Row>
        <Row title="Tóm tắt biên bản" description="Thêm phần tóm tắt vào biên bản sau mỗi cuộc họp">
          <Switch defaultChecked aria-label="Tóm tắt biên bản" />
        </Row>
      </Group>
    </>
  ),
  hotkeys: (
    <Group title="Phím tắt toàn cục" description="Dùng được cả khi cửa sổ họp đang ở trên cùng.">
      {HOTKEYS.map((h) => (
        <Row key={h.action} title={h.action}>
          <Kbd keys={h.keys} />
          <Button variant="ghost" size="icon-sm" aria-label={`Đổi phím: ${h.action}`} className="text-muted-foreground">
            <Icon name="note-edit" className="size-4" />
          </Button>
        </Row>
      ))}
    </Group>
  ),
  profiles: (
    <>
      <div className="grid gap-3">
        {PROFILES.map((p) => (
          <Card key={p.id} size="sm">
            <CardContent className="flex items-center gap-4">
              <span className={cn('flex size-9 shrink-0 items-center justify-center rounded-tile',
                p.active ? 'bg-accent text-primary' : 'bg-muted text-muted-foreground')}>
                <Icon name="user-group" active={p.active} className="size-5" />
              </span>
              <div className="min-w-0 flex-1">
                <p className="flex items-center gap-2 text-body font-semibold">
                  {p.name}{p.active && <Badge>Đang dùng</Badge>}
                </p>
                <p className="truncate text-meta text-muted-foreground">{p.detail}</p>
              </div>
              {!p.active && <Button variant="outline" size="sm">Dùng</Button>}
              <Button variant="ghost" size="icon-sm" aria-label={`Tuỳ chọn: ${p.name}`} className="text-muted-foreground">
                <Icon name="more-horizontal" className="size-4" />
              </Button>
            </CardContent>
          </Card>
        ))}
      </div>
      <div className="flex items-center justify-between">
        <p className="text-meta text-muted-foreground">Hồ sơ lưu thiết bị, ngôn ngữ, giọng và phụ đề cho từng kiểu cuộc họp.</p>
        <Button variant="outline">Lưu cài đặt hiện tại thành hồ sơ</Button>
      </div>
    </>
  ),
}

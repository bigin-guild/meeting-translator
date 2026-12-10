import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { Icon } from '@/components/icon'
import { Alert, AlertAction, AlertDescription } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/utils'
import { DEFAULT_MIC } from '@/engine/live'
import { SONIOX, aiService, sonioxBadge, type KeyStatus } from '@/engine/keys'
import type { EngineSettings } from '@/engine/source'
import { LAYOUTS, hotkeyPress, keysOf, outputChoices, profileDetail, type HotkeyRow, type ProfileRow } from '@/engine/settings'
import { Group, Pick, SettingsShell, SliderValue } from './Settings'
import { LINES, speakerName } from '@/mock'
import { Kbd, Row, Segmented, speakerText } from './shared'
import { KeyInput, useKeyField } from './FirstRun'

const pct = (v: number) => `${Math.round(v * 100)}%`
const times = (v: number) => `${v.toFixed(2)}×`

const PRESETS = [
  { value: 'bottom', label: 'Dưới giữa' },
  { value: 'top', label: 'Trên giữa' },
  { value: 'bottom-right', label: 'Dưới phải' },
  { value: 'bottom-left', label: 'Dưới trái' },
  { value: 'right', label: 'Cạnh phải' },
  { value: 'custom', label: 'Tự kéo' },
]

/** The settings window of the desktop app. `keySlot`: the Soniox key's group; `aiKeySlot`: the chosen AI provider's
 * key field. Both come from the app (`App.tsx`), which holds the key commands. */
export function SettingsWindow({ engine, tab, onTab, keySlot, aiKeySlot }: {
  engine: EngineSettings
  tab: string
  onTab: (id: string) => void
  keySlot?: ReactNode
  aiKeySlot?: (provider: { id: string; name: string }) => ReactNode
}) {
  const { view, note } = engine
  const href = (id: string) => `?window=settings&tab=${id}`
  if (!view) {
    return (
      <div className="flex h-screen items-center justify-center bg-background p-6 text-body text-muted-foreground">
        {note?.error
          ? (
            <Alert variant="destructive" className="max-w-lg">
              <Icon name="alert-02" />
              <AlertDescription>{note.text}</AlertDescription>
              <AlertAction><Button size="sm" variant="outline" onClick={() => location.reload()}>Thử lại</Button></AlertAction>
            </Alert>
          )
          : 'Đang mở…'}
      </div>
    )
  }
  const page: Record<string, () => ReactNode> = {
    devices: () => <Devices engine={engine} />,
    voices: () => <Voices engine={engine} />,
    captions: () => <Captions engine={engine} />,
    ai: () => <Ai engine={engine} keySlot={keySlot} aiKeySlot={aiKeySlot} />,
    hotkeys: () => <Hotkeys engine={engine} />,
    profiles: () => <Profiles engine={engine} />,
  }
  return (
    <SettingsShell current={tab} href={href} onPick={onTab}>
      {note && (
        <Alert variant={note.error ? 'destructive' : 'default'} role={note.error ? 'alert' : 'status'} className="sticky top-0 z-10 shadow-e1">
          <Icon name={note.error ? 'alert-02' : 'checkmark-circle-02'} />
          <AlertDescription>{note.text}</AlertDescription>
        </Alert>
      )}
      {(page[tab] ?? page.devices)()}
    </SettingsShell>
  )
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (on: boolean) => void }) {
  return <Switch checked={checked} onCheckedChange={onChange} aria-label={label} />
}

/** Counts the answers to a field's commits: after each, the field shows the value the app kept (a name refused, an
 * empty voice ignored), not the draft. Another window's change does not reset a draft being typed. */
function useAnswered() {
  const [count, setCount] = useState(0)
  return { count, after: (p: Promise<void>) => void p.then(() => setCount((n) => n + 1)) }
}

/** A text setting, sent when it loses the focus or on Enter (`<FocusOut>`, `<Return>`). */
function TextSetting({ label, value, placeholder, onCommit, className = 'w-60' }: {
  label: string
  value: string
  placeholder?: string
  onCommit: (value: string) => Promise<void>
  className?: string
}) {
  const [text, setText] = useState(value)
  const answered = useAnswered()
  useEffect(() => setText(value), [value, answered.count])
  const commit = () => { if (text !== value) answered.after(onCommit(text)) }
  return (
    <Input aria-label={label} value={text} placeholder={placeholder} className={className}
      onChange={(e) => setText(e.target.value)} onBlur={commit}
      onKeyDown={(e) => { if (e.key === 'Enter') commit() }} />
  )
}

/** A list in a text box (keywords, terms), sent when it loses the focus. */
function AreaSetting({ id, label, hint, value, onCommit }: { id: string; label: string; hint: string; value: string; onCommit: (value: string) => Promise<void> }) {
  const [text, setText] = useState(value)
  const answered = useAnswered()
  useEffect(() => setText(value), [value, answered.count])
  return (
    <div className="grid gap-1.5 py-3 first:pt-0 last:pb-0">
      <Label htmlFor={id}>{label}</Label>
      <Textarea id={id} value={text} rows={3} onChange={(e) => setText(e.target.value)}
        onBlur={() => { if (text !== value) answered.after(onCommit(text)) }} />
      <p className="text-meta text-muted-foreground">{hint}</p>
    </div>
  )
}

function Devices({ engine }: { engine: EngineSettings }) {
  const { view, devices, set } = engine
  const s = view!.settings
  const listen = s.listen ?? {}
  const speak = s.speak ?? {}
  const sources = devices?.sources ?? [{ value: listen.source, label: listen.source }]
  const mics = (devices?.mics ?? [{ value: speak.device, label: speak.device || 'Mặc định của Windows' }])
    .map((o) => ({ value: o.value || DEFAULT_MIC, label: o.label }))
  const outs = devices?.outs ?? []
  const listenOut = outputChoices(outs, listen.voice_out ?? '')
  const speakOut = outputChoices(outs, speak.voice_out ?? '')
  // only a device the setting names, once the devices are known
  const cable = !devices || ['none', 'speakers', ''].includes(speak.voice_out ?? '') ? null
    : devices.voice_out_found
      ? <Badge variant="success"><Icon name="checkmark-circle-02" className="size-3.5" />{speak.voice_out} sẵn sàng</Badge>
      : <Badge variant="destructive">Chưa thấy {speak.voice_out}</Badge>
  return (
    <>
      <Group title="Nghe" description="Âm thanh của cuộc họp mà app dịch cho bạn.">
        <Row title="Nguồn" description="Một ứng dụng họp, toàn bộ hệ thống, hoặc một cable ảo">
          <Pick label="Nguồn nghe" value={listen.source} options={sources} onChange={(v) => set('listen.source', v)} />
        </Row>
        <Row title="Âm lượng thu" description="Tăng lên nếu người nói nhỏ bị bỏ sót">
          <SliderValue label="Âm lượng thu chiều Nghe" value={listen.input_volume} min={0.2} max={2} step={0.05} format={pct}
            onCommit={(v) => set('listen.input_volume', v)} />
        </Row>
        <Row title="Loa phát giọng dịch" description="Bạn nghe giọng dịch qua thiết bị này">
          <Pick label="Loa phát giọng dịch" value={listenOut.value} options={listenOut.options}
            onChange={(v) => set('listen.voice_out', v)} />
        </Row>
        <Row title="Âm lượng phát">
          <SliderValue label="Âm lượng phát chiều Nghe" value={listen.voice_volume} min={0} max={2} step={0.05} format={pct}
            onCommit={(v) => set('listen.voice_volume', v)} />
        </Row>
        {String(listen.source).startsWith('cable:') && (
          <Row title="Tự chuyển âm thanh các ứng dụng vào cáp" description="Khi dịch; trả lại khi dừng">
            <Toggle label="Tự chuyển âm thanh các ứng dụng vào cáp" checked={!!s.cable_auto} onChange={(on) => set('cable_auto', on)} />
          </Row>
        )}
      </Group>
      <Group title="Nói" description="Giọng dịch của bạn đi vào cuộc họp qua micro ảo.">
        <Row title="Micro">
          <Pick label="Micro" value={speak.device || DEFAULT_MIC} options={mics}
            onChange={(v) => set('speak.device', v === DEFAULT_MIC ? '' : v)} />
        </Row>
        <Row title="Âm lượng thu" description="Độ to micro khi app nhận dạng giọng bạn">
          <SliderValue label="Âm lượng thu chiều Nói" value={speak.input_volume} min={0.2} max={2} step={0.05} format={pct}
            onCommit={(v) => set('speak.input_volume', v)} />
        </Row>
        <Row title="Micro ảo" description="Trong ứng dụng họp, chọn CABLE Output làm micro">{cable}</Row>
        <Row title="Phát giọng dịch vào" description="Micro ảo, ví dụ CABLE Input">
          <Pick label="Phát giọng dịch vào" value={speakOut.value} options={speakOut.options} width="w-80"
            onChange={(v) => set('speak.voice_out', v)} />
        </Row>
        <Row title="Âm lượng phát" description="Người khác trong cuộc họp nghe to chừng này">
          <SliderValue label="Âm lượng phát chiều Nói" value={speak.voice_volume} min={0} max={2} step={0.05} format={pct}
            onCommit={(v) => set('speak.voice_volume', v)} />
        </Row>
        <Row title="Tự chuyển micro của ứng dụng họp" description="Sang cable khi bắt đầu, trả lại khi dừng">
          <Toggle label="Tự chuyển micro của ứng dụng họp" checked={!!s.mic_auto} onChange={(on) => set('mic_auto', on)} />
        </Row>
      </Group>
      <div>
        <Button variant="outline" onClick={engine.refreshDevices}><Icon name="refresh" className="size-4" />Làm mới danh sách thiết bị</Button>
      </div>
    </>
  )
}

function Voices({ engine }: { engine: EngineSettings }) {
  const { view, set } = engine
  const s = view!.settings
  return (
    <>
      <Group title="Giọng dịch" description="Tên giọng Soniox (Adrian, Maya…) hoặc ID của giọng bạn đã clone.">
        <Row title="Giọng dịch" description="Nhiều giọng cách nhau bằng dấu phẩy, theo thứ tự người nói">
          <TextSetting label="Giọng dịch" value={s.voice_name} onCommit={(v) => set('voice_name', v)} />
        </Row>
        <Row title="Giọng nói" description="Giọng của bạn phát vào cuộc họp: một giọng">
          <TextSetting label="Giọng nói" value={s.speak_voice_name} onCommit={(v) => set('speak_voice_name', v)} />
        </Row>
        <Row title="Mỗi người nói một giọng" description="Giữ giọng cố định cho từng người trong cuộc họp">
          <Toggle label="Mỗi người nói một giọng" checked={!!s.voice_per_speaker} onChange={(on) => set('voice_per_speaker', on)} />
        </Row>
        <Row title="Chọn giọng nam, nữ theo cao độ" description="Đoán từ cao độ của người nói">
          <Toggle label="Chọn giọng theo cao độ" checked={!!s.voice_by_gender} onChange={(on) => set('voice_by_gender', on)} />
        </Row>
        <Row title="Cho phép giọng chồng nhau" description="Khi hai người nói cùng lúc">
          <Toggle label="Cho phép giọng chồng nhau" checked={!!s.overlap_voices} onChange={(on) => set('overlap_voices', on)} />
        </Row>
      </Group>
      <Group title="Tốc độ" description="Giọng dịch đọc nhanh hơn khi bị chậm so với người nói.">
        <Row title="Tốc độ đọc chiều Nghe">
          <SliderValue label="Tốc độ đọc chiều Nghe" value={s.tts_speed} min={0.7} max={1.3} step={0.05} format={times}
            onCommit={(v) => set('tts_speed', v)} />
        </Row>
        <Row title="Tốc độ đọc chiều Nói">
          <SliderValue label="Tốc độ đọc chiều Nói" value={s.speak_tts_speed} min={0.7} max={1.3} step={0.05} format={times}
            onCommit={(v) => set('speak_tts_speed', v)} />
        </Row>
        <Row title="Tốc độ tối đa khi đuổi kịp" description="1.00× là tắt">
          <SliderValue label="Tốc độ tối đa" value={s.catch_up} min={1} max={1.5} step={0.05} format={times}
            onCommit={(v) => set('catch_up', v)} />
        </Row>
      </Group>
      <Group title="Giọng thật của bạn" description="Giọng micro đi thẳng vào cuộc họp khi không dịch.">
        <Row title="Âm lượng" description="Cộng thêm sau phần tự cân">
          <SliderValue label="Âm lượng giọng thật" value={s.own_volume} min={0} max={2} step={0.05} format={pct}
            onCommit={(v) => set('own_volume', v)} />
        </Row>
        <Row title="Tự cân âm lượng" description="To ngang giọng dịch">
          <Toggle label="Tự cân âm lượng" checked={!!s.own_auto_level} onChange={(on) => set('own_auto_level', on)} />
        </Row>
        <Row title="Giảm tiếng xung quanh" description="Khi bạn không nói">
          <Toggle label="Giảm tiếng xung quanh" checked={!!s.own_reduce_room} onChange={(on) => set('own_reduce_room', on)} />
        </Row>
      </Group>
      <Group title="Từ khoá và thuật ngữ">
        <AreaSetting id="terms" label="Từ khoá" value={s.terms} onCommit={(v) => set('terms', v)}
          hint="Tên người, sản phẩm, viết tắt… cách nhau bằng dấu phẩy hoặc xuống dòng. Giúp nhận dạng đúng hơn." />
        <AreaSetting id="translation-terms" label="Thuật ngữ dịch" value={s.translation_terms} onCommit={(v) => set('translation_terms', v)}
          hint="“nguồn = đích”; chỉ ghi “nguồn” để giữ nguyên. Ví dụ: rent roll, cap rate = tỷ suất vốn hoá." />
      </Group>
    </>
  )
}

function Captions({ engine }: { engine: EngineSettings }) {
  const { view, set } = engine
  const s = view!.settings
  const [dir, setDir] = useState<'listen' | 'speak'>('listen')
  const o = s[`${dir}_overlay`] ?? {}
  const put = (key: string, value: unknown) => set(`${dir}_overlay.${key}`, value)
  const rolling = o.layout !== 'sentences'
  return (
    <>
      <Segmented label="Khung phụ đề" value={dir} className="w-72" onChange={(v) => setDir(v as 'listen' | 'speak')} options={[
        { value: 'listen', label: 'Phụ đề Nghe' },
        { value: 'speak', label: 'Phụ đề Nói' },
      ]} />
      <Group title="Hiển thị" description={dir === 'listen' ? 'Lời người khác nói' : 'Để bạn kiểm tra bản dịch của mình'}>
        <Row title="Bố cục">
          <Segmented label="Bố cục phụ đề" value={o.layout} className="w-72" options={LAYOUTS} onChange={(v) => put('layout', v)} />
        </Row>
        {rolling
          ? <Row title="Số dòng"><SliderValue label="Số dòng" value={o.rows} min={1} max={12} unit="" onCommit={(v) => put('rows', v)} /></Row>
          : <Row title="Giữ câu trước" description="Câu, cộng câu đang nói"><SliderValue label="Giữ câu trước" value={o.history} min={0} max={10} onCommit={(v) => put('history', v)} /></Row>}
        <Row title="Cỡ chữ"><SliderValue label="Cỡ chữ phụ đề" value={o.font_size} min={10} max={48} unit="px" onCommit={(v) => put('font_size', v)} /></Row>
        <Row title="Độ đậm nền"><SliderValue label="Độ đậm nền phụ đề" value={o.opacity} min={0.3} max={1} step={0.01} format={pct} onCommit={(v) => put('opacity', v)} /></Row>
        <Row title="Hiện câu gốc" description="Dòng nhỏ dưới bản dịch">
          <Toggle label="Hiện câu gốc" checked={!!o.show_source} onChange={(on) => put('show_source', on)} />
        </Row>
        {o.show_source && (
          <Row title="Cỡ câu gốc">
            <SliderValue label="Cỡ câu gốc" value={o.source_scale} min={0.4} max={1} step={0.1} format={pct} onCommit={(v) => put('source_scale', v)} />
          </Row>
        )}
        {dir === 'listen' && (
          <Row title="Tên người nói" description="Người 1, Nam 2, Nữ 3…">
            <Toggle label="Tên người nói" checked={!!o.show_speaker} onChange={(on) => put('show_speaker', on)} />
          </Row>
        )}
        <Row title="Hiện lần lượt từng chữ" description="Như YouTube">
          <Toggle label="Hiện lần lượt từng chữ" checked={!!o.typewriter} onChange={(on) => put('typewriter', on)} />
        </Row>
        <Row title="Vị trí" description="Kéo khung phụ đề tới chỗ bạn muốn">
          <Pick label="Vị trí phụ đề" value={o.preset} options={PRESETS} width="w-40" onChange={(v) => put('preset', v)} />
          <Button variant="outline" size="sm" onClick={engine.editCaptions}><Icon name="move" className="size-4" />Chỉnh vị trí</Button>
        </Row>
        <Row title="Tự ẩn phụ đề sau" description="Giây im lặng; 0 là luôn hiện">
          <SliderValue label="Tự ẩn phụ đề sau" value={s.hide_after_s} min={0} max={60} unit=" giây" onCommit={(v) => set('hide_after_s', v)} />
        </Row>
      </Group>
      <CaptionPreview font={o.font_size} source={!!o.show_source} speaker={dir === 'listen' && !!o.show_speaker} />
      <Group title="Cửa sổ ứng dụng">
        <Row title="Độ đậm Bản ghi trực tiếp"><SliderValue label="Độ đậm Bản ghi trực tiếp" value={s.transcript_opacity} min={0.3} max={1} step={0.01} format={pct} onCommit={(v) => set('transcript_opacity', v)} /></Row>
        <Row title="Độ đậm Ghi chú"><SliderValue label="Độ đậm Ghi chú" value={s.notes_opacity} min={0.3} max={1} step={0.01} format={pct} onCommit={(v) => set('notes_opacity', v)} /></Row>
        <Row title="Đóng cửa sổ thì thu nhỏ xuống khay hệ thống">
          <Toggle label="Thu nhỏ xuống khay khi đóng" checked={!!s.close_to_tray} onChange={(on) => set('close_to_tray', on)} />
        </Row>
      </Group>
    </>
  )
}

/** A fictional caption in the box's font size, with the original and the speaker as chosen. */
function CaptionPreview({ font, source, speaker }: { font: number; source: boolean; speaker: boolean }) {
  const line = LINES[4]
  return (
    <div role="figure" className="rounded-card bg-caption-bg p-4 font-caption" aria-label="Xem trước phụ đề">
      {speaker && <p className={cn('text-meta font-medium', speakerText(line.speaker))}>{speakerName(line.speaker)}</p>}
      <p className="text-caption text-caption-fg" style={{ fontSize: `${font}px` }}>{line.translation}</p>
      {source && <p className="text-caption-sm text-caption-source">{line.source}</p>}
    </div>
  )
}

function Ai({ engine, keySlot, aiKeySlot }: {
  engine: EngineSettings
  keySlot?: ReactNode
  aiKeySlot?: (provider: { id: string; name: string }) => ReactNode
}) {
  const { view, set } = engine
  const s = view!.settings
  const providers = view!.providers
  const provider = providers.find((p) => p.id === s.summary_provider) ?? providers[0]
  return (
    <>
      {keySlot}
      <Group title="Trợ lý AI" description="Dịch lại một dòng, sửa ngôn ngữ nghe nhầm và tóm tắt biên bản.">
        <Row title="Nhà cung cấp">
          <Pick label="Nhà cung cấp AI" value={s.summary_provider} width="w-48"
            options={providers.map((p) => ({ value: p.id, label: p.name }))} onChange={(v) => set('summary_provider', v)} />
        </Row>
        {provider && aiKeySlot?.(provider)}
        <Row title="Model" description={`Để trống là ${provider?.model ?? ''}`}>
          <TextSetting label="Model" value={s.summary_model} placeholder={provider?.model} onCommit={(v) => set('summary_model', v)} />
        </Row>
        <Row title="Sửa câu nghe nhầm ngôn ngữ" description="AI dịch lại câu mà Soniox nhận sai ngôn ngữ">
          <Toggle label="Sửa câu nghe nhầm ngôn ngữ" checked={!!s.mishear_ai} onChange={(on) => set('mishear_ai', on)} />
        </Row>
      </Group>
      <Group title="Chất lượng dịch (thử nghiệm)" description="Dùng để so sánh khi phụ đề dịch khó hiểu. Đổi được cả khi đang dịch.">
        <Row title="Chốt câu nhanh" description="Khi người nói ngừng 0,3 giây (chiều Nghe)">
          <Toggle label="Chốt câu nhanh" checked={!!s.fast_finalize} onChange={(on) => set('fast_finalize', on)} />
        </Row>
        <Row title="Ghi log thô mỗi lần dịch">
          <Toggle label="Ghi log thô mỗi lần dịch" checked={!!s.debug_log} onChange={(on) => set('debug_log', on)} />
        </Row>
        <Row title="Lưu file âm thanh (.wav) mỗi lần dịch">
          <Toggle label="Lưu file âm thanh mỗi lần dịch" checked={!!s.save_audio} onChange={(on) => set('save_audio', on)} />
        </Row>
      </Group>
    </>
  )
}

function Hotkeys({ engine }: { engine: EngineSettings }) {
  const rows = engine.view!.hotkeys
  return (
    <Group title="Phím tắt toàn cục" description="Dùng được cả khi cửa sổ họp đang ở trên cùng. Bấm nút sửa rồi nhấn tổ hợp mới; Delete để tắt phím, Esc để thôi.">
      {rows.map((h) => <HotkeyLine key={h.key || h.spec} row={h} engine={engine} />)}
    </Group>
  )
}

function HotkeyLine({ row, engine }: { row: HotkeyRow; engine: EngineSettings }) {
  const [picking, setPicking] = useState(false)
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null)
  const onKey = (e: KeyboardEvent<HTMLButtonElement>) => {
    e.preventDefault()
    const press = hotkeyPress(e)
    if (press.kind === 'wait') return
    if (press.kind === 'cancel') {
      setPicking(false)
      setMessage(null)
      return
    }
    engine.hotkey(row.key, press.mods, press.vk).then((a) => {
      setMessage({ text: a.message, error: a.error })
      // a clash is not saved: the next keys are waited for
      if (a.saved) setPicking(false)
    }, (err) => setMessage({ text: String(err), error: true }))
  }
  return (
    <div className="py-3 first:pt-0 last:pb-0">
      <div className="flex items-center justify-between gap-6">
        <p className="text-body">{row.label}</p>
        <div className="flex shrink-0 items-center gap-2">
          {picking
            ? <span className="text-meta text-primary">Nhấn tổ hợp phím…</span>
            : row.spec ? <Kbd keys={keysOf(row.spec)} /> : <span className="text-meta text-muted-foreground">Đã tắt</span>}
          {row.fixed
            ? <span className="size-7 shrink-0" aria-hidden />
            : (
              <Button variant="ghost" size="icon-sm" aria-label={`Đổi phím: ${row.label}`} aria-pressed={picking}
                className={cn('text-muted-foreground', picking && 'text-primary')}
                onClick={() => { setPicking((p) => !p); setMessage(null) }} onKeyDown={picking ? onKey : undefined}
                onBlur={() => setPicking(false)}>
                <Icon name="note-edit" className="size-4" />
              </Button>
            )}
        </div>
      </div>
      {message && (
        <p role={message.error ? 'alert' : 'status'} className={cn('pt-1 text-right text-meta', message.error ? 'text-destructive' : 'text-muted-foreground')}>
          {message.text}
        </p>
      )}
    </div>
  )
}

function Profiles({ engine }: { engine: EngineSettings }) {
  const profiles = engine.view!.profiles
  const [naming, setNaming] = useState(false)
  const [deleting, setDeleting] = useState<string | null>(null)
  const locked = engine.active
  return (
    <>
      <div className="grid gap-3">
        {profiles.length === 0 && (
          <p className="text-body text-muted-foreground">Chưa có hồ sơ nào.</p>
        )}
        {profiles.map((p) => (
          <ProfileCard key={p.name} profile={p} locked={locked} engine={engine} onDelete={() => setDeleting(p.name)} />
        ))}
      </div>
      <div className="flex items-center justify-between gap-4">
        <p className="text-meta text-muted-foreground">
          {locked ? 'Dừng dịch trước khi đổi hồ sơ.' : 'Hồ sơ lưu thiết bị, ngôn ngữ, giọng và phụ đề cho từng kiểu cuộc họp.'}
        </p>
        <Button variant="outline" onClick={() => setNaming(true)}>Lưu cài đặt hiện tại thành hồ sơ</Button>
      </div>
      <SaveDialog open={naming} names={profiles.map((p) => p.name)} engine={engine} onClose={() => setNaming(false)} />
      <Dialog open={deleting !== null} onOpenChange={(open) => { if (!open) setDeleting(null) }}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Xoá hồ sơ “{deleting}”?</DialogTitle>
            <DialogDescription>Cài đặt đang dùng giữ nguyên; chỉ hồ sơ bị xoá.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDeleting(null)}>Thôi</Button>
            <Button variant="destructive" onClick={() => { engine.deleteProfile(deleting!); setDeleting(null) }}>Xoá</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}

function ProfileCard({ profile: p, locked, engine, onDelete }: { profile: ProfileRow; locked: boolean; engine: EngineSettings; onDelete: () => void }) {
  return (
    <Card size="sm">
      <CardContent className="flex items-center gap-4">
        <span className={cn('flex size-9 shrink-0 items-center justify-center rounded-tile',
          p.active ? 'bg-accent text-primary' : 'bg-muted text-muted-foreground')}>
          <Icon name="user-group" active={p.active} className="size-5" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 text-body font-semibold">
            {p.name}{p.active && <Badge>Đang dùng</Badge>}
          </p>
          <p className="truncate text-meta text-muted-foreground">{profileDetail(p.data)}</p>
        </div>
        {!p.active && <Button variant="outline" size="sm" disabled={locked} onClick={() => engine.useProfile(p.name)}>Dùng</Button>}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label={`Tuỳ chọn: ${p.name}`} className="text-muted-foreground">
              <Icon name="more-horizontal" className="size-4" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => void engine.saveProfile(p.name, true).then((e) => e && engine.showError(e))}>Lưu cài đặt hiện tại vào hồ sơ này</DropdownMenuItem>
            {p.active && <DropdownMenuItem onSelect={() => engine.useProfile('')}>Thôi dùng hồ sơ này</DropdownMenuItem>}
            <DropdownMenuItem variant="destructive" onSelect={onDelete}>Xoá…</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </CardContent>
    </Card>
  )
}

/** A name for the new profile; one already used asks before writing over it (`save_profile_as`). */
function SaveDialog({ open, names, engine, onClose }: { open: boolean; names: string[]; engine: EngineSettings; onClose: () => void }) {
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)
  // the names when the dialog opened: a save that failed after the profile was kept in memory is not an overwrite
  const [existing, setExisting] = useState<string[]>(names)
  useEffect(() => {
    if (open) {
      setName('')
      setError(null)
      setExisting(names)
    }
  }, [open])
  const trimmed = name.trim()
  const taken = existing.includes(trimmed)
  const save = () => {
    if (!trimmed) return
    // shown in the dialog: the page's note is behind it
    engine.saveProfile(trimmed, taken).then((e) => (e ? setError(e) : onClose()))
  }
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!o) onClose() }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Lưu thành hồ sơ</DialogTitle>
          <DialogDescription>Thiết bị, ngôn ngữ, giọng và phụ đề đang dùng; phím tắt và key không đổi theo hồ sơ.</DialogDescription>
        </DialogHeader>
        <div className="grid gap-1.5">
          <Label htmlFor="profile-name">Tên hồ sơ</Label>
          <Input id="profile-name" value={name} autoFocus onChange={(e) => { setName(e.target.value); setError(null) }}
            onKeyDown={(e) => { if (e.key === 'Enter') save() }} />
          {taken && <p className="text-meta text-destructive">Đã có hồ sơ “{trimmed}”: lưu sẽ ghi đè.</p>}
          {error && <p role="alert" className="text-meta text-destructive">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>Thôi</Button>
          <Button disabled={!trimmed} onClick={save}>{taken ? 'Ghi đè' : 'Lưu'}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** The Soniox group of Settings › AI: whether a key is there (valid once checked in this run), and "Đổi key". */
export function SonioxKeyGroup({ status, check, onSaved }: {
  status?: KeyStatus
  check: (key: string) => Promise<KeyStatus>
  onSaved?: () => void
}) {
  const [open, setOpen] = useState(false)
  const toggle = useRef<HTMLButtonElement>(null)
  const key = useKeyField(check, () => {
    setOpen(false)
    // the field closes under the focus: give it back to the button that opened it
    toggle.current?.focus()
    onSaved?.()
  })
  const badge = sonioxBadge(status)
  return (
    <Group title="Soniox" description="Nhận dạng giọng nói, dịch và đọc.">
      <Row title="API key" description="Lưu trong Windows Credential Manager">
        {badge.tone === 'success'
          ? <Badge variant="success"><Icon name="checkmark-circle-02" className="size-3.5" />{badge.label}</Badge>
          : <Badge variant="outline" className={cn(badge.tone === 'missing' && 'text-destructive')}>{badge.label}</Badge>}
        <Button ref={toggle} variant="outline" size="sm" aria-expanded={open} aria-controls="soniox-key-field"
          onClick={() => setOpen((o) => !o)}>
          {status?.present ? 'Đổi key' : 'Nhập key'}
        </Button>
      </Row>
      {open && (
        <div id="soniox-key-field" className="py-3 last:pb-0">
          <KeyInput id="soniox-key" label="Key mới" service={SONIOX} field={key.field} saved={status} onType={key.onType} onCheck={key.onCheck} />
        </div>
      )}
    </Group>
  )
}

/** The chosen AI provider's key field, in the Trợ lý AI group. */
export function AiKeyField({ provider, status, check, onSaved }: {
  provider: { id: string; name: string }
  status?: KeyStatus
  check: (key: string) => Promise<KeyStatus>
  onSaved?: () => void
}) {
  const key = useKeyField(check, onSaved)
  const service = aiService(provider)
  return (
    <div className="py-3">
      <KeyInput id="ai-key" reveal={false} service={service} field={key.field} saved={status} onType={key.onType} onCheck={key.onCheck} />
    </div>
  )
}

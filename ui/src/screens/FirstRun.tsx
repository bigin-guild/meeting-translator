import { useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Icon } from '@/components/icon'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'
import {
  SONIOX, answered, cableView, checking as checkingField, emptyField, failed, help, placeholder, stepDone, typed, type CableStatus, type KeyField, type KeyStatus, type Service,
} from '@/engine/keys'

/** The approved mock's states (`?screen=first-run&state=…`), drawn by the same screen the app shows. */
export function FirstRunScreen({ state }: { state: string }) {
  const invalid = state === 'key-invalid'
  const ready = state === 'ready'
  const field: KeyField = invalid
    ? { draft: 'not-a-real-key-000000', phase: 'rejected', error: null }
    : ready ? { draft: '', phase: 'valid', error: null } : emptyField()
  const cable: CableStatus | null = ready
    ? { state: 'found', play: 'CABLE Input (VB-Audio Virtual Cable)', record: 'CABLE Output (VB-Audio Virtual Cable)' }
    : null
  return <FirstRun field={field} cable={cable} />
}

/** The first run: the Soniox key, then the virtual cable. `field`: the key being typed and its check's answer. */
export function FirstRun({ field, saved, cable, cableChecking, onType, onCheck, onRecheck, onLater, onStart }: {
  field: KeyField
  saved?: KeyStatus
  /** `null`: not checked yet. */
  cable: CableStatus | null
  cableChecking?: boolean
  onType?: (text: string) => void
  onCheck?: () => void
  onRecheck?: () => void
  onLater?: () => void
  onStart?: () => void
}) {
  const keyDone = stepDone(field, saved)
  const rejected = field.phase === 'rejected'
  const c = cableView(cable)
  // the key's field goes once its key is saved: focus moves on rather than falling to the page
  const start = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => {
    if (keyDone && (!document.activeElement || document.activeElement === document.body)) start.current?.focus()
  }, [keyDone])
  return (
    <div className="flex h-screen items-center justify-center overflow-auto bg-background p-6 text-foreground">
      <Card className="w-full max-w-lg">
        <CardHeader>
          <span className="mb-2 flex size-10 items-center justify-center rounded-tile bg-primary text-primary-foreground">
            <Icon name="translate" className="size-6" />
          </span>
          <CardTitle className="text-title">Thiết lập Meeting Translator</CardTitle>
          <CardDescription>Hai bước, khoảng một phút. Bạn có thể đổi lại trong Cài đặt.</CardDescription>
        </CardHeader>

        <CardContent className="grid gap-3">
          <Step n={1} title="API key của Soniox" done={keyDone}
            status={keyDone ? <Done>Key hợp lệ</Done> : rejected ? <Badge variant="destructive">Bị từ chối</Badge> : <Badge variant="outline">Cần nhập</Badge>}>
            {!keyDone && (
              <KeyInput id="soniox-key" service={SONIOX} field={field} saved={saved} onType={onType} onCheck={onCheck} />
            )}
          </Step>

          <Step n={2} title="Cable âm thanh ảo" done={c.found}
            status={c.found ? <Done>{c.label}</Done> : <Badge variant="outline">{c.label}</Badge>}>
            <p className="text-meta text-muted-foreground">{c.text}</p>
            {c.retry && (
              <div>
                <Button variant="outline" size="sm" aria-disabled={cableChecking || undefined}
                  className={cn(cableChecking && 'cursor-default opacity-50 active:translate-y-0')}
                  onClick={() => !cableChecking && onRecheck?.()}>
                  {cableChecking ? 'Đang kiểm tra…' : 'Kiểm tra lại'}
                </Button>
              </div>
            )}
          </Step>
        </CardContent>

        <CardFooter className="justify-between">
          <Button variant="link" className="px-0 text-muted-foreground" onClick={onLater}>Để sau</Button>
          <Button ref={start} disabled={!keyDone} size="lg" className="px-4" onClick={onStart}>Bắt đầu dùng</Button>
        </CardFooter>
      </Card>
    </div>
  )
}

/** A key's field: typed hidden (the eye, where the design has one, shows what is being typed, never a saved key;
 * Edge's own reveal button is hidden), checked, then saved by the app. */
export function KeyInput({ id, label = 'API key', reveal = true, service, field, saved, onType, onCheck }: {
  id: string
  label?: string
  reveal?: boolean
  service: Service
  field: KeyField
  saved?: KeyStatus
  onType?: (text: string) => void
  onCheck?: () => void
}) {
  const [shown, setShown] = useState(false)
  const checking = field.phase === 'checking'
  const wrong = field.phase === 'rejected' || field.phase === 'error'
  const h = help(field, service)
  return (
    <div className="grid gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <div className="flex gap-2">
        <div className="relative flex-1">
          <Input id={id} type={shown ? 'text' : 'password'} placeholder={placeholder(saved, service)}
            value={field.draft} readOnly={!onType || checking} onChange={(e) => onType?.(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && !checking) onCheck?.() }}
            autoComplete="off" spellCheck={false} aria-invalid={wrong || undefined}
            aria-describedby={`${id}-help`} className={cn('[&::-ms-reveal]:hidden', reveal && 'pr-9')} />
          {reveal && <Button variant="ghost" size="icon-sm" aria-label={shown ? 'Ẩn key' : 'Hiện key'} aria-pressed={shown}
            className="absolute top-0.5 right-0.5 text-muted-foreground" onClick={() => setShown((s) => !s)}>
            <Icon name={shown ? 'view-off' : 'view'} className="size-4" />
          </Button>}
        </div>
        <Button variant={wrong ? 'default' : 'outline'} aria-disabled={checking || undefined}
          className={cn(checking && 'cursor-default opacity-50 active:translate-y-0')}
          onClick={() => !checking && onCheck?.()}>
          {checking ? 'Đang kiểm tra…' : 'Kiểm tra'}
        </Button>
      </div>
      <p id={`${id}-help`} aria-live="polite"
        className={cn('text-meta', h.error ? 'text-destructive' : 'text-muted-foreground')}>
        {h.text}
      </p>
    </div>
  )
}

/** A key field's state with its handlers: the typed key stays in this component only. */
export function useKeyField(check: (key: string) => Promise<KeyStatus>, onSaved?: (s: KeyStatus) => void) {
  const [field, setField] = useState<KeyField>(emptyField)
  return {
    field,
    onType: (text: string) => setField((f) => typed(f, text)),
    onCheck: () => {
      const key = field.draft
      setField(checkingField)
      check(key).then(
        (s) => {
          setField((f) => answered(f, s))
          if (s.checked === 'valid') onSaved?.(s)
        },
        (e) => setField((f) => failed(f, String(e))),
      )
    },
  }
}

function Step({ n, title, status, done, children }: { n: number; title: string; status: ReactNode; done: boolean; children: ReactNode }) {
  return (
    <section className="grid gap-3 rounded-tile bg-muted/50 p-4" aria-label={`Bước ${n}: ${title}`}>
      <div className="flex items-center gap-3">
        <span className={cn('flex size-6 shrink-0 items-center justify-center rounded-full text-meta font-medium',
          done ? 'bg-success text-success-foreground' : 'bg-card text-foreground shadow-e1')}>
          {done ? <Icon name="tick-02" className="size-3.5" /> : n}
        </span>
        <h2 className="flex-1 text-body font-semibold">{title}</h2>
        <span aria-live="polite" className="flex">{status}</span>
      </div>
      {children}
    </section>
  )
}

function Done({ children }: { children: ReactNode }) {
  return (
    <Badge variant="success">
      <Icon name="checkmark-circle-02" className="size-3.5" />{children}
    </Badge>
  )
}

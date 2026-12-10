import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { LEVELS, type SpeakerId } from '@/mock'
import { Label } from '@/components/ui/label'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'

/** The listening indicator: violet bars that breathe with the audio level while running. */
export function LevelMeter({ active, bars = 16, className }: { active: boolean; bars?: number; className?: string }) {
  return (
    <div className={cn('flex h-6 items-center gap-0.5', className)} role="meter" aria-label="Mức âm thanh"
      aria-valuemin={0} aria-valuemax={100} aria-valuenow={active ? 72 : 0}>
      {LEVELS.slice(0, bars).map((v, i) => (
        <span
          key={i}
          className={cn(
            'w-1 origin-center rounded-full',
            active ? 'bg-primary motion-safe:animate-level' : 'bg-control-off/50',
          )}
          style={{ height: `${Math.round((active ? v : 0.18) * 100)}%`, animationDelay: `${(i % 5) * -0.18}s` }}
        />
      ))}
    </div>
  )
}

export function Kbd({ keys }: { keys: string[] }) {
  return (
    <span className="inline-flex items-center gap-1">
      {keys.map((k) => (
        <kbd key={k} className="rounded-item bg-muted px-1.5 py-0.5 font-sans text-meta font-medium tabular-nums text-muted-foreground">
          {k}
        </kbd>
      ))}
    </span>
  )
}

const SPEAKER_TEXT: Record<SpeakerId, string> = {
  1: 'text-speaker-1', 2: 'text-speaker-2', 3: 'text-speaker-3', 4: 'text-speaker-4', 5: 'text-speaker-5', 6: 'text-speaker-6',
}
const SPEAKER_BG: Record<SpeakerId, string> = {
  1: 'bg-speaker-1', 2: 'bg-speaker-2', 3: 'bg-speaker-3', 4: 'bg-speaker-4', 5: 'bg-speaker-5', 6: 'bg-speaker-6',
}
export const speakerText = (id: SpeakerId) => SPEAKER_TEXT[id]
export const speakerBg = (id: SpeakerId) => SPEAKER_BG[id]

/** A synthetic meeting window (no real people): the stage the overlay and compact bar sit on. */
export function MeetingFrame({ children }: { children: ReactNode }) {
  const tiles = [
    { initials: 'KT', tone: 'from-speaker-2/40 to-speaker-2/10' },
    { initials: 'SM', tone: 'from-speaker-3/40 to-speaker-3/10' },
    { initials: 'AN', tone: 'from-speaker-1/40 to-speaker-1/10' },
    { initials: 'BH', tone: 'from-speaker-4/40 to-speaker-4/10' },
  ]
  return (
    <div className="dark relative h-screen w-full overflow-hidden bg-background text-foreground">
      <div className="grid h-full grid-cols-2 grid-rows-2 gap-2 p-2 pb-16">
        {tiles.map((t) => (
          <div key={t.initials} className={cn('flex items-center justify-center rounded-2xl bg-linear-to-br', t.tone)}>
            <span className="flex size-24 items-center justify-center rounded-full bg-card/60 text-title text-foreground/80">
              {t.initials}
            </span>
          </div>
        ))}
      </div>
      <div className="absolute inset-x-0 bottom-0 flex h-14 items-center justify-center gap-3" aria-hidden>
        {[0, 1, 2, 3].map((i) => <span key={i} className="size-9 rounded-full bg-card/70" />)}
        <span className="h-9 w-16 rounded-full bg-destructive/70" />
      </div>
      {children}
    </div>
  )
}

/** With `onChange` the field shows `value` and reports each pick; without, it starts at `value` (design routes). */
export function SelectField({ id, label, value, options, className, onChange }: {
  id: string
  label: string
  value: string
  options: { value: string; label: string }[]
  className?: string
  onChange?: (value: string) => void
}) {
  const bound = onChange ? { value, onValueChange: onChange } : { defaultValue: value }
  return (
    <div className={cn('grid min-w-0 gap-1.5', className)}>
      <Label htmlFor={id}>{label}</Label>
      <Select {...bound}>
        <SelectTrigger id={id} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
  )
}

/** A settings row: label and one-line description on the left, the control on the right. */
export function Row({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-3 first:pt-0 last:pb-0">
      <div className="min-w-0">
        <p className="text-body">{title}</p>
        {description && <p className="text-meta text-muted-foreground">{description}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  )
}

/** Segmented choice (one of a few): the tabs look, on a muted track. */
export function Segmented({ value, options, label, className, onChange }: {
  value: string
  options: { value: string; label: string }[]
  label: string
  className?: string
  onChange?: (value: string) => void
}) {
  // a click on the chosen item would clear the choice: only a new value is reported
  const bound = onChange ? { value, onValueChange: (v: string) => { if (v) onChange(v) } } : { defaultValue: value }
  return (
    <ToggleGroup type="single" {...bound} spacing={0} aria-label={label}
      className={cn('w-full rounded-tile bg-muted p-0.5', className)}>
      {options.map((o) => (
        <ToggleGroupItem key={o.value} value={o.value}
          className="h-7 flex-1 rounded-item px-2 text-label text-muted-foreground hover:bg-transparent data-[state=on]:bg-card data-[state=on]:text-foreground data-[state=on]:shadow-e1">
          {o.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

import { Icon } from '@/components/icon'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/utils'
import { NOTES } from '@/mock'

export function NotesScreen() {
  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-14 shrink-0 items-center gap-3 px-6">
        <h1 className="text-heading">Ghi chú</h1>
        <span className="text-meta text-muted-foreground">Đã lưu</span>
        <div className="ml-auto flex items-center gap-1">
          <Button variant="outline"><Icon name="left-to-right-list-bullet" className="size-4 text-primary" />Tóm tắt bằng AI</Button>
          <Button variant="ghost" size="icon" aria-label="Sao chép ghi chú" className="text-muted-foreground"><Icon name="copy-01" className="size-5" /></Button>
          <Button variant="ghost" size="icon" aria-label="Luôn ở trên cùng" aria-pressed className="text-primary"><Icon name="pin" active className="size-5" /></Button>
        </div>
      </header>

      <main className="min-h-0 flex-1 overflow-auto px-6 pb-6">
        <article className="mx-auto max-w-2xl rounded-card bg-card px-10 py-8 shadow-e1">
          <h2 className="text-title">{NOTES.title}</h2>
          <p className="mt-1 text-meta text-muted-foreground">{NOTES.meta}</p>

          <section className="mt-6" aria-labelledby="notes-summary">
            <h3 id="notes-summary" className="flex items-center gap-2 text-heading">
              Tóm tắt<Badge>AI</Badge>
            </h3>
            <ul className="mt-2 grid list-disc gap-1 pl-5 text-body marker:text-muted-foreground">
              {NOTES.summary.map((s) => <li key={s}>{s}</li>)}
            </ul>
          </section>

          <section className="mt-6" aria-labelledby="notes-todos">
            <h3 id="notes-todos" className="text-heading">Việc cần làm</h3>
            <ul className="mt-2 grid gap-2">
              {NOTES.todos.map((t, i) => (
                <li key={t.text} className="flex items-start gap-3">
                  <Checkbox id={`todo-${i}`} defaultChecked={t.done} className="mt-0.5" />
                  <label htmlFor={`todo-${i}`} className={cn('flex-1 text-body', t.done && 'text-muted-foreground line-through')}>
                    {t.text}
                  </label>
                  <Badge variant="secondary">{t.owner}</Badge>
                </li>
              ))}
            </ul>
          </section>

          <section className="mt-6" aria-labelledby="notes-free">
            <h3 id="notes-free" className="text-heading">Ghi chú</h3>
            <Textarea aria-labelledby="notes-free" defaultValue={NOTES.body} placeholder="Gõ ghi chú ở đây" className="mt-2 min-h-24" />
          </section>
        </article>
      </main>
    </div>
  )
}

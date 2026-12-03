import type { ReactNode } from 'react'
import { Icon } from '@/components/icon'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'

export function FirstRunScreen({ state }: { state: string }) {
  const invalid = state === 'key-invalid'
  const ready = state === 'ready'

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
          <Step n={1} title="API key của Soniox" done={ready}
            status={ready ? <Done>Key hợp lệ</Done> : invalid ? <Badge variant="destructive">Bị từ chối</Badge> : <Badge variant="outline">Cần nhập</Badge>}>
            {!ready && (
              <div className="grid gap-1.5">
                <Label htmlFor="soniox-key">API key</Label>
                <div className="flex gap-2">
                  <div className="relative flex-1">
                    <Input id="soniox-key" type="password" placeholder="Dán key từ console.soniox.com"
                      defaultValue={invalid ? 'not-a-real-key-000000' : ''} aria-invalid={invalid || undefined}
                      aria-describedby="soniox-key-help" className="pr-9" />
                    <Button variant="ghost" size="icon-sm" aria-label="Hiện key" className="absolute top-0.5 right-0.5 text-muted-foreground">
                      <Icon name="view" className="size-4" />
                    </Button>
                  </div>
                  <Button variant={invalid ? 'default' : 'outline'}>Kiểm tra</Button>
                </div>
                <p id="soniox-key-help" className={cn('text-meta', invalid ? 'text-destructive' : 'text-muted-foreground')}>
                  {invalid
                    ? 'Soniox không nhận key này. Kiểm tra key còn hạn trong console.soniox.com rồi dán lại.'
                    : 'Key được lưu trong Windows Credential Manager, không lưu vào tệp.'}
                </p>
              </div>
            )}
          </Step>

          <Step n={2} title="Cable âm thanh ảo" done={ready}
            status={ready ? <Done>Đã tìm thấy</Done> : <Badge variant="outline">Chưa kiểm tra</Badge>}>
            <p className="text-meta text-muted-foreground">
              {ready
                ? 'CABLE Input và CABLE Output có sẵn. Trong Teams hoặc Zoom, chọn CABLE Output làm micro.'
                : 'Cần cho chiều Nói. Chỉ nghe và xem phụ đề thì có thể bỏ qua.'}
            </p>
          </Step>
        </CardContent>

        <CardFooter className="justify-between">
          <Button variant="link" className="px-0 text-muted-foreground">Để sau</Button>
          <Button disabled={!ready} size="lg" className="px-4">Bắt đầu dùng</Button>
        </CardFooter>
      </Card>
    </div>
  )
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
        {status}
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

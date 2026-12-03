import { Icon, type IconName } from '@/components/icon';

const PRODUCT: IconName[] = [
  'mic-01', 'headphones', 'translate', 'subtitle', 'closed-caption', 'note-01',
  'record', 'pause', 'replay', 'search-01', 'settings-01', 'plug-socket',
];

const SIZES = [
  { cls: 'size-4', label: '16 · cạnh chữ 13–14' },
  { cls: 'size-5', label: '20 · nút icon, thanh công cụ' },
  { cls: 'size-6', label: '24 · thanh nhỏ (compact bar)' },
] as const;

export function IconSet() {
  return (
    <section className="space-y-3" aria-labelledby="pg-icons">
      <h3 id="pg-icons" className="text-sm font-bold uppercase tracking-wider text-muted-foreground">
        Icon (HugeIcons Pro)
      </h3>
      <div className="space-y-6 rounded-xl bg-card p-6 text-card-foreground shadow-e1">
        <div className="grid grid-cols-1 gap-6 md:grid-cols-2">
          {([false, true] as const).map((active) => (
            <div key={String(active)} className="space-y-2">
              <span className="block text-label text-muted-foreground">
                {active ? 'Solid · đang bật, đang chọn' : 'Stroke · mặc định'}
              </span>
              <div className="flex flex-wrap gap-2">
                {PRODUCT.map((n) => (
                  <div key={n} className="flex size-10 items-center justify-center rounded-lg bg-muted/60" title={n}>
                    <Icon name={n} active={active} className={active ? 'size-5 text-primary' : 'size-5'} />
                  </div>
                ))}
              </div>
            </div>
          ))}
        </div>

        <div className="space-y-2">
          <span className="block text-label text-muted-foreground">Cỡ</span>
          <div className="flex flex-wrap items-end gap-8">
            {SIZES.map((s) => (
              <div key={s.cls} className="flex items-center gap-2">
                <Icon name="mic-01" className={s.cls} />
                <span className="text-meta text-muted-foreground">{s.label}</span>
              </div>
            ))}
          </div>
        </div>

        <div className="space-y-2">
          <span className="block text-label text-muted-foreground">Màu và trạng thái (nút chỉ có icon, vùng bấm 32px)</span>
          <div className="flex flex-wrap items-center gap-6">
            <span className="flex items-center gap-2">
              <span className="flex size-8 items-center justify-center rounded-lg text-muted-foreground">
                <Icon name="subtitle" label="Phụ đề" className="size-5" />
              </span>
              <span className="text-meta text-muted-foreground">Nghỉ</span>
            </span>
            <span className="flex items-center gap-2">
              <span className="flex size-8 items-center justify-center rounded-lg bg-muted text-foreground">
                <Icon name="subtitle" label="Phụ đề" className="size-5" />
              </span>
              <span className="text-meta text-muted-foreground">Rê chuột</span>
            </span>
            <span className="flex items-center gap-2">
              <span className="flex size-8 items-center justify-center rounded-lg bg-accent text-primary">
                <Icon name="subtitle" active label="Phụ đề" className="size-5" />
              </span>
              <span className="text-meta text-muted-foreground">Đang bật</span>
            </span>
            <span className="flex items-center gap-2">
              <span className="flex size-8 items-center justify-center rounded-lg text-muted-foreground opacity-50">
                <Icon name="subtitle" label="Phụ đề" className="size-5" />
              </span>
              <span className="text-meta text-muted-foreground">Tắt</span>
            </span>
            <span className="flex items-center gap-2 text-body">
              <Icon name="mic-01" className="size-4 text-muted-foreground" />
              Micro mặc định
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}

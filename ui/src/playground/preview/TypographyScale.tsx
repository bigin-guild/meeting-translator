const ROLES = [
  { cls: 'text-title', spec: 'title · 20/28 · 600 · -0.01em', use: 'Tiêu đề cửa sổ', sample: 'Cài đặt' },
  { cls: 'text-heading', spec: 'heading · 16/24 · 600 · -0.006em', use: 'Tiêu đề card', sample: 'Nghe cuộc họp' },
  { cls: 'text-body', spec: 'body · 14/20 · 400', use: 'Nội dung, giá trị ô nhập', sample: 'Dịch giọng nói trong cuộc họp sang tiếng Việt theo thời gian thực.' },
  { cls: 'text-body font-semibold', spec: 'body nhấn · 14/20 · 600', use: 'Tiêu đề thông báo, mục nổi bật', sample: 'Không nhận được âm thanh từ micro' },
  { cls: 'text-label', spec: 'label · 13/18 · 500', use: 'Nhãn, nút, tab', sample: 'Ngôn ngữ nguồn' },
  { cls: 'text-meta text-muted-foreground', spec: 'meta · 12/16 · 400 (nhấn 500)', use: 'Mốc thời gian, chú thích, badge', sample: '10:42 · Người nói 2' },
  { cls: 'text-label tabular-nums', spec: 'số · label + tabular-nums', use: 'Đồng hồ, mức âm, phím tắt', sample: '01:24:07  ·  -18 dB  ·  Ctrl+Shift+L' },
] as const;

export function TypographyScale() {
  return (
    <section className="space-y-3" aria-labelledby="pg-type">
      <h3 id="pg-type" className="text-sm font-bold uppercase tracking-wider text-muted-foreground">
        Kiểu chữ theo vai trò (Typography)
      </h3>
      <div className="space-y-5 rounded-xl bg-card p-6 text-card-foreground shadow-e1">
        <dl className="divide-y divide-muted">
          {ROLES.map((r) => (
            <div key={r.spec} className="grid grid-cols-1 gap-1 py-3 first:pt-0 sm:grid-cols-[14rem_1fr] sm:gap-6">
              <dt>
                <span className="block font-mono text-meta text-muted-foreground">{r.spec}</span>
                <span className="block text-meta text-muted-foreground">{r.use}</span>
              </dt>
              <dd className={r.cls}>{r.sample}</dd>
            </div>
          ))}
        </dl>

        <div className="space-y-2">
          <span className="block font-mono text-meta text-muted-foreground">
            caption · 24 mặc định (18–40) · dòng 1.35 · 500 · lớp phủ luôn tối
          </span>
          <div className="space-y-1 rounded-xl bg-caption-bg p-4 font-caption">
            <p className="text-meta font-medium text-speaker-2">Người nói 2</p>
            <p className="text-caption text-caption-old">Chúng ta đã chốt lịch phát hành vào thứ Sáu.</p>
            <p className="text-caption text-caption-fg">
              Phần dịch phụ đề cần thêm một vòng kiểm thử <span className="text-caption-partial">với nhóm hỗ trợ…</span>
            </p>
            <p className="text-caption-sm text-caption-source">The caption translation needs one more test round with the support team…</p>
          </div>
        </div>
      </div>
    </section>
  );
}

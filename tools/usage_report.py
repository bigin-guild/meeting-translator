"""Token usage and estimated cost per feature, from the usage.jsonl the app writes (mt/usage.py).

    python tools/usage_report.py [--days N] [--by feature|model|feature,model] [--file PATH]

Shows, per group (costliest first): estimated cost (mt/pricing.py, prices.json overrides it), calls,
errors, retries (asked again because the reply came back in the wrong language) and the tokens they
cost, meeting audio minutes, total and average tokens in/out, latency p50/p95 and the share of the cost. The features worth improving are usually at the top, or have many retries.
"""
import argparse
import sys
from datetime import datetime, timedelta
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mt import pricing, usage  # noqa: E402


def fmt(n: int) -> str:
    return f"{n:,}".replace(",", ".")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--days", type=float, default=0, help="only the last N days (default: all)")
    ap.add_argument("--by", default="feature", help="feature, model, provider, or a comma list")
    ap.add_argument("--file", type=Path, default=None, help=f"default: {usage.path()}")
    a = ap.parse_args(argv)
    if hasattr(sys.stdout, "reconfigure"):  # a Windows console is not UTF-8 by default
        sys.stdout.reconfigure(encoding="utf-8")

    since = datetime.now() - timedelta(days=a.days) if a.days else None
    entries = usage.load(a.file, since)
    if not entries:
        print(f"Chưa có dữ liệu trong {a.file or usage.path()}")
        return
    by = tuple(k.strip() for k in a.by.split(",") if k.strip())
    prices = pricing.Prices.load()
    rows = usage.summarize(entries, by, prices)

    head = ["Nhóm", "Chi phí", "% chi phí", "Lượt", "Lỗi", "Hỏi lại", "Token hỏi lại", "Phút âm thanh", "Vào",
            "Ra", "Cache đọc", "TB vào", "TB ra", "p50 ms", "p95 ms"]
    table = []
    for r in rows:
        name = " / ".join(usage.FEATURE_LABELS.get(r[k], r[k]) if k == "feature" else str(r[k]) for k in by)
        cost = pricing.fmt_usd(r["cost"]) + (" +?" if r["cost_unknown"] else "")
        table.append([name, cost, f"{r['share']:.0%}", str(r["calls"]), str(r["errors"]), str(r["retries"]),
                      fmt(r["retry_tokens"]), f"{(r['audio_s'] + r['audio_out_s']) / 60:.1f}",
                      fmt(r["input"]), fmt(r["output"]), fmt(r["cache_read"]), fmt(r["avg_input"]),
                      fmt(r["avg_output"]), fmt(r["p50_ms"]), fmt(r["p95_ms"])])
    widths = [max(len(head[i]), *(len(t[i]) for t in table)) for i in range(len(head))]
    line = lambda cells: "  ".join(c.ljust(w) if i == 0 else c.rjust(w)  # noqa: E731
                                   for i, (c, w) in enumerate(zip(cells, widths)))
    first = min(e["time"] for e in entries)[:10]
    print(f"{len(entries)} lượt gọi từ {first} ({a.file or usage.path()})\n")
    print(line(head))
    print("  ".join("-" * w for w in widths))
    for t in table:
        print(line(t))
    total = sum(r["total"] for r in rows)
    cost = sum(r["cost"] for r in rows)
    print(f"\nTổng: {fmt(total)} token (vào {fmt(sum(r['input'] for r in rows))}, "
          f"ra {fmt(sum(r['output'] for r in rows))}); chi phí ước tính {pricing.fmt_usd(cost)} "
          f"≈ {pricing.fmt_vnd(prices.vnd(cost))} (giá ngày {pricing.PRICES_DATE}, sửa ở {pricing.path()})")


if __name__ == "__main__":
    main()

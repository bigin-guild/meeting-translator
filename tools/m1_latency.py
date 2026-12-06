"""Milestone M1: compares the speak direction's latency of two runs on the same WAV, the Python one
(`python main.py speak --file`) and the Rust one (`mt-cli speak --file`), from their JSONL logs.

A sentence is a stretch of speech in the WAV: 20 ms frames louder than --threshold-db, split where the
silence lasts at least --gap seconds. Its latency is the time from its first audible frame to the first
`audio_start` of the log at or after it and before the next sentence starts. The log's `t` counts from the
moment the run opened its log and the WAV's time from its first frame, so each latency also holds the time
the run took to connect before streaming: the same for every sentence of one run.

    python tools/m1_latency.py --wav logs/m1/m1.wav logs/m1/python.jsonl logs/m1/rust.jsonl

Prints a Markdown table per sentence, the median and p90 of each run, the difference (Rust minus Python)
and the sentences only one run answered. Reads files only; calls no API."""
import argparse
import json
import math
import statistics
import sys
import wave
from array import array
from pathlib import Path

FRAME_S = 0.02


class M1Error(Exception):
    """A log or WAV the comparison cannot use; the message names the file and what is wrong."""


def sentences(path, threshold_db=-40.0, gap=0.7, min_len=0.2):
    """Onsets (s) of the speech stretches in a 16-bit PCM WAV."""
    try:
        with wave.open(str(path), "rb") as w:
            if w.getsampwidth() != 2:
                raise M1Error(f"{path}: the WAV must be 16-bit PCM")
            rate, ch = w.getframerate(), w.getnchannels()
            samples = array("h", w.readframes(w.getnframes()))
    except (OSError, EOFError, wave.Error) as e:
        raise M1Error(f"{path}: cannot read the WAV: {e}") from e
    if sys.byteorder != "little":
        samples.byteswap()
    step = max(1, int(rate * FRAME_S)) * ch
    limit = 32768 * 10 ** (threshold_db / 20)
    loud = []
    for i in range(0, len(samples) - step + 1, step):
        frame = samples[i:i + step]
        loud.append(math.sqrt(sum(s * s for s in frame) / len(frame)) > limit)
    runs, start, quiet = [], None, 0
    for k, on in enumerate(loud + [False] * (int(gap / FRAME_S) + 1)):
        if on:
            if start is None:
                start = k
            quiet, end = 0, k + 1
        elif start is not None:
            quiet += 1
            if quiet * FRAME_S >= gap:
                runs.append((start, end))
                start = None
    onsets = [round(a * FRAME_S, 3) for a, b in runs if (b - a) * FRAME_S >= min_len]
    if not onsets:
        raise M1Error(f"{path}: no speech louder than {threshold_db} dBFS in the WAV")
    return onsets


def audio_starts(path):
    """Times (s) of the log's `audio_start` lines, in order."""
    try:
        lines = Path(path).read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as e:
        raise M1Error(f"{path}: cannot read the log: {e}") from e
    if not any(line.strip() for line in lines):
        raise M1Error(f"{path}: the log is empty")
    times = []
    for n, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            rec = json.loads(line)
            kind, t = rec["kind"], rec["t"]
        except (ValueError, TypeError, KeyError) as e:
            raise M1Error(f"{path}:{n}: not a log line with \"t\" and \"kind\": {e}") from e
        if kind == "audio_start":
            if isinstance(t, bool) or not isinstance(t, (int, float)) or not math.isfinite(t):
                raise M1Error(f"{path}:{n}: \"t\" is not a number of seconds: {t!r}")
            times.append(float(t))
    if not times:
        raise M1Error(f"{path}: no audio_start event: the run produced no voice "
                      "(speak --out none --log FILE writes one each time the voice starts)")
    return sorted(times)


def latencies(onsets, starts):
    """Per sentence, the first audio_start at or after its onset and before the next onset, minus the onset;
    None when there is none."""
    out = []
    for i, on in enumerate(onsets):
        end = onsets[i + 1] if i + 1 < len(onsets) else math.inf
        t = next((t for t in starts if on <= t < end), None)
        out.append(None if t is None else round(t - on, 3))
    return out


def p90(values):
    """Nearest rank: the smallest value with at least 90% of the values at or below it."""
    s = sorted(values)
    return s[math.ceil(0.9 * len(s)) - 1]


def compare(onsets, a, b):
    """The rows and the summary for two runs' latencies (lists aligned with onsets)."""
    rows = [{"n": i + 1, "onset": on, "a": x, "b": y,
             "diff": None if x is None or y is None else round(y - x, 3)}
            for i, (on, x, y) in enumerate(zip(onsets, a, b))]

    def stats(vals):
        vals = [v for v in vals if v is not None]
        return {"count": len(vals), "median": round(statistics.median(vals), 3) if vals else None,
                "p90": round(p90(vals), 3) if vals else None}
    return rows, {"a": stats(a), "b": stats(b), "diff": stats([r["diff"] for r in rows]),
                  "only_a": [r["n"] for r in rows if r["a"] is not None and r["b"] is None],
                  "only_b": [r["n"] for r in rows if r["b"] is not None and r["a"] is None],
                  "neither": [r["n"] for r in rows if r["a"] is None and r["b"] is None]}


def report(rows, summary, name_a, name_b):
    def f(v):
        return "n/a" if v is None else f"{v:.3f}"
    out = [f"| # | onset (s) | {name_a} (s) | {name_b} (s) | {name_b} - {name_a} (s) |",
           "|---|---|---|---|---|"]
    out += [f"| {r['n']} | {r['onset']:.3f} | {f(r['a'])} | {f(r['b'])} | {f(r['diff'])} |" for r in rows]
    out += ["", "| | sentences | median (s) | p90 (s) |", "|---|---|---|---|"]
    for key, label in (("a", name_a), ("b", name_b), ("diff", f"{name_b} - {name_a}")):
        s = summary[key]
        out.append(f"| {label} | {s['count']} of {len(rows)} | {f(s['median'])} | {f(s['p90'])} |")
    out.append("")
    for key, label in (("only_a", f"only {name_a}"), ("only_b", f"only {name_b}"), ("neither", "neither")):
        nums = summary[key]
        out.append(f"Sentences answered by {label}: {', '.join(map(str, nums)) if nums else 'none'}")
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description="M1: speak latency of two runs on the same WAV, from their JSONL logs")
    ap.add_argument("log_a", help="the Python run's log (main.py speak --log)")
    ap.add_argument("log_b", help="the Rust run's log (mt-cli speak --log)")
    ap.add_argument("--wav", required=True, help="the WAV both runs read (--file)")
    ap.add_argument("--threshold-db", type=float, default=-40.0, help="speech is louder than this (default -40 dBFS)")
    ap.add_argument("--gap", type=float, default=0.7, help="silence (s) that ends a sentence (default 0.7)")
    args = ap.parse_args(argv)
    try:
        onsets = sentences(args.wav, args.threshold_db, args.gap)
        a = latencies(onsets, audio_starts(args.log_a))
        b = latencies(onsets, audio_starts(args.log_b))
    except M1Error as e:
        print(f"[m1] {e}", file=sys.stderr)
        return 2
    print(report(*compare(onsets, a, b), "python", "rust"))
    return 0


if __name__ == "__main__":
    sys.exit(main())

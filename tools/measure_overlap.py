"""How much sooner would the next speaker's translated voice be heard if two voices could play at once?

Reads the listen direction's raw logs (%APPDATA%\\MeetingTranslator\\logs\\listen-*.jsonl, written with
"Ghi log thô" on), rebuilds when each spoken sentence was ready, and simulates two ways of playing them:
  sequential (today): one TTS stream at a time, one Player, sentences one after another, sped up to
                      catch_up when a finished sentence waits (mt.pace.decide, as mt.audio.Player does);
  overlapped:         one TTS stream and one track per speaker, at most --max-tracks playing at once.
See docs/goals/overlap-voices.md. Prints numbers only: no meeting text is printed or written.

  python tools/measure_overlap.py calibrate --out calib.json [--n 40]   # real Soniox TTS, ~$0.03
  python tools/measure_overlap.py measure --calib calib.json [--json result.json]
  python tools/measure_overlap.py real --calib calib.json [--since 20261129]  # logs with "played" events
"""
from __future__ import annotations

import argparse
import asyncio
import glob
import json
import os
import random
import statistics
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from mt import pace  # noqa: E402

SPLIT_AT = ("started", "target", "stopped")  # a new connection: speakers numbered anew, the voice restarts


def log_dir() -> Path:
    return Path(os.environ.get("APPDATA") or Path.home()) / "MeetingTranslator" / "logs"


def norm(s: str) -> str:
    return "".join(ch for ch in s.casefold() if ch.isalnum())


def load(path: str) -> list[dict]:
    out = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            try:
                out.append(json.loads(line))
            except ValueError:
                pass
    return out


def runs(events: list[dict]) -> list[list[dict]]:
    """The log cut where a connection starts or stops (speaker numbers mean nothing across)."""
    out, cur = [], []
    for e in events:
        if e.get("kind") in SPLIT_AT and cur:
            out.append(cur)
            cur = []
        cur.append(e)
    if cur:
        out.append(cur)
    return out


def sentences(run: list[dict]) -> tuple[list[dict], int]:
    """The sentences read aloud in one run: {t_speak, chars, speaker, t_last}, t_last = when the last
    piece of its translation reached the app. Returns them and how many could not be matched."""
    stream, times, spks = [], [], []
    speaker = None
    spoken = []  # (t, text, speaker from voice_pick or None)
    pick = None
    for e in run:
        k, v, t = e.get("kind"), e.get("text"), e.get("t", 0.0)
        if k == "speaker":
            speaker = v
        elif k == "dst" and isinstance(v, str):
            n = norm(v)
            stream.append(n)
            times.extend([t] * len(n))
            spks.extend([speaker] * len(n))
        elif k == "voice_pick" and isinstance(v, dict):
            pick = (norm(v.get("text") or ""), v.get("speaker"))
        elif k == "speaking" and isinstance(v, str):
            n = norm(v)
            who = pick[1] if pick and pick[0] == n else None
            spoken.append((t, v, n, who))
            pick = None
    full = "".join(stream)
    out, missed, cursor = [], 0, 0
    for t, text, n, who in spoken:
        if not n:
            continue
        head, tail = n[:12], n[-12:]
        a = full.find(head, cursor)
        b = full.find(tail, a) if a >= 0 else -1
        if a < 0 or b < 0 or b - a > 3 * len(n) + 40 or times[b + len(tail) - 1] > t + 0.05:
            missed += 1
            continue
        end = b + len(tail) - 1
        cursor = end + 1
        out.append({"t_speak": t, "chars": len(text.strip()), "speaker": who or spks[end] or "?",
                    "t_last": times[end], "_key": n})
    return out, missed


# ---------------------------------------------------------------- calibration (real Soniox TTS)

async def _calibrate(texts: list[str], voices: list[str], lang: str, speed: float) -> list[dict]:
    from mt import soniox
    rows = []
    live = soniox.Live(tts_speed=speed)
    state = {}

    def emit(kind, payload):
        if kind == "audio":
            state.setdefault("first", time.perf_counter())
            state["bytes"] = state.get("bytes", 0) + len(payload)
        elif kind == "error":
            state["error"] = payload
    tts = soniox._TTS(emit, os.environ["SONIOX_API_KEY"], lang, voices[0], live)
    await tts._ensure()  # as in the app: the connection is open before the first sentence
    try:
        for i, text in enumerate(texts):
            state.clear()
            t0 = time.perf_counter()
            await tts.say(text, voices[i % len(voices)])
            t1 = time.perf_counter()
            if "error" in state or "first" not in state:
                continue
            rows.append({"chars": len(text.strip()), "first_s": state["first"] - t0, "synth_s": t1 - t0,
                         "audio_s": state["bytes"] / 2 / soniox.OUT_RATE})
    finally:
        await tts.close()
    return rows


def fit(xs: list[float], ys: list[float]) -> tuple[float, float]:
    """Least squares y = a + b x."""
    mx, my = statistics.fmean(xs), statistics.fmean(ys)
    sxx = sum((x - mx) ** 2 for x in xs) or 1e-9
    b = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx
    return my - b * mx, b


def calibrate(args):
    sys.path.insert(0, str(ROOT))
    os.environ.setdefault("MT_USAGE_PATH", str(Path(tempfile.mkdtemp()) / "usage.jsonl"))
    from mt import keystore, settings
    keystore.load_into_env()
    if not os.environ.get("SONIOX_API_KEY"):
        sys.exit("Không có SONIOX_API_KEY.")
    cfg = settings.load()
    pool = []
    for f in sorted(glob.glob(str(Path(args.logs) / "listen-*.jsonl"))):
        pool += [e["text"] for e in load(f) if e.get("kind") == "speaking" and isinstance(e.get("text"), str)
                 and e["text"].strip()]
    if not pool:  # before any TTS call: nothing is billed for an empty run
        sys.exit(f"Không có câu giọng dịch nào (sự kiện 'speaking') trong {Path(args.logs) / 'listen-*.jsonl'}: "
                 "bật Ghi log thô và họp có giọng dịch trước.")
    random.Random(7).shuffle(pool)
    texts = pool[:args.n]
    voices = [v.strip() for v in cfg.voice_name.split(",") if v.strip()] or ["Adrian"]
    rows = asyncio.run(_calibrate(texts, voices, cfg.listen.dst, cfg.tts_speed))
    rows = [r for r in rows if r["audio_s"] > 0]
    if len(rows) < 3:
        sys.exit(f"Chỉ {len(rows)} câu có giọng đọc (TTS lỗi hoặc trả về rỗng): quá ít để ước lượng.")
    chars = [r["chars"] for r in rows]
    a_audio, b_audio = fit(chars, [r["audio_s"] for r in rows])
    a_synth, b_synth = fit(chars, [r["synth_s"] for r in rows])
    first = statistics.median(r["first_s"] for r in rows)
    err = [abs(a_audio + b_audio * r["chars"] - r["audio_s"]) / r["audio_s"] for r in rows if r["audio_s"] > 0]
    audio_total = sum(r["audio_s"] for r in rows)
    cost = audio_total / 3600 * 0.70 + sum(chars) / 4 / 1e6 * 4.00  # mt/pricing.py: tts-rt-v2
    out = {"lang": cfg.listen.dst, "tts_speed": cfg.tts_speed, "voices": voices, "n": len(rows),
           "audio_a": a_audio, "audio_b": b_audio, "synth_a": a_synth, "synth_b": b_synth, "first_s": first,
           "audio_rel_err_median": statistics.median(err), "audio_rel_err_p90": sorted(err)[int(0.9 * len(err))],
           "audio_total_s": audio_total, "cost_usd": cost}
    Path(args.out).write_text(json.dumps(out, indent=2), encoding="utf-8")
    print(json.dumps(out, indent=2))


# ---------------------------------------------------------------- simulation

def q(xs, p):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(p * len(xs)))] if xs else float("nan")


class Model:
    def __init__(self, c: dict, release: float, catch_up: float):
        self.c, self.release, self.catch_up = c, release, catch_up

    def audio(self, chars):
        return max(0.3, self.c["audio_a"] + self.c["audio_b"] * chars)

    def synth(self, chars):
        return max(self.c["first_s"], self.c["synth_a"] + self.c["synth_b"] * chars)


def play_track(items: list[dict], model: Model, key: str, can_start):
    """Plays one track's sentences in order like mt.audio.Player: a sentence fully synthesized before its
    turn is sped up by pace.decide (backlog: it and what of the later ones has arrived)."""
    free = 0.0
    for i, s in enumerate(items):
        first = s[f"{key}_synth"] + model.c["first_s"]
        start = can_start(max(first, free), s)
        dur = s["dur"]
        tempo = 1.0
        if s[f"{key}_synth"] + s["synth"] <= start:  # complete: it waited
            later = [x for x in items[i + 1:] if x[f"{key}_synth"] <= start]
            got = sum(x["dur"] * min(1.0, max(0.0, (start - x[f"{key}_synth"] - model.c["first_s"])
                                              / max(0.05, x["synth"] - model.c["first_s"]))) for x in later)
            tempo = pace.decide(dur, dur + got, len(later), target_lag=0.0, max_speed=model.catch_up,
                                max_lag=0.0) or 1.0
        s[f"{key}_play"], s[f"{key}_end"], s[f"{key}_tempo"] = start, start + dur / tempo, tempo
        free = s[f"{key}_end"]


def simulate(sents: list[dict], model: Model, max_tracks: int, min_sentences: int = 0):
    """min_sentences: as soniox.OVERLAP_MIN_SENTENCES, a speaker with fewer sentences read goes on the
    track of the sentence before (behind it); 0 = every speaker on their own track at once."""
    for s in sents:
        s["ready"] = min(s["t_speak"], s["t_last"] + model.release)
        s["dur"], s["synth"] = model.audio(s["chars"]), model.synth(s["chars"])
    # sequential: one TTS stream, in the order they were spoken
    done = 0.0
    for s in sents:
        s["seq_synth"] = max(s["ready"], done)
        s["seq_waited"] = done > s["ready"]  # its start is the model's guess of when the one before finished
        done = s["seq_synth"] + s["synth"]
    play_track(sents, model, "seq", lambda t, s: t)
    # overlapped: a TTS stream and a track per speaker, at most max_tracks playing at once
    count: dict = {}
    prev = None
    for s in sents:
        n = count.get(s["speaker"], 0)
        s["lane"] = s["speaker"] if n >= min_sentences or prev is None else prev["lane"]
        count[s["speaker"]] = n + 1
        prev = s
    by = {}
    for s in sents:
        by.setdefault(s["lane"], []).append(s)
    for items in by.values():
        done = 0.0
        for s in items:
            s["ovl_synth"] = max(s["ready"], done)
            done = s["ovl_synth"] + s["synth"]
    busy: list[tuple[float, float, str]] = []

    def can_start(t, s):
        while True:
            others = [(a, b) for a, b, w in busy if w != s["lane"] and a <= t < b]
            if len(others) < max_tracks:  # this one makes at most max_tracks voices at once
                return t
            t = min(b for _, b in others)

    # tracks are played in order of readiness so the max_tracks limit sees earlier sentences first
    order = sorted(sents, key=lambda s: s["ovl_synth"])
    track_free: dict[str, float] = {}
    for s in order:
        items = by[s["lane"]]
        i = items.index(s)
        first = s["ovl_synth"] + model.c["first_s"]
        start = can_start(max(first, track_free.get(s["lane"], 0.0)), s)
        tempo = 1.0
        if s["ovl_synth"] + s["synth"] <= start:
            later = [x for x in items[i + 1:] if x["ovl_synth"] <= start]
            got = sum(x["dur"] * min(1.0, max(0.0, (start - x["ovl_synth"] - model.c["first_s"])
                                              / max(0.05, x["synth"] - model.c["first_s"]))) for x in later)
            tempo = pace.decide(s["dur"], s["dur"] + got, len(later), target_lag=0.0, max_speed=model.catch_up,
                                max_lag=0.0) or 1.0
        s["ovl_play"], s["ovl_end"], s["ovl_tempo"] = start, start + s["dur"] / tempo, tempo
        track_free[s["lane"]] = s["ovl_end"]
        busy.append((start, s["ovl_end"], s["lane"]))


def overlap_seconds(sents):
    pts = sorted([(s["ovl_play"], 1) for s in sents] + [(s["ovl_end"], -1) for s in sents])
    n, last, total = 0, None, 0.0
    for t, d in pts:
        if n >= 2 and last is not None:
            total += t - last
        n += d
        last = t
    return total


def measure(args):
    c = json.loads(Path(args.calib).read_text(encoding="utf-8"))
    catch_up = args.catch_up
    files = sorted(glob.glob(str(Path(args.logs) / "listen-*.jsonl")))
    all_runs, missed, total = [], 0, 0
    for f in files:
        ev = load(f)
        if not any(e.get("kind") == "speaking" for e in ev):
            continue
        for r in runs(ev):
            sents, m = sentences(r)
            missed += m
            total += len(sents) + m
            if sents:
                all_runs.append(sents)
    # how long after its last translation piece arrived a sentence is spoken when nothing is ahead of it:
    # the worker's flush wait, measured (the sentence before had long finished synthesizing)
    base = Model(c, 0.0, catch_up)
    gaps = []
    for sents in all_runs:
        for p, s in zip(sents, sents[1:]):
            if s["t_speak"] - (p["t_speak"] + base.synth(p["chars"])) > 0.5:
                gaps.append(s["t_speak"] - s["t_last"])
    release = statistics.median(gaps) if gaps else 0.2
    model = Model(c, release, catch_up)
    errs, changes, seq_lag, ovl_lag, sped = [], [], [], [], {"seq": 0, "ovl": 0}
    waited_errs, real_waits = [], []
    n_sent, ovl_s = 0, 0.0
    for sents in all_runs:
        simulate(sents, model, args.max_tracks)
        n_sent += len(sents)
        ovl_s += overlap_seconds(sents)
        for s in sents:
            errs.append(s["seq_synth"] - s["t_speak"])
            if s["seq_waited"]:
                waited_errs.append(s["seq_synth"] - s["t_speak"])
            # did the real log wait too? spoken later than ready by more than the release wait would explain
            real_waits.append(s["t_speak"] - s["ready"] > 0.3)
            seq_lag.append(s["seq_play"] - s["ready"])
            ovl_lag.append(s["ovl_play"] - s["ready"])
            sped["seq"] += s["seq_tempo"] > 1.01
            sped["ovl"] += s["ovl_tempo"] > 1.01
        for p, s in zip(sents, sents[1:]):
            if s["speaker"] != p["speaker"]:
                changes.append({"save": s["seq_play"] - s["ovl_play"], "seq_wait": s["seq_play"] - s["ready"],
                                "ovl_wait": s["ovl_play"] - s["ready"], "gap": s["ready"] - p["ready"]})
    saves = [x["save"] for x in changes]
    share = sum(1 for x in saves if x >= 1.0) / len(saves) if saves else 0.0
    res = {
        "files": len(files), "runs_with_voice": len(all_runs), "sentences": n_sent,
        "sentences_unmatched": missed, "sentences_total": total,
        "release_wait_s_median": release, "release_samples": len(gaps),
        "model_err_s": {"median": q(errs, 0.5), "median_abs": q([abs(e) for e in errs], 0.5),
                        "p90_abs": q([abs(e) for e in errs], 0.9),
                        "waited_n": len(waited_errs), "waited_median": q(waited_errs, 0.5),
                        "waited_median_abs": q([abs(e) for e in waited_errs], 0.5),
                        "waited_p90_abs": q([abs(e) for e in waited_errs], 0.9)},
        "sentences_waiting_in_log": sum(real_waits),
        "speaker_changes": len(changes),
        "save_s": {"median": q(saves, 0.5), "p75": q(saves, 0.75), "p90": q(saves, 0.9), "max": max(saves or [0])},
        "share_save_ge_1s": share,
        "share_save_ge_0_5s": sum(1 for x in saves if x >= 0.5) / len(saves) if saves else 0.0,
        "change_wait_s": {"seq_median": q([x["seq_wait"] for x in changes], 0.5),
                          "seq_p90": q([x["seq_wait"] for x in changes], 0.9),
                          "ovl_median": q([x["ovl_wait"] for x in changes], 0.5),
                          "ovl_p90": q([x["ovl_wait"] for x in changes], 0.9)},
        "all_sentence_lag_s": {"seq_median": q(seq_lag, 0.5), "seq_p90": q(seq_lag, 0.9),
                               "ovl_median": q(ovl_lag, 0.5), "ovl_p90": q(ovl_lag, 0.9)},
        "sped_up_sentences": sped, "two_voices_at_once_s": ovl_s,
        "catch_up": catch_up, "max_tracks": args.max_tracks, "threshold_met": share >= 0.20,
    }
    print(json.dumps(res, indent=2))
    if args.json:
        Path(args.json).write_text(json.dumps(res, indent=2), encoding="utf-8")


def real(args):
    """From logs with "played" events (written since the overlap feature, with Ghi log thô on): when each
    sentence really started playing, the wait at speaker changes, and what the model says for the same
    sentences: sequential, overlapped, and overlapped with the app's check on new speakers
    (--min-sentences, soniox.OVERLAP_MIN_SENTENCES). The model's delay from the start of synthesis to
    playing is taken from these logs (sentences whose track was idle), not from the calibration: it
    includes the Player and the event queue."""
    c = json.loads(Path(args.calib).read_text(encoding="utf-8"))
    files = sorted(glob.glob(str(Path(args.logs) / "listen-*.jsonl")))
    if args.since:
        files = [f for f in files if Path(f).name >= f"listen-{args.since}"]
    found, n_played, n_files, latency = [], 0, 0, []
    for f in files:
        ev = load(f)
        if not any(e.get("kind") == "played" for e in ev):
            continue
        n_files += 1
        for r in runs(ev):
            sents, _ = sentences(r)
            starts: dict[str, list[tuple]] = {}
            tracks = set()
            for e in r:
                if e.get("kind") == "played" and isinstance(e.get("text"), dict):
                    p = e["text"]
                    starts.setdefault(norm(p.get("text") or ""), []).append(
                        (e["t"] + float(p.get("delay") or 0), p.get("track", 0), float(p.get("tempo") or 1.0)))
                    tracks.add(p.get("track", 0))
                    n_played += 1
            used: dict[str, int] = {}  # each spoken sentence to its "played" start, in order, by its text
            for s in sents:
                k = s["_key"]
                i = used.get(k, 0)
                if k in starts and i < len(starts[k]):
                    s["real_play"], s["real_track"], s["real_tempo"] = starts[k][i]
                    used[k] = i + 1
            free: dict[int, float] = {}
            for s in sents:  # start of synthesis -> playing, when nothing was ahead on its track
                if "real_play" not in s:
                    continue
                if free.get(s["real_track"], -1.0) <= s["t_speak"]:
                    latency.append(s["real_play"] - s["t_speak"])
                dur = c["audio_a"] + c["audio_b"] * s["chars"]
                free[s["real_track"]] = s["real_play"] + dur / s["real_tempo"]
            found.append((sents, "overlap" if tracks - {0} else "sequential"))
    first = statistics.median(latency) if latency else c["first_s"]
    model = Model({**c, "first_s": first}, args.release, args.catch_up)
    waits = {"overlap": [], "sequential": []}
    m_seq, m_ovl, m_guard = [], [], []
    for sents, mode in found:
        simulate(sents, model, args.max_tracks)
        plain = {id(s): s["ovl_play"] for s in sents}
        simulate(sents, model, args.max_tracks, args.min_sentences)
        for p, s in zip(sents, sents[1:]):
            if s["speaker"] != p["speaker"] and "real_play" in s:
                waits[mode].append(s["real_play"] - s["ready"])
                m_seq.append(s["seq_play"] - s["ready"])
                m_ovl.append(plain[id(s)] - s["ready"])
                m_guard.append(s["ovl_play"] - s["ready"])
    res = {"files": n_files, "played_events": n_played,
           "start_to_play_s": {"median": first, "n": len(latency), "calibration_first_audio": c["first_s"]},
           **{f"{m}_changes": len(w) for m, w in waits.items()},
           **{f"{m}_wait_s": {"median": q(w, 0.5), "p90": q(w, 0.9)} for m, w in waits.items() if w},
           "model_for_same_changes_s": {
               "sequential": {"median": q(m_seq, 0.5), "p90": q(m_seq, 0.9)},
               "overlap_no_check": {"median": q(m_ovl, 0.5), "p90": q(m_ovl, 0.9)},
               f"overlap_min_{args.min_sentences}_sentences": {"median": q(m_guard, 0.5), "p90": q(m_guard, 0.9)}}}
    print(json.dumps(res, indent=2))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--logs", default=str(log_dir()))
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("calibrate")
    c.add_argument("--out", required=True)
    c.add_argument("--n", type=int, default=40)
    m = sub.add_parser("measure")
    m.add_argument("--calib", required=True)
    m.add_argument("--catch-up", type=float, default=1.5)
    m.add_argument("--max-tracks", type=int, default=2)
    m.add_argument("--json")
    r = sub.add_parser("real", help="logs with 'played' events: the real wait at speaker changes")
    r.add_argument("--calib", required=True)
    r.add_argument("--catch-up", type=float, default=1.5)
    r.add_argument("--max-tracks", type=int, default=2)
    r.add_argument("--release", type=float, default=0.165, help="worker flush wait (measure reports it)")
    r.add_argument("--since", help="only logs from this stamp on, e.g. 20261129")
    r.add_argument("--min-sentences", type=int, default=2, help="as soniox.OVERLAP_MIN_SENTENCES")
    args = ap.parse_args()
    {"calibrate": calibrate, "measure": measure, "real": real}[args.cmd](args)


if __name__ == "__main__":
    main()

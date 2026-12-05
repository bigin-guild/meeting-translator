"""Golden outputs of mt/audio.py Player (parity tier 4) over the signals and cases in player_cases.json.

A case scripts the queue (`ops`: start, write a signal, end, each on a track), sets the device (rate, channels), the
voice volume, the overlap switch and the pacing, and runs the Player without a device, synchronously, as
tests/pace_test.py does: everything queued, then `_run()`. `time.monotonic` reads 100.0 throughout. Recorded: every
device write (interleaved int16; the frame count of each write), what the echo reference and the recorder got, each
sentence start reported (track, tempo and time as float64 bits) and how many sentences pacing skipped."""
import contextlib
import io
import json
import math
import queue
import threading
from pathlib import Path
from unittest import mock

import numpy as np

from golden import common, tier4
from mt import audio as mt_audio

HERE = Path(__file__).resolve().parent
CASES = HERE / "player_cases.json"
EXPECTED = HERE / "player.json"
AUDIO = HERE / "audio" / "player"
KINDS = ("player",)
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval
CLOCK = 100.0
PACING = ("target_lag", "max_speed", "max_lag")


def _int(v, low: int) -> bool:
    return isinstance(v, int) and not isinstance(v, bool) and v >= low


def _number(v) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def _settings(c: dict) -> tuple[int, int, int, float, int, dict]:
    cid = c.get("id")
    in_rate, rate, ch = c.get("in_rate"), c.get("rate"), c.get("channels")
    if not (_int(in_rate, 1) and _int(rate, 1) and _int(ch, 1)):
        raise ValueError(f"{cid}: in_rate, rate and channels are positive integers")
    gain = c.get("gain", 1.0)
    if not _number(gain):
        raise ValueError(f"{cid}: gain is not a finite number: {gain!r}")
    overlap = c.get("overlap", 0)
    if not _int(overlap, 0) or overlap > 1:
        raise ValueError(f"{cid}: overlap is 0 or 1: {overlap!r}")
    pacing = c.get("pacing", {})
    if not isinstance(pacing, dict) or any(k not in PACING or not _number(v) for k, v in pacing.items()):
        raise ValueError(f"{cid}: pacing takes finite numbers for {PACING}: {pacing!r}")
    pacing = {"target_lag": 0.0, "max_speed": 1.0, "max_lag": 0.0} | {k: float(v) for k, v in pacing.items()}
    return in_rate, rate, ch, float(gain), overlap, pacing


def _ops(c: dict, by_id: dict, made: dict, in_rate: int) -> list[tuple]:
    cid, ops = c.get("id"), c.get("ops")
    if not isinstance(ops, list) or not ops:
        raise ValueError(f"{cid}: ops is a non-empty list")
    out = []
    for op in ops:
        if not isinstance(op, list) or len(op) < 2 or op[0] not in ("start", "write", "end") or not _int(op[1], 0):
            raise ValueError(f"{cid}: an op is [start|write|end, track(, signal)]: {op!r}")
        if op[0] != "write":
            if len(op) != 2:
                raise ValueError(f"{cid}: {op[0]} takes only a track: {op!r}")
            out.append((op[0], op[1], None))
            continue
        if len(op) != 3 or op[2] not in by_id:
            raise ValueError(f"{cid}: write names a known signal: {op!r}")
        sig = by_id[op[2]]
        if sig.get("channels", 1) != 1 or sig["rate"] != in_rate:
            raise ValueError(f"{cid}: signal {op[2]} is not mono at the case's in_rate {in_rate}")
        out.append(("write", op[1], made[op[2]]))
    return out


def _play(in_rate: int, rate: int, ch: int, gain: float, overlap: int, pacing: dict, ops: list) -> dict:
    """A Player as tests/app_test.py's _mix_player builds it, run synchronously on the queued ops."""
    p = object.__new__(mt_audio.Player)
    p.ch, p.in_rate, p.rate = ch, in_rate, rate
    p.rs = mt_audio.Resampler(in_rate, 1, rate)
    writes, echo, rec, played = [], [], [], []
    p.stream = type("S", (), {"write": staticmethod(lambda b: writes.append(np.frombuffer(b, np.int16).copy()))})()

    def add(x, r):
        if r != rate:
            raise ValueError(f"the echo reference was told {r} Hz, not {rate}")
        echo.append(np.asarray(x, np.int16).copy())
    p.echo_ref = type("R", (), {"add": staticmethod(add)})()
    p.recorder = type("W", (), {"write": staticmethod(lambda b: rec.append(np.frombuffer(b, np.int16).copy()))})()
    p.on_played = lambda track, tempo, at: played.append([track, tier4.bits(tempo), tier4.bits(at)])
    p.max_speed, p.max_lag, p.target_lag = pacing["max_speed"], pacing["max_lag"], pacing["target_lag"]
    p.lock, p.queued, p.pending, p.ended, p.q = threading.Lock(), 0, 0, 0, queue.Queue()
    p.overlap, p.gain = bool(overlap), gain
    for kind, track, x in ops:
        if kind == "start":
            p.start_sentence(track)
        elif kind == "end":
            p.end_sentence(track)
        else:
            p.write(x.tobytes(), track)
    p.q.put(None)
    log = io.StringIO()
    with mock.patch.object(mt_audio.time, "monotonic", lambda: CLOCK), contextlib.redirect_stderr(log):
        p._run()
    empty = np.zeros(0, np.int16)
    return {"writes": writes, "out": np.concatenate(writes) if writes else empty,
            "echo": np.concatenate(echo) if echo else empty, "rec": np.concatenate(rec) if rec else empty,
            "played": played, "skipped": log.getvalue().count("skipped a sentence")}


def _run(corpus: dict) -> tuple[dict, dict]:
    by_id, made = tier4.signals(corpus)
    files, cases = {}, []
    for c in corpus["player"]:
        in_rate, rate, ch, gain, overlap, pacing = _settings(c)
        ops = _ops(c, by_id, made, in_rate)
        got = _play(in_rate, rate, ch, gain, overlap, pacing, ops)
        recorded_ops = []
        for (kind, track, x), op in zip(ops, c["ops"]):
            if kind == "write":
                fname = tier4.name(x)
                files[fname] = x
                recorded_ops.append([kind, track, fname, len(x)])
            else:
                recorded_ops.append(op)
        case = {"id": c.get("id"), "in_rate": in_rate, "rate": rate, "channels": ch, "overlap": overlap,
                "gain": repr(gain), "pacing": {k: repr(v) for k, v in pacing.items()}, "ops": recorded_ops,
                "writes": [len(w) // ch for w in got["writes"]], "played": got["played"], "skipped": got["skipped"]}
        for key in ("out", "echo", "rec"):
            fname = tier4.name(got[key])
            files[fname] = got[key]
            case[key], case[f"{key}_len"] = fname, len(got[key])
        cases.append(case)
    return {"source": "mt/audio.py", "player": cases}, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, _ = _run(corpus)
    common.by_id(got["player"], "player")
    return got


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the Player produces now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    """One line per file a case names (its outputs and the signals it writes) that is missing or does not hold its
    samples, and per file no case names."""
    problems, named = [], set()
    for c in expected.get("player", []):
        files = [(key, c[key], c[f"{key}_len"]) for key in ("out", "echo", "rec")]
        files += [(f"ops[{i}]", op[2], op[3]) for i, op in enumerate(c["ops"]) if op[0] == "write"]
        for key, fname, n in files:
            named.add(fname)
            f = folder / fname
            if not f.is_file():
                problems.append(f"player {c['id']}: {key} file {fname} is missing")
                continue
            try:
                samples = tier4.read(f)
            except (KeyError, ValueError):
                samples = None
            if samples is None or len(samples) != n or tier4.name(samples) != fname:
                problems.append(f"player {c['id']}: {key} file {fname} does not hold the recorded samples")
    if folder.is_dir():
        problems += [f"{f.name}: no player case names it" for f in sorted(folder.iterdir()) if f.name not in named]
    return sorted(set(problems))


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    return tier4.size(folder, manifest)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    return tier4.size_problem("player", total, budget)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, files = _run(corpus)
    common.by_id(got["player"], "player")
    return tier4.write("player", got, files, KINDS, baseline, audio, expected, budget)

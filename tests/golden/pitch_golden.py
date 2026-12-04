"""Golden outputs of mt/pitch.py (parity tiers 4 and 1) over the signals and cases in pitch_cases.json.

`frames` (tier 4): f0_frames of a generated int16 signal, kept as a float64 file per case, and sentence_gender's
(gender, rounded median, voiced frames) in the manifest. `tape`: scripts of Tape writes (counting samples) and gets,
each get recorded as runs of consecutive values. `genders`: scripts of Genders.speech / flush / gender / settled on
fictional F0: every stretch measured gives one frame per 20 ms hop (as f0_frames would of that much audio), at its
centre taking the hz of the case's timeline. Signals add `voice` (tests/app_test.py's `_voice_like`) and `rumble`
(test_pitch_gender's noise, numpy's default_rng) to tier4's kinds."""
import json
import math
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import numpy as np

from golden import common, tier4
from golden.stretch_golden import _length, _num
from mt import pitch

HERE = Path(__file__).resolve().parent
CASES = HERE / "pitch_cases.json"
EXPECTED = HERE / "pitch.json"
AUDIO = HERE / "audio" / "pitch"
KINDS = ("frames", "tape", "genders")
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval


def _number(x) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x)


def _int(x) -> bool:
    return isinstance(x, int) and not isinstance(x, bool)


def _signal(sig: dict, made: dict) -> np.ndarray:
    sid, kind = sig.get("id"), sig.get("kind")
    if kind not in ("voice", "rumble"):
        return tier4.signal(sig, made)
    rate = _num(sid, sig, "rate", int)
    if rate <= 0 or sig.get("channels", 1) != 1:
        raise ValueError(f"signal {sid}: a positive rate and one channel")
    n = _length(sid, sig, rate)
    if kind == "voice":
        # _voice_like: a vowel-ish sound at pitch f0, harmonics falling off, a slight vibrato
        f0 = _num(sid, sig, "f0", float)
        t = np.arange(n) / rate
        phase = 2 * np.pi * np.cumsum(f0 * (1 + 0.02 * np.sin(2 * np.pi * 5 * t))) / rate
        x = sum(np.sin(k * phase) / k for k in range(1, 12))
        return (x / np.abs(x).max() * 8000).astype(np.int16) if n else np.zeros(0, dtype=np.int16)
    # test_pitch_gender's rumbling noise: no period, its autocorrelation decays from lag 0
    rng = np.random.default_rng(_num(sid, sig, "seed", int))
    noise = np.cumsum(rng.standard_normal(n))
    noise -= np.convolve(noise, np.ones(400) / 400, "same")
    return (noise / np.abs(noise).max() * 8000).astype(np.int16)


def _signals(corpus: dict) -> tuple[dict, dict]:
    by_id, made = {}, {}
    for s in corpus.get("signals", []):
        if s.get("id") in by_id:
            raise ValueError(f"signal id {s.get('id')!r} repeats")
        by_id[s["id"]] = s
        made[s["id"]] = _signal(s, made)
    return by_id, made


def _frames(corpus: dict, by_id: dict, made: dict, files: dict) -> list:
    cases = []
    for c in corpus["frames"]:
        cid, sid = c.get("id"), c.get("signal")
        if set(c) != {"id", "signal"}:
            raise ValueError(f"frames {cid}: a case is an id and a signal: {sorted(c)}")
        if sid not in by_id:
            raise ValueError(f"frames {cid}: unknown signal {sid!r}")
        if by_id[sid].get("channels", 1) != 1:
            raise ValueError(f"frames {cid}: pitch takes one channel")
        x, rate = made[sid], by_id[sid]["rate"]
        y = np.asarray(pitch.f0_frames(x, rate), dtype=np.float64)
        gender, hz, n = pitch.sentence_gender(x, rate)
        xi, yo = tier4.name(x), tier4.name(y)
        files[xi], files[yo] = x, y
        cases.append({"id": cid, "signal": sid, "rate": rate, "in": xi, "in_len": len(x), "out": yo,
                      "out_len": len(y), "sentence": [gender, hz, n]})
    return cases


def _counting(start: int, n: int) -> bytes:
    return (np.arange(start, start + n) % 65536).astype(np.uint16).view(np.int16).tobytes()


def _runs(x: np.ndarray) -> list:
    """Samples as runs of consecutive values (each one more than the last, wrapping as int16): [first, count]."""
    out = []
    for v in x.tolist():
        if out and (out[-1][0] + out[-1][1] + 32768) % 65536 - 32768 == v:
            out[-1][1] += 1
        else:
            out.append([v, 1])
    return out


def _tape(c: dict) -> dict:
    cid = c.get("id")
    if set(c) != {"id", "keep_s", "rate", "ops"}:
        raise ValueError(f"tape {cid}: id, keep_s, rate and ops: {sorted(c)}")
    if not _number(c["keep_s"]) or not _int(c["rate"]) or c["rate"] <= 0 or int(c["keep_s"] * c["rate"]) < 1:
        raise ValueError(f"tape {cid}: keep_s and rate must keep at least one sample")
    if not isinstance(c["ops"], list) or not c["ops"]:
        raise ValueError(f"tape {cid}: no ops")
    tape = pitch.Tape(keep_s=c["keep_s"], rate=c["rate"])
    ops = []
    for op in c["ops"]:
        if isinstance(op, list) and len(op) == 3 and op[0] == "write" and _int(op[1]) and _int(op[2]) and op[2] >= 0:
            tape.write(_counting(op[1], op[2]))
            ops.append({"op": op, "total": tape.total})
        elif isinstance(op, list) and len(op) == 3 and op[0] == "get" and _number(op[1]) and _number(op[2]):
            ops.append({"op": op, "out": _runs(tape.get(op[1], op[2]))})
        else:
            raise ValueError(f"tape {cid}: unknown op {op!r}")
    return {"id": cid, "keep_s": c["keep_s"], "rate": c["rate"], "ops": ops}


def _fictional(timeline: list, span: tuple) -> list:
    """One frame per 20 ms hop of the span (a 40 ms frame), at its centre, the hz of the first segment holding it."""
    a, b = span
    if b - a < 40:
        return []
    out = []
    for k in range(math.floor((b - a - 40) / 20) + 1):
        t = a + 20 * k + 20
        hz = next((h for s, e, h in timeline if s <= t < e), None)
        if hz is not None:
            out.append(float(hz))
    return out


def _speaker(x) -> bool:
    return isinstance(x, str)


def _genders(c: dict) -> dict:
    cid = c.get("id")
    if set(c) != {"id", "f0", "ops"}:
        raise ValueError(f"genders {cid}: id, f0 and ops: {sorted(c)}")
    timeline = c["f0"]
    if not isinstance(timeline, list) or any(not isinstance(s, list) or len(s) != 3 or not all(map(_number, s))
                                             for s in timeline):
        raise ValueError(f"genders {cid}: f0 is a list of [start_ms, end_ms, hz]")
    if not isinstance(c["ops"], list) or not c["ops"]:
        raise ValueError(f"genders {cid}: no ops")
    expanded = []
    for op in c["ops"]:
        if isinstance(op, list) and len(op) == 5 and op[0] == "words" and _speaker(op[1]) \
                and all(map(_int, op[2:])) and op[4] > 0:
            expanded += [["speech", op[1], t, t + op[4]] for t in range(op[2], op[3], op[4])]
        elif (isinstance(op, list) and len(op) == 4 and op[0] == "speech" and _speaker(op[1])
              and _number(op[2]) and _number(op[3])) or op == ["flush"] \
                or (isinstance(op, list) and len(op) == 2 and op[0] in ("gender", "settled")
                    and (op[1] is None or _speaker(op[1]))):
            expanded.append(op)
        else:
            raise ValueError(f"genders {cid}: unknown op {op!r}")
    tape = SimpleNamespace(rate=pitch.RATE, get=lambda a, b: (a, b))
    with mock.patch.object(pitch, "f0_frames", lambda span, _rate: _fictional(timeline, span)):
        g = pitch.Genders(tape)

        def stats(spk):
            st = g.stats(spk)
            return [st["hz"], st["frames"], st["gender"], g.settled(spk)]
        ops = []
        for op in expanded:
            if op[0] in ("speech", "flush"):
                out = g.speech(*op[1:]) if op[0] == "speech" else g.flush()
                shown = out + ([op[1]] if op[0] == "speech" and op[1] not in out else [])
                ops.append({"op": op, "out": out, "stats": {s: stats(s) for s in shown}})
            elif op[0] == "gender":
                ops.append({"op": op, "out": g.gender(op[1])})
            else:
                ops.append({"op": op, "out": g.settled(op[1])})
        speakers = sorted({op[1] for op in expanded if op[0] == "speech"})
        return {"id": cid, "f0": timeline, "ops": ops, "end": {s: stats(s) for s in speakers}}


def _run(corpus: dict) -> tuple[dict, dict]:
    by_id, made = _signals(corpus)
    files = {}
    got = {"source": "mt/pitch.py", "frames": _frames(corpus, by_id, made, files),
           "tape": [_tape(c) for c in corpus["tape"]], "genders": [_genders(c) for c in corpus["genders"]]}
    for kind in KINDS:
        common.by_id(got[kind], kind)
    return got, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    return _run(corpus)[0]


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the module produces now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    return tier4.file_problems(expected, "frames", ("in", "out"), folder)


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    return tier4.size(folder, manifest)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    return tier4.size_problem("pitch", total, budget)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, files = _run(corpus)
    return tier4.write("pitch", got, files, KINDS, baseline, audio, expected, budget)

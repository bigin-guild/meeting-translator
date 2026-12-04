"""Golden outputs of mt/echo.py (parity tier 4) over the signals and cases in echo_cases.json.

`reference`: scripts of Reference.add (slices of a generated int16 signal at a rate and a time) and Reference.get;
every get's samples go into one float32 file, each add records the run_id after it (or "error" when refused).
`cancel`: fictional scenarios built as tests/app_test.py's test_echo_cancel builds its signals: a "translated voice"
(syllable-shaped noise) written at the device rate, heard in the capture after a fractional delay at a lower level, with
fictional "meeting" speech and noise; playback may start late and pause. Every add and feed is recorded with its time,
and per feed the output length and the `stats` after it; the files hold the voice, the capture, the capture without the
echo (`clean`, when the scenario asks) and the output, with Python's echo removed over the second half (dB). Time is
fixed from outside: time.monotonic is patched while cancel_echo runs."""
import json
import math
from pathlib import Path
from unittest import mock

import numpy as np
import soxr

from golden import common, tier4
from mt import echo

HERE = Path(__file__).resolve().parent
CASES = HERE / "echo_cases.json"
EXPECTED = HERE / "echo.json"
AUDIO = HERE / "audio" / "echo"
KINDS = ("reference", "cancel")
FILES = {"reference": ("in", "out"), "cancel": ("voice", "capture", "clean", "out")}
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval

PARAMS = {"window_s": 0.5, "max_delay_s": 0.9, "taps": 8, "memory": 0.97, "recheck_chunks": 10}
SCENE = {"id", "rate", "seconds", "lead_s", "pauses", "delay", "delay2", "gain", "voice_seed", "meeting_seed",
         "meeting_gain", "noise", "noise_seed", "step", "t0", "params", "clean", "voice_kind"}


def _number(x) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x)


def _int(x) -> bool:
    return isinstance(x, int) and not isinstance(x, bool)


def _reference(c: dict, by_id: dict, made: dict) -> tuple[dict, dict]:
    cid = c.get("id")
    if set(c) - {"id", "seconds", "signal", "ops"}:
        raise ValueError(f"{cid}: unknown fields {sorted(set(c) - {'id', 'seconds', 'signal', 'ops'})}")
    if c.get("signal") not in by_id:
        raise ValueError(f"{cid}: unknown signal {c.get('signal')!r}")
    seconds = c.get("seconds")
    if not _number(seconds) or int(seconds * echo.RATE) <= 0:
        raise ValueError(f"{cid}: seconds must hold at least one sample: {seconds!r}")
    ops = c.get("ops")
    if not isinstance(ops, list) or not ops:
        raise ValueError(f"{cid}: ops is a non-empty list")
    x = made[c["signal"]]
    ref = echo.Reference(seconds)
    recorded, gets = [], []
    for op in ops:
        if (isinstance(op, list) and len(op) == 5 and op[0] == "add" and all(_int(v) for v in op[1:4])
                and _number(op[4]) and op[1] >= 0 and op[2] >= 0 and op[1] + op[2] <= len(x) and op[3] >= 0):
            try:
                ref.add(x[op[1]:op[1] + op[2]], op[3], op[4])
                out = ref.run_id
            except ValueError:
                out = "error"
        elif isinstance(op, list) and len(op) == 3 and op[0] == "get" and _int(op[1]) and _int(op[2]) and op[2] >= 0:
            gets.append(ref.get(op[1], op[2]))
            out = op[2]
        else:
            raise ValueError(f"{cid}: bad op {op!r}")
        recorded.append({"op": op, "out": out})
    y = np.concatenate(gets).astype(np.float32) if gets else np.zeros(0, np.float32)
    xi, yo = tier4.name(x), tier4.name(y)
    return ({"id": cid, "seconds": seconds, "signal": c["signal"], "in": xi, "in_len": len(x), "out": yo,
             "out_len": len(y), "ops": recorded}, {xi: x, yo: y})


def _speechy(n: int, seed: int) -> np.ndarray:
    # test_echo_cancel's noise bursts shaped like syllables
    g = np.random.default_rng(seed)
    env = np.repeat(g.random(n // 1600 + 1) > 0.3, 1600)[:n] * np.sin(np.pi * (np.arange(n) % 1600) / 1600)
    return (g.standard_normal(n) * env * 6000).astype(np.float32)


def _scene(c: dict) -> dict:
    cid = c.get("id")
    if set(c) - SCENE:
        raise ValueError(f"{cid}: unknown fields {sorted(set(c) - SCENE)}")
    for key in ("rate", "step", "voice_seed", "meeting_seed", "noise_seed"):
        if not _int(c.get(key)) or c[key] <= 0:
            raise ValueError(f"{cid}: {key} is a positive integer: {c.get(key)!r}")
    for key in ("seconds", "lead_s", "delay", "gain", "meeting_gain", "noise", "t0"):
        if not _number(c.get(key)) or c[key] < 0:
            raise ValueError(f"{cid}: {key} is a number of at least 0: {c.get(key)!r}")
    if not _number(c.get("delay2", c["delay"])) or c.get("delay2", c["delay"]) < 0:
        raise ValueError(f"{cid}: delay2 is a number of at least 0")
    pauses = c.get("pauses")
    if not isinstance(pauses, list) or any(not isinstance(p, list) or len(p) != 2 or not all(map(_number, p))
                                           or p[0] >= p[1] for p in pauses) or any(
            a[1] > b[0] for a, b in zip(pauses, pauses[1:])):
        raise ValueError(f"{cid}: pauses is a sorted list of disjoint [from_s, to_s]")
    params = c.get("params")
    if (not isinstance(params, dict) or set(params) - set(PARAMS)
            or any(type(v) is not type(PARAMS[k]) or v <= 0 for k, v in params.items())):
        raise ValueError(f"{cid}: params takes {sorted(PARAMS)} with positive values: {params!r}")
    if c.get("voice_kind", "speechy") not in ("speechy", "noise"):
        raise ValueError(f"{cid}: voice_kind is speechy or noise: {c.get('voice_kind')!r}")
    if not isinstance(c.get("clean"), bool):
        raise ValueError(f"{cid}: clean is true or false")
    return PARAMS | params


def _step(coro):
    try:
        coro.send(None)
    except StopIteration as e:
        return e.value
    raise RuntimeError("cancel_echo waited on something")


def _cancel(c: dict) -> tuple[dict, dict]:
    params = _scene(c)
    cid, rate, step, R = c["id"], c["rate"], c["step"], echo.RATE
    n = int(c["seconds"] * R)
    n -= n % step
    if n == 0:
        raise ValueError(f"{cid}: shorter than one step")

    def playing(ts: float) -> bool:
        return ts >= c["lead_s"] and not any(a <= ts < b for a, b in c["pauses"])

    plays = [playing(k * step / R) for k in range(n // step)]
    if c.get("voice_kind", "speechy") == "speechy":
        voice = _speechy(n * rate // R, c["voice_seed"])
    else:  # loud from the first sample, for chunks that come before the voice could be located
        voice = np.random.default_rng(c["voice_seed"]).standard_normal(n * rate // R) * 6000
    voice = np.clip(voice, -32768, 32767).astype(np.int16)
    for k, on in enumerate(plays):
        if not on:
            voice[k * step * rate // R:(k + 1) * step * rate // R] = 0
    voice16 = soxr.resample(voice.astype(np.float32), rate, R)[:n]
    voice16 = np.concatenate([voice16, np.zeros(n - len(voice16), np.float32)])
    t = np.arange(n) / R
    switch = c["pauses"][0][1] if c["pauses"] else math.inf
    heard = np.where(t < switch, np.interp(t - c["delay"], t, voice16, left=0.0),
                     np.interp(t - c.get("delay2", c["delay"]), t, voice16, left=0.0)) * c["gain"]
    meeting = _speechy(n, c["meeting_seed"]) * c["meeting_gain"]
    noise = np.random.default_rng(c["noise_seed"]).standard_normal(n) * c["noise"]
    capture = np.clip(heard + meeting + noise, -32768, 32767).astype(np.int16)
    clean = np.clip(meeting + noise, -32768, 32767).astype(np.int16) if c["clean"] else None

    ops = []
    for k, on in enumerate(plays):
        i = k * step
        if on:
            a, b = i * rate // R, (i + step) * rate // R
            ops.append(["add", a, b - a, c["t0"] + k * step / R])
        ops.append(["feed", i, step, c["t0"] + (k + 1) * step / R])
    ref, clock, st, recorded = echo.Reference(), [0.0], {}, []

    async def source():
        for op in ops:
            if op[0] == "add":
                ref.add(voice[op[1]:op[1] + op[2]], rate, op[3])
                recorded.append({"op": op, "out": ref.run_id})
            else:
                clock[0] = op[3]
                yield capture[op[1]:op[1] + op[2]].tobytes()

    agen = echo.cancel_echo(source(), ref, stats=st, **params)
    outs = []
    with mock.patch.object(echo.time, "monotonic", lambda: clock[0]):
        while True:
            try:
                chunk = _step(agen.__anext__())
            except StopAsyncIteration:
                break
            y = np.frombuffer(chunk, np.int16)
            outs.append(y)
            recorded.append({"op": ops[len(recorded)], "out": [len(y), st.get("offset"),
                                                                    None if "strength" not in st else float(st["strength"])]})
    y = np.concatenate(outs).astype(np.int16)
    files = {tier4.name(voice): voice, tier4.name(capture): capture, tier4.name(y): y}
    case = {"id": cid, "voice_kind": c.get("voice_kind", "speechy"), "rate": rate, "seconds": c["seconds"], "step": step, "lead_s": c["lead_s"],
            "pauses": c["pauses"], "delay": c["delay"], "delay2": c.get("delay2", c["delay"]), "gain": c["gain"],
            "t0": c["t0"], "params": params, "voice": tier4.name(voice), "voice_len": len(voice),
            "capture": tier4.name(capture), "capture_len": len(capture), "clean": None, "clean_len": None,
            "out": tier4.name(y), "out_len": len(y), "removed_db": None, "ops": recorded}
    if clean is not None:
        files[tier4.name(clean)] = clean
        half = slice(len(y) // 2, len(y))

        def db(a):
            return 10 * np.log10(np.mean(a ** 2) + 1e-9)
        removed = (db(capture[half].astype(np.float64) - clean[half])
                   - db(y[half].astype(np.float64) - clean[half]))
        case |= {"clean": tier4.name(clean), "clean_len": len(clean), "removed_db": float(removed)}
    return case, files


def _run(corpus: dict) -> tuple[dict, dict]:
    by_id, made = tier4.signals(corpus)
    files, got = {}, {"source": "mt/echo.py", "reference": [], "cancel": []}
    for c in corpus.get("reference", []):
        case, f = _reference(c, by_id, made)
        got["reference"].append(case)
        files |= f
    for c in corpus.get("cancel", []):
        case, f = _cancel(c)
        got["cancel"].append(case)
        files |= f
    for kind in KINDS:
        common.by_id(got[kind], kind)
    return got, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    return _run(corpus)[0]


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/echo.py produces now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    """One line per file a case names that is missing or does not hold its samples, and per file no case names."""
    problems, named = [], set()
    for kind in KINDS:
        for c in expected.get(kind, []):
            for key in FILES[kind]:
                fname = c[key]
                if fname is None:
                    continue
                named.add(fname)
                f = folder / fname
                if not f.is_file():
                    problems.append(f"{kind} {c['id']}: {key} file {fname} is missing")
                    continue
                try:
                    samples = tier4.read(f)
                except (KeyError, ValueError):
                    samples = None
                if samples is None or len(samples) != c[f"{key}_len"] or tier4.name(samples) != fname:
                    problems.append(f"{kind} {c['id']}: {key} file {fname} does not hold the recorded samples")
    if folder.is_dir():
        problems += [f"{f.name}: no {kind} case names it" for f in sorted(folder.iterdir()) if f.name not in named
                     for kind in KINDS]
    return sorted(problems)


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    return tier4.size(folder, manifest)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    return tier4.size_problem("echo", total, budget)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    got, files = _run(json.loads(CASES.read_text(encoding="utf-8")))
    return tier4.write("echo", got, files, KINDS, baseline, audio, expected, budget)

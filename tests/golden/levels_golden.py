"""Golden outputs of mt/audio.py Gate, VoiceGate and AutoLevel and mt/session.py amplified (parity tier 4) over the
signals and cases in levels_cases.json.

A case cuts its int16 signal into blocks (the `blocks` sizes, repeated) and runs each block through its stages, as
Passthrough and the capture do: the float stages get samples / 32768 as float32; with both gates, AutoLevel learns
only while the VoiceGate is open. Gate reads the clock the case scripts (`dt` seconds before each block, repeated) and
`closed` (one 0/1 per block, repeated). The output file holds every block's output: int16 for amplify, float32 for
VoiceGate and AutoLevel, float64 for Gate (its fade multiplies by a float64 ramp)."""
import json
from pathlib import Path
from unittest import mock

import numpy as np

from golden import common, tier4
from mt import audio as mt_audio, session

HERE = Path(__file__).resolve().parent
CASES = HERE / "levels_cases.json"
EXPECTED = HERE / "levels.json"
AUDIO = HERE / "audio" / "levels"
KINDS = ("levels",)
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval
STAGES = (["gate"], ["voice_gate"], ["auto_level"], ["voice_gate", "auto_level"], ["amplify"])


def _list(cid: str, c: dict, key: str, ok, default=None) -> list:
    v = c.get(key, default)
    if not isinstance(v, list) or not v or not all(ok(x) for x in v):
        raise ValueError(f"{cid}: {key} is not a list of the right values: {v!r}")
    return v


def _number(x) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool) and np.isfinite(x)


def _params(cid: str, c: dict, key: str, allowed: tuple) -> dict:
    p = c.get(key, {})
    if not isinstance(p, dict) or any(k not in allowed or not _number(v) for k, v in p.items()):
        raise ValueError(f"{cid}: {key} takes numbers for {allowed}: {p!r}")
    return {k: float(v) for k, v in p.items()}


def _flag(v) -> bool:
    # 0 or 1, never a JSON boolean: the Rust test reads the flags as integers
    return not isinstance(v, bool) and v in (0, 1)


def _one(c: dict, x: np.ndarray, rate: int) -> tuple[np.ndarray, dict]:
    cid, stages = c["id"], c.get("stages")
    if stages not in STAGES:
        raise ValueError(f"{cid}: stages must be one of {STAGES}: {stages!r}")
    blocks = _list(cid, c, "blocks", lambda n: isinstance(n, int) and not isinstance(n, bool) and n >= 0)
    if not any(blocks):
        raise ValueError(f"{cid}: every block is empty")
    state = {}
    if stages == ["amplify"]:
        gain = c.get("gain")
        if not _number(gain):
            raise ValueError(f"{cid}: gain is not a number: {gain!r}")
        state["gain"] = tier4.bits(gain)

        def chunk_out(chunk):
            async def src():
                yield chunk.tobytes()

            async def run():
                return [y async for y in session.amplified(src(), lambda: float(gain))]
            import asyncio
            return np.frombuffer(asyncio.run(run())[0], dtype=np.int16)
        out = [chunk_out(x[i:i + n]) for i, n in _cut(len(x), blocks)]
        return np.concatenate(out).astype(np.int16), state
    f = x.astype(np.float32) / 32768
    if stages == ["gate"]:
        if 0 in blocks:
            raise ValueError(f"{cid}: the Gate fails on an empty block while it fades (IndexError in Python)")
        closed = _list(cid, c, "closed", _flag)
        dt = _list(cid, c, "dt", lambda v: _number(v) and v >= 0)
        g_params = _params(cid, c, "gate", ("fade_s", "hold_s"))
        now = [1000.0]
        flags = [False]
        with mock.patch.object(mt_audio.time, "monotonic", lambda: now[0]):
            gate = mt_audio.Gate(lambda: flags[0], rate, **g_params)
            out = []
            for k, (i, n) in enumerate(_cut(len(f), blocks)):
                now[0] += dt[k % len(dt)]
                flags[0] = bool(closed[k % len(closed)])
                out.append(np.asarray(gate.apply(f[i:i + n]), dtype=np.float64))
        state["g"] = tier4.bits(gate.g)
        return np.concatenate(out), state
    vg = mt_audio.VoiceGate(rate, **_params(cid, c, "voice_gate", ("below_db", "cut_db", "hold_s", "open_s", "close_s"))) \
        if "voice_gate" in stages else None
    lv = mt_audio.AutoLevel(**_params(cid, c, "auto_level", ("block_s",))) if "auto_level" in stages else None
    learn_pattern = _list(cid, c, "learn", _flag, default=[1])
    out, opened = [], []
    for k, (i, n) in enumerate(_cut(len(f), blocks)):
        y, learn = f[i:i + n], bool(learn_pattern[k % len(learn_pattern)])
        if vg is not None:
            y = vg.apply(y)
            learn = vg.open
            opened.append("1" if vg.open else "0")
        if lv is not None:
            y = lv.apply(y, learn=learn)
        if y.dtype != np.float32:
            raise ValueError(f"{cid}: block {k} came out as {y.dtype}, not float32")
        out.append(y)
    if vg is not None:
        state |= {"open": "".join(opened), "voice_g": tier4.bits(vg.g), "voice": tier4.bits(vg.voice)}
    if lv is not None:
        state |= {"level": tier4.bits(lv.level), "gain": tier4.bits(lv.gain)}
    return np.concatenate(out), state


def _cut(total: int, blocks: list) -> list[tuple[int, int]]:
    """(start, length) of each block, the sizes repeated, the last one cut at the end of the signal."""
    cuts, pos, k = [], 0, 0
    while pos < total:
        n = min(blocks[k % len(blocks)], total - pos)
        cuts.append((pos, n))
        pos, k = pos + n, k + 1
    return cuts


def _run(corpus: dict) -> tuple[dict, dict]:
    by_id, made = tier4.signals(corpus)
    files, cases = {}, []
    for c in corpus["levels"]:
        cid, sid = c.get("id"), c.get("signal")
        if sid not in by_id:
            raise ValueError(f"{cid}: unknown signal {sid!r}")
        if by_id[sid].get("channels", 1) != 1:
            raise ValueError(f"{cid}: the levels take one channel")
        x, rate = made[sid], by_id[sid]["rate"]
        y, state = _one(c, x, rate)
        xi, yo = tier4.name(x), tier4.name(y)
        files[xi], files[yo] = x, y
        case = {k: c[k] for k in ("id", "signal", "stages", "blocks") if k in c}
        for k in ("closed", "dt", "learn", "gate", "voice_gate", "auto_level"):
            if k in c:
                case[k] = c[k]
        if "gain" in c:
            case["gain"] = repr(float(c["gain"]))
        cases.append(case | {"rate": rate, "in": xi, "in_len": len(x), "out": yo, "out_len": len(y), "state": state})
    return {"source": "mt/audio.py", "levels": cases}, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, _ = _run(corpus)
    common.by_id(got["levels"], "levels")
    return got


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the modules produce now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    return tier4.file_problems(expected, "levels", ("in", "out"), folder)


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    return tier4.size(folder, manifest)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    return tier4.size_problem("levels", total, budget)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, files = _run(corpus)
    common.by_id(got["levels"], "levels")
    return tier4.write("levels", got, files, KINDS, baseline, audio, expected, budget)


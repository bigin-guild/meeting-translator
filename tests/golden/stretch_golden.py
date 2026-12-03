"""Golden outputs of mt/pace.py stretch() (parity tier 4: audio samples) over the signals and cases in stretch_cases.json.

Samples are raw little-endian int16 files in tests/golden/audio/stretch/, named by the first 16 hex digits of their
SHA-256, so cases that share audio share a file. stretch.json maps each case to its input and output file, the rate,
the tempo (repr plus its IEEE 754 bits) and both lengths; the Rust test reads the same files."""
import hashlib
import json
import math
from pathlib import Path

import numpy as np

from golden import common
from mt.pace import stretch

HERE = Path(__file__).resolve().parent
CASES = HERE / "stretch_cases.json"
EXPECTED = HERE / "stretch.json"
AUDIO = HERE / "audio" / "stretch"
KINDS = ("stretch",)
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval


def _num(sid: str, sig: dict, key: str, kind=(int, float)):
    v = sig.get(key)
    if not isinstance(v, kind) or isinstance(v, bool):
        raise ValueError(f"signal {sid}: {key} is not a number: {v!r}")
    if isinstance(v, float) and not math.isfinite(v):
        raise ValueError(f"signal {sid}: {key} is not finite: {v!r}")
    return v


def _length(sid: str, sig: dict, rate: int) -> int:
    if ("seconds" in sig) == ("samples" in sig):
        raise ValueError(f"signal {sid}: give `seconds` or `samples`")
    n = _num(sid, sig, "samples", int) if "samples" in sig else int(rate * _num(sid, sig, "seconds"))
    if n < 0:
        raise ValueError(f"signal {sid}: a negative length")
    return n


def _lcg(seed: int, n: int, amp: int) -> np.ndarray:
    # a 32-bit LCG, so that the input never depends on numpy's generators
    out, state = np.empty(n, dtype=np.int16), seed & 0xFFFFFFFF
    for i in range(n):
        state = (1664525 * state + 1013904223) & 0xFFFFFFFF
        out[i] = (state >> 8) % (2 * amp + 1) - amp
    return out


def signal(sig: dict) -> np.ndarray:
    sid, kind = sig.get("id"), sig.get("kind")
    rate = _num(sid, sig, "rate", int)
    if rate <= 0:
        raise ValueError(f"signal {sid}: rate must be positive")
    n = _length(sid, sig, rate)
    t = np.arange(n) / rate
    if kind == "tone":
        # the formula of tests/pace_test.py's tone(), clipped so an amp past int16 reaches both extremes
        y = _num(sid, sig, "amp") * np.sin(2 * np.pi * _num(sid, sig, "hz") * t)
        return np.clip(y, -32768, 32767).astype(np.int16)
    if kind == "harmonics":
        hz, amps = _num(sid, sig, "hz"), sig.get("amps")
        if not isinstance(amps, list) or not amps:
            raise ValueError(f"signal {sid}: amps is a list of numbers")
        y = np.zeros(n)
        for i, a in enumerate(amps):
            y += _num(sid, {"a": a}, "a") * np.sin(2 * np.pi * hz * (i + 1) * t)
        return np.clip(y, -32768, 32767).astype(np.int16)
    if kind == "noise":
        amp = _num(sid, sig, "amp", int)
        if not 0 < amp <= 32767:
            raise ValueError(f"signal {sid}: noise amp must be 1..32767")
        return _lcg(_num(sid, sig, "seed", int), n, amp)
    if kind == "silence":
        return np.zeros(n, dtype=np.int16)
    if kind == "gaps":
        on, off = _num(sid, sig, "on"), _num(sid, sig, "off")
        if on <= 0 or off < 0:
            raise ValueError(f"signal {sid}: gaps need on > 0 and off >= 0")
        tone = _num(sid, sig, "amp") * np.sin(2 * np.pi * _num(sid, sig, "hz") * t)
        return np.clip(np.where(np.mod(t, on + off) < on, tone, 0.0), -32768, 32767).astype(np.int16)
    if kind == "square":
        half = _num(sid, sig, "half", int)
        if half <= 0:
            raise ValueError(f"signal {sid}: half must be positive")
        return np.where((np.arange(n) // half) % 2 == 0, 32767, -32768).astype(np.int16)
    raise ValueError(f"signal {sid}: unknown kind {kind!r}")


def name(samples: np.ndarray) -> str:
    return hashlib.sha256(samples.astype("<i2").tobytes()).hexdigest()[:16] + ".i16"


def bits(x: float) -> str:
    import struct
    return f"{struct.unpack('<Q', struct.pack('<d', x))[0]:016x}"


def _run(corpus: dict) -> tuple[dict, dict]:
    signals = {s["id"]: s for s in corpus["signals"]}
    if len(signals) != len(corpus["signals"]):
        raise ValueError("a signal id repeats")
    made, files, cases = {}, {}, []
    for c in corpus["stretch"]:
        cid, sid, tempo = c.get("id"), c.get("signal"), c.get("tempo")
        if sid not in signals:
            raise ValueError(f"{cid}: unknown signal {sid!r}")
        if not isinstance(tempo, (int, float)) or isinstance(tempo, bool) or not math.isfinite(tempo) or tempo <= 0:
            raise ValueError(f"{cid}: tempo is not a positive number: {tempo!r}")
        if sid not in made:
            made[sid] = signal(signals[sid])
        x, rate = made[sid], signals[sid]["rate"]
        y = np.asarray(stretch(x, float(tempo), rate), dtype=np.int16)
        xi, yo = name(x), name(y)
        files[xi], files[yo] = x, y
        cases.append({"id": cid, "signal": sid, "rate": rate, "tempo": repr(float(tempo)),
                      "tempo_bits": bits(float(tempo)), "in": xi, "in_len": len(x), "out": yo, "out_len": len(y)})
    return {"source": "mt/pace.py", "stretch": cases}, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, _ = _run(corpus)
    common.by_id(got["stretch"], "stretch")  # raises on a repeated id, which diff's id map would otherwise collapse
    return got


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/pace.py produces now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    """One line per audio file a case names that is missing or whose content is not its name, and per file no case names."""
    problems, named = [], set()
    for c in expected.get("stretch", []):
        for key in ("in", "out"):
            f = folder / c[key]
            named.add(c[key])
            if not f.is_file():
                problems.append(f"stretch {c['id']}: {key} file {c[key]} is missing")
                continue
            data = f.read_bytes()
            if len(data) != 2 * c[f"{key}_len"] or name(np.frombuffer(data, dtype="<i2")) != c[key]:
                problems.append(f"stretch {c['id']}: {key} file {c[key]} does not hold the recorded samples")
    if folder.is_dir():
        problems += [f"{f.name}: no stretch case names it" for f in sorted(folder.iterdir()) if f.name not in named]
    return sorted(problems)


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    files = list(folder.iterdir()) if folder.is_dir() else []
    return sum(f.stat().st_size for f in files) + (manifest.stat().st_size if manifest.exists() else 0)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    if total > budget:
        return f"tier-4 stretch golden takes {total} bytes, over the {budget}-byte budget: ask before growing it"
    return None


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    """Rewrites the manifest and the audio files, or nothing when they would exceed the size budget."""
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, files = _run(corpus)
    common.by_id(got["stretch"], "stretch")
    existing = json.loads(expected.read_text(encoding="utf-8")) if expected.exists() else None
    data = json.dumps(common.regenerate(existing, baseline, got, KINDS), ensure_ascii=False, indent=1) + "\n"
    problem = size_problem(len(data.encode("utf-8")) + sum(2 * len(x) for x in files.values()), budget)
    if problem:
        raise ValueError(problem)
    audio.mkdir(parents=True, exist_ok=True)
    for fname, samples in files.items():
        (audio / fname).write_bytes(samples.astype("<i2").tobytes())
    expected.write_text(data, encoding="utf-8", newline="\n")
    for f in audio.iterdir():
        if f.is_file() and f.name not in files:
            f.unlink()
    return expected

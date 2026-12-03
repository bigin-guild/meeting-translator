"""Golden outputs of mt/audio.py Resampler (parity tier 4) over the signals and cases in resample_cases.json.

Each case feeds its signal to one Resampler in chunks of raw samples (the `chunks` sizes, repeated), then flushes it,
and records the output length of every call and all the output in one int16 file under tests/golden/audio/resample/."""
import json
from pathlib import Path

import numpy as np

from golden import common, tier4
from mt.audio import Resampler

HERE = Path(__file__).resolve().parent
CASES = HERE / "resample_cases.json"
EXPECTED = HERE / "resample.json"
AUDIO = HERE / "audio" / "resample"
KINDS = ("resample",)
BUDGET = 512 * 1024  # bytes for AUDIO plus EXPECTED; growing it needs the product lead's approval


def _rate(cid: str, c: dict, key: str) -> int:
    v = c.get(key)
    if not isinstance(v, int) or isinstance(v, bool) or v <= 0:
        raise ValueError(f"{cid}: {key} is not a positive integer: {v!r}")
    return v


def _chunks(cid: str, c: dict) -> list[int]:
    chunks = c.get("chunks")
    if (not isinstance(chunks, list) or not chunks or any(not isinstance(n, int) or isinstance(n, bool) or n < 0
                                                          for n in chunks) or not any(chunks)):
        raise ValueError(f"{cid}: chunks is a list of sample counts, not all 0: {chunks!r}")
    return chunks


def _run(corpus: dict) -> tuple[dict, dict]:
    by_id, made = tier4.signals(corpus)
    files, cases = {}, []
    for c in corpus["resample"]:
        cid, sid = c.get("id"), c.get("signal")
        if sid not in by_id:
            raise ValueError(f"{cid}: unknown signal {sid!r}")
        in_rate, out_rate = _rate(cid, by_id[sid], "rate"), _rate(cid, c, "out_rate")
        channels = by_id[sid].get("channels", 1)
        chunks = _chunks(cid, c)
        x = made[sid]
        rs = Resampler(in_rate, channels, out_rate)
        lens, out, pos, i = [], [], 0, 0
        while pos < len(x):
            n = chunks[i % len(chunks)]
            y = np.frombuffer(rs.process(x[pos:pos + n].tobytes()), dtype=np.int16)
            lens.append(len(y))
            out.append(y)
            pos, i = pos + n, i + 1
        y = np.frombuffer(rs.flush(), dtype=np.int16)
        lens.append(len(y))
        out.append(y)
        y = np.concatenate(out).astype(np.int16)
        xi, yo = tier4.name(x), tier4.name(y)
        files[xi], files[yo] = x, y
        cases.append({"id": cid, "signal": sid, "in_rate": in_rate, "channels": channels, "out_rate": out_rate,
                      "chunks": chunks, "in": xi, "in_len": len(x), "out": yo, "out_len": len(y), "lens": lens})
    return {"source": "mt/audio.py", "resample": cases}, files


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, _ = _run(corpus)
    common.by_id(got["resample"], "resample")
    return got


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/audio.py produces now."""
    return common.diff(expected, got, KINDS)


def file_problems(expected: dict, folder: Path = AUDIO) -> list[str]:
    return tier4.file_problems(expected, "resample", ("in", "out"), folder)


def size(folder: Path = AUDIO, manifest: Path = EXPECTED) -> int:
    return tier4.size(folder, manifest)


def size_problem(total: int, budget: int = BUDGET) -> str | None:
    return tier4.size_problem("resample", total, budget)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str, *, audio: Path = AUDIO, expected: Path = EXPECTED, budget: int = BUDGET) -> Path:
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    got, files = _run(corpus)
    common.by_id(got["resample"], "resample")
    return tier4.write("resample", got, files, KINDS, baseline, audio, expected, budget)

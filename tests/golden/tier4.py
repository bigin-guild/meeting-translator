"""What the tier-4 golden modules of mt/audio.py share: generated signals, sample files named by their content, and
the checks that every file a case names is there and holds its samples."""
import hashlib
import json
from pathlib import Path

import numpy as np

from golden import common
from golden.stretch_golden import _num, _length, signal as base_signal

SUFFIX = {"<i2": "i16", "<f4": "f32", "<f8": "f64"}
DTYPE = {v: k for k, v in SUFFIX.items()}


def name(samples: np.ndarray) -> str:
    """The first 16 hex digits of the SHA-256 of the little-endian bytes, and the sample type as the suffix."""
    dt = np.dtype(samples.dtype).newbyteorder("<").str
    if dt not in SUFFIX:
        raise ValueError(f"no file type for samples of {samples.dtype}")
    return hashlib.sha256(samples.astype(dt).tobytes()).hexdigest()[:16] + "." + SUFFIX[dt]


def read(path: Path) -> np.ndarray:
    return np.frombuffer(path.read_bytes(), dtype=DTYPE[path.suffix[1:]])


def _syllables(sid: str, sig: dict, rate: int) -> np.ndarray:
    # tests/app_test.py's voice: a 180 Hz tone at a 3 Hz syllable rate, scaled to an RMS of `db` dBFS
    n = _length(sid, sig, rate)
    if n == 0:
        raise ValueError(f"signal {sid}: syllables need samples")
    t = np.arange(n) / rate
    v = np.sin(2 * np.pi * _num(sid, sig, "hz") * t) * (0.6 + 0.4 * np.sin(2 * np.pi * 3 * t))
    v = v * 10 ** (_num(sid, sig, "db") / 20) / np.sqrt(np.mean(v ** 2)) * 32768
    return np.clip(v, -32768, 32767).astype(np.int16)


def signal(sig: dict, made: dict) -> np.ndarray:
    """The int16 samples of one signal; `made` holds the signals already built, which concat and sum refer to."""
    sid, kind = sig.get("id"), sig.get("kind")
    rate = _num(sid, sig, "rate", int)
    if rate <= 0:
        raise ValueError(f"signal {sid}: rate must be positive")
    channels = sig.get("channels", 1)
    if kind in ("concat", "sum", "interleave"):
        parts = sig.get("parts")
        if not isinstance(parts, list) or not parts or any(p not in made for p in parts):
            raise ValueError(f"signal {sid}: parts must name signals listed before it")
        xs = [made[p] for p in parts]
        if kind == "concat":
            return np.concatenate(xs)
        if len({len(x) for x in xs}) != 1:
            raise ValueError(f"signal {sid}: {kind} parts differ in length")
        if kind == "sum":
            return np.clip(np.sum([x.astype(np.int32) for x in xs], axis=0), -32768, 32767).astype(np.int16)
        if channels != len(parts):
            raise ValueError(f"signal {sid}: channels must be the number of parts")
        return np.stack(xs, axis=1).reshape(-1)
    if channels != 1:
        raise ValueError(f"signal {sid}: only interleave makes more than one channel")
    if kind == "syllables":
        return _syllables(sid, sig, rate)
    if kind == "const":
        value = _num(sid, sig, "value", int)
        if not -32768 <= value <= 32767:
            raise ValueError(f"signal {sid}: value is not an int16")
        return np.full(_length(sid, sig, rate), value, dtype=np.int16)
    if kind == "clicks":
        every, value = _num(sid, sig, "every", int), _num(sid, sig, "value", int)
        if every <= 0 or not -32768 <= value <= 32767:
            raise ValueError(f"signal {sid}: clicks need every > 0 and an int16 value")
        x = np.zeros(_length(sid, sig, rate), dtype=np.int16)
        x[::every] = value
        return x
    if kind == "bang":
        # tests/app_test.py's knock and cough: a square wave at amp
        n = _length(sid, sig, rate)
        return (_num(sid, sig, "amp") * np.sign(np.sin(np.arange(n) * 0.3)) * 32768).astype(np.int16)
    return base_signal(sig)


def signals(corpus: dict) -> tuple[dict, dict]:
    """(signal by id, samples by id), built in corpus order."""
    by_id, made = {}, {}
    for s in corpus.get("signals", []):
        if s.get("id") in by_id:
            raise ValueError(f"signal id {s.get('id')!r} repeats")
        by_id[s["id"]] = s
        made[s["id"]] = signal(s, made)
    return by_id, made


def bits(x: float) -> str:
    import struct
    return f"{struct.unpack('<Q', struct.pack('<d', float(x)))[0]:016x}"


def file_problems(expected: dict, kind: str, keys: tuple, folder: Path) -> list[str]:
    """One line per file a case names that is missing or does not hold its samples, and per file no case names."""
    problems, named = [], set()
    for c in expected.get(kind, []):
        for key in keys:
            fname = c[key]
            named.add(fname)
            f = folder / fname
            if not f.is_file():
                problems.append(f"{kind} {c['id']}: {key} file {fname} is missing")
                continue
            try:
                samples = read(f)
            except (KeyError, ValueError):
                problems.append(f"{kind} {c['id']}: {key} file {fname} does not hold the recorded samples")
                continue
            if len(samples) != c[f"{key}_len"] or name(samples) != fname:
                problems.append(f"{kind} {c['id']}: {key} file {fname} does not hold the recorded samples")
    if folder.is_dir():
        problems += [f"{f.name}: no {kind} case names it" for f in sorted(folder.iterdir()) if f.name not in named]
    return sorted(problems)


def size(folder: Path, manifest: Path) -> int:
    files = list(folder.iterdir()) if folder.is_dir() else []
    return sum(f.stat().st_size for f in files) + (manifest.stat().st_size if manifest.exists() else 0)


def size_problem(module: str, total: int, budget: int) -> str | None:
    if total > budget:
        return f"tier-4 {module} golden takes {total} bytes, over the {budget}-byte budget: ask before growing it"
    return None


def write(module: str, got: dict, files: dict, kinds: tuple, baseline: str, audio: Path, expected: Path,
          budget: int) -> Path:
    """Rewrites the manifest and the sample files, or nothing when they would exceed the size budget."""
    existing = json.loads(expected.read_text(encoding="utf-8")) if expected.exists() else None
    data = json.dumps(common.regenerate(existing, baseline, got, kinds), ensure_ascii=False, indent=1) + "\n"
    problem = size_problem(module, len(data.encode("utf-8")) + sum(x.nbytes for x in files.values()), budget)
    if problem:
        raise ValueError(problem)
    audio.mkdir(parents=True, exist_ok=True)
    for fname, samples in files.items():
        (audio / fname).write_bytes(samples.astype(DTYPE[fname.rsplit(".", 1)[1]]).tobytes())
    expected.write_text(data, encoding="utf-8", newline="\n")
    for f in audio.iterdir():
        if f.is_file() and f.name not in files:
            f.unlink()
    return expected

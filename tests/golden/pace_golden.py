"""Golden outputs of mt/pace.py decide() over the grid and the named cases in pace_cases.json.

Each case records its six arguments as Python writes them (`repr`, so "nan", "inf" and "-0.0" survive JSON) and the
result as `repr` plus the IEEE 754 bits as 16 hex digits, which the Rust test compares exactly. A result Python
returns as an int (an int `max_speed` that caps the speed) is recorded as that number's float."""
import itertools
import json
import struct
from pathlib import Path

from golden import common
from mt.pace import decide

HERE = Path(__file__).resolve().parent
CASES = HERE / "pace_cases.json"
EXPECTED = HERE / "pace.json"
KINDS = ("decide",)
ARGS = ("sentence_s", "backlog_s", "newer", "target_lag", "max_speed", "max_lag")


def bits(x: float) -> str:
    return f"{struct.unpack('<Q', struct.pack('<d', x))[0]:016x}"


def _arg(name: str, v):
    if name == "newer":
        if not isinstance(v, int) or isinstance(v, bool) or v < 0:
            raise ValueError(f"newer is a count of queued sentences, not {v!r}")
        return v
    if isinstance(v, str):
        return float(v)
    if not isinstance(v, (int, float)) or isinstance(v, bool):
        raise ValueError(f"{name} is not a number: {v!r}")
    if isinstance(v, int) and abs(v) > 2**53:
        raise ValueError(f"{name}: {v} is not exact as a float, so its recorded repr would not be what Python ran on")
    return v


def _case(cid: str, given: list) -> dict:
    if len(given) != len(ARGS):
        raise ValueError(f"{cid}: give the {len(ARGS)} arguments {', '.join(ARGS)}")
    s, b, n, t, v, m = (_arg(name, x) for name, x in zip(ARGS, given))
    out = decide(s, b, n, target_lag=t, max_speed=v, max_lag=m)
    recorded = [n if name == "newer" else repr(float(x)) for name, x in zip(ARGS, (s, b, n, t, v, m))]
    if out is None:
        return {"id": cid, "in": recorded, "out": None, "bits": None}
    return {"id": cid, "in": recorded, "out": repr(float(out)), "bits": bits(float(out))}


def grid_cases(grid: dict) -> list[tuple[str, list]]:
    if set(grid) != set(ARGS):
        raise ValueError(f"the grid needs exactly the axes {', '.join(ARGS)}")
    axes = [grid[name] for name in ARGS]
    out = []
    for values in itertools.product(*axes):
        cid = "grid " + " ".join(f"{name}={x!r}" for name, x in zip(ARGS, values))
        out.append((cid, list(values)))
    return out


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    given = grid_cases(corpus["grid"]) + [(c["id"], c["in"]) for c in corpus["decide"]]
    out = {"source": "mt/pace.py", "decide": [_case(cid, args) for cid, args in given]}
    common.by_id(out["decide"], "decide")  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/pace.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

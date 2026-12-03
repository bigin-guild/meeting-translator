"""What every golden module shares: case ids, the drift report, and the rule that a recorded baseline only grows."""
import json
from pathlib import Path


def by_id(cases: list, kind: str) -> dict:
    seen = {}
    for c in cases:
        if c["id"] in seen:
            raise ValueError(f"{kind}: case id {c['id']!r} repeats")
        seen[c["id"]] = c
    return seen


def first_difference(want: dict, have: dict) -> str:
    if "ops" in want and "ops" in have:
        for n, (w, h) in enumerate(zip(want["ops"], have["ops"])):
            if w != h:
                return (f"step {n}: golden {json.dumps(w, ensure_ascii=False)}"
                        f" != now {json.dumps(h, ensure_ascii=False)}")
        if len(want["ops"]) != len(have["ops"]):
            return f"golden has {len(want['ops'])} steps, now {len(have['ops'])}"
    return f"golden {json.dumps(want, ensure_ascii=False)} != now {json.dumps(have, ensure_ascii=False)}"


def diff(expected: dict, got: dict, kinds: tuple) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the module produces now."""
    problems = []
    for kind in kinds:
        want = by_id(expected.get(kind, []), kind)
        have = by_id(got[kind], kind)
        for cid in want.keys() | have.keys():
            if cid not in have:
                problems.append(f"{kind} {cid}: in the golden file, not in the corpus")
            elif cid not in want:
                problems.append(f"{kind} {cid}: not in the golden file")
            elif want[cid] != have[cid]:
                problems.append(f"{kind} {cid}: {first_difference(want[cid], have[cid])}")
    return sorted(problems)


def regenerate(existing: dict | None, baseline: str, got: dict, kinds: tuple) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    if existing is not None and existing.get("baseline") == baseline:
        moved = [p for p in diff(existing, got, kinds) if not p.endswith(": not in the golden file")]
        if moved:
            raise ValueError(f"recorded outputs move under baseline {baseline!r}; give a new label:\n"
                             + "\n".join(moved[:20]))
    return {"source": got["source"], "baseline": baseline} | {k: got[k] for k in kinds}


def write(path: Path, baseline: str, regenerate_fn) -> Path:
    existing = json.loads(path.read_text(encoding="utf-8")) if path.exists() else None
    data = json.dumps(regenerate_fn(existing, baseline), ensure_ascii=False, indent=1) + "\n"
    path.write_text(data, encoding="utf-8", newline="\n")
    return path

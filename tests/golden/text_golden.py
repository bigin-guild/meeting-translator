"""Golden outputs of mt/text.py over the fictional corpus in text_cases.json."""
import json
from pathlib import Path

from mt.text import SentenceBuffer, split_sentences, words

HERE = Path(__file__).resolve().parent
CASES = HERE / "text_cases.json"
EXPECTED = HERE / "text.json"
SHORT = 80  # char-by-char feeds only for texts up to this length, to keep the golden file small
NARROW = 40
KINDS = ("words", "split_sentences", "sentence_buffer")


def _run(case_id: str, max_chars: int, ops: list) -> dict:
    buf = SentenceBuffer(max_chars)
    steps = []
    for op in ops:
        if op[0] == "push":
            steps.append({"op": "push", "in": op[1], "out": buf.push(op[1])})
        elif op[0] == "at_sentence_end":
            steps.append({"op": "at_sentence_end", "out": buf.at_sentence_end()})
        elif op[0] == "flush":
            steps.append({"op": "flush", "out": buf.flush()})
        else:
            raise ValueError(f"{case_id}: unknown op {op[0]!r}")
        steps[-1]["pending"] = buf.pending
    return {"id": case_id, "max_chars": max_chars, "ops": steps}


def _feed(chunks: list[str], check_end: bool) -> list:
    ops = []
    for c in chunks:
        ops.append(["push", c])
        if check_end:
            ops.append(["at_sentence_end"])
    return ops + [["flush"]]


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/text.py"} | {k: [] for k in KINDS}
    for item in corpus["texts"]:
        cid, text = item["id"], item["text"]
        out["words"].append({"id": cid, "in": text, "out": words(text)})
        out["split_sentences"].append({"id": cid, "in": text, "out": split_sentences(text)})
        out["sentence_buffer"].append(_run(f"{cid}/whole", 220, _feed([text], True)))
        out["sentence_buffer"].append(_run(f"{cid}/words", 220, _feed(words(text), True)))
        out["sentence_buffer"].append(_run(f"{cid}/words-max{NARROW}", NARROW, _feed(words(text), False)))
        if len(text) <= SHORT:
            out["sentence_buffer"].append(_run(f"{cid}/chars", 220, _feed(list(text), True)))
    for script in corpus["buffer_scripts"]:
        if not script["ops"]:
            raise ValueError(f"{script['id']}: a buffer script with no ops checks nothing")
        out["sentence_buffer"].append(_run(script["id"], script["max_chars"], script["ops"]))
    for kind in KINDS:
        _by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def _by_id(cases: list, kind: str) -> dict:
    seen = {}
    for c in cases:
        if c["id"] in seen:
            raise ValueError(f"{kind}: case id {c['id']!r} repeats")
        seen[c["id"]] = c
    return seen


def _first_difference(want: dict, have: dict) -> str:
    if "ops" in want and "ops" in have:
        for n, (w, h) in enumerate(zip(want["ops"], have["ops"])):
            if w != h:
                return (f"step {n}: golden {json.dumps(w, ensure_ascii=False)}"
                        f" != now {json.dumps(h, ensure_ascii=False)}")
        if len(want["ops"]) != len(have["ops"]):
            return f"golden has {len(want['ops'])} steps, now {len(have['ops'])}"
    return f"golden {json.dumps(want, ensure_ascii=False)} != now {json.dumps(have, ensure_ascii=False)}"


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/text.py produces now."""
    problems = []
    for kind in KINDS:
        want = _by_id(expected.get(kind, []), kind)
        have = _by_id(got[kind], kind)
        for cid in want.keys() | have.keys():
            if cid not in have:
                problems.append(f"{kind} {cid}: in the golden file, not in the corpus")
            elif cid not in want:
                problems.append(f"{kind} {cid}: not in the golden file")
            elif want[cid] != have[cid]:
                problems.append(f"{kind} {cid}: {_first_difference(want[cid], have[cid])}")
    return sorted(problems)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    got = build(corpus)
    if existing is not None and existing.get("baseline") == baseline:
        moved = [p for p in diff(existing, got) if not p.endswith(": not in the golden file")]
        if moved:
            raise ValueError(f"recorded outputs move under baseline {baseline!r}; give a new label:\n"
                             + "\n".join(moved[:20]))
    return {"source": got["source"], "baseline": baseline} | {k: got[k] for k in KINDS}


def write(baseline: str) -> Path:
    existing = json.loads(EXPECTED.read_text(encoding="utf-8")) if EXPECTED.exists() else None
    data = json.dumps(regenerate(existing, baseline), ensure_ascii=False, indent=1) + "\n"
    EXPECTED.write_text(data, encoding="utf-8", newline="\n")
    return EXPECTED

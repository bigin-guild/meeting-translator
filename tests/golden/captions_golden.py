"""Golden outputs of mt/captions.py: fictional event scripts from captions_cases.json fed to `Captions` and `Paragraphs`
of one direction or two, with a clock fixed from outside the module, and what each model shows after every step."""
import json
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from golden import common
from mt import captions
from mt.fillers import live

HERE = Path(__file__).resolve().parent
CASES = HERE / "captions_cases.json"
EXPECTED = HERE / "captions.json"
KINDS = ("speaker_name", "scripts")
DIRECTIONS = ("listen", "speak")
METHODS = ("new_connection", "clear")
TEXT_KINDS = {"src", "dst", "same", "src_partial", "dst_partial", "same_partial", "speaker", "dst_speaker", "language",
              "error", "same_echo", "echo", "warning"}
EMPTY_KINDS = {"endpoint", "fin", "connect"}
T0, STEP = 100.0, 0.25  # step n happens at T0 + n * STEP seconds (exact in binary)


def _line(ln: captions.Line) -> list:
    return [ln.src, ln.dst, ln.live, ln.src_at, ln.dst_at, ln.speaker, live(ln.dst)]


def _captions(c: captions.Captions, changed) -> dict:
    keep = c.pairs.maxlen
    return {"changed": changed, "all": [_line(ln) for ln in c.lines(keep)],
            "final": [_line(ln) for ln in c.lines(keep, partials=False)], "now": [_line(ln) for ln in c.lines(0)],
            "total": [c.total("src"), c.total("dst")], "same_tail": c.same_tail(), "hearing": c.hearing(),
            "empty": [c.empty(), c.empty(partials=False)], "labelled": c.labelled(), "speaker": c.speaker,
            "updated": c.updated}


def _para(p: captions.Paragraph) -> list:
    return [p.speaker, p.src, p.dst, p.done, live(p.dst.strip())]


def _paragraphs(ps: captions.Paragraphs, changed) -> dict:
    waiting = None
    if ps.waiting is not None:
        at = next((n for n, p in enumerate(ps.paras) if p is ps.waiting), None)
        waiting = [at] + _para(ps.waiting)
    return {"changed": changed, "paras": [_para(p) for p in ps.paras], "src_part": ps.src_part,
            "same_part": ps.same_part, "labelled": ps.labelled(), "empty": ps.empty(), "speaker": ps.speaker,
            "waiting": waiting, "updated": ps.updated}


def _event_line(cid: str, n: int, kind: str, payload, now: float) -> str:
    """The op as one line of the event log (`mt_core::events::LogRecord`), which is how the Rust test reads it back."""
    if kind in TEXT_KINDS:
        ok = isinstance(payload, str)
    elif kind in EMPTY_KINDS:
        ok = payload == ""
    elif kind == "pause":
        ok = isinstance(payload, (int, float)) and not isinstance(payload, bool)
    else:
        raise ValueError(f"{cid} step {n}: unknown op {kind!r}")
    if not ok:
        raise ValueError(f"{cid} step {n}: {kind} cannot carry {payload!r}")
    return json.dumps({"t": now, "kind": kind, "text": payload}, ensure_ascii=False)


def _script(script: dict) -> dict:
    cid, keep = script["id"], script.get("keep", 12)
    if not script["ops"]:
        raise ValueError(f"{cid}: a script with no ops checks nothing")
    if not isinstance(keep, int) or isinstance(keep, bool) or keep < 0:
        raise ValueError(f"{cid}: keep must be a count, got {keep!r}")
    models = {d: (captions.Captions(keep), captions.Paragraphs()) for d in DIRECTIONS}
    clock = [0.0]
    out = []
    with mock.patch.object(captions, "time", SimpleNamespace(monotonic=lambda: clock[0])):
        for n, op in enumerate(script["ops"]):
            if len(op) not in (2, 3) or (len(op) == 3 and op[2] not in DIRECTIONS):
                raise ValueError(f"{cid} step {n}: an op is [kind, payload] or [kind, payload, direction], got {op!r}")
            kind, payload = op[0], op[1]
            direction = op[2] if len(op) == 3 else "listen"
            c, ps = models[direction]
            clock[0] = now = T0 + n * STEP
            step = {"dir": direction, "kind": kind, "now": now}
            if kind in METHODS:
                if payload is not None:
                    raise ValueError(f"{cid} step {n}: {kind} takes no payload")
                getattr(c, kind)()
                getattr(ps, kind)()
                changed = [None, None]
            else:
                step["line"] = _event_line(cid, n, kind, payload, now)
                changed = [c.feed(kind, payload), ps.feed(kind, payload)]
            step["captions"] = _captions(c, changed[0])
            step["paragraphs"] = _paragraphs(ps, changed[1])
            out.append(step)
    return {"id": cid, "keep": keep, "ops": out}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/captions.py"}
    out["speaker_name"] = [{"id": c["id"], "speaker": c["speaker"], "gender": c["gender"],
                            "out": captions.speaker_name(c["speaker"], c["gender"])} for c in corpus["speaker_name"]]
    out["scripts"] = [_script(s) for s in corpus["scripts"]]
    for kind in KINDS:
        common.by_id(out[kind], kind)
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/captions.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

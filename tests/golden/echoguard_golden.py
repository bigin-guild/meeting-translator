"""Golden outputs of mt/echoguard.py over the fictional corpus in echoguard_cases.json.

`words` and `covered` cases record the function's result. A `guard` script runs ops on one EchoGuard (built with
`params`, the defaults otherwise) and records what each returns: ["heard", text, now, start, end] (start and end null
when not known), ["heard_speech", start, end, now], ["activity", now], ["boundary"], ["is_echo", text, now, whole,
since, span] and ["recently_heard", now]. ["say_timed", text, start, end] stands for the ops tests/app_test.py's
`_say_timed` runs; the recorded ops are those.

A `gate` script feeds an EchoGate (`hold_s`, `switch_words`) whose guard sits behind a probe recording every is_echo
call. The guard is a real EchoGuard ({"real": params}, fed by the guard ops above) or a scripted one like the Python
tests' fakes ({"fake": {"heard", "prefix", "contains", "from"}}: an echo when the text starts with `prefix`, holds
`contains` and the gate's clock has reached `from`, each when given; ["set_heard", bool] changes what recently_heard
answers). Gate ops: ["feed", kind, payload, now] (also recorded as its event log line), ["poll", now] and
["flush", now], each with the gate's clock at `now`. After every op: the events let through, the gate's mode,
`dropped` and the guard calls made. Every time is recorded as a float."""
import json
import re
import unicodedata
from pathlib import Path

from golden import common
from mt.echoguard import EchoGate, EchoGuard, covered, words

HERE = Path(__file__).resolve().parent
CASES = HERE / "echoguard_cases.json"
EXPECTED = HERE / "echoguard.json"
KINDS = ("words", "covered", "guard", "gate")
UNICODE = "15.0.0"  # Python 3.12: the \w and lower() tables the Rust port copies (mt_core::fillers)
FLOAT_PARAMS = ("window_s", "short_window_s", "share", "keep_s", "active_margin_s", "overlap", "pad_s", "near_s")
TEXT_KINDS = ("src", "dst", "same", "src_partial", "dst_partial", "same_partial", "speaker", "dst_speaker",
              "same_echo", "language", "echo", "error", "warning", "speaking", "started")
EMPTY_KINDS = ("endpoint", "fin", "connect", "finalize", "stopped", "audio_start")
FAKE_KEYS = {"heard", "prefix", "contains", "from"}


def _num(cid: str, v, what: str) -> float:
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        raise ValueError(f"{cid}: {what} {v!r} is not a number")
    return float(v)


def _opt(cid: str, v, what: str):
    return None if v is None else _num(cid, v, what)


def _str(cid: str, v, what: str) -> str:
    if not isinstance(v, str):
        raise ValueError(f"{cid}: {what} {v!r} is not a string")
    return v


def _span(cid: str, v, what: str):
    if v is None:
        return None
    if not isinstance(v, list) or len(v) != 2:
        raise ValueError(f"{cid}: {what} {v!r} is not [start, end]")
    return _num(cid, v[0], what), _num(cid, v[1], what)


def _params(cid: str, given) -> dict:
    if not isinstance(given, dict):
        raise ValueError(f"{cid}: params {given!r} is not an object")
    out = {}
    for k, v in given.items():
        if k == "tail_words":
            if isinstance(v, bool) or not isinstance(v, int) or v < 0:
                raise ValueError(f"{cid}: tail_words {v!r} is not a count")
            out[k] = v
        elif k in FLOAT_PARAMS:
            out[k] = _num(cid, v, k)
        else:
            raise ValueError(f"{cid}: unknown parameter {k!r}")
    return out


def _expand(cid: str, ops) -> list:
    """The ops with each say_timed replaced by what tests/app_test.py's `_say_timed` runs."""
    if not isinstance(ops, list) or not ops:
        raise ValueError(f"{cid}: a script needs a list of ops")
    out = []
    for op in ops:
        if not isinstance(op, list) or not op:
            raise ValueError(f"{cid}: op {op!r} is not a list")
        if op[0] != "say_timed":
            out.append(op)
            continue
        if len(op) != 4:
            raise ValueError(f"{cid}: say_timed is [text, start, end], got {op!r}")
        text, start, end = _str(cid, op[1], "text"), _num(cid, op[2], "start"), _num(cid, op[3], "end")
        toks = re.findall(r"\s*\S+", text)
        if not toks:
            raise ValueError(f"{cid}: say_timed needs words")
        step = (end - start) / len(toks)
        for i, tok in enumerate(toks):
            a, b = start + i * step, start + (i + 1) * step
            out += [["heard", tok, end + 1.0, a, b], ["heard_speech", a, b, end + 1.0]]
        out.append(["boundary"])
    return out


def _guard_op(cid: str, g: EchoGuard, op: list):
    """(the op as recorded, its result) for a guard op; None for any other op."""
    name, args = op[0], op[1:]
    if name == "heard" and len(args) in (2, 4):
        text, now = _str(cid, args[0], "text"), _num(cid, args[1], "now")
        start, end = (_opt(cid, args[2], "start"), _opt(cid, args[3], "end")) if len(args) == 4 else (None, None)
        g.heard(text, now=now, start=start, end=end)
        return ["heard", text, now, start, end], None
    if name == "heard_speech" and len(args) == 3:
        start, end, now = (_num(cid, v, name) for v in args)
        g.heard_speech(start, end, now=now)
        return [name, start, end, now], None
    if name == "activity" and len(args) == 1:
        now = _num(cid, args[0], "now")
        g.activity(now=now)
        return [name, now], None
    if name == "boundary" and not args:
        g.boundary()
        return [name], None
    if name == "is_echo" and len(args) == 5:
        text, now = _str(cid, args[0], "text"), _num(cid, args[1], "now")
        if not isinstance(args[2], bool):
            raise ValueError(f"{cid}: whole {args[2]!r} is not a bool")
        since, span = _opt(cid, args[3], "since"), _span(cid, args[4], "span")
        got = g.is_echo(text, now=now, whole=args[2], since=since, span=span)
        return [name, text, now, args[2], since, None if span is None else list(span)], got
    if name == "recently_heard" and len(args) == 1:
        now = _num(cid, args[0], "now")
        return [name, now], g.recently_heard(now=now)
    return None


def _guard_script(s: dict) -> dict:
    cid = s["id"]
    params = _params(cid, s.get("params", {}))
    g = EchoGuard(**params)
    out = {"id": cid, "params": params, "ops": []}
    for op in _expand(cid, s.get("ops")):
        done = _guard_op(cid, g, op)
        if done is None:
            raise ValueError(f"{cid}: unknown op {op!r}")
        out["ops"].append({"op": done[0], "out": done[1]})
    return out


class _Fake:
    """A scripted guard, as the Python tests write them."""

    def __init__(self, cid: str, spec, clock: list):
        if not isinstance(spec, dict) or set(spec) - FAKE_KEYS or not isinstance(spec.get("heard"), bool):
            raise ValueError(f"{cid}: a fake guard is {{heard, prefix, contains, from}}, got {spec!r}")
        self.heard, self.clock = spec["heard"], clock
        self.prefix = None if spec.get("prefix") is None else _str(cid, spec["prefix"], "prefix")
        self.contains = None if spec.get("contains") is None else _str(cid, spec["contains"], "contains")
        self.since = _opt(cid, spec.get("from"), "from")

    def recently_heard(self, _now):
        return self.heard

    def is_echo(self, text, _now, since=None, span=None):
        return ((self.prefix is None or text.startswith(self.prefix))
                and (self.contains is None or self.contains in text)
                and (self.since is None or self.clock[0] >= self.since))


class _Probe:
    def __init__(self, guard):
        self.guard, self.judged = guard, []

    def recently_heard(self, now):
        return self.guard.recently_heard(now)

    def is_echo(self, text, now, since=None, span=None):
        self.judged.append([text, now, since, None if span is None else list(span)])
        return self.guard.is_echo(text, now, since=since, span=span)


def _payload(cid: str, kind, payload):
    if kind in TEXT_KINDS:
        return _str(cid, payload, kind)
    if kind in EMPTY_KINDS:
        if payload != "":
            raise ValueError(f"{cid}: {kind} carries \"\", got {payload!r}")
        return payload
    if kind == "span":
        return _span(cid, payload, "span")
    if kind == "pause":
        if isinstance(payload, bool) or not isinstance(payload, (int, float)):
            raise ValueError(f"{cid}: pause {payload!r} is not a number")
        return payload
    if kind == "level":  # a float, written as Rust writes an f64
        if not isinstance(payload, float):
            raise ValueError(f"{cid}: level {payload!r} is not a float")
        return payload
    raise ValueError(f"{cid}: unknown event kind {kind!r}")


def _events(out) -> list:
    return [[k, list(p) if isinstance(p, tuple) else p] for k, p in out]


def _gate_script(s: dict) -> dict:
    cid = s["id"]
    hold_s = _num(cid, s.get("hold_s", 1.0), "hold_s")
    switch_words = s.get("switch_words", 5)
    if isinstance(switch_words, bool) or not isinstance(switch_words, int) or switch_words < 0:
        raise ValueError(f"{cid}: switch_words {switch_words!r} is not a count")
    spec, clock = s.get("guard"), [0.0]
    if isinstance(spec, dict) and set(spec) == {"real"}:
        real, fake = EchoGuard(**_params(cid, spec["real"])), None
    elif isinstance(spec, dict) and set(spec) == {"fake"}:
        real, fake = None, _Fake(cid, spec["fake"], clock)
    else:
        raise ValueError(f"{cid}: guard is {{\"real\": params}} or {{\"fake\": {{...}}}}, got {spec!r}")
    probe = _Probe(real if real is not None else fake)
    gate = EchoGate(probe, hold_s=hold_s, switch_words=switch_words, clock=lambda: clock[0])
    out = {"id": cid, "guard": {"real": _params(cid, spec["real"])} if real is not None else spec, "hold_s": hold_s,
           "switch_words": switch_words, "ops": []}
    for op in _expand(cid, s.get("ops")):
        line, name = None, op[0]
        if name == "feed" and len(op) == 4:
            kind, now = op[1], _num(cid, op[3], "now")
            payload = _payload(cid, kind, op[2])
            clock[0] = now
            got = _events(gate.feed(kind, payload))
            recorded = list(payload) if isinstance(payload, tuple) else payload
            line = json.dumps({"t": now, "kind": kind, "text": recorded}, ensure_ascii=False)
            op = ["feed", kind, recorded, now]
        elif name in ("poll", "flush") and len(op) == 2:
            clock[0] = _num(cid, op[1], "now")
            got = _events(gate.poll() if name == "poll" else gate.flush())
            op = [name, clock[0]]
        elif name == "set_heard" and len(op) == 2 and fake is not None:
            if not isinstance(op[1], bool):
                raise ValueError(f"{cid}: set_heard {op[1]!r} is not a bool")
            fake.heard, got = op[1], None
        elif real is not None and (done := _guard_op(cid, real, op)) is not None:
            op, got = done
        else:
            raise ValueError(f"{cid}: unknown op {op!r} for a {'real' if real is not None else 'fake'} guard")
        step = {"op": op, "out": got, "mode": gate.mode, "dropped": gate.dropped, "judged": probe.judged}
        if line is not None:
            step["line"] = line
        probe.judged = []
        out["ops"].append(step)
    return out


def _covered(c: dict) -> dict:
    cid = c["id"]
    span = _span(cid, c.get("span"), "span")
    if span is None or not isinstance(c.get("intervals"), list):
        raise ValueError(f"{cid}: covered needs a span and a list of intervals")
    intervals = [_span(cid, v, "interval") for v in c["intervals"]]
    if None in intervals:
        raise ValueError(f"{cid}: an interval is null")
    pad = _num(cid, c.get("pad"), "pad")
    return {"id": cid, "span": list(span), "intervals": [list(v) for v in intervals], "pad": pad,
            "out": covered(span, intervals, pad)}


def build(corpus: dict | None = None) -> dict:
    if unicodedata.unidata_version != UNICODE:
        raise ValueError(f"Python has Unicode {unicodedata.unidata_version}; the echoguard golden is for {UNICODE}")
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/echoguard.py",
           "words": [{"id": c["id"], "in": c["in"], "out": words(_str(c["id"], c["in"], "in"))}
                     for c in corpus["words"]],
           "covered": [_covered(c) for c in corpus["covered"]],
           "guard": [_guard_script(s) for s in corpus["guard"]],
           "gate": [_gate_script(s) for s in corpus["gate"]]}
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/echoguard.py
    produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

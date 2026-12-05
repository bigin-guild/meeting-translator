"""Golden outputs of mt/transcript.py: fictional event scripts from transcript_cases.json fed to one `Transcript`, with
its clock and entry counter fixed from outside the module, and what it told its listeners, asked its echo check and
wrote to its minutes after every step."""
import contextlib
import io
import itertools
import json
import os
import tempfile
import time
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from golden import common
from mt import transcript

HERE = Path(__file__).resolve().parent
CASES = HERE / "transcript_cases.json"
EXPECTED = HERE / "transcript.json"
KINDS = ("scripts",)
DIRECTIONS = ("listen", "speak")
TEXT_KINDS = {"src", "dst", "same", "src_partial", "dst_partial", "same_partial", "speaker", "dst_speaker", "language"}
EMPTY_KINDS = {"endpoint", "fin"}
MISHEAR_KEYS = ["before", "head", "rest", "langs", "translation", "soniox", "error", "speaker", "start_ms", "end_ms", "ms"]
# methods: whether they take a direction, and what their payload must be
METHODS = {"set_langs": True, "set_gender": True, "tick": False, "note": False, "aside": False, "close": False,
           "wait": False, "restart": False}
WALL0, MONO0, STEP = 1796000000.0, 5000.0, 0.25  # step n happens STEP after step n-1, plus any `wait` (exact in binary)


def _number(x) -> bool:
    return isinstance(x, (int, float)) and not isinstance(x, bool)


def _event_line(where: str, kind: str, payload, now: float) -> str:
    """The op as one line of the event log (`mt_core::events::LogRecord`), which is how the Rust test reads it back."""
    if kind in TEXT_KINDS:
        ok = isinstance(payload, str)
    elif kind in EMPTY_KINDS:
        ok = payload == ""
    elif kind == "pause":
        ok = _number(payload)
    elif kind == "span":
        ok = isinstance(payload, list) and len(payload) == 2 and all(isinstance(x, float) for x in payload)
    elif kind == "mishear":
        ok = isinstance(payload, dict) and list(payload) == MISHEAR_KEYS
    else:
        raise ValueError(f"{where}: unknown op {kind!r}")
    if not ok:
        raise ValueError(f"{where}: {kind} cannot carry {payload!r}")
    return json.dumps({"t": now, "kind": kind, "text": payload}, ensure_ascii=False)


def _method_args(where: str, kind: str, payload):
    ok = {"set_langs": lambda p: isinstance(p, list) and len(p) == 2 and all(isinstance(x, str) for x in p),
          "set_gender": lambda p: (isinstance(p, list) and len(p) == 2 and isinstance(p[0], str)
                                   and (p[1] is None or isinstance(p[1], str))),
          "note": lambda p: isinstance(p, str), "aside": lambda p: isinstance(p, str),
          "wait": lambda p: _number(p) and p > 0}.get(kind, lambda p: p is None)(payload)
    if not ok:
        raise ValueError(f"{where}: {kind} cannot take {payload!r}")
    _raw_text(where, payload)


def _raw_text(where: str, value):
    """Text that reaches the file as is (notes, titles, speakers, language codes) must not hold a carriage return:
    Python's text mode writes it differently per platform, so the recorded minutes would hold on one platform only."""
    if any(isinstance(x, str) and "\r" in x for x in (value if isinstance(value, list) else [value])):
        raise ValueError(f"{where}: a carriage return in {value!r} makes the minutes platform-dependent")


def file_text(path: Path) -> str:
    """The file as written, with Python's text-mode line ends (os.linesep) turned back into the `\\n` it was given."""
    raw = path.read_bytes().decode("utf-8")
    return raw.replace(os.linesep, "\n") if os.linesep != "\n" else raw


def _script(script: dict) -> dict:
    cid = script["id"]
    if not script["ops"]:
        raise ValueError(f"{cid}: a script with no ops checks nothing")
    if script.get("folder") is not None and not isinstance(script["folder"], str):
        raise ValueError(f"{cid}: folder is a relative path or null")
    echoes = script.get("echo")
    if echoes is not None and not (isinstance(echoes, list) and all(isinstance(e, str) for e in echoes)):
        raise ValueError(f"{cid}: echo is a list of originals or null")
    title = script.get("title", "Biên bản dịch họp")
    _raw_text(cid, title)
    clock = SimpleNamespace(wall=WALL0, mono=MONO0)
    fake_time = SimpleNamespace(
        time=lambda: clock.wall, monotonic=lambda: clock.mono, localtime=time.gmtime,
        strftime=lambda fmt, t=None: time.strftime(fmt, t if t is not None else time.gmtime(clock.wall)))
    told, calls, out = [], [], []

    def echo(original, now, since, span):
        calls.append([original, now, since, list(span) if span is not None else None])
        return original in echoes

    def broken(_item):
        raise RuntimeError("window gone")

    with tempfile.TemporaryDirectory() as tmp, mock.patch.object(transcript, "time", fake_time), \
            mock.patch.object(transcript, "_IDS", itertools.count(1)), contextlib.redirect_stdout(io.StringIO()):
        root = Path(tmp)

        def make():
            folder = root / script["folder"] if script.get("folder") is not None else None
            t = transcript.Transcript(folder, title, echo=echo if echoes is not None else None)
            if script.get("broken_listener"):
                t.listeners.append(broken)
            if script.get("listener", True):
                t.listeners.append(lambda item: told.append(json.loads(json.dumps(item))))
            return t

        t = make()
        prev = (t.path, file_text(t.path) if t.path else None)
        start = {"now": [WALL0, MONO0], "path": t.path.name if t.path else None, "wrote": prev[1]}
        for n, op in enumerate(script["ops"]):
            where = f"{cid} step {n}"
            if not isinstance(op, list) or len(op) not in (2, 3):
                raise ValueError(f"{where}: an op is [kind, payload] or [kind, payload, direction], got {op!r}")
            kind, payload = op[0], op[1]
            takes_dir = METHODS.get(kind, True)
            if len(op) == 3 and (not takes_dir or op[2] not in DIRECTIONS):
                raise ValueError(f"{where}: bad direction in {op!r}")
            direction = op[2] if len(op) == 3 else "listen"
            clock.wall += STEP
            clock.mono += STEP
            step = {"kind": kind, "now": [clock.wall, clock.mono]}
            if takes_dir:
                step["dir"] = direction
            told.clear()
            calls.clear()
            if kind in METHODS:
                _method_args(where, kind, payload)
                step["payload"] = payload
                if kind == "set_langs":
                    t.set_langs(direction, *payload)
                elif kind == "set_gender":
                    t.set_gender(direction, *payload)
                elif kind in ("note", "aside"):
                    getattr(t, kind)(payload)
                elif kind == "wait":
                    clock.wall += payload
                    clock.mono += payload
                    step["now"] = [clock.wall, clock.mono]
                elif kind == "restart":
                    t = make()
                else:
                    getattr(t, kind)()
            else:
                step["line"] = _event_line(where, kind, payload, clock.mono)
                if kind == "speaker":
                    _raw_text(where, payload)
                t.feed(direction, kind, payload)
            text = file_text(t.path) if t.path else None
            if text is None:
                wrote = None
            elif prev[0] == t.path and text.startswith(prev[1]):
                wrote = [False, text[len(prev[1]):]]
            else:
                wrote = [True, text]
            prev = (t.path, text)
            step.update({"told": list(told), "echo": list(calls), "path": t.path.name if t.path else None,
                         "wrote": wrote, "lines": t.lines, "echo_dropped": t.echo_dropped})
            out.append(step)
        files = {p.relative_to(root).as_posix(): file_text(p) for p in sorted(root.rglob("*.md"))}
        end = {"files": files, "text": t.text()}
    return {"id": cid, "folder": script.get("folder"), "title": title, "echo": echoes,
            "broken_listener": bool(script.get("broken_listener")), "listener": script.get("listener", True),
            "start": start, "ops": out, "end": end}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/transcript.py", "scripts": [_script(s) for s in corpus["scripts"]]}
    common.by_id(out["scripts"], "scripts")
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per script missing on either side or whose recorded output differs from what mt/transcript.py
    produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add scripts."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

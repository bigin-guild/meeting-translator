"""The event contract against the Python code: the table in docs/parity/events.md checked against every kind the code
emits and reads, and the JSONL log lines that main.Sink._write_log and app.App._raw_write write for the fictional
events in events_cases.json (plus Python's float repr), which the Rust tests read and write back. `cli` is the line
`_write_log` writes for an event, not whether `Sink.emit` passes that event on (it skips `dst_partial` and empty
payloads, and the CLI never sees the app-only kinds)."""
import io
import json
import random
import re
import struct
import time
from pathlib import Path
from types import SimpleNamespace

from golden import common

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
CASES = HERE / "events_cases.json"
EXPECTED = HERE / "events.json"
TABLE = ROOT / "docs" / "parity" / "events.md"
KINDS = ("lines", "floats")
LOGGED = {"app", "cli", "app, cli", "no"}

# where the code emits an event: the kind is a literal in the call's first argument (`final("dst" if … else "src", …)`)
_EMIT = re.compile(r'\b(?:emit|ev|final)\(\s*([^,)]*)|\bon_event\(name,\s*([^,)]*)|return \[\(\s*([^,]*)')
_LOG = re.compile(r'\b_write_log\(\s*([^,)]*)|\b_raw_write\(name,\s*([^,)]*)')
# where the code reads one: a comparison or membership test on `kind`, or the kind sets it tests against
_READ = re.compile(r'\bkind\s*(?:==|!=)\s*("[a-z_]+")|\bkind\s+(?:not\s+)?in\s+\(([^)]*)\)|'
                   r'\b(?:BOUNDARY|TEXT) = ([^\n]*)')
EMITTERS = ("mt/soniox.py", "mt/session.py", "mt/openai_rt.py")
LOG_WRITERS = ("main.py", "app.py")
READERS = ("mt/captions.py", "mt/transcript.py", "mt/text.py", "mt/echoguard.py", "mt/session.py", "mt/soniox.py",
           "main.py")


def _literals(pattern: re.Pattern, source: str) -> set[str]:
    found = set()
    for m in pattern.finditer(source):
        for group in m.groups():
            found |= set(re.findall(r'"([a-z_]+)"', group or ""))
    return found


def _on_event(app_source: str) -> str:
    start = app_source.index("    def on_event(")
    end = app_source.index("\n    def ", start + 1)
    return app_source[start:end]


def code_kinds() -> set[str]:
    """Every event kind the Python code emits, writes to a log or reads."""
    def read(rel: str) -> str:
        return (ROOT / rel).read_text(encoding="utf-8")
    kinds = set()
    for rel in EMITTERS:
        kinds |= _literals(_EMIT, read(rel))
    for rel in LOG_WRITERS:
        kinds |= _literals(_LOG, read(rel))
    for rel in READERS:
        kinds |= _literals(_READ, read(rel))
    return kinds | _literals(_READ, _on_event(read("app.py")))


def table_rows(md: str, section: str) -> list[list[str]]:
    """The rows of the table under `## <section>`, one list of cells each."""
    start = md.index(f"## {section}\n")
    end = md.find("\n## ", start + 1)
    body = md[start:end if end >= 0 else len(md)]
    return [[c.strip() for c in line.strip().strip("|").split("|")]
            for line in body.splitlines() if line.startswith("| `")]


def table_problems(md: str, code: set[str]) -> list[str]:
    problems, seen = [], set()
    for row in table_rows(md, "Events"):
        kind = row[0]
        if kind in seen:
            problems.append(f"repeated row: {kind}")
        seen.add(kind)
        if len(row) != 6 or not all(row):
            problems.append(f"{kind}: a row needs every column")
        elif row[5] not in LOGGED:
            problems.append(f"{kind}: Logged is {row[5]!r}, not app, cli, 'app, cli' or no")
    listed = {k.strip("`") for k in seen}
    problems += [f"`{k}`: emitted or read by the code, not in the table" for k in code - listed]
    problems += [f"`{k}`: in the table, not in the code" for k in listed - code]
    return sorted(problems)


def _bits(x: float) -> int:
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def _payload(kind: str, payload):
    """The Python type each emitter gives (JSON has no tuple)."""
    if kind in ("target", "span"):
        return tuple(payload)
    if kind == "replayed":
        return dict(payload, token=tuple(payload["token"]))
    return payload


def _lines(elapsed: float, kind: str, payload) -> list[str]:
    """The line the CLI log and the app's raw log write for this event `elapsed` s after they were opened."""
    import app
    import main
    cli, raw = io.StringIO(), io.StringIO()
    real = time.monotonic
    time.monotonic = lambda: elapsed
    try:
        main.Sink._write_log(SimpleNamespace(log=cli, t0=0.0), kind, payload)
        app.App._raw_write(SimpleNamespace(_raw={"listen": (raw, 0.0)}), "listen", kind, payload)
    finally:
        time.monotonic = real
    out = []
    for buf in (cli, raw):
        text = buf.getvalue()
        if not text.endswith("\n") or "\n" in text[:-1]:
            raise ValueError(f"{kind}: not one line: {text!r}")
        out.append(text[:-1])
    return out


def _floats(spec: dict) -> list[tuple[str, float]]:
    rng = random.Random(spec["seed"])
    out = []
    while len(out) < spec["bit_patterns"]:
        x = struct.unpack("<d", struct.pack("<Q", rng.getrandbits(64)))[0]
        if x == x and abs(x) != float("inf"):
            out.append((f"bits-{len(out)}", x))
    for n in range(spec["log_times"]):  # what `t`, tempos and delays look like
        out.append((f"time-{n}", round(rng.uniform(0, 10 ** rng.randint(0, 6)), rng.choice((1, 2, 3, 6)))))
    return out


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "main.py Sink._write_log, app.py App._raw_write"} | {k: [] for k in KINDS}
    for item in corpus["events"]:
        cli, raw = _lines(item["elapsed"], item["kind"], _payload(item["kind"], item["payload"]))
        out["lines"].append({"id": item["id"], "elapsed_bits": _bits(item["elapsed"]), "kind": item["kind"],
                             "cli": cli, "app": raw})
    floats = [(f["id"], f["value"]) for f in corpus["floats"]] + _floats(corpus["random_floats"])
    out["floats"] = [{"id": fid, "bits": _bits(x), "repr": json.dumps(x)} for fid, x in floats]
    for kind in KINDS:
        common.by_id(out[kind], kind)
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded line differs from what Python writes now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

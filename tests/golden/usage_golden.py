"""Golden outputs of mt/pricing.py and mt/usage.py on fictional prices.json and usage.jsonl files and calls.

The clock and the time zone are fixed from outside the modules: `usage.datetime.now()` returns the case's `now`,
`usage.time.perf_counter()` the op's `t`, and a time without a zone in `pricing._peak` is read at the case's `zone`
(hours east of UTC) instead of the machine's. Values that `json.dumps` writes are recorded as its compact text
(`json.dumps(v, ensure_ascii=False)`), a lone surrogate as its `\\udXXX` escape; floats as `repr`; where Python
raises, the exception's class name."""
import contextvars
import json
import os
import tempfile
from contextlib import ExitStack
from datetime import datetime, timedelta, timezone
from pathlib import Path

from golden import common
from mt import pricing, usage

HERE = Path(__file__).resolve().parent
CASES = HERE / "usage_cases.json"
EXPECTED = HERE / "usage.json"
KINDS = ("template", "prices", "cost", "fmt", "convert", "entry", "session", "load", "summarize", "paths")
ENV = ("MT_USAGE_PATH", "MT_PRICES_PATH", "APPDATA", "USERPROFILE", "HOMEDRIVE", "HOMEPATH")
NOW = "2026-11-18T14:05:09"


def dumps(obj) -> str:
    return json.dumps(obj, ensure_ascii=False).encode("utf-8", "backslashreplace").decode("utf-8")


def _raises(fn) -> dict:
    try:
        return {"out": fn()}
    except Exception as e:  # the golden records what Python lets through
        return {"raises": type(e).__name__}


def _file_bytes(case: dict, prefix: str = "") -> bytes | None:
    keys = {prefix + "file", prefix + "file_hex", prefix + "missing"}
    given = keys & case.keys()
    if len(given) != 1:
        raise ValueError(f"{case['id']}: give exactly one of {', '.join(sorted(keys))}")
    if prefix + "missing" in case:
        return None
    if prefix + "file" in case:
        return case[prefix + "file"].encode("utf-8")
    return bytes.fromhex(case[prefix + "file_hex"])


class _Zone:
    """`pricing.datetime` with a time that has no zone read at a fixed offset."""

    def __init__(self, hours):
        if not isinstance(hours, (int, float)) or isinstance(hours, bool):
            raise ValueError(f"zone is hours east of UTC, not {hours!r}")
        zone = timezone(timedelta(hours=hours))

        class Fixed(datetime):
            @classmethod
            def fromisoformat(cls, s):
                d = datetime.fromisoformat(s)
                return d if d.tzinfo else d.replace(tzinfo=zone)

        self.cls = Fixed

    def __enter__(self):
        self.saved, pricing.datetime = pricing.datetime, self.cls

    def __exit__(self, *exc):
        pricing.datetime = self.saved


class _Clock:
    """`usage.datetime.now()` and `usage.time.perf_counter()` from the case."""

    def __init__(self):
        self.now, self.t = NOW, 0.0
        clock = self

        class Now(datetime):
            @classmethod
            def now(cls, tz=None):
                return datetime.fromisoformat(clock.now)

        class Time:
            @staticmethod
            def perf_counter():
                return clock.t

        self.dt, self.time = Now, Time

    def __enter__(self):
        self.saved = usage.datetime, usage.time
        usage.datetime, usage.time = self.dt, self.time
        return self

    def __exit__(self, *exc):
        usage.datetime, usage.time = self.saved


def _with_prices_file(case: dict, fn):
    """fn(path of prices.json holding the case's `prices` text, or None for the built-in table)."""
    text = case.get("prices")
    if text is None:
        return fn(None)
    if not isinstance(text, str):
        raise ValueError(f"{case['id']}: prices is the text of a prices.json")
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "prices.json"
        p.write_bytes(text.encode("utf-8"))
        return fn(p)


def _template_case(case: dict) -> dict:
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "sub" / "prices.json"
        if "existing" in case:
            p.parent.mkdir()
            p.write_bytes(case["existing"].encode("utf-8"))
        assert pricing.write_template(p) == p
        text = p.read_bytes().decode("utf-8").replace(os.linesep, "\n")
    return {"id": case["id"], "text": text, "prices_date": pricing.PRICES_DATE}


def _prices_out(prices: pricing.Prices) -> dict:
    return {"table": dumps(prices.table), "usd_vnd": repr(prices.usd_vnd)}


def _prices_case(case: dict) -> dict:
    data = _file_bytes(case)
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "prices.json"
        if data is not None:
            p.write_bytes(data)
        r = _raises(lambda: _prices_out(pricing.Prices.load(p)))
    return {"id": case["id"]} | (r["out"] if "out" in r else r)


def _repr(x):
    return None if x is None else repr(x)


def _cost_case(case: dict) -> dict:
    entries = json.loads(case["entries"])
    finds = case.get("find", [])
    if not isinstance(entries, list) or not all(isinstance(f, list) and len(f) == 2 for f in finds):
        raise ValueError(f"{case['id']}: entries is a JSON list, find a list of [provider, model]")

    def run(p):
        prices = pricing.Prices.load(p) if p else pricing.Prices()
        with _Zone(case.get("zone", 7)):
            costs = []
            for e in entries:
                r = _raises(lambda: _repr(prices.cost(e)))
                costs.append(r["out"] if "out" in r else {"raises": r["raises"]})
        return {"costs": costs, "find": [dumps(prices.find(*f)) for f in finds]}
    return {"id": case["id"]} | _with_prices_file(case, run)


def _fmt_case(case: dict) -> dict:
    values = json.loads(case["values"])
    if not isinstance(values, list) or not all(v is None or isinstance(v, float) for v in values):
        raise ValueError(f"{case['id']}: values is a JSON list of floats (costs are floats) and nulls")
    prices = pricing.Prices(usd_vnd=case.get("usd_vnd", pricing.USD_VND))
    out = []
    for v in values:
        row = {"usd": pricing.fmt_usd(v)}
        if v is not None:
            row["vnd"] = repr(prices.vnd(v))
            r = _raises(lambda: pricing.fmt_vnd(v))
            row["fmt_vnd"] = r["out"] if "out" in r else {"raises": r["raises"]}
        out.append(row)
    return {"id": case["id"], "out": out}


CONVERT = {"anthropic": usage.from_anthropic, "openai": usage.from_openai, "gemini": usage.from_gemini}


def _convert_case(case: dict) -> dict:
    if case.get("fn") not in CONVERT:
        raise ValueError(f"{case['id']}: fn is one of {', '.join(CONVERT)}")
    u = json.loads(case["u"])
    r = _raises(lambda: dumps(CONVERT[case["fn"]](u)))
    return {"id": case["id"]} | r


def _context(stack: ExitStack, op: dict):
    if op.get("feature") is not None:
        stack.enter_context(usage.feature(op["feature"]))
    if op.get("retry"):
        stack.enter_context(usage.retry())


def _numbers(cid: str, counts) -> dict:
    """Counts as the app passes them: numbers only (no bool, which the app never passes)."""
    if not isinstance(counts, dict) or not all(
            isinstance(v, (int, float)) and not isinstance(v, bool) for v in counts.values()):
        raise ValueError(f"{cid}: counts are numbers only")
    return counts


def _read_log(p: Path) -> str:
    return p.read_bytes().decode("utf-8").replace(os.linesep, "\n") if p.exists() else ""


def _entry_case(case: dict) -> dict:
    counts = _numbers(case["id"], json.loads(case["counts"]))
    with tempfile.TemporaryDirectory() as d, _Clock() as clock, _Env({"MT_USAGE_PATH": str(Path(d) / "u.jsonl")}):
        clock.now = case.get("now", NOW)

        def run():
            with ExitStack() as stack:
                _context(stack, case)
                usage.record(case["provider"], case["model"], counts, case["ms"], case.get("error"))
            return _read_log(Path(d) / "u.jsonl")
        r = contextvars.copy_context().run(lambda: _raises(run))
    return {"id": case["id"]} | r


SESSION_OPS = {"call", "meter", "add", "flush", "set_feature"}


def _session_case(case: dict) -> dict:
    ops = case["ops"]
    if not ops or any(op.get("op") not in SESSION_OPS for op in ops):
        raise ValueError(f"{case['id']}: ops are {', '.join(sorted(SESSION_OPS))}")
    with tempfile.TemporaryDirectory() as d, _Clock() as clock, _Env({"MT_USAGE_PATH": str(Path(d) / "u.jsonl")}):
        log = Path(d) / "u.jsonl"

        def run():
            meter = None
            for op in ops:
                clock.now = op.get("now", NOW)
                with ExitStack() as stack:
                    _context(stack, op)
                    if op["op"] == "set_feature":
                        usage.set_feature(op["name"])
                    elif op["op"] == "call":
                        if "u" in op:
                            counts = CONVERT[op["from"]](op["u"])
                        else:
                            counts = _numbers(case["id"], op.get("counts", {}))
                        clock.t = op["t0"]
                        try:
                            with usage.Call(op["provider"], op["model"]) as c:
                                if op.get("tokens", True):
                                    c.tokens(counts, op.get("answered"))
                                clock.t = op["t1"]
                                if op.get("error") is not None:
                                    raise RuntimeError(op["error"])
                        except RuntimeError:
                            pass
                    elif op["op"] == "meter":
                        clock.t = op["t"]
                        meter = usage.Meter(op["provider"], op["model"], op.get("every_s", 300))
                    elif op["op"] == "add":
                        clock.t = op["t"]
                        meter.add(**_numbers(case["id"], op["counts"]))
                    else:
                        clock.t = op["t"]
                        meter.flush(op.get("error"))
            entries = usage.load(log)
            with _Zone(case.get("zone", 7)):
                rows = usage.summarize(entries, prices=pricing.Prices())
            return {"lines": _read_log(log), "entries": dumps(entries), "rows": dumps(rows)}
        r = contextvars.copy_context().run(lambda: _raises(run))
    return {"id": case["id"]} | (r["out"] if "out" in r else r)


def _load_case(case: dict) -> dict:
    data = _file_bytes(case)
    since = datetime.fromisoformat(case["since"]) if case.get("since") else None
    if since is not None and since.tzinfo is not None:
        raise ValueError(f"{case['id']}: since is a local time without a zone")
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "usage.jsonl"
        if data is not None:
            p.write_bytes(data)
        if case.get("features_only"):  # json.dumps cannot write back what is nested as deep as json.loads reads
            r = _raises(lambda: [e["feature"] for e in usage.load(p, since)])
        else:
            r = _raises(lambda: dumps(usage.load(p, since)))
    return {"id": case["id"]} | r


def _summarize_case(case: dict) -> dict:
    by = tuple(case.get("by", ["feature"]))
    if not by or not all(isinstance(k, str) for k in by):
        raise ValueError(f"{case['id']}: by is a list of keys")
    if "entries" in case:
        if {"file", "file_hex"} & case.keys():
            raise ValueError(f"{case['id']}: give entries or a file, not both")
        entries = json.loads(case["entries"])

        def read(_p):
            return entries
    else:
        data = _file_bytes(case)

        def read(p):
            p.write_bytes(data)
            return usage.load(p)

    def run(prices_path):
        prices = pricing.Prices.load(prices_path) if prices_path else pricing.Prices()
        with tempfile.TemporaryDirectory() as d, _Zone(case.get("zone", 7)):
            es = read(Path(d) / "usage.jsonl")
            return _raises(lambda: dumps(usage.summarize(es, by, prices)))
    return {"id": case["id"]} | _with_prices_file(case, run)


class _Env:
    def __init__(self, env: dict):
        self.env = env

    def __enter__(self):
        self.saved = {k: os.environ.get(k) for k in ENV}
        for k in ENV:
            os.environ.pop(k, None)
        os.environ.update(self.env)

    def __exit__(self, *exc):
        for k, v in self.saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def _call(fn):
    try:
        return str(fn())
    except RuntimeError:  # Path.home(): "Could not determine home directory"
        return None


def _paths_case(case: dict) -> dict:
    env = case["env"]
    if not isinstance(env, dict) or set(env) - set(ENV) or not all(isinstance(v, str) for v in env.values()):
        raise ValueError(f"{case['id']}: env holds only string values of {', '.join(ENV)}")
    with _Env(env):
        return {"id": case["id"], "usage": _call(usage.path), "prices": _call(pricing.path)}


BUILD = {"template": _template_case, "prices": _prices_case, "cost": _cost_case, "fmt": _fmt_case,
         "convert": _convert_case, "entry": _entry_case, "session": _session_case, "load": _load_case,
         "summarize": _summarize_case, "paths": _paths_case}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    if set(corpus) - {"_doc"} != set(KINDS):
        raise ValueError(f"the corpus has exactly the kinds {', '.join(KINDS)}")
    out = {"source": "mt/pricing.py, mt/usage.py"}
    for kind in KINDS:
        common.by_id(corpus[kind], kind)
        out[kind] = [BUILD[kind](c) for c in corpus[kind]]
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the modules give now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

"""Golden outputs of mt.text.Display, main.py's console captions, over the fictional event sequences in
display_cases.json: what Display writes to stdout after each event it is fed, and after `close()`.

A case gives the two labels (`src`, `dst`, as main.py passes --src and --dst), the console width (`columns`, given to
shutil.get_terminal_size through the COLUMNS variable, as a terminal of that width would) and the events as
[kind, text]. Each step records [kind, text, written]; the last step is ["close", "", written]."""
import contextlib
import io
import json
import os
from pathlib import Path
from unittest import mock

from golden import common
from mt import text

HERE = Path(__file__).resolve().parent
CASES = HERE / "display_cases.json"
EXPECTED = HERE / "display.json"
KINDS = ("display",)
CASE_FIELDS = {"id", "src", "dst", "columns", "events"}


def _check(c: dict):
    cid = c.get("id")
    if set(c) != CASE_FIELDS:
        raise ValueError(f"{cid}: a case is exactly {sorted(CASE_FIELDS)}")
    if not (isinstance(c["src"], str) and isinstance(c["dst"], str)):
        raise ValueError(f"{cid}: src and dst are strings")
    if type(c["columns"]) is not int or c["columns"] <= 0:
        raise ValueError(f"{cid}: columns is a positive int")
    if not c["events"] or not all(isinstance(e, list) and len(e) == 2 and all(isinstance(x, str) for x in e)
                                  for e in c["events"]):
        raise ValueError(f"{cid}: events are [kind, text] pairs of strings")


def _case(c: dict) -> dict:
    _check(c)
    out = io.StringIO()
    ops = []

    def step(kind: str, txt: str, fn):
        start = len(out.getvalue())
        fn()
        ops.append([kind, txt, out.getvalue()[start:]])

    # os.system("") only turns on escape codes in a real console; there is none here
    with mock.patch.dict(os.environ, {"COLUMNS": str(c["columns"])}), mock.patch.object(text.os, "system"), \
            contextlib.redirect_stdout(out):
        display = text.Display(c["src"], c["dst"])
        for kind, txt in c["events"]:
            step(kind, txt, lambda: display.feed(kind, txt))
        step("close", "", display.close)
    return {"id": c["id"], "src": c["src"], "dst": c["dst"], "columns": c["columns"], "ops": ops}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["display"], "display")
    return {"source": "mt/text.py", "display": [_case(c) for c in corpus["display"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/text.py writes now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

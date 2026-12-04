"""Golden outputs of the hotkey spec parsing in mt/winutil.py (parse_hotkey, hotkey_spec, hotkey_problem) over the
fictional corpus in hotkeys_cases.json.

A `parse` case is a spec string: it records parse_hotkey's (mods, vk) or its ValueError text, hotkey_spec of the parsed
pair (null when parsing failed) and hotkey_problem. A `spec` case is a [mods, vk] pair of integers from 0 to
0xFFFFFFFF (Win32 UINT), recorded with hotkey_spec's string."""
import json
from pathlib import Path

from golden import common
from mt.winutil import hotkey_problem, hotkey_spec, parse_hotkey

HERE = Path(__file__).resolve().parent
CASES = HERE / "hotkeys_cases.json"
EXPECTED = HERE / "hotkeys.json"
KINDS = ("parse", "spec")
UINT = 0xFFFFFFFF


def _parse(c: dict) -> dict:
    spec = c["in"]
    if not isinstance(spec, str):
        raise ValueError(f"{c['id']}: {spec!r} is not a string")
    try:
        mods, vk = parse_hotkey(spec)
    except ValueError as e:
        out, label = {"error": str(e)}, None
    else:
        out, label = {"mods": mods, "vk": vk}, hotkey_spec(mods, vk)
    return {"id": c["id"], "in": spec, "out": out, "spec": label, "problem": hotkey_problem(spec)}


def _spec(c: dict) -> dict:
    pair = c["in"]
    if not (isinstance(pair, list) and len(pair) == 2
            and all(type(n) is int and 0 <= n <= UINT for n in pair)):
        raise ValueError(f"{c['id']}: {pair!r} is not a [mods, vk] pair of integers from 0 to {UINT:#x}")
    return {"id": c["id"], "in": pair, "out": hotkey_spec(*pair)}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/winutil.py", "parse": [_parse(c) for c in corpus["parse"]],
           "spec": [_spec(c) for c in corpus["spec"]]}
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/winutil.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

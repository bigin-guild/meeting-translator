"""Golden outputs of mt/fillers.py over the fictional corpus in fillers_cases.json."""
import json
import unicodedata
from pathlib import Path

from golden import common
from mt.fillers import Repeats, backchannel, clean, live

HERE = Path(__file__).resolve().parent
CASES = HERE / "fillers_cases.json"
EXPECTED = HERE / "fillers.json"
KINDS = ("clean", "live", "backchannel", "repeats")
UNICODE = "15.0.0"  # Python 3.12; crates/mt-core/src/fillers.rs lists what changed since


def _repeats(script: dict) -> dict:
    window, max_words = script.get("window"), script.get("max_words")
    if (window is None) != (max_words is None):
        raise ValueError(f"{script['id']}: give window and max_words together, or neither for the defaults")
    if not script["ops"]:
        raise ValueError(f"{script['id']}: a repeats script with no ops checks nothing")
    r = Repeats() if window is None else Repeats(window, max_words)
    ops = [{"in": text, "now": now, "out": r.again(text, now)} for text, now in script["ops"]]
    return {"id": script["id"], "window": window, "max_words": max_words, "ops": ops}


def build(corpus: dict | None = None) -> dict:
    if unicodedata.unidata_version != UNICODE:
        raise ValueError(f"Python has Unicode {unicodedata.unidata_version}; the fillers golden and the Rust port's "
                         f"exception lists are for {UNICODE}")
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/fillers.py"} | {k: [] for k in KINDS}
    for item in corpus["texts"]:
        cid, text = item["id"], item["text"]
        out["clean"].append({"id": cid, "in": text, "out": clean(text)})
        out["live"].append({"id": cid, "in": text, "out": live(text)})
        out["backchannel"].append({"id": cid, "in": text, "out": backchannel(text)})
    out["repeats"] = [_repeats(s) for s in corpus["repeats"]]
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/fillers.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

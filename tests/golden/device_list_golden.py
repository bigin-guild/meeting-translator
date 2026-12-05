"""Golden outputs of audio.list_devices, `main.py devices`, over the fictional machines in device_list_cases.json:
the text it prints for each table.

A table is one machine's WASAPI devices (index, name, input and output channels, loopback flag, rate) and its
default input and output device indexes (null: none), as in devices_cases.json; PyAudio is replaced by the same fake
as devices_golden.py's."""
import contextlib
import io
import json
from pathlib import Path

from golden import common
from golden.devices_golden import _Pa, _PyAudio
from mt import audio

HERE = Path(__file__).resolve().parent
CASES = HERE / "device_list_cases.json"
EXPECTED = HERE / "device_list.json"
KINDS = ("tables",)
CASE_FIELDS = {"id", "devices", "default_in", "default_out"}
DEVICE_FIELDS = {"index", "name", "in", "out", "loopback", "rate"}


def _check(t: dict):
    cid = t.get("id")
    if set(t) != CASE_FIELDS:
        raise ValueError(f"{cid}: a table is exactly {sorted(CASE_FIELDS)}")
    for d in t["devices"]:
        if not isinstance(d, dict) or set(d) != DEVICE_FIELDS:
            raise ValueError(f"{cid}: a device is exactly {sorted(DEVICE_FIELDS)}")
    indexes = [d["index"] for d in t["devices"]]
    if len(set(indexes)) != len(indexes):
        raise ValueError(f"{cid}: device indexes repeat")
    for key in ("default_in", "default_out"):
        if t[key] is not None and t[key] not in indexes:
            raise ValueError(f"{cid}: {key} {t[key]!r} is not a device of the table")


def _table(t: dict) -> dict:
    _check(t)
    p = _Pa(t)
    out = io.StringIO()
    saved = audio._pa, audio._new_pa, audio._end_pa
    audio._pa, audio._new_pa, audio._end_pa = (lambda: _PyAudio), (lambda: p), (lambda _: None)
    try:
        with contextlib.redirect_stdout(out):
            audio.list_devices()
    finally:
        audio._pa, audio._new_pa, audio._end_pa = saved
    return {"id": t["id"], "devices": t["devices"], "default_in": t["default_in"], "default_out": t["default_out"],
            "printed": out.getvalue()}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    common.by_id(corpus["tables"], "tables")
    return {"source": "mt/audio.py", "tables": [_table(t) for t in corpus["tables"]]}


def diff(expected: dict, got: dict) -> list[str]:
    """One line per table missing on either side or whose recorded listing differs from what mt/audio.py prints now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

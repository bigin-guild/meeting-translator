"""Golden outputs of the device helpers in mt/audio.py (best_match, find_device, device_name, devices, cable_key,
cable_input), mt/session.py (same_device) and mt/approute.py (cable_mic) over the fictional corpus in
devices_cases.json.

A `tables` case is one machine's WASAPI devices (index, name, input and output channels, loopback flag, rate) and its
default input and output device indexes. PyAudio is replaced by a fake that lists them, with an MME device at every
index the table leaves free (PortAudio numbers every host API's devices together), and each op runs against it:
["find_device", kind, spec] or ["device_name", kind, spec] records the device's index and name, or the SystemExit
message. `devices` records audio.devices() for the table. A `cable_mic` case gives the output and input endpoint
names that mt.approute.endpoints would list."""
import json
from pathlib import Path

from golden import common
from mt import approute, audio
from mt.session import same_device

HERE = Path(__file__).resolve().parent
CASES = HERE / "devices_cases.json"
EXPECTED = HERE / "devices.json"
KINDS = ("best_match", "tables", "cable_key", "cable_input", "same_device", "cable_mic")
WASAPI, MME = 0, 1


class _PyAudio:
    paWASAPI = 13


class _Pa:
    """The calls mt/audio.py makes on a PyAudio instance, answered from one table."""

    def __init__(self, table: dict):
        self.table = table
        by_index = {d["index"]: d for d in table["devices"]}
        n = max(by_index) + 1 if by_index else 0
        self.infos = [self._info(by_index[i]) if i in by_index else
                      {"index": i, "name": f"MME device {i}", "hostApi": MME, "maxInputChannels": 2,
                       "maxOutputChannels": 2, "defaultSampleRate": 44100.0} for i in range(n)]

    @staticmethod
    def _info(d: dict) -> dict:
        info = {"index": d["index"], "name": d["name"], "hostApi": WASAPI, "maxInputChannels": d["in"],
                "maxOutputChannels": d["out"], "defaultSampleRate": float(d["rate"])}
        if d["loopback"]:
            info["isLoopbackDevice"] = True
        return info

    def get_host_api_info_by_type(self, kind):
        assert kind == _PyAudio.paWASAPI
        return {"index": WASAPI, "defaultInputDevice": self.table["default_in"],
                "defaultOutputDevice": self.table["default_out"]}

    def get_device_count(self):
        return len(self.infos)

    def get_device_info_by_index(self, i):
        return self.infos[i]


def _table(t: dict) -> dict:
    cid = t["id"]
    names = [d["name"] for d in t["devices"]]
    if len(set(d["index"] for d in t["devices"])) != len(names):
        raise ValueError(f"{cid}: device indexes repeat")
    for key in ("default_in", "default_out"):
        if t[key] not in [d["index"] for d in t["devices"]]:
            raise ValueError(f"{cid}: {key} {t[key]!r} is not a device of the table")
    p = _Pa(t)
    saved = audio._pa, audio._new_pa, audio._end_pa
    audio._pa, audio._new_pa, audio._end_pa = (lambda: _PyAudio), (lambda: p), (lambda _: None)
    try:
        out = {"id": cid, "devices": t["devices"], "default_in": t["default_in"], "default_out": t["default_out"],
               "listed": audio.devices(), "ops": []}
        for op in t["ops"]:
            if not (isinstance(op, list) and len(op) == 3 and op[0] in ("find_device", "device_name")
                    and op[1] in ("mic", "loopback", "out") and (op[2] is None or isinstance(op[2], str))):
                raise ValueError(f"{cid}: unknown op {op!r}")
            try:
                if op[0] == "find_device":
                    d = audio.find_device(p, _PyAudio, op[1], op[2])
                    got = {"index": d["index"], "name": d["name"]}
                else:
                    got = {"name": audio.device_name(op[1], op[2])}
            except SystemExit as e:
                got = {"error": str(e)}
            out["ops"].append({"op": op, "out": got})
        return out
    finally:
        audio._pa, audio._new_pa, audio._end_pa = saved


def _cable_mic(c: dict) -> dict:
    saved = approute.endpoints
    approute.endpoints = lambda flow=approute.E_RENDER: {
        n: f"id-{n}" for n in (c["mics"] if flow == approute.E_CAPTURE else c["outs"])}
    try:
        try:
            got = {"name": approute.cable_mic(c["play_end"])}
        except OSError as e:
            got = {"error": str(e)}
    finally:
        approute.endpoints = saved
    return {"id": c["id"], "outs": c["outs"], "mics": c["mics"], "play_end": c["play_end"], "out": got}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/audio.py, mt/session.py, mt/approute.py"}
    out["best_match"] = [{"id": c["id"], "names": c["names"], "spec": c["spec"],
                          "out": audio.best_match(c["names"], c["spec"])} for c in corpus["best_match"]]
    out["tables"] = [_table(t) for t in corpus["tables"]]
    out["cable_key"] = [{"id": c["id"], "in": c["in"], "out": audio.cable_key(c["in"])} for c in corpus["cable_key"]]
    out["cable_input"] = [{"id": c["id"], "in": c["in"], "out": audio.cable_input(c["in"])}
                          for c in corpus["cable_input"]]
    out["same_device"] = [{"id": c["id"], "loopback": c["loopback"], "out_name": c["out_name"],
                           "out": same_device(c["loopback"], c["out_name"])} for c in corpus["same_device"]]
    out["cable_mic"] = [_cable_mic(c) for c in corpus["cable_mic"]]
    for kind in KINDS:
        common.by_id(out[kind], kind)
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what the modules produce now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

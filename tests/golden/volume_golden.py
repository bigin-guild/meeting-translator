"""Golden outputs of the per-app volume bookkeeping in mt/volume.py (OriginalVolume: apply, restore, recover and its
restore file) over the fictional scenarios in volume_cases.json.

Each scenario runs against a mixer that behaves like Windows, as test_original_volume_logic's: one session per pid,
each program remembers the volume it last had and a new session of it starts there. Our own process is pid 1,
"python.exe". Ops: ["start", pid, exe], ["stop", pid], ["set", pid, volume] (the user moves a slider),
["proc", pid, exe] (a process with no audio session), ["file", text] (the restore file's raw text, written by hand),
["apply", level, "all" | [pids]], ["restore"], ["recover"] (a new OriginalVolume on the same file, as the next
start after a crash). After each op the case records every session's volume (in the mixer's order), whether
anything is pending, and the restore file's raw text (null when there is none)."""
import json
import tempfile
import types
from pathlib import Path

from golden import common
from mt import proc_capture, volume

HERE = Path(__file__).resolve().parent
CASES = HERE / "volume_cases.json"
EXPECTED = HERE / "volume.json"
KINDS = ("scenarios",)
ME = 1
OPS = {"start": 2, "stop": 1, "set": 2, "proc": 2, "file": 1, "apply": 2, "restore": 0, "recover": 0}


class Mixer:
    def __init__(self):
        self.exe, self.vol, self.remembered = {ME: "python.exe"}, {}, {}

    def start(self, pid, exe):
        self.exe[pid] = exe
        self.vol[pid] = self.remembered.get(exe, 1.0)

    def stop(self, pid):
        self.remembered[self.exe[pid]] = self.vol.pop(pid)
        del self.exe[pid]

    def set(self, pid, v):
        self.vol[pid] = v
        self.remembered[self.exe[pid]] = v


def _check(c: dict):
    for n, op in enumerate(c["ops"]):
        if not (isinstance(op, list) and op and op[0] in OPS and len(op) == OPS[op[0]] + 1):
            raise ValueError(f"{c['id']}: op {n} {op!r} is not one of {sorted(OPS)} with its arguments")


def _run(c: dict) -> dict:
    _check(c)
    m = Mixer()
    saved = (volume.sessions, volume._get, volume._set, volume._release, volume.os, volume.sys,
             proc_capture.processes)
    volume.sessions = lambda: [(pid, pid) for pid in m.vol]
    volume._get = lambda pid: m.vol[pid]
    volume._set = lambda pid, v: m.set(pid, max(0.0, min(1.0, v)))
    volume._release = lambda pid: None
    volume.os = types.SimpleNamespace(getpid=lambda: ME)
    volume.sys = types.SimpleNamespace(platform="win32")
    proc_capture.processes = lambda: [(pid, 0, exe) for pid, exe in m.exe.items()]
    steps = []
    try:
        with tempfile.TemporaryDirectory() as d:
            backup = Path(d) / "volume_restore.json"
            ov = volume.OriginalVolume(backup=backup)
            for op in c["ops"]:
                name, args = op[0], op[1:]
                if name == "start":
                    m.start(*args)
                elif name == "stop":
                    m.stop(*args)
                elif name == "set":
                    m.set(*args)
                elif name == "proc":
                    m.exe[args[0]] = args[1]
                elif name == "file":
                    backup.write_text(args[0], encoding="utf-8")
                elif name == "apply":
                    pids = args[1]
                    ov.apply(args[0], (lambda pid: True) if pids == "all" else (lambda pid: pid in pids))
                elif name == "restore":
                    ov.restore()
                else:
                    ov = volume.OriginalVolume(backup=backup)
                    ov.recover()
                steps.append({"op": op, "vol": [[pid, v] for pid, v in m.vol.items()], "pending": ov.pending(),
                              "file": backup.read_text(encoding="utf-8") if backup.exists() else None})
    finally:
        (volume.sessions, volume._get, volume._set, volume._release, volume.os, volume.sys,
         proc_capture.processes) = saved
    return {"id": c["id"], "ops": steps}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/volume.py", "scenarios": [_run(c) for c in corpus["scenarios"]]}
    common.by_id(out["scenarios"], "scenarios")
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/volume.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)


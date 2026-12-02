"""Find out where a meeting app's sound goes, as this app hears it.

    python tools/probe_app_audio.py [seconds] [exe]

Every second prints three things side by side:
  app    - level captured from the app's process tree (what "Nguồn: ứng dụng" uses)
  system - level of everything playing on this PC (what "Nguồn: cả máy" uses)
  playing - every process Windows says is producing sound right now (peak meter)
If "playing" shows the voice under a process that is not the app, that process
is where the meeting audio really comes from.
"""
import asyncio
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mt import proc_capture, volume  # noqa: E402

DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 60
APP = sys.argv[2] if len(sys.argv) > 2 else "ms-teams.exe"


def playing() -> dict[str, float]:
    """name(pid) -> peak 0..1 for every app the Windows mixer hears playing."""
    names = {pid: n for pid, _, n in proc_capture.processes()}
    return {f"{names.get(pid, '?')}({pid})": v for pid, v in volume.peaks().items()}


def db(x: float) -> str:
    return f"{20 * np.log10(x):6.1f}" if x > 1e-6 else "  -inf"


async def level(source, box: dict, key: str):
    async for chunk in source:
        a = np.frombuffer(chunk, np.int16).astype(np.float32)
        if a.size:
            box[key] = max(box[key], float(np.sqrt(np.mean(a * a))) / 32768)


async def main():
    tree = volume.app_pids(APP)
    print(f"{APP}: root pid {proc_capture.root_pid(APP)}, process tree {sorted(tree)}")
    box = {"app": 0.0, "system": 0.0}
    tasks = [asyncio.create_task(level(proc_capture.capture(16000, app=APP), box, "app")),
             asyncio.create_task(level(proc_capture.capture(16000), box, "system"))]
    print("  time   app dB  system dB   playing (peak dB; * = inside the app's tree)")
    t0 = time.monotonic()
    try:
        while time.monotonic() - t0 < DUR:
            await asyncio.sleep(1)
            for t in tasks:
                if t.done() and t.exception():
                    raise t.exception()
            p = await asyncio.to_thread(playing)
            tree = volume.app_pids(APP)
            loud = ", ".join(f"{k}{'*' if int(k.rsplit('(', 1)[1][:-1]) in tree else ''} {db(v).strip()}"
                             for k, v in sorted(p.items(), key=lambda kv: -kv[1]) if v > 0.001)
            print(f"{time.monotonic() - t0:5.0f}s  {db(box['app'])}   {db(box['system'])}    {loud or '-'}",
                  flush=True)
            box["app"] = box["system"] = 0.0
    finally:
        for t in tasks:
            t.cancel()

asyncio.run(main())

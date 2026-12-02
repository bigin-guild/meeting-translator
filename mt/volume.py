"""Per-app volume (the Windows Volume Mixer), via plain ctypes COM.

Used to turn the meeting's original voice down, always or only while the
translated voice is speaking. Every change is remembered so restore() puts the
apps back exactly where they were.
"""
from __future__ import annotations

import ctypes
import os
import sys
from ctypes import POINTER, byref, c_void_p, wintypes
from typing import Callable

from .proc_capture import GUID, HRESULT, _check, _release, _vcall

CLSID_MMDeviceEnumerator = GUID.parse("BCDE0395-E52F-467C-8E3D-C4579291692E")
IID_IMMDeviceEnumerator = GUID.parse("A95664D2-9614-4F35-A746-DE8DB63617E6")
IID_IAudioSessionManager2 = GUID.parse("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F")
IID_IAudioSessionControl2 = GUID.parse("bfb7ff88-7239-4fc9-8fa2-07c950be9c6d")
IID_ISimpleAudioVolume = GUID.parse("87CE5498-68D6-44E5-9215-6DA47EF883D8")
E_RENDER, E_CAPTURE, DEVICE_STATE_ACTIVE, CLSCTX_ALL = 0, 1, 1, 0x17


def _qi(obj, iid) -> c_void_p:
    out = c_void_p()
    _check(_vcall(obj, 0, HRESULT, POINTER(GUID), POINTER(c_void_p))(obj, byref(iid), byref(out)), "QueryInterface")
    return out


IID_IAudioMeterInformation = GUID.parse("C02216F6-8C67-4B5B-9D00-D008E73E0064")


def sessions() -> list[tuple[int, c_void_p]]:
    """(pid, ISimpleAudioVolume) for every audio session on every active output
    device. The caller must _release() the volume objects."""
    return _sessions(IID_ISimpleAudioVolume)


def capture_sessions() -> list[tuple[int, c_void_p]]:
    """As sessions(), on every active input device: the programs recording now."""
    return _sessions(IID_ISimpleAudioVolume, E_CAPTURE)


def peaks() -> dict[int, float]:
    """pid -> peak level (0..1) each app is playing right now, as the Windows mixer
    meters it. Works even for streams that process loopback cannot capture."""
    out: dict[int, float] = {}
    for pid, meter in _sessions(IID_IAudioMeterInformation):
        try:
            v = ctypes.c_float()
            _check(_vcall(meter, 3, HRESULT, POINTER(ctypes.c_float))(meter, byref(v)), "GetPeakValue")
            out[pid] = max(out.get(pid, 0.0), v.value)
        except OSError:
            pass
        finally:
            _release(meter)
    return out


def _sessions(iid, flow: int = E_RENDER, device: str | None = None) -> list[tuple[int, c_void_p]]:
    """device: only the sessions on this endpoint (its id, as mt.approute.endpoints gives it)."""
    ole = ctypes.windll.ole32
    # same apartment rule as the audio devices: this runs on the UI thread (must stay apartment-
    # threaded for Tk's dialogs) and on pooled workers that later open audio devices (multithreaded)
    from .audio import com_init
    com_init()
    enum = c_void_p()
    _check(ole.CoCreateInstance(byref(CLSID_MMDeviceEnumerator), None, CLSCTX_ALL,
                                byref(IID_IMMDeviceEnumerator), byref(enum)), "CoCreateInstance")
    out = []
    coll = c_void_p()
    try:
        _check(_vcall(enum, 3, HRESULT, ctypes.c_int, wintypes.DWORD, POINTER(c_void_p))(
            enum, flow, DEVICE_STATE_ACTIVE, byref(coll)), "EnumAudioEndpoints")
        n = wintypes.UINT()
        _check(_vcall(coll, 3, HRESULT, POINTER(wintypes.UINT))(coll, byref(n)), "GetCount")
        for i in range(n.value):
            dev, mgr, senum = c_void_p(), c_void_p(), c_void_p()
            try:
                _check(_vcall(coll, 4, HRESULT, wintypes.UINT, POINTER(c_void_p))(coll, i, byref(dev)), "Item")
                if device is not None:
                    dev_id = ctypes.c_wchar_p()
                    _check(_vcall(dev, 5, HRESULT, POINTER(ctypes.c_wchar_p))(dev, byref(dev_id)), "GetId")
                    same = dev_id.value == device
                    ole.CoTaskMemFree(dev_id)
                    if not same:
                        continue
                _check(_vcall(dev, 3, HRESULT, POINTER(GUID), wintypes.DWORD, c_void_p, POINTER(c_void_p))(
                    dev, byref(IID_IAudioSessionManager2), CLSCTX_ALL, None, byref(mgr)), "Activate")
                _check(_vcall(mgr, 5, HRESULT, POINTER(c_void_p))(mgr, byref(senum)), "GetSessionEnumerator")
                cnt = ctypes.c_int()
                _check(_vcall(senum, 3, HRESULT, POINTER(ctypes.c_int))(senum, byref(cnt)), "GetCount")
                for j in range(cnt.value):
                    ctl = c_void_p()
                    if _vcall(senum, 4, HRESULT, ctypes.c_int, POINTER(c_void_p))(senum, j, byref(ctl)) < 0:
                        continue
                    try:
                        ctl2 = _qi(ctl, IID_IAudioSessionControl2)
                        pid = wintypes.DWORD()
                        _vcall(ctl2, 14, HRESULT, POINTER(wintypes.DWORD))(ctl2, byref(pid))
                        _release(ctl2)
                        if pid.value:  # 0 = system sounds
                            out.append((pid.value, _qi(ctl, iid)))
                    except OSError:
                        pass
                    finally:
                        _release(ctl)
            except OSError:
                continue  # a device can vanish while we look at it
            finally:
                for o in (senum, mgr, dev):
                    _release(o)
    finally:
        _release(coll)
        _release(enum)
    return out


def _get(vol) -> float:
    v = ctypes.c_float()
    _check(_vcall(vol, 4, HRESULT, POINTER(ctypes.c_float))(vol, byref(v)), "GetMasterVolume")
    return v.value


def _set(vol, level: float):
    _check(_vcall(vol, 3, HRESULT, ctypes.c_float, c_void_p)(vol, max(0.0, min(1.0, level)), None),
           "SetMasterVolume")


def raise_own() -> float | None:
    """Our own sessions (this process, every output device) back to 100% in the Volume Mixer; returns
    the lowest level one had before, or None when all were at 100% already. Windows remembers a
    program's mixer volume per device, and run from source every Python script is "python.exe": a
    level left by another script (or by older versions, which could turn our own program down) made
    the meeting played on from the cable, and the translated voice, quiet for good. The app has its
    own volume settings, so its mixer level is not one to keep."""
    if sys.platform != "win32":
        return None
    me, before = os.getpid(), None
    for pid, vol in sessions():
        try:
            if pid == me and (v := _get(vol)) < 0.999:
                _set(vol, 1.0)
                before = v if before is None else min(before, v)
        except OSError:
            pass
        finally:
            _release(vol)
    return before


def app_levels(device_id: str, exes) -> dict[str, float]:
    """exe -> the lowest Volume Mixer level of its sessions on one output device (the cable the
    meeting app plays into), for the programs in `exes` (lower-case names) that have one."""
    if sys.platform != "win32":
        return {}
    from .proc_capture import processes
    names = {pid: name.lower() for pid, _, name in processes()}
    out: dict[str, float] = {}
    for pid, vol in _sessions(IID_ISimpleAudioVolume, E_RENDER, device_id):
        try:
            exe = names.get(pid, "")
            if exe in exes:
                v = _get(vol)
                out[exe] = min(out.get(exe, 1.0), v)
        except OSError:
            pass
        finally:
            _release(vol)
    return out


class OriginalVolume:
    """Scales other apps' volume to `level` x what it was, and restores it.

    Sessions are turned down one by one (the matching ones, e.g. Teams' process tree), but each
    program's original volume is kept per program (exe name). Windows gives a new audio session the
    volume its program last had, so when the original was kept per process, a new session of an app
    we had turned down was taken as "original" and turned down again (0.3 -> 0.09 -> 0.027 ...), and
    restoring only went back to that lowered level: Teams / Edge got quieter with every call.

    Putting back only touches sessions that sit at a volume we set (ours, or one Windows handed down
    from ours), so a volume the user changed is left alone. Our own program is never turned down, not
    even another process of it (run from source every Python process is "python.exe", and our next
    start would inherit the lowered volume). A program whose sessions closed while lowered stays listed
    (`pending()`): Windows will start it at the lowered volume, and a later pass puts it back. The list
    is also written to `backup`, so a crash never leaves Teams quiet: recover() puts it back."""

    SAME = 0.005  # volumes this close count as the same setting

    def __init__(self, backup=None):
        # exe -> [volume before we touched it, [volumes we set on it]]
        self.saved: dict[str, list] = {}
        self.level = 1.0
        self.backup = backup
        self.own_exe: str | None = None  # our program, never turned down; None = this process's exe

    def pending(self) -> bool:
        return bool(self.saved)

    def _write_backup(self):
        if not self.backup:
            return
        import json
        try:
            if self.saved:
                self.backup.write_text(json.dumps(self.saved), encoding="utf-8")
            elif self.backup.exists():
                self.backup.unlink()
        except OSError:
            pass

    def recover(self):
        """Restore volumes left lowered by a previous run that did not exit cleanly."""
        if not (self.backup and self.backup.exists()):
            return
        import json
        try:
            data = json.loads(self.backup.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            data = {}
        names = None
        for k, v in data.items() if isinstance(data, dict) else ():
            try:
                if isinstance(v, list) and len(v) == 2 and isinstance(v[1], list):
                    self.saved[str(k).lower()] = [float(v[0]), [float(x) for x in v[1]]]
                elif str(k).isdigit():  # written by an older version: pid -> original volume
                    if names is None:
                        from .proc_capture import processes
                        names = {pid: name.lower() for pid, _, name in processes()}
                    if int(k) in names:  # what we set then is unknown: put back whatever it is now
                        self.saved.setdefault(names[int(k)], [float(v), ["any"]])
            except (TypeError, ValueError):
                continue
        self.restore()

    def _ours(self, exe: str, vol: float) -> bool:
        """This session sits at a volume we set on its program (or Windows handed it down)."""
        return any(x == "any" or abs(vol - x) < self.SAME for x in self.saved[exe][1])

    def apply(self, level: float, match: Callable[[int], bool]):
        """Matching sessions to level x their program's original volume; sessions we turned down
        that no longer match, back to it. Cheap enough to call every second (new sessions appear
        when an app starts playing)."""
        if sys.platform != "win32":
            return
        if level >= 0.999 and not self.saved:
            self.level = 1.0
            return
        from .proc_capture import processes
        names = {pid: name.lower() for pid, _, name in processes()}
        me = os.getpid()
        mine = names.get(me, "") if self.own_exe is None else self.own_exe.lower()
        lowered, seen = set(), set()
        changed = False
        for pid, vol in sessions():
            try:
                exe = names.get(pid, "")
                if pid == me or not exe:
                    continue
                if level < 0.999 and exe != mine and match(pid):
                    if exe not in self.saved:
                        self.saved[exe] = [_get(vol), []]
                        changed = True
                    original, mine_set = self.saved[exe]
                    target = original * level
                    _set(vol, target)
                    if not any(abs(target - x) < self.SAME for x in mine_set if x != "any"):
                        mine_set.append(target)
                        changed = True
                    lowered.add(exe)
                elif exe in self.saved:
                    seen.add(exe)
                    if self._ours(exe, _get(vol)):
                        _set(vol, self.saved[exe][0])
            except OSError:
                pass
            finally:
                _release(vol)
        self.level = level
        # a program seen and put back (and not lowered anywhere) is done: Windows now remembers its
        # original. One not seen at all is still lowered in Windows' memory: keep it for later
        for exe in seen - lowered:
            del self.saved[exe]
            changed = True
        if changed:
            self._write_backup()

    def restore(self):
        if self.saved:
            self.apply(1.0, lambda pid: False)
        self.level = 1.0

def app_pids(exe: str) -> set[int]:
    """All pids in the process trees of an app (Teams/Chrome play audio from children)."""
    from .proc_capture import processes
    procs = processes()
    children: dict[int, list[int]] = {}
    for pid, ppid, _ in procs:
        children.setdefault(ppid, []).append(pid)
    todo = [pid for pid, _, name in procs if name.lower() == exe.lower()]
    out = set()
    while todo:
        p = todo.pop()
        if p not in out:
            out.add(p)
            todo.extend(children.get(p, []))
    return out

"""API keys in Windows Credential Manager (not in plain-text files)."""
from __future__ import annotations

import ctypes
import os
import sys
from ctypes import wintypes

PREFIX = "MeetingTranslator/"
KEYS = ("SONIOX_API_KEY", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY", "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY")
IS_WIN = sys.platform == "win32"

CRED_TYPE_GENERIC = 1
CRED_PERSIST_LOCAL_MACHINE = 2


class CREDENTIAL(ctypes.Structure):
    _fields_ = [("Flags", wintypes.DWORD), ("Type", wintypes.DWORD), ("TargetName", wintypes.LPWSTR),
                ("Comment", wintypes.LPWSTR), ("LastWritten", wintypes.FILETIME),
                ("CredentialBlobSize", wintypes.DWORD), ("CredentialBlob", ctypes.POINTER(ctypes.c_ubyte)),
                ("Persist", wintypes.DWORD), ("AttributeCount", wintypes.DWORD), ("Attributes", ctypes.c_void_p),
                ("TargetAlias", wintypes.LPWSTR), ("UserName", wintypes.LPWSTR)]


def _api():
    adv = ctypes.windll.advapi32
    adv.CredReadW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.POINTER(ctypes.POINTER(CREDENTIAL))]
    adv.CredWriteW.argtypes = [ctypes.POINTER(CREDENTIAL), wintypes.DWORD]
    adv.CredDeleteW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD]
    adv.CredFree.argtypes = [ctypes.c_void_p]
    return adv


def get(name: str) -> str:
    if not IS_WIN:
        return ""
    adv = _api()
    p = ctypes.POINTER(CREDENTIAL)()
    if not adv.CredReadW(PREFIX + name, CRED_TYPE_GENERIC, 0, ctypes.byref(p)):
        return ""
    try:
        c = p.contents
        return ctypes.string_at(c.CredentialBlob, c.CredentialBlobSize).decode("utf-8")
    finally:
        adv.CredFree(p)


def put(name: str, value: str):
    if not IS_WIN:
        raise OSError("Credential Manager is Windows only")
    adv = _api()
    if not value:
        adv.CredDeleteW(PREFIX + name, CRED_TYPE_GENERIC, 0)
        return
    blob = value.encode("utf-8")
    buf = (ctypes.c_ubyte * len(blob)).from_buffer_copy(blob)
    c = CREDENTIAL(Type=CRED_TYPE_GENERIC, TargetName=PREFIX + name, CredentialBlobSize=len(blob),
                   CredentialBlob=buf, Persist=CRED_PERSIST_LOCAL_MACHINE, UserName=name)
    if not adv.CredWriteW(ctypes.byref(c), 0):
        raise OSError(f"CredWrite failed ({ctypes.GetLastError()})")


def load_into_env():
    """Fill missing env vars from Credential Manager (a .env file still wins)."""
    for k in KEYS:
        if not os.environ.get(k):
            v = get(k)
            if v:
                os.environ[k] = v

"""Golden outputs of the proxy rules the Python app's libraries apply on Windows, over the fictional corpus in
proxy_cases.json: urllib.request's getproxies_environment, getproxies_registry, getproxies, proxy_bypass and its
ProxyHandler's choice for a request; websockets' get_proxy and parse_proxy; the anthropic SDK's
get_environment_proxies and the mount httpx2 picks for a URL.

A `cases` case gives the environment (`env`, name and value pairs as os.environ holds them) and the registry key
(`reg`: null for a missing key, else ProxyEnable, ProxyServer and ProxyOverride, each null or [type, value] with type
dword, qword, sz, expand_sz, multi_sz or binary in hex); `hosts`, `urllib`, `ws` and `sdk` list what to ask. A `parse`
case is a proxy string for urllib's _parse_proxy and websockets' parse_proxy; an `fnmatch` case is [name, pattern].
Errors are recorded by class and by the words the Rust port keeps (never the proxy URL, which may hold a password)."""
import http.client
import json
import re
import sys
import types
import urllib.request
from pathlib import Path

from golden import common

HERE = Path(__file__).resolve().parent
CASES = HERE / "proxy_cases.json"
EXPECTED = HERE / "proxy.json"
KINDS = ("cases", "parse", "fnmatch")
REG_TYPES = {"dword": 4, "qword": 11, "sz": 1, "expand_sz": 2, "multi_sz": 7, "binary": 3}
CASE_KEYS = {"id", "env", "reg", "hosts", "urllib", "ws", "sdk"}
REG_KEYS = {"ProxyEnable", "ProxyServer", "ProxyOverride"}


def _value(v, cid):
    if v is None:
        return None
    if not (isinstance(v, list) and len(v) == 2 and v[0] in REG_TYPES):
        raise ValueError(f"{cid}: registry value {v!r} is not [type, value]")
    kind, raw = v
    if kind in ("dword", "qword"):
        if type(raw) is not int or raw < 0 or raw >= (1 << (32 if kind == "dword" else 64)):
            raise ValueError(f"{cid}: {kind} {raw!r} out of range")
        return raw, REG_TYPES[kind]
    if kind in ("sz", "expand_sz"):
        if not isinstance(raw, str):
            raise ValueError(f"{cid}: {kind} {raw!r} is not a string")
        return raw, REG_TYPES[kind]
    if kind == "multi_sz":
        if not (isinstance(raw, list) and all(isinstance(s, str) for s in raw)):
            raise ValueError(f"{cid}: multi_sz {raw!r} is not a list of strings")
        return list(raw), REG_TYPES[kind]
    if not isinstance(raw, str):
        raise ValueError(f"{cid}: binary {raw!r} is not hex")
    data = bytes.fromhex(raw)
    return (data or None), REG_TYPES[kind]


def _fake_winreg(reg):
    mod = types.ModuleType("winreg")
    mod.HKEY_CURRENT_USER = object()

    class Key:
        def Close(self):
            pass

    def open_key(root, path):
        if reg is None or root is not mod.HKEY_CURRENT_USER or \
                path != r"Software\Microsoft\Windows\CurrentVersion\Internet Settings":
            raise FileNotFoundError(2, "The system cannot find the file specified")
        return Key()

    def query(key, name):
        if reg.get(name) is None:
            raise FileNotFoundError(2, "The system cannot find the file specified")
        return reg[name]

    mod.OpenKey, mod.QueryValueEx = open_key, query
    return mod


class _Env:
    """urllib.request's view of os: only `environ` (upper-cased names, as on Windows) is replaced."""

    def __init__(self, pairs):
        self.environ = {}
        for name, value in pairs:
            self.environ[name.upper()] = value

    def __getattr__(self, name):
        import os
        return getattr(os, name)


def _error(e: BaseException) -> dict:
    from websockets.exceptions import InvalidProxy
    kind = type(e).__name__
    if isinstance(e, InvalidProxy):
        return {"error": kind, "reason": f"isn't a valid proxy: {e.msg}"}
    text = str(e)
    for kept in ("Unknown scheme for proxy URL", "Invalid network", "proxy URL with no authority"):
        if text.startswith(kept):
            return {"error": kind, "reason": kept}
    if kind in ("ValueError", "ImportError", "InvalidURL"):
        # The value Rust's messages leave out: it can be part of a proxy password.
        for quoted, plain in ((r"^Port could not be cast to integer value as .*$", "Port could not be cast to integer value"),
                              (r"^Invalid port: .*$", "Invalid port"),
                              (r"^.* does not appear to be an IPv4 or IPv6 address$",
                               "does not appear to be an IPv4 or IPv6 address")):
            if re.match(quoted, text, re.S):
                return {"error": kind, "reason": plain}
        return {"error": kind, "reason": text}
    return {"error": kind, "reason": None}


def _urllib(url: str):
    req = urllib.request.Request(url)
    req.timeout = None
    handler = urllib.request.ProxyHandler(urllib.request.getproxies())
    reopened = []
    handler.parent = types.SimpleNamespace(open=lambda r, timeout=None: reopened.append(r.type))
    meth = getattr(handler, f"{req.type}_open", None)
    if meth is None:
        return None
    try:
        meth(req)
    except ValueError as e:
        return _error(e)
    if req._tunnel_host is None and not req.has_proxy() and not reopened:
        return None
    connect = None
    if not reopened:
        # The address http.client connects to: HTTPSConnection (443) for an https URL, else HTTPConnection (80).
        default = 443 if url.lower().startswith("https:") else 80
        try:
            host, port = http.client.HTTPConnection._get_hostport(
                types.SimpleNamespace(default_port=default), req.host, None)
            connect = [host, port] if 0 <= port <= 65535 else None
        except http.client.InvalidURL:
            connect = None
    return {"host": req.host, "type": req.type, "tunnel": req._tunnel_host,
            "auth": req.get_header("Proxy-authorization"), "reopen": bool(reopened), "connect": connect}


def _ws(url: str):
    from websockets.proxy import get_proxy, parse_proxy
    from websockets.uri import parse_uri
    proxy = get_proxy(parse_uri(url))
    if proxy is None:
        return {"proxy": None}
    try:
        p = parse_proxy(proxy)
    except Exception as e:  # noqa: BLE001 - every class is recorded
        return {"proxy": proxy, "parsed": _error(e)}
    return {"proxy": proxy, "parsed": {"scheme": p.scheme, "host": p.host, "port": p.port,
                                       "username": p.username, "password": p.password}}


def _sdk(url: str, mounts: dict):
    import httpx2
    from httpx2._config import Proxy
    from httpx2._utils import URLPattern
    built = {}
    try:
        for key, proxy in mounts.items():
            if proxy is not None:
                p = Proxy(url=proxy)
                if p.url.scheme in ("socks5", "socks5h"):
                    httpx2.HTTPTransport(proxy=p)
                built[key] = p
            else:
                built[key] = None
        patterns = sorted(((URLPattern(k), v) for k, v in built.items()), key=lambda kv: kv[0].priority)
    except Exception as e:  # noqa: BLE001 - every class is recorded
        return _error(e)
    target = httpx2.URL(url)
    for pattern, proxy in patterns:
        if pattern.matches(target):
            if proxy is None:
                return None
            auth = None
            if proxy.raw_auth is not None:
                import base64
                auth = "Basic " + base64.b64encode(proxy.raw_auth[0] + b":" + proxy.raw_auth[1]).decode("ascii")
            return {"scheme": proxy.url.scheme, "host": proxy.url.host, "port": proxy.url.port, "auth": auth}
    return None


def _case(c: dict) -> dict:
    cid = c.get("id")
    if set(c) - CASE_KEYS or "env" not in c or "reg" not in c:
        raise ValueError(f"{cid}: fields {sorted(c)} are not {sorted(CASE_KEYS)}")
    env = c["env"]
    if not (isinstance(env, list) and all(isinstance(p, list) and len(p) == 2 and all(isinstance(s, str) for s in p)
                                          for p in env)):
        raise ValueError(f"{cid}: env {env!r} is not a list of [name, value]")
    reg = c["reg"]
    if reg is not None:
        if not isinstance(reg, dict) or set(reg) - REG_KEYS:
            raise ValueError(f"{cid}: reg {reg!r} has unknown values")
        reg = {k: _value(reg.get(k), cid) for k in REG_KEYS}
    for field in ("hosts", "urllib", "ws", "sdk"):
        if not (isinstance(c.get(field, []), list) and all(isinstance(s, str) for s in c.get(field, []))):
            raise ValueError(f"{cid}: {field} is not a list of strings")
    from anthropic._utils._httpx import get_environment_proxies
    saved_os, saved_winreg = urllib.request.os, sys.modules.get("winreg")
    urllib.request.os = _Env(env)
    sys.modules["winreg"] = _fake_winreg(reg)
    try:
        mounts = get_environment_proxies()
        out = {
            "environment": [list(kv) for kv in urllib.request.getproxies_environment().items()],
            "registry": [list(kv) for kv in urllib.request.getproxies_registry().items()],
            "getproxies": [list(kv) for kv in urllib.request.getproxies().items()],
            "bypass": [[h, bool(urllib.request.proxy_bypass(h))] for h in c.get("hosts", [])],
            "urllib": [[u, _urllib(u)] for u in c.get("urllib", [])],
            "ws": [[u, _ws(u)] for u in c.get("ws", [])],
            "sdk_mounts": [[k, v] for k, v in mounts.items()],
            "sdk": [[u, _sdk(u, mounts)] for u in c.get("sdk", [])],
        }
    finally:
        urllib.request.os = saved_os
        if saved_winreg is None:
            sys.modules.pop("winreg", None)
        else:
            sys.modules["winreg"] = saved_winreg
    return {"id": cid, "env": env, "reg": c["reg"], "out": out}


def _parse(c: dict) -> dict:
    from websockets.proxy import parse_proxy
    if set(c) != {"id", "in"} or not isinstance(c["in"], str):
        raise ValueError(f"{c.get('id')}: a parse case is {{id, in}} with a string")
    try:
        s, u, p, hp = urllib.request._parse_proxy(c["in"])
        urllib_out = {"scheme": s, "user": u, "password": p, "hostport": hp}
    except ValueError as e:
        urllib_out = _error(e)
    try:
        w = parse_proxy(c["in"])
        ws_out = {"scheme": w.scheme, "host": w.host, "port": w.port, "username": w.username, "password": w.password}
    except Exception as e:  # noqa: BLE001 - every class is recorded
        ws_out = _error(e)
    return {"id": c["id"], "in": c["in"], "urllib": urllib_out, "ws": ws_out}


def _fnmatch(c: dict) -> dict:
    from fnmatch import fnmatch
    pair = c.get("in")
    if set(c) != {"id", "in"} or not (isinstance(pair, list) and len(pair) == 2
                                      and all(isinstance(s, str) for s in pair)):
        raise ValueError(f"{c.get('id')}: an fnmatch case is {{id, in: [name, pattern]}}")
    return {"id": c["id"], "in": pair, "out": fnmatch(*pair)}


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    if set(corpus) != set(KINDS):
        raise ValueError(f"the corpus has {sorted(corpus)}, not {sorted(KINDS)}")
    out = {"source": "urllib.request (Python 3.12), websockets 17.4, anthropic 2.15 / httpx2 2.17",
           "cases": [_case(c) for c in corpus["cases"]], "parse": [_parse(c) for c in corpus["parse"]],
           "fnmatch": [_fnmatch(c) for c in corpus["fnmatch"]]}
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what Python gives now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

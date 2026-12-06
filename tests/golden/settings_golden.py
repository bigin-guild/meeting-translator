"""Golden outputs of mt/settings.py: load on fictional settings files of older versions, settings built from the
defaults, snapshot and apply_profile, and the settings and notes paths for given environments.

A loaded or built Settings is recorded as the text `save` writes (`json.dumps(asdict(s), ensure_ascii=False,
indent=2)`), which pins every field and the file format at once; where Python raises, the exception's class name.
Settings holding a lone surrogate are recorded with it as a `\\udXXX` escape and `save_raises`: Python keeps the
string on load, and its save raises."""
import json
import os
import tempfile
from dataclasses import asdict
from pathlib import Path

from golden import common
from mt import settings

HERE = Path(__file__).resolve().parent
CASES = HERE / "settings_cases.json"
EXPECTED = HERE / "settings.json"
KINDS = ("load", "built", "profiles", "paths")
ENV = ("APPDATA", "USERPROFILE", "HOMEDRIVE", "HOMEPATH")


def dumps(obj) -> str:
    """A lone surrogate, which no UTF-8 file can hold, as its `\\udXXX` escape."""
    return json.dumps(obj, ensure_ascii=False, indent=2).encode("utf-8", "backslashreplace").decode("utf-8")


def text_of(s: settings.Settings) -> str:
    return dumps(asdict(s))


def _file_bytes(case: dict) -> bytes | None:
    given = {"file", "file_hex", "missing"} & case.keys()
    if len(given) != 1:
        raise ValueError(f"{case['id']}: give exactly one of file, file_hex, missing")
    if "missing" in case:
        return None
    if "file" in case:
        return case["file"].encode("utf-8")
    return bytes.fromhex(case["file_hex"])


def _load(data: bytes | None) -> tuple[settings.Settings | None, str | None]:
    """settings.load on a file holding `data` (None: no file there): the settings, or the exception it raised."""
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "settings.json"
        if data is not None:
            p.write_bytes(data)
        try:
            return settings.load(p), None
        except Exception as e:  # the golden records what Python's load lets through
            return None, type(e).__name__


def _built(cid: str, sets: list) -> settings.Settings:
    """Settings() with each [dotted.path, value] assigned, as the Python tests do."""
    s = settings.Settings()
    for item in sets:
        if not (isinstance(item, list) and len(item) == 2 and isinstance(item[0], str)):
            raise ValueError(f"{cid}: a set is [\"dotted.path\", value], not {item!r}")
        *parents, name = item[0].split(".")
        obj = s
        for part in parents + [name]:
            if not hasattr(obj, "__dataclass_fields__") or part not in obj.__dataclass_fields__:
                raise ValueError(f"{cid}: {item[0]!r} is not a settings field")
            if part != name:
                obj = getattr(obj, part)
        setattr(obj, name, item[1])
    return s


def _save_error(s: settings.Settings) -> str | None:
    with tempfile.TemporaryDirectory() as d:
        try:
            settings.save(s, Path(d) / "settings.json")
        except Exception as e:  # the golden records what Python's save lets through
            return type(e).__name__
    return None


def _settings_out(s, err) -> dict:
    if err:
        return {"raises": err}
    out = {"text": text_of(s), "ptt": [s.listen.ptt, s.speak.ptt]}
    save_err = _save_error(s)
    return out | {"save_raises": save_err} if save_err else out


def _base(case: dict) -> settings.Settings:
    if "set" in case:
        if {"file", "file_hex", "missing"} & case.keys():
            raise ValueError(f"{case['id']}: give the base as a file or a set, not both")
        return _built(case["id"], case["set"])
    s, err = _load(_file_bytes(case))
    if err:
        raise ValueError(f"{case['id']}: the base settings raise {err}")
    return s


def _profile(case: dict):
    given = {"profile", "profile_set"} & case.keys()
    if len(given) != 1:
        raise ValueError(f"{case['id']}: give exactly one of profile (JSON text), profile_set")
    if "profile" in case:
        return json.loads(case["profile"])
    return settings.snapshot(_built(case["id"], case["profile_set"]))


def _profile_case(case: dict) -> dict:
    base = _base(case["base"] | {"id": case["id"]})
    profile = _profile(case)
    out = {"id": case["id"], "base": text_of(base), "profile": dumps(profile),
           "snapshot": dumps(settings.snapshot(base))}
    try:
        applied = settings.apply_profile(base, profile)
    except Exception as e:  # apply_profile lets every error through
        return out | {"applied": {"raises": type(e).__name__}}
    return out | {"applied": _settings_out(applied, None)}


def _call(fn):
    try:
        return str(fn())
    except RuntimeError:  # Path.home(): "Could not determine home directory"
        return None


def _paths_case(case: dict) -> dict:
    env = case["env"]
    if not isinstance(env, dict) or set(env) - set(ENV) or not all(isinstance(v, str) for v in env.values()):
        raise ValueError(f"{case['id']}: env holds only string values of {', '.join(ENV)}")
    if not isinstance(case.get("transcript_dir"), str):
        raise ValueError(f"{case['id']}: give transcript_dir ('' for the default folder)")
    saved = {k: os.environ.get(k) for k in ENV}
    try:
        for k in ENV:
            os.environ.pop(k, None)
        os.environ.update(env)
        s = settings.Settings(transcript_dir=case["transcript_dir"])
        return {"id": case["id"], "path": _call(settings.path), "notes_path": _call(settings.notes_path),
                "transcript_dir": _call(lambda: settings.transcript_dir(s))}
    finally:
        for k, v in saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v


def build(corpus: dict | None = None) -> dict:
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    if set(corpus) - {"_doc"} != set(KINDS):
        raise ValueError(f"the corpus has exactly the kinds {', '.join(KINDS)}")
    out = {"source": "mt/settings.py",
           "load": [{"id": c["id"]} | _settings_out(*_load(_file_bytes(c))) for c in corpus["load"]],
           "built": [{"id": c["id"]} | _settings_out(_built(c["id"], c["set"]), None) for c in corpus["built"]],
           "profiles": [_profile_case(c) for c in corpus["profiles"]],
           "paths": [_paths_case(c) for c in corpus["paths"]]}
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/settings.py gives now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

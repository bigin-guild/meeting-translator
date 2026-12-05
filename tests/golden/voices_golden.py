"""Golden outputs of the voice choice in mt/soniox.py (Voices, voice_list, check_voice and their tables) over the
fictional corpus in voices_cases.json.

A `voices` script builds `Voices(voices, pool)` (the default pool when `pool` is null) and runs its ops in order:
["get", speaker, gender], ["other_kind", speaker, gender] or ["reset"], which builds a fresh Voices with the same
arguments, as a new Soniox connection does. Speaker is a string or null, gender "m", "f" or null (other_kind needs
one). Each op records its result and the `of` and `alt` maps afterwards, in their insertion order."""
import json
import unicodedata
from pathlib import Path

from golden import common
from mt.soniox import BUILTIN_VOICES, GENDER_VOICES, SPEAKER_VOICES, VOICE_GENDER, Voices, check_voice, voice_list

HERE = Path(__file__).resolve().parent
CASES = HERE / "voices_cases.json"
EXPECTED = HERE / "voices.json"
KINDS = ("tables", "voice_list", "check_voice", "voices")
UNICODE = "15.0.0"  # Python 3.12: the case folding the Rust port copies (mt_core::fillers)


def _text(cid: str, v) -> str:
    if not isinstance(v, str):
        raise ValueError(f"{cid}: {v!r} is not a string")
    return v


def _speaker(cid: str, v):
    if v is not None and not isinstance(v, str):
        raise ValueError(f"{cid}: speaker {v!r} is not a string or null")
    return v


def _gender(cid: str, v, optional: bool):
    if v is None and optional:
        return v
    if v not in ("m", "f"):
        raise ValueError(f"{cid}: gender {v!r} is not \"m\" or \"f\"")
    return v


def _script(s: dict) -> dict:
    cid = s["id"]
    voices = _text(cid, s["voices"])
    pool = s.get("pool")
    if pool is not None and not (isinstance(pool, list) and all(isinstance(v, str) for v in pool)):
        raise ValueError(f"{cid}: pool {pool!r} is not a list of strings or null")
    if not isinstance(s.get("ops"), list) or not s["ops"]:
        raise ValueError(f"{cid}: a voices script needs a list of ops")

    def fresh():
        return Voices(voices) if pool is None else Voices(voices, tuple(pool))
    v = fresh()
    out = {"id": cid, "voices": voices, "pool": pool, "order": list(v.order), "main": v.main, "ops": []}
    for op in s["ops"]:
        if not isinstance(op, list) or not op:
            raise ValueError(f"{cid}: op {op!r} is not a list")
        if op == ["reset"]:
            v, got = fresh(), None
        elif op[0] == "get" and len(op) == 3:
            got = v.get(_speaker(cid, op[1]), _gender(cid, op[2], True))
        elif op[0] == "other_kind" and len(op) == 3:
            got = v.other_kind(_speaker(cid, op[1]), _gender(cid, op[2], False))
        else:
            raise ValueError(f"{cid}: unknown op {op!r}")
        out["ops"].append({"op": op, "out": got, "of": [[k, x] for k, x in v.of.items()],
                           "alt": [[k, x] for k, x in v.alt.items()]})
    return out


def build(corpus: dict | None = None) -> dict:
    if unicodedata.unidata_version != UNICODE:
        raise ValueError(f"Python has Unicode {unicodedata.unidata_version}; the voices golden is for {UNICODE}")
    if corpus is None:
        corpus = json.loads(CASES.read_text(encoding="utf-8"))
    out = {"source": "mt/soniox.py", "tables": [{
        "id": "tables", "speaker_voices": list(SPEAKER_VOICES), "builtin_voices": list(BUILTIN_VOICES),
        "voice_gender": [[k, g] for k, g in VOICE_GENDER.items()],
        "gender_voices": [[g, list(vs)] for g, vs in GENDER_VOICES.items()]}]}
    out["voice_list"] = [{"id": c["id"], "in": c["in"], "out": voice_list(_text(c["id"], c["in"]))}
                         for c in corpus["voice_list"]]
    out["check_voice"] = [{"id": c["id"], "in": c["in"], "out": check_voice(_text(c["id"], c["in"]))}
                          for c in corpus["check_voice"]]
    out["voices"] = [_script(s) for s in corpus["voices"]]
    for kind in KINDS:
        common.by_id(out[kind], kind)  # raises on a repeated id, which diff's id map would otherwise collapse
    return out


def diff(expected: dict, got: dict) -> list[str]:
    """One line per case missing on either side or whose recorded output differs from what mt/soniox.py produces now."""
    return common.diff(expected, got, KINDS)


def regenerate(existing: dict | None, baseline: str, corpus: dict | None = None) -> dict:
    """The golden data under `baseline`; under the recorded label it may only add cases."""
    return common.regenerate(existing, baseline, build(corpus), KINDS)


def write(baseline: str) -> Path:
    return common.write(EXPECTED, baseline, regenerate)

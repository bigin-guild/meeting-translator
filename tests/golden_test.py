"""Parity tier 1, golden outputs: the Python modules run on fictional inputs and their results are the JSON that the Rust
tests compare against, character for character. `python tests/golden_test.py --write <module> <baseline>` regenerates
tests/golden/<module>.json: under the recorded baseline label it may only add cases; changing or dropping a recorded
output needs a new label, given only when the parity baseline moves by a recorded decision, never to make a Rust test
pass. One module per call, so a new label for one module never relabels another."""
import ast
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

from runner import run

HARD_CASES = {"vi-diacritics", "vi-decomposed", "cjk", "language-switch", "already-target", "run-on",
              "fillers-stutter", "decimals-versions", "unicode-whitespace", "quick-turns"}


def test_text_golden_matches_python():
    from golden.text_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_drifted_golden_names_the_case():
    from golden.text_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = drifted["sentence_buffer"][3]
    case["ops"][-1]["pending"] += "x"
    problems = diff(drifted, got)
    assert problems, "a changed pending text was not reported"
    assert case["id"] in problems[0], problems[0]


def test_drift_report_shows_the_differing_step():
    from golden.text_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["sentence_buffer"] if len(c["ops"]) > 40)
    case["ops"][-1]["pending"] += "x"
    problem = diff(drifted, got)[0]
    assert f"step {len(case['ops']) - 1}" in problem, problem


def test_repeated_case_id_is_refused():
    from golden import text_golden
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    corpus["texts"].append(dict(corpus["texts"][0], text="Another text."))
    try:
        text_golden.build(corpus)
    except ValueError as e:
        assert corpus["texts"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated case id was accepted")


def test_unknown_buffer_op_is_refused():
    from golden import text_golden
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    corpus["buffer_scripts"][0]["ops"].append(["at_end"])
    try:
        text_golden.build(corpus)
    except ValueError as e:
        assert "at_end" in str(e), e
    else:
        raise AssertionError("an unknown op was run")


def test_repeated_case_id_in_golden_file_is_refused():
    from golden.text_golden import build, diff
    got = build()
    expected = json.loads(json.dumps(got))
    expected["words"].append(expected["words"][0])
    try:
        diff(expected, got)
    except ValueError as e:
        assert got["words"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated id in the golden file was accepted")


def test_empty_buffer_script_is_refused():
    from golden import text_golden
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    corpus["buffer_scripts"].append({"id": "nothing", "max_chars": 10, "ops": []})
    try:
        text_golden.build(corpus)
    except ValueError as e:
        assert "nothing" in str(e), e
    else:
        raise AssertionError("a script with no ops was accepted")


def test_corpus_case_missing_from_golden_file_is_reported():
    from golden import text_golden
    expected = text_golden.build()
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    corpus["texts"].append({"id": "added-later", "tags": [], "text": "New case."})
    problems = text_golden.diff(expected, text_golden.build(corpus))
    assert "words added-later: not in the golden file" in problems, problems


def test_golden_case_missing_from_corpus_is_reported():
    from golden.text_golden import build, diff
    expected = build()
    got = json.loads(json.dumps(expected))
    gone = got["split_sentences"].pop()
    problems = diff(expected, got)
    assert f"split_sentences {gone['id']}: in the golden file, not in the corpus" in problems, problems


def test_regenerating_under_the_same_baseline_only_adds_cases():
    from golden import text_golden
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    current = text_golden.regenerate(None, "b1", corpus)
    corpus["texts"].append({"id": "added-later", "tags": [], "text": "New case."})
    grown = text_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["words"])
    changed = json.loads(json.dumps(current))
    changed["words"][0]["out"] = ["stale"]
    shrunk = dict(corpus, texts=corpus["texts"][1:])
    for existing, smaller_corpus in ((changed, corpus), (current, shrunk)):
        try:
            text_golden.regenerate(existing, "b1", smaller_corpus)
        except ValueError as e:
            assert "b1" in str(e), e
        else:
            raise AssertionError("a recorded output moved without a new baseline")


def test_a_new_baseline_takes_changed_outputs():
    from golden import text_golden
    corpus = json.loads(text_golden.CASES.read_text(encoding="utf-8"))
    changed = text_golden.regenerate(None, "b1", corpus)
    changed["words"][0]["out"] = ["stale"]
    moved = text_golden.regenerate(changed, "b2", corpus)
    assert moved["baseline"] == "b2"
    assert moved["words"][0]["out"] != ["stale"]


def test_text_corpus_covers_hard_cases():
    import unicodedata
    from golden.text_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for item in corpus["texts"] for t in item["tags"]}
    assert HARD_CASES <= tags, f"missing: {sorted(HARD_CASES - tags)}"
    for item in corpus["texts"]:
        if HARD_CASES & set(item["tags"]):
            assert item["text"], f"{item['id']}: a hard case with no text"
        if "vi-decomposed" in item["tags"]:
            assert not unicodedata.is_normalized("NFC", item["text"]), f"{item['id']} is not decomposed"
        if "run-on" in item["tags"]:
            assert len(item["text"]) > 220, f"{item['id']} does not pass the 220-char limit"


FILLER_HARD_CASES = {"en-fillers", "vi-fillers", "stutter-phrase", "stutter-word", "kieu-nhu-mid", "kieu-nhu-head",
                     "kieu-nhu-end", "kieu-nhu-lookahead", "filler-head", "filler-punct", "case-diacritics",
                     "vi-decomposed", "only-fillers", "nothing-to-drop", "backchannel", "py-word-marks", "py-isdigit",
                     "py-ignorecase-i", "py-space", "py-unicode-15", "from-test-fillers", "from-test-live-caption-fillers"}


def test_fillers_golden_matches_python():
    from golden.fillers_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_fillers_drifted_golden_names_the_case():
    from golden.fillers_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = drifted["clean"][2]
    case["out"] += "x"
    problems = diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    script = next(c for c in drifted["repeats"] if len(c["ops"]) > 3)
    script["ops"][3]["out"] = not script["ops"][3]["out"]
    problems = diff(drifted, got)
    line = next(p for p in problems if script["id"] in p)
    assert "step 3" in line, line
    drifted["live"].append(drifted["live"][0])
    try:
        diff(drifted, got)
    except ValueError as e:
        assert got["live"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated id in the fillers golden file was accepted")
    gone = json.loads(json.dumps(got))
    lost = gone["backchannel"].pop()
    assert f"backchannel {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_fillers_regenerating_only_adds_cases():
    from golden import fillers_golden
    corpus = json.loads(fillers_golden.CASES.read_text(encoding="utf-8"))
    current = fillers_golden.regenerate(None, "b1", corpus)
    corpus["texts"].append({"id": "added-later", "tags": [], "text": "Um, new case."})
    grown = fillers_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["clean"])
    changed = json.loads(json.dumps(current))
    changed["clean"][0]["out"] = "stale"
    try:
        fillers_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded fillers output moved without a new baseline")
    assert fillers_golden.regenerate(changed, "b2", corpus)["clean"][0]["out"] != "stale"


def test_fillers_corpus_covers_hard_cases():
    import unicodedata
    from golden.fillers_golden import CASES
    from mt.fillers import Repeats, backchannel, clean
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for item in corpus["texts"] for t in item["tags"]}
    assert FILLER_HARD_CASES <= tags, f"missing: {sorted(FILLER_HARD_CASES - tags)}"
    for item in corpus["texts"]:
        text = item["text"]
        if "vi-decomposed" in item["tags"]:
            assert not unicodedata.is_normalized("NFC", text), f"{item['id']} is not decomposed"
        if "only-fillers" in item["tags"]:
            assert clean(text) == "", f"{item['id']} leaves {clean(text)!r}"
        if "nothing-to-drop" in item["tags"]:
            assert clean(text) == text.strip(), f"{item['id']} drops something: {clean(text)!r}"
        if "backchannel" in item["tags"]:
            assert backchannel(text), f"{item['id']} is not an answer"
    scripts = corpus["repeats"]
    assert any("from-test-cut-off-repeats" in s["tags"] for s in scripts)
    assert any(s.get("window") is None for s in scripts) and any(s.get("window") is not None for s in scripts)
    answers = set()
    for s in scripts:
        r = Repeats() if s.get("window") is None else Repeats(s["window"], s["max_words"])
        answers |= {r.again(text, now) for text, now in s["ops"]}
    assert answers == {True, False}, answers


EVENT_HARD_CASES = {"vi-diacritics", "vi-decomposed", "escapes", "control-chars", "int", "float", "list", "object",
                    "null", "bool", "replayed-read", "replayed-failed", "mishear-audio", "mishear-no-audio",
                    "pause-int", "pause-float", "round-up", "round-down", "round-tie"}


def test_event_table_matches_the_code():
    from golden.events_golden import TABLE, code_kinds, table_problems
    problems = table_problems(TABLE.read_text(encoding="utf-8"), code_kinds())
    assert not problems, "\n".join(problems)


def test_event_table_names_missing_and_stale_rows():
    from golden.events_golden import table_problems
    table = "\n".join([
        "## Events", "",
        "| Event | Direction | Payload | Emitted by | Read by | Logged |",
        "|---|---|---|---|---|---|",
        "| `src` | engine → session | str | soniox | app | app, cli |",
        "| `src` | engine → session | str | soniox | app | app, cli |",
        "| `gone` | engine → session | str | soniox | app | app |",
        "| `half` | engine → session | str | | app | app |",
        "| `odd` | engine → session | str | soniox | app | sometimes |",
        "", "## Commands", "",
        "| `start` | x |",
    ])
    problems = table_problems(table, {"src", "half", "odd", "dst"})
    assert problems == [
        "`dst`: emitted or read by the code, not in the table",
        "`gone`: in the table, not in the code",
        "`half`: a row needs every column",
        "`odd`: Logged is 'sometimes', not app, cli, 'app, cli' or no",
        "repeated row: `src`",
    ], problems


def test_events_golden_matches_python():
    from golden.events_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_events_drifted_golden_names_the_case():
    from golden.events_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = drifted["lines"][3]
    case["app"] = case["app"].replace('"text": ', '"text":')
    problems = diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["floats"].pop()
    assert f"floats {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_events_regenerating_only_adds_cases():
    from golden import events_golden
    corpus = json.loads(events_golden.CASES.read_text(encoding="utf-8"))
    current = events_golden.regenerate(None, "b1", corpus)
    corpus["events"].append({"id": "added-later", "tags": [], "elapsed": 1.5, "kind": "src", "payload": "New."})
    grown = events_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["lines"])
    changed = json.loads(json.dumps(current))
    changed["lines"][0]["cli"] = "stale"
    try:
        events_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded log line moved without a new baseline")
    assert events_golden.regenerate(changed, "b2", corpus)["lines"][0]["cli"] != "stale"


def test_events_corpus_covers_hard_cases():
    import unicodedata
    from fractions import Fraction
    from golden.events_golden import CASES, TABLE, table_rows
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for item in corpus["events"] for t in item["tags"]}
    assert EVENT_HARD_CASES <= tags, f"missing: {sorted(EVENT_HARD_CASES - tags)}"
    rows = table_rows(TABLE.read_text(encoding="utf-8"), "Events")
    logged = {r[0].strip("`") for r in rows if r[5] != "no"}
    kinds = {item["kind"] for item in corpus["events"]}
    assert logged <= kinds, f"logged kinds with no case: {sorted(logged - kinds)}"
    assert kinds <= logged, f"cases of kinds that are never logged: {sorted(kinds - logged)}"
    for item in corpus["events"]:
        if "vi-decomposed" in item["tags"]:
            assert not unicodedata.is_normalized("NFC", json.dumps(item["payload"], ensure_ascii=False)), item["id"]
        thousandths = Fraction(item["elapsed"]) * 1000
        if "round-tie" in item["tags"]:
            assert thousandths.denominator == 2, f"{item['id']}: {item['elapsed']!r} is not a tie at 3 decimals"
        if "round-up" in item["tags"] or "round-down" in item["tags"]:
            up = round(item["elapsed"], 3) > item["elapsed"]
            assert up == ("round-up" in item["tags"]), f"{item['id']}: {item['elapsed']!r} rounds the other way"


def test_pace_golden_matches_python():
    from golden.pace_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_pace_drifted_golden_names_the_case():
    from golden.pace_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["decide"] if c["bits"] is not None)
    case["bits"] = case["bits"][:-1] + ("0" if case["bits"][-1] != "0" else "1")
    problems = diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["decide"].pop()
    assert f"decide {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_pace_regenerating_only_adds_cases():
    from golden import pace_golden
    corpus = json.loads(pace_golden.CASES.read_text(encoding="utf-8"))
    current = pace_golden.regenerate(None, "b1", corpus)
    corpus["decide"].append({"id": "added-later", "tags": [], "in": [2.0, 2.5, 0, 1.0, 1.3, 0.0]})
    grown = pace_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["decide"])
    changed = json.loads(json.dumps(current))
    changed["decide"][0]["out"] = "stale"
    try:
        pace_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded pace output moved without a new baseline")
    assert pace_golden.regenerate(changed, "b2", corpus)["decide"][0]["out"] != "stale"
    for bad in ([3.0, 1.0, 0.5, 1.0, 1.3, 0.0], [3.0, 1.0, 0, 1.0, 1.3], [3.0, None, 0, 1.0, 1.3, 0.0],
                [2**53 + 1, 1.0, 0, 1.0, 1.3, 0.0]):
        try:
            pace_golden.build(dict(corpus, decide=[{"id": "bad", "tags": [], "in": bad}]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a case with arguments {bad} was accepted")


def decide_calls_in_pace_test() -> list[tuple]:
    """The (args, kwargs) of every pace.decide call in pace_test.py's test_decide, `**kw` spelled out."""
    tree = ast.parse((HERE / "pace_test.py").read_text(encoding="utf-8"))
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "test_decide")
    shared = {}
    for node in ast.walk(fn):
        if isinstance(node, ast.Assign) and isinstance(node.value, ast.Call) and getattr(node.value.func, "id", "") == "dict":
            shared[node.targets[0].id] = {k.arg: ast.literal_eval(k.value) for k in node.value.keywords}
    calls = []
    for node in ast.walk(fn):
        if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "decide":
            try:
                kwargs = {}
                for k in node.keywords:
                    kwargs |= shared[k.value.id] if k.arg is None else {k.arg: ast.literal_eval(k.value)}
                calls.append((tuple(ast.literal_eval(a) for a in node.args), kwargs))
            except (KeyError, AttributeError, ValueError) as e:
                raise AssertionError(f"cannot read test_decide's call `{ast.unparse(node)}` (literal arguments and "
                                     f"`**name` of a `name = dict(...)` only): {e!r}") from None
    return calls


def test_pace_corpus_covers_edges_and_test_decide():
    from golden.pace_golden import build
    cases = build()["decide"]
    parsed = [([float(x) for x in c["in"][:2]] + [c["in"][2]] + [float(x) for x in c["in"][3:]], c) for c in cases]
    calls = decide_calls_in_pace_test()
    assert len(calls) == 6, calls
    for args, kw in calls:
        want = [float(x) for x in args[:2]] + [args[2]] + [float(kw[k]) for k in ("target_lag", "max_speed", "max_lag")]
        assert any(p == want for p, _ in parsed), f"test_decide's case {args} {kw} is not in the corpus"

    def some(what, test):
        assert any(test(p, c) for p, c in parsed), f"no case where {what}"
    reaches = (lambda s, b, n, t, v, m: not (m > 0 and b > m and n > 0) and b - t > 0 and v > 1.0 and s > 0)
    some("max_lag is 0", lambda p, c: p[5] == 0)
    some("max_lag is 0 with a backlog and newer sentences", lambda p, c: p[5] == 0 and p[1] > p[3] and p[2] > 0)
    some("newer is 0 past max_lag", lambda p, c: p[2] == 0 and p[5] > 0 and p[1] > p[5])
    some("a sentence is dropped", lambda p, c: c["out"] is None)
    some("excess equals sentence_s", lambda p, c: reaches(*p) and p[1] - p[3] == p[0])
    some("excess exceeds sentence_s", lambda p, c: reaches(*p) and p[1] - p[3] > p[0])
    some("max_speed is 1.0 with an excess", lambda p, c: p[4] == 1.0 and p[1] > p[3] and p[0] > 0)
    some("sentence_s is 0 with an excess", lambda p, c: p[0] == 0 and p[1] > p[3] and p[4] > 1.0)
    for i, name in enumerate(("sentence_s", "backlog_s", None, "target_lag", None, "max_lag")):
        if name:
            some(f"{name} is negative", lambda p, c, i=i: p[i] < 0)
    some("the speed lies strictly between 1.0 and max_speed",
         lambda p, c: c["out"] is not None and 1.0 < float(c["out"]) < p[4])
    some("an input is NaN", lambda p, c: any(x != x for x in p))
    some("an input is infinite", lambda p, c: any(abs(x) == float("inf") for x in p))


def test_stretch_golden_matches_python():
    from golden.stretch_golden import EXPECTED, build, diff, file_problems
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build()) + file_problems(expected)
    assert not problems, "\n".join(problems[:20])


def test_stretch_drifted_golden_names_the_case():
    import numpy as np
    from golden import stretch_golden
    got = stretch_golden.build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["stretch"] if c["in"] != c["out"])
    samples = np.frombuffer((stretch_golden.AUDIO / case["out"]).read_bytes(), dtype="<i2").copy()
    samples[len(samples) // 2] += 1
    case["out"] = stretch_golden.name(samples)
    problems = stretch_golden.diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["stretch"].pop()
    assert f"stretch {lost['id']}: in the golden file, not in the corpus" in stretch_golden.diff(got, gone)


def test_stretch_missing_changed_and_stray_audio_files_are_reported():
    import shutil
    import tempfile
    from golden import stretch_golden
    got = stretch_golden.build()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for f in stretch_golden.AUDIO.iterdir():
            shutil.copy(f, folder / f.name)
        victim = got["stretch"][0]
        (folder / victim["out"]).unlink()
        (folder / "stray.i16").write_bytes(b"\0\0")
        other = next(c for c in got["stretch"] if c["out"] not in (victim["out"], victim["in"]))
        data = bytearray((folder / other["out"]).read_bytes())
        data[0] ^= 1
        (folder / other["out"]).write_bytes(bytes(data))
        problems = stretch_golden.file_problems(got, folder)
    assert any(victim["id"] in p and "missing" in p for p in problems), problems
    assert any(other["id"] in p and "recorded samples" in p for p in problems), problems
    assert "stray.i16: no stretch case names it" in problems, problems


def test_stretch_regenerating_only_adds_cases():
    from golden import stretch_golden
    corpus = json.loads(stretch_golden.CASES.read_text(encoding="utf-8"))
    small = dict(corpus, stretch=[c for c in corpus["stretch"] if c["signal"] == "tone-440"])
    current = stretch_golden.regenerate(None, "b1", small)
    small["stretch"].append({"id": "added-later", "signal": "tone-440", "tempo": 1.4, "tags": []})
    grown = stretch_golden.regenerate(current, "b1", small)
    assert any(c["id"] == "added-later" for c in grown["stretch"])
    changed = json.loads(json.dumps(current))
    changed["stretch"][0]["out"] = "0000000000000000.i16"
    try:
        stretch_golden.regenerate(changed, "b1", small)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded stretch output moved without a new baseline")
    assert stretch_golden.regenerate(changed, "b2", small)["stretch"][0]["out"] != "0000000000000000.i16"


def test_stretch_bad_corpus_is_refused():
    from golden import stretch_golden
    corpus = json.loads(stretch_golden.CASES.read_text(encoding="utf-8"))
    small = dict(corpus, stretch=[c for c in corpus["stretch"] if c["signal"] == "tone-440"])
    tone = small["stretch"][0]
    for bad in (dict(tone, signal="nowhere"), dict(tone, tempo="1.3"), dict(tone, tempo=None), dict(tone, tempo=0)):
        try:
            stretch_golden.build(dict(small, stretch=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a case {bad} was accepted")
    sig = next(s for s in corpus["signals"] if s["id"] == "tone-440")
    gaps = next(s for s in corpus["signals"] if s["kind"] == "gaps")
    for bad_sig in (dict(sig, kind="chirp"), dict(sig, rate="24000"), dict(sig, rate=0), dict(sig, samples=10),
                    dict(gaps, id=sig["id"], on=0), dict(gaps, id=sig["id"], off=-0.01)):
        try:
            stretch_golden.build(dict(small, signals=[bad_sig], stretch=[tone]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a signal {bad_sig} was accepted")
    try:
        stretch_golden.build(dict(small, stretch=[tone, tone]))
    except ValueError as e:
        assert tone["id"] in str(e), e
    else:
        raise AssertionError("a repeated stretch case id was accepted")


def stretch_calls_in_pace_test() -> list[float]:
    """The tempo of every pace.stretch call in pace_test.py's test_stretch."""
    tree = ast.parse((HERE / "pace_test.py").read_text(encoding="utf-8"))
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "test_stretch")
    tempos = []
    for node in ast.walk(fn):
        if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "stretch":
            try:
                tempos.append(float(ast.literal_eval(node.args[1])))
            except (IndexError, ValueError) as e:
                raise AssertionError(f"cannot read test_stretch's call `{ast.unparse(node)}`: {e!r}") from None
    return tempos


def test_stretch_corpus_covers_edges_and_test_stretch():
    import numpy as np
    import pace_test
    from golden import stretch_golden
    corpus = json.loads(stretch_golden.CASES.read_text(encoding="utf-8"))
    signals = {s["id"]: s for s in corpus["signals"]}
    made = {sid: stretch_golden.signal(s) for sid, s in signals.items()}
    cases = stretch_golden.build()["stretch"]

    def some(what, test):
        assert any(test(c, signals[c["signal"]], made[c["signal"]]) for c in cases), f"no case where {what}"
    for kind in ("tone", "harmonics", "noise", "silence", "gaps"):
        some(f"the input is a {kind}", lambda c, s, x, kind=kind: s["kind"] == kind)
    some("the input reaches -32768 and 32767", lambda c, s, x: x.min() == -32768 and x.max() == 32767)
    some("the input is shorter than 0.1 s", lambda c, s, x: len(x) < c["rate"] // 10)
    some("the input is exactly rate // 10 samples", lambda c, s, x: len(x) == c["rate"] // 10)
    some("the input is rate // 10 - 1 samples", lambda c, s, x: len(x) == c["rate"] // 10 - 1)
    some("the tempo is below 1", lambda c, s, x: float(c["tempo"]) < 0.99)
    some("the tempo is 1.0", lambda c, s, x: float(c["tempo"]) == 1.0)
    some("the tempo is within 0.01 of 1.0 but not 1.0", lambda c, s, x: 0 < abs(float(c["tempo"]) - 1.0) < 0.01)
    some("the tempo is just past 0.01 from 1.0", lambda c, s, x: 0.01 <= abs(float(c["tempo"]) - 1.0) < 0.011)
    some("the tempo is above 1", lambda c, s, x: float(c["tempo"]) > 1.01)
    some("the frame length is odd", lambda c, s, x: int(c["rate"] * 0.030) % 2 == 1 and len(x) >= c["rate"] // 10)
    some("the output is empty", lambda c, s, x: c["out_len"] == 0 and len(x) >= c["rate"] // 10)
    some("the splice search range is 0", lambda c, s, x: int(c["rate"] * 0.010) == 0 and c["out_len"] != len(x))
    assert len({c["rate"] for c in cases}) >= 3, "fewer than three sample rates"
    tone = made["test-stretch-tone"]
    assert signals["test-stretch-tone"]["rate"] == pace_test.RATE
    assert np.array_equal(tone, pace_test.tone(2.0)), "test-stretch-tone is not test_stretch's input"
    tempos = stretch_calls_in_pace_test()
    assert tempos, "no pace.stretch call in test_stretch"
    for tempo in tempos:
        assert any(c["signal"] == "test-stretch-tone" and float(c["tempo"]) == tempo for c in cases), \
            f"test_stretch's tempo {tempo} is not in the corpus"


def test_stretch_test_case_keeps_pitch_and_length():
    import numpy as np
    import pace_test
    from golden import stretch_golden
    expected = json.loads(stretch_golden.EXPECTED.read_text(encoding="utf-8"))
    case = next(c for c in expected["stretch"] if c["id"] == "test-stretch-1.25")
    assert case["rate"] == pace_test.RATE, "dominant_hz measures at pace_test.RATE"
    y = np.frombuffer((stretch_golden.AUDIO / case["out"]).read_bytes(), dtype="<i2")
    assert abs(len(y) - case["in_len"] / 1.25) < 2, len(y)
    assert abs(pace_test.dominant_hz(y) - 220.0) < 3, pace_test.dominant_hz(y)


def test_stretch_gaps_past_int16_are_clipped():
    from golden import stretch_golden
    x = stretch_golden.signal({"id": "loud-gaps", "kind": "gaps", "rate": 24000, "samples": 2400, "hz": 100.0,
                               "amp": 40000, "on": 0.05, "off": 0.01})
    assert x.min() == -32768 and x.max() == 32767, (x.min(), x.max())


def test_stretch_write_refuses_past_the_budget_and_writes_nothing():
    import tempfile
    from golden import stretch_golden
    with tempfile.TemporaryDirectory() as tmp:
        audio, expected = Path(tmp) / "audio", Path(tmp) / "stretch.json"
        try:
            stretch_golden.write("b1", audio=audio, expected=expected, budget=1000)
        except ValueError as e:
            assert "1000-byte budget" in str(e), e
        else:
            raise AssertionError("a golden past its budget was written")
        assert not expected.exists() and not audio.exists()
        stretch_golden.write("b1", audio=audio, expected=expected)
        (audio / "stray.i16").write_bytes(b"\0\0")
        stretch_golden.write("b1", audio=audio, expected=expected)
        written = json.loads(expected.read_text(encoding="utf-8"))
        assert not stretch_golden.file_problems(written, audio), stretch_golden.file_problems(written, audio)


def test_stretch_golden_stays_small():
    from golden import stretch_golden
    total = stretch_golden.size()
    problem = stretch_golden.size_problem(total)
    assert problem is None, problem
    assert total > 0, "the stretch golden is missing"
    over = stretch_golden.size_problem(stretch_golden.BUDGET + 1)
    assert over and str(stretch_golden.BUDGET + 1) in over, over


def test_settings_golden_matches_python():
    from golden.settings_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def settings_recorded_texts(golden: dict) -> list[tuple[str, str]]:
    texts = [(c["id"], c["text"]) for kind in ("load", "built") for c in golden[kind] if "text" in c]
    for c in golden["profiles"]:
        texts.append((c["id"] + " base", c["base"]))
        if "text" in c["applied"]:
            texts.append((c["id"] + " applied", c["applied"]["text"]))
    return texts


def test_settings_recorded_text_reads_back_in_python():
    import os
    import tempfile
    from golden.settings_golden import EXPECTED
    from mt import settings
    texts = settings_recorded_texts(json.loads(EXPECTED.read_text(encoding="utf-8")))
    assert len(texts) > 80, len(texts)
    with tempfile.TemporaryDirectory() as d:
        src, out = Path(d) / "rust.json", Path(d) / "sub" / "python.json"
        for cid, text in texts:
            src.write_bytes(text.replace("\n", os.linesep).encode("utf-8"))
            settings.save(settings.load(src), out)
            assert out.read_bytes() == src.read_bytes(), f"{cid}: Python does not write the recorded text back"


def test_settings_drift_and_regenerating():
    from golden import settings_golden
    got = settings_golden.build()
    drifted = json.loads(json.dumps(got))
    case = drifted["load"][20]
    case["text"] = case["text"].replace('"vi"', '"vn"', 1)
    problems = settings_golden.diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["paths"].pop()
    assert f"paths {lost['id']}: in the golden file, not in the corpus" in settings_golden.diff(got, gone)
    corpus = json.loads(settings_golden.CASES.read_text(encoding="utf-8"))
    current = settings_golden.regenerate(None, "b1", corpus)
    corpus["load"].append({"id": "added-later", "tags": [], "file": '{"terms": "later"}'})
    grown = settings_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["load"])
    changed = json.loads(json.dumps(current))
    changed["built"][0]["text"] = "stale"
    try:
        settings_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded settings output moved without a new baseline")
    assert settings_golden.regenerate(changed, "b2", corpus)["built"][0]["text"] != "stale"
    bad_cases = [("load", {"id": "two-inputs", "file": "{}", "missing": True}),
                 ("load", {"id": "no-input"}),
                 ("built", {"id": "unknown-field", "set": [["listen.bogus", 1]]}),
                 ("built", {"id": "bad-set", "set": [["terms"]]}),
                 ("profiles", {"id": "no-profile", "base": {"set": []}}),
                 ("profiles", {"id": "base-raises", "base": {"file": "[]"}, "profile": "{}"}),
                 ("paths", {"id": "odd-env", "env": {"PATH": "C:\\"}}),
                 ("load", dict(corpus["load"][0]))]
    for kind, bad in bad_cases:
        try:
            settings_golden.build(dict(corpus, **{kind: corpus[kind] + [bad]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"the {kind} case {bad} was accepted")


def test_settings_corpus_covers_hard_cases():
    from golden import settings_golden
    corpus = json.loads(settings_golden.CASES.read_text(encoding="utf-8"))
    tags = {t for kind in settings_golden.KINDS for c in corpus[kind] for t in c["tags"]}
    need = {"missing-fields", "renamed:ptt", "renamed:alt_dst", "renamed:lines", "renamed:layout", "renamed:voice",
            "renamed:speed", "renamed:voice-switch", "renamed:tray_hint_shown", "profile", "wrong-type", "wrong-value",
            "unknown-key", "empty-file", "broken-file", "missing-file", "non-object", "raises", "clamp", "strings",
            "from:test_settings_roundtrip", "from:test_profiles", "from:test_transcript_settings",
            "from:test_notes_settings"}
    assert need <= tags, f"no case tagged {sorted(need - tags)}"
    got = settings_golden.build(corpus)
    raised = {c.get("raises") for c in got["load"]} | {c["applied"].get("raises") for c in got["profiles"]}
    assert {"TypeError", "AttributeError", "OverflowError", "ZeroDivisionError", "ValueError"} <= raised, raised
    test_profiles = next(c for c in got["profiles"] if c["id"] == "test-profiles")
    snap = json.loads(test_profiles["snapshot"])
    assert "profiles" not in snap and "hotkeys" not in snap and "transcript_opacity" not in snap
    applied = json.loads(test_profiles["applied"]["text"])
    assert applied["listen"]["src"] == "ja" and applied["terms"] == "Sony" and applied["hotkeys"] is False
    assert "Nhật" in applied["profiles"]


GOLDEN_MODULES = ("text", "fillers", "events", "pace", "stretch", "settings")


def write_golden(args: list[str]) -> Path:
    """`--write <module> <label>`: rewrites that module's golden file only."""
    if len(args) != 2 or args[0] not in GOLDEN_MODULES:
        raise ValueError(f"usage: python tests/golden_test.py --write <{'|'.join(GOLDEN_MODULES)}> <baseline label>")
    import importlib
    return importlib.import_module(f"golden.{args[0]}_golden").write(args[1])


def test_write_takes_one_module_and_its_label():
    from golden import fillers_golden, text_golden
    for bad in ([], ["b1"], ["all", "b1"], ["fillers"], ["fillers", "b1", "text"]):
        try:
            write_golden(bad)
        except ValueError as e:
            assert "usage" in str(e), e
        else:
            raise AssertionError(f"--write {bad} was accepted")
    calls, saved = [], (text_golden.write, fillers_golden.write)
    try:
        text_golden.write = lambda label: calls.append(("text", label))
        fillers_golden.write = lambda label: calls.append(("fillers", label))
        write_golden(["fillers", "b2"])
        write_golden(["text", "b1"])
    finally:
        text_golden.write, fillers_golden.write = saved
    assert calls == [("fillers", "b2"), ("text", "b1")], calls


TEST_MAP = HERE.parent / "docs" / "parity" / "python-tests.md"
TEST_MAP_CLASSES = {"rust", "ui", "drop-tk", "drop-tool"}


def python_tests() -> set[str]:
    """Top-level test_* functions, as runner.py runs them, and mock_test's cases named by their "ok" line."""
    names = set()
    for file in ("app_test.py", "pace_test.py"):
        tree = ast.parse((HERE / file).read_text(encoding="utf-8"))
        names |= {f"tests/{file} › {n.name}" for n in tree.body
                  if isinstance(n, ast.FunctionDef) and n.name.startswith("test_")}
    names |= {f"tests/mock_test.py › test_cli_engines › {case}"
              for case in mock_cases((HERE / "mock_test.py").read_text(encoding="utf-8"))}
    return names


def mock_cases(source: str) -> list[str]:
    """Each case's name from its print("ok  <case>") line; an "ok" line in another form fails, not passes unmapped."""
    lines = [line.strip() for line in source.splitlines() if re.search(r"""print\(f?["']ok\b""", line)]
    matches = {line: re.match(r'print\("ok  ([^"{}]+?)(?: ->)?"', line) for line in lines}
    odd = [line for line, m in matches.items() if not m]
    assert not odd, "mock_test \"ok\" lines not in the form print(\"ok  <case>\"): " + "; ".join(odd)
    return [m[1] for m in matches.values()]


def map_rows(table: str) -> list[list[str]]:
    rows = []
    for line in table.splitlines():
        if line.startswith("| `tests/"):
            rows.append([cell.strip() for cell in line.strip().strip("|").split("|")])
    return rows


def map_problems(table: str, tests: set[str]) -> list[str]:
    """Missing and stale rows, repeated rows, and rows whose class, crate or change is not filled in."""
    problems, seen = [], set()
    for row in map_rows(table):
        name = row[0].strip("`")
        if name in seen:
            problems.append(f"repeated row: {name}")
        seen.add(name)
        if len(row) != 7:
            problems.append(f"{name}: {len(row)} columns, expected 7")
            continue
        _, _, _, cls, crate, _, change = row
        if cls not in TEST_MAP_CLASSES:
            problems.append(f"{name}: unknown class {cls!r}")
        elif cls in ("rust", "ui") and (crate in ("", "—") or not re.match(r"(C(0[1-9]|[1-3]\d|40)|UI)\b", change)):
            problems.append(f"{name}: a {cls} row needs a target crate and a receiving change")
    problems += [f"missing row: {n}" for n in sorted(tests - seen)]
    problems += [f"stale row: {n}" for n in sorted(seen - tests)]
    return problems


def test_python_test_map_matches_the_tests():
    problems = map_problems(TEST_MAP.read_text(encoding="utf-8"), python_tests())
    assert not problems, "\n".join(problems)


def test_python_test_map_names_missing_and_stale_rows():
    row = "| `tests/app_test.py › test_{}` | behaviour | F-50 | rust | mt-core | 1 | C06 |"
    table = "\n".join(row.format(n) for n in ("kept", "gone"))
    problems = map_problems(table, {"tests/app_test.py › test_kept", "tests/app_test.py › test_new"})
    assert problems == ["missing row: tests/app_test.py › test_new",
                        "stale row: tests/app_test.py › test_gone"], problems


def test_python_test_map_rows_are_complete():
    tests = {f"tests/app_test.py › test_{n}" for n in ("a", "b", "c", "d")}
    table = "\n".join([
        "| `tests/app_test.py › test_a` | behaviour | F-50 | port | mt-core | 1 | C06 |",
        "| `tests/app_test.py › test_b` | behaviour | F-50 | rust | — | 1 | C06 |",
        "| `tests/app_test.py › test_c` | behaviour | F-33 | ui | ui (Tauri) | screenshot | later |",
        "| `tests/app_test.py › test_d` | behaviour | — | drop-tk | — | — | — |",
    ])
    problems = map_problems(table, tests)
    assert problems == [
        "tests/app_test.py › test_a: unknown class 'port'",
        "tests/app_test.py › test_b: a rust row needs a target crate and a receiving change",
        "tests/app_test.py › test_c: a ui row needs a target crate and a receiving change",
    ], problems


def test_python_test_map_names_repeated_and_broken_rows():
    row = "| `tests/app_test.py › test_a` | behaviour | F-50 | rust | mt-core | 1 | C06 |"
    broken = "| `tests/app_test.py › test_b` | a | b | F-50 | rust | mt-core | 1 | C06 |"  # a "|" in a description
    problems = map_problems("\n".join([row, row, broken]), {"tests/app_test.py › test_a", "tests/app_test.py › test_b"})
    assert problems == ["repeated row: tests/app_test.py › test_a",
                        "tests/app_test.py › test_b: 8 columns, expected 7"], problems


def test_python_test_map_reads_every_mock_case():
    source = '\n'.join(['    print("ok  soniox listen")', '    print("ok  soniox speak ->", seen)',
                        '    print("ok  Gemini-2 listen")', '    print("ALL PASSED")'])
    assert mock_cases(source) == ["soniox listen", "soniox speak", "Gemini-2 listen"], mock_cases(source)
    for odd in ('print(f"ok  {name} listen")', "print('ok  openai speak')", 'print("ok openai listen")'):
        try:
            mock_cases(source + "\n    " + odd)
        except AssertionError as e:
            assert odd in str(e), e
        else:
            raise AssertionError(f"an \"ok\" line the map cannot name passed: {odd}")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] == ["--write"]:
        try:
            print("wrote", write_golden(args[1:]))
        except ValueError as e:
            sys.exit(str(e))
        sys.exit(0)
    sys.exit(run(globals()))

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


CAPTION_TESTS = {"test_captions": "from-test-captions", "test_caption_speakers": "from-test-caption-speakers",
                 "test_caption_paragraphs": "from-test-caption-paragraphs",
                 "test_caption_paragraphs_late_translation": "from-test-caption-paragraphs-late-translation",
                 "test_live_caption_fillers": "from-test-live-caption-fillers"}
CAPTION_HARD_CASES = {"late-translation", "same", "same-partial", "speaker-change-mid-sentence", "new-connection",
                      "clear", "long-talk", "two-directions", "eviction", "keep", "py-space"}


def test_captions_golden_matches_python():
    from golden.captions_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_captions_drifted_golden_names_the_case_and_step():
    from golden.captions_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    script = next(s for s in drifted["scripts"] if len(s["ops"]) > 5)
    script["ops"][5]["paragraphs"]["updated"] += 1
    problems = diff(drifted, got)
    assert problems and script["id"] in problems[0] and "step 5" in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["speaker_name"].pop()
    assert f"speaker_name {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_captions_regenerating_only_adds_cases():
    from golden import captions_golden
    corpus = json.loads(captions_golden.CASES.read_text(encoding="utf-8"))
    current = captions_golden.regenerate(None, "b1", corpus)
    corpus["scripts"].append({"id": "added-later", "tags": [], "ops": [["src", "New."]]})
    grown = captions_golden.regenerate(current, "b1", corpus)
    assert any(s["id"] == "added-later" for s in grown["scripts"])
    changed = json.loads(json.dumps(current))
    changed["speaker_name"][0]["out"] = "stale"
    try:
        captions_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded captions output moved without a new baseline")
    assert captions_golden.regenerate(changed, "b2", corpus)["speaker_name"][0]["out"] != "stale"


def test_captions_bad_corpus_is_refused():
    from golden import captions_golden
    corpus = json.loads(captions_golden.CASES.read_text(encoding="utf-8"))
    for bad_ops in ([], [["bogus", "x"]], [["src", 3]], [["pause", "700"]], [["pause", True]], [["endpoint", "x"]],
                    [["clear", ""]], [["src", "x", "both"]], [["src"]]):
        try:
            captions_golden.build(dict(corpus, scripts=[{"id": "bad", "tags": [], "ops": bad_ops}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a script with ops {bad_ops} was accepted")
    for keep in (-1, 1.5, True):
        try:
            captions_golden.build(dict(corpus, scripts=[{"id": "bad", "tags": [], "keep": keep, "ops": [["src", "x"]]}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"keep {keep!r} was accepted")
    repeated = dict(corpus, scripts=corpus["scripts"] + corpus["scripts"][:1])
    try:
        captions_golden.build(repeated)
    except ValueError as e:
        assert corpus["scripts"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated script id was accepted")


def caption_inputs(source: str, name: str) -> tuple[set, set]:
    """The (kind, payload) events test `name` in `source` feeds, also through a loop over constants, and the texts
    it gives `live`."""
    from golden.captions_golden import EMPTY_KINDS, TEXT_KINDS
    kinds = TEXT_KINDS | EMPTY_KINDS | {"pause"}
    tree = ast.parse(source)
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == name)
    events, texts = set(), set()
    for node in ast.walk(fn):
        pair = None
        if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "feed" and len(node.args) == 2:
            pair = node.args
        elif isinstance(node, ast.Tuple) and len(node.elts) == 2:
            pair = node.elts
        if pair and all(isinstance(a, ast.Constant) for a in pair) and pair[0].value in kinds:
            events.add((pair[0].value, pair[1].value))
        if (isinstance(node, ast.For) and isinstance(node.target, ast.Name)
                and isinstance(node.iter, (ast.Tuple, ast.List))
                and all(isinstance(e, ast.Constant) for e in node.iter.elts)):
            for call in ast.walk(node):
                if (isinstance(call, ast.Call) and getattr(call.func, "attr", "") == "feed" and len(call.args) == 2
                        and isinstance(call.args[0], ast.Constant) and call.args[0].value in kinds
                        and isinstance(call.args[1], ast.Name) and call.args[1].id == node.target.id):
                    events |= {(call.args[0].value, e.value) for e in node.iter.elts}
        if (isinstance(node, ast.Call) and getattr(node.func, "id", "") == "live" and node.args
                and isinstance(node.args[0], ast.Constant)):
            texts.add(node.args[0].value)
    return events, texts


def uncovered_texts(texts: set, payloads: list[str]) -> list[str]:
    """The texts no single payload holds (a blank text is held by any)."""
    return sorted(t for t in texts if not any(t.strip() in p for p in payloads))


def test_captions_corpus_covers_hard_cases_and_the_python_tests():
    from golden.captions_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for s in corpus["scripts"] for t in s["tags"]}
    assert CAPTION_HARD_CASES <= tags, f"missing: {sorted(CAPTION_HARD_CASES - tags)}"
    assert any(len({op[2] for op in s["ops"] if len(op) == 3}) == 2 for s in corpus["scripts"]), "no two-direction script"
    for test, tag in CAPTION_TESTS.items():
        scripts = [s for s in corpus["scripts"] if tag in s["tags"]]
        assert scripts, f"no script tagged {tag}"
        fed = {(op[0], op[1]) for s in scripts for op in s["ops"]}
        payloads = [op[1] for s in scripts for op in s["ops"] if isinstance(op[1], str)]
        events, texts = caption_inputs((HERE / "app_test.py").read_text(encoding="utf-8"), test)
        assert events or texts, f"read nothing from {test}"
        assert events <= fed, f"{test}: events not in the corpus: {sorted(events - fed, key=str)}"
        missing = uncovered_texts(texts, payloads)
        assert not missing, f"{test}: texts not in the corpus: {missing}"


def test_caption_inputs_reads_loops_and_checks_single_payloads():
    source = "\n".join([
        "def test_x():",
        "    c.feed('src', 'Hi.')",
        "    for s in ('One.', ' Two.'):",
        "        c.feed('same', s)",
        "    for k, p in (('speaker', '1'), ('pause', 700)):",
        "        c.feed(k, p)",
        "    assert live('ok so') == 'ok so'",
    ])
    events, texts = caption_inputs(source, "test_x")
    assert events == {("src", "Hi."), ("same", "One."), ("same", " Two."), ("speaker", "1"), ("pause", 700)}, events
    assert texts == {"ok so"}, texts
    assert uncovered_texts({"ok so"}, ["fine ok", " so it goes"]) == ["ok so"]
    assert uncovered_texts({"ok so", " "}, ["well, ok so."]) == []


TRANSCRIPT_TESTS = {"test_transcript": "from-test-transcript",
                    "test_transcript_keeps_order_behind_held_entry": "from-test-transcript-keeps-order-behind-held-entry",
                    "test_transcript_fillers": "from-test-transcript-fillers",
                    "test_transcript_speakers_and_echo": "from-test-transcript-speakers-and-echo",
                    "test_transcript_listeners": "from-test-transcript-listeners",
                    "test_transcript_pause_paragraphs": "from-test-transcript-pause-paragraphs",
                    "test_transcript_live_line": "from-test-transcript-live-line",
                    "test_speaker_names_by_gender": "from-test-speaker-names-by-gender"}
# their lines come from a real meeting, or their events from a variable: the corpus has their shape, not their text
TRANSCRIPT_SHAPE_TESTS = {"test_transcript_pairs_by_segment": "from-test-transcript-pairs-by-segment",
                          "test_echo_gate_and_transcript_audio_times": "from-test-echo-gate-and-transcript-audio-times"}
TRANSCRIPT_HARD_CASES = {"two-directions", "held-then-released", "tick-release", "echo-dropped", "pause-paragraph",
                         "max-block-same", "max-block-translated", "max-block-multibyte", "note", "aside",
                         "replay-line", "no-folder", "restart", "ids-run-wide", "restart-same-second", "py-space",
                         "newline-in-text", "span", "broken-listener", "nested-folder", "mishear", "live"}


def test_transcript_golden_matches_python():
    from golden.transcript_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_transcript_drifted_golden_names_the_script_and_step():
    from golden.transcript_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    script = next(s for s in drifted["scripts"] if len(s["ops"]) > 5)
    script["ops"][5]["lines"] += 1
    problems = diff(drifted, got)
    assert problems and script["id"] in problems[0] and "step 5" in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["scripts"].pop()
    assert f"scripts {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_transcript_regenerating_only_adds_scripts():
    from golden import transcript_golden
    corpus = json.loads(transcript_golden.CASES.read_text(encoding="utf-8"))
    current = transcript_golden.regenerate(None, "b1", corpus)
    corpus["scripts"].append({"id": "added-later", "tags": [], "folder": None, "echo": None,
                              "ops": [["src", "New.", "listen"]]})
    grown = transcript_golden.regenerate(current, "b1", corpus)
    assert any(s["id"] == "added-later" for s in grown["scripts"])
    changed = json.loads(json.dumps(current))
    changed["scripts"][0]["end"]["text"] = "stale"
    try:
        transcript_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded transcript output moved without a new baseline")
    assert transcript_golden.regenerate(changed, "b2", corpus)["scripts"][0]["end"]["text"] != "stale"


def test_transcript_bad_corpus_is_refused():
    from golden import transcript_golden
    corpus = json.loads(transcript_golden.CASES.read_text(encoding="utf-8"))
    for bad_ops in ([], [["bogus", "x"]], [["src", 3]], [["pause", "700"]], [["pause", True]], [["endpoint", "x"]],
                    [["span", [1, 2]]], [["span", [1.5]]], [["mishear", {"translation": "x"}]], [["close", ""]],
                    [["tick", None, "listen"]], [["note", None]], [["wait", 0]], [["set_langs", ["en"]]],
                    [["set_gender", ["1", 2]]], [["src", "x", "both"]], [["src"]],
                    # a carriage return reaches the file as is: Python's text mode makes it platform-dependent
                    [["note", "a\rb"]], [["aside", "a\r\nb"]]):
        try:
            transcript_golden.build(dict(corpus, scripts=[{"id": "bad", "tags": [], "folder": None, "echo": None,
                                                           "ops": bad_ops}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a script with ops {bad_ops} was accepted")
    for field, value in (("folder", 3), ("echo", "Okay."), ("title", "a\rb")):
        script = {"id": "bad", "tags": [], "folder": None, "echo": None, "ops": [["src", "x"]]} | {field: value}
        try:
            transcript_golden.build(dict(corpus, scripts=[script]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"{field} {value!r} was accepted")
    repeated = dict(corpus, scripts=corpus["scripts"] + corpus["scripts"][:1])
    try:
        transcript_golden.build(repeated)
    except ValueError as e:
        assert corpus["scripts"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated script id was accepted")


def transcript_inputs(source: str, name: str) -> set:
    """The (direction, kind, payload) events test `name` in `source` feeds a transcript with constants."""
    fn = next(n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name == name)
    return {tuple(a.value for a in node.args) for node in ast.walk(fn)
            if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "feed" and len(node.args) == 3
            and all(isinstance(a, ast.Constant) for a in node.args)}


def test_transcript_corpus_covers_hard_cases_and_the_python_tests():
    from golden.transcript_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for s in corpus["scripts"] for t in s["tags"]}
    assert TRANSCRIPT_HARD_CASES <= tags, f"missing: {sorted(TRANSCRIPT_HARD_CASES - tags)}"
    source = (HERE / "app_test.py").read_text(encoding="utf-8")
    for test, tag in TRANSCRIPT_TESTS.items():
        scripts = [s for s in corpus["scripts"] if tag in s["tags"]]
        assert scripts, f"no script tagged {tag}"
        fed = {(op[2] if len(op) == 3 else "listen", op[0], op[1]) for s in scripts for op in s["ops"]
               if not isinstance(op[1], (list, dict))}
        events = transcript_inputs(source, test)
        assert events, f"read nothing from {test}"
        assert events <= fed, f"{test}: events not in the corpus: {sorted(events - fed, key=str)}"
    for test, tag in TRANSCRIPT_SHAPE_TESTS.items():
        assert any(tag in s["tags"] for s in corpus["scripts"]), f"no script tagged {tag}"
    fn = next(n for n in ast.parse(source).body
              if isinstance(n, ast.FunctionDef) and n.name == "test_transcript_pairs_by_segment")
    real = {n.value.strip() for n in ast.walk(fn) if isinstance(n, ast.Constant) and isinstance(n.value, str)
            and len(n.value.split()) >= 3}
    texts = [op[1] for s in corpus["scripts"] for op in s["ops"] if isinstance(op[1], str)]
    copied = sorted(r for r in real if any(r in t for t in texts))
    assert not copied, f"real-meeting lines in the corpus: {copied}"


SONIOX_TESTS = ("test_soniox_reports_audio_times", "test_soniox_reports_times_per_utterance", "test_soniox_same_partial",
                "test_soniox_pause", "test_same_language", "test_no_translation", "test_mishear", "test_mishear_prompt",
                "test_t0_asked_at_first_sample", "test_language_hints")
SONIOX_HARD_CASES = {"vi-diacritics", "language-switch", "quick-turns", "already-target", "run-on", "fillers-stutter",
                     "mishear-head", "mishear-ai-answer", "mishear-ai-fails", "mishear-timeout", "mishear-empty-answer",
                     "mishear-long-head", "mishear-other-speaker", "mishear-boundaries", "mishear-translated-before",
                     "py-space", "float-times", "null-times", "no-t0", "no-finished", "no-translation", "partials",
                     "pause", "fin"}


def test_soniox_golden_matches_python():
    from golden.soniox_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_soniox_drifted_golden_names_the_case_and_step():
    from golden.soniox_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    stream = next(c for c in drifted["streams"] if len(c["ops"]) > 5)
    stream["ops"][4] = ["msg", 99]
    problems = diff(drifted, got)
    assert problems and stream["id"] in problems[0] and "step 4" in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["hints"].pop()
    assert f"hints {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)
    drifted = json.loads(json.dumps(got))
    drifted["tail_spans"].append(drifted["tail_spans"][0])
    try:
        diff(drifted, got)
    except ValueError as e:
        assert got["tail_spans"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated id in the soniox golden file was accepted")


def test_soniox_regenerating_only_adds_cases():
    from golden import soniox_golden
    corpus = json.loads(soniox_golden.CASES.read_text(encoding="utf-8"))
    current = soniox_golden.regenerate(None, "b1", corpus)
    corpus["hints"].append({"id": "added-later", "tags": [], "src": "ko", "dst": "vi"})
    grown = soniox_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["hints"])
    changed = json.loads(json.dumps(current))
    changed["streams"][0]["ops"][1] = ["msg", 7]
    try:
        soniox_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded soniox output moved without a new baseline")
    assert soniox_golden.regenerate(changed, "b2", corpus)["streams"][0]["ops"][1] != ["msg", 7]


def test_soniox_bad_corpus_is_refused():
    from golden import soniox_golden
    corpus = json.loads(soniox_golden.CASES.read_text(encoding="utf-8"))
    stream = next(c for c in corpus["streams"] if c["id"] == "from-test-mishear")
    bad = {
        "no messages": dict(stream, id="bad", messages=[]),
        "an unknown repair answer": dict(stream, id="bad", repair=[{"maybe": "x"}]),
        "a repair asked more often than it has answers": dict(stream, id="bad", repair=[]),
        "a repair asked twice more than it has answers": dict(
            next(c for c in corpus["streams"] if c["id"] == "mishear-held-across-boundaries"), id="bad",
            repair=[{"text": "a"}, {"text": "b"}]),
        "a repair answer never asked for": dict(stream, id="bad", repair=[{"text": "a"}, {"text": "b"}]),
        "a zero t0": dict(stream, id="bad", t0=0.0),
        "an int t0": dict(stream, id="bad", t0=1000),
    }
    for what, case in bad.items():
        try:
            soniox_golden.build(dict(corpus, streams=[case]))
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a stream with {what} was accepted")
    try:
        soniox_golden.build(dict(corpus, hints=corpus["hints"] + corpus["hints"][:1]))
    except ValueError as e:
        assert corpus["hints"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated soniox case id was accepted")


def soniox_test_texts(source: str, name: str) -> set:
    """The token texts test `name` in `source` sends: `"text"` values of dict literals and the first argument of its
    `tok(...)` / `w(...)` helpers, without the `<end>` and `<fin>` markers."""
    fn = next(n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name == name)
    texts = set()
    for node in ast.walk(fn):
        if isinstance(node, ast.Dict):
            for k, v in zip(node.keys, node.values):
                if isinstance(k, ast.Constant) and k.value == "text" and isinstance(v, ast.Constant):
                    texts.add(v.value)
        if (isinstance(node, ast.Call) and getattr(node.func, "id", "") in ("tok", "w") and node.args
                and isinstance(node.args[0], ast.Constant) and isinstance(node.args[0].value, str)):
            texts.add(node.args[0].value)
    return texts - {"<end>", "<fin>"}


def test_soniox_corpus_covers_hard_cases_and_the_python_tests():
    from golden.soniox_golden import CASES, build
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for kind in ("streams", "tail_spans", "hints") for c in corpus[kind] for t in c["tags"]}
    assert SONIOX_HARD_CASES <= tags, f"missing: {sorted(SONIOX_HARD_CASES - tags)}"
    source = (HERE / "app_test.py").read_text(encoding="utf-8")
    for test in SONIOX_TESTS:
        tag = "from-test-" + test.removeprefix("test_").replace("_", "-")
        assert tag in tags, f"no case tagged {tag}"
        sent = soniox_test_texts(source, test)
        if test in ("test_mishear_prompt", "test_language_hints"):
            assert not sent, f"{test} sends tokens now: {sorted(sent)}"
            continue
        assert sent, f"read no token text from {test}"
        cased = {t["text"] for c in corpus["streams"] if tag in c["tags"] for m in c["messages"] for t in m["tokens"]}
        assert sent <= cased, f"{test}: token texts not in its cases: {sorted(sent - cased)}"
    tree = ast.parse(source)
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "test_language_hints")
    asked = {tuple(a.value for a in n.args) for n in ast.walk(fn)
             if isinstance(n, ast.Call) and getattr(n.func, "attr", "") == "language_hints"}
    hinted = {(c["src"], c["dst"]) for c in corpus["hints"] if "from-test-language-hints" in c["tags"]}
    assert asked and asked <= hinted, f"language_hints pairs not in the corpus: {sorted(asked - hinted)}"
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "test_mishear_prompt")
    prompts = {tuple(a.value.strip() for a in n.args[:3]) for n in ast.walk(fn)
               if isinstance(n, ast.Call) and getattr(n.func, "attr", "") == "prompt"
               and all(isinstance(a, ast.Constant) for a in n.args[:3])}
    repaired = {tuple(x.strip() for x in op[1:4]) for s in build(corpus)["streams"] for op in s["ops"]
                if op[0] == "repair"}
    assert prompts and prompts <= repaired, f"mishear prompts no stream asks for: {sorted(prompts - repaired)}"


SONIOX_CLIENT_SCENARIOS = {"session", "from-mock-test", "terms", "translation-terms", "hints", "diarize", "vi-diacritics",
                           "wrong-key", "server-closes", "clean-end", "finalize", "no-translation", "audio-fails",
                           "server-error", "error-before-tokens", "server-closes-error", "connection-lost", "t0-known",
                           "t0-asked", "t0-asked-zero", "t0-asked-null"}


def test_soniox_client_golden_matches_python():
    from golden.soniox_client_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def mock_stt_texts(source: str) -> set:
    """The token texts the fake Soniox STT server of tests/mock_test.py sends, without the `<end>` marker."""
    fn = next(n for n in ast.parse(source).body if isinstance(n, ast.AsyncFunctionDef) and n.name == "soniox_stt")
    texts = set()
    for node in ast.walk(fn):
        if isinstance(node, ast.Call) and getattr(node.func, "id", "") == "tok" and isinstance(node.args[0], ast.Constant):
            texts.add(node.args[0].value)
        if isinstance(node, ast.Dict):
            texts |= {v.value for k, v in zip(node.keys, node.values)
                      if isinstance(k, ast.Constant) and k.value == "text" and isinstance(v, ast.Constant)}
    return texts - {"<end>"}


def test_soniox_client_corpus_covers_the_scenarios():
    from golden.soniox_client_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert SONIOX_CLIENT_SCENARIOS <= tags, f"missing: {sorted(SONIOX_CLIENT_SCENARIOS - tags)}"
    sent = mock_stt_texts((HERE / "mock_test.py").read_text(encoding="utf-8"))
    assert sent, "read no token text from mock_test.py"
    cased = {t["text"] for c in corpus["sessions"] if "from-mock-test" in c["tags"]
             for s in c["server"] for m in s.get("send", []) for t in m.get("tokens", [])}
    assert sent <= cased, f"mock_test token texts not in the session: {sorted(sent - cased)}"


def test_soniox_client_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import soniox_client_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus["sessions"] = [c for c in corpus["sessions"] if c["id"] in ("mock-session", "wrong-key")]
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    drifted["sessions"][0]["ops"][2] = ["binary", "00"]
    problems = g.diff(drifted, current)
    assert problems and "mock-session" in problems[0] and "step 2" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded soniox_client output moved without a new baseline")
    fewer = dict(corpus, sessions=corpus["sessions"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["sessions"]] == ["mock-session", "wrong-key"], grown["sessions"]


def test_soniox_client_bad_corpus_is_refused():
    from golden import soniox_client_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "wrong-key")
    bad = {
        "an unknown audio item": dict(base, id="bad", audio=["silence"]),
        "audio after a hold": dict(base, id="bad", audio=["hold", {"pcm": 2, "seed": 0}]),
        "a step that never runs": dict(base, id="bad", server=[{"after": 9, "close": 1000}]),
        "an unknown step field": dict(base, id="bad", server=[{"after": 4, "close": 1000, "wait": 1}]),
        "no end": dict(base, id="bad", server=[{"after": 2, "send": [{"tokens": []}]}]),
        "an end before the audio is sent": dict(base, id="bad", server=[{"after": 1, "close": 1000}]),
        "an int t0": dict(base, id="bad", t0=100),
        "a step racing the close failing audio makes": dict(
            base, id="bad", audio=[{"pcm": 2, "seed": 0}, {"fail": "x"}], server=[{"after": 2, "close": 1000}]),
    }
    for what, case in bad.items():
        try:
            g.build(dict(corpus, sessions=[case]))
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a session with {what} was accepted")
    try:
        g.build(dict(corpus, sessions=[base, base]))
    except ValueError as e:
        assert "wrong-key" in str(e), e
    else:
        raise AssertionError("a repeated soniox_client case id was accepted")


OPENAI_RT_SCENARIOS = {"session", "listen", "from-mock-test", "want-audio", "no-audio", "near-field",
                       "no-noise-reduction", "transcribe-model", "error-event", "unknown-event", "missing-delta",
                       "vi-diacritics", "drain", "server-closes", "clean-end", "server-closes-error", "connection-lost",
                       "closed-early", "hold", "audio-fails"}


def test_openai_rt_golden_matches_python():
    from golden.openai_rt_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def mock_openai_deltas(source: str) -> set:
    """The transcript deltas the fake OpenAI server of tests/mock_test.py sends."""
    fn = next(n for n in ast.parse(source).body if isinstance(n, ast.AsyncFunctionDef) and n.name == "openai_rt")
    return {v.value for node in ast.walk(fn) if isinstance(node, ast.Dict)
            for k, v in zip(node.keys, node.values)
            if isinstance(k, ast.Constant) and k.value == "delta" and isinstance(v, ast.Constant)}


def test_openai_rt_corpus_covers_the_scenarios():
    from golden.openai_rt_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert OPENAI_RT_SCENARIOS <= tags, f"missing: {sorted(OPENAI_RT_SCENARIOS - tags)}"
    sent = mock_openai_deltas((HERE / "mock_test.py").read_text(encoding="utf-8"))
    assert sent, "read no transcript delta from mock_test.py"
    mocked = [c for c in corpus["sessions"] if "from-mock-test" in c["tags"]]
    runs = {(c["dst"], c["want_audio"], c["near_field"]) for c in mocked}
    assert {("en", True, True), ("vi", False, False)} <= runs, runs  # mock_test's speak and listen runs
    for c in mocked:
        deltas = {m.get("delta") for s in c["server"] for m in s.get("send", [])}
        assert sent <= deltas or c["dst"] != "en", f"{c['id']}: mock_test deltas missing: {sorted(sent - deltas)}"
        sends = [m for s in c["server"] for m in s.get("send", [])]
        assert any("audio" in m for m in sends) and sends[-1] == {"type": "session.closed"}, c["id"]


def test_openai_rt_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import openai_rt_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus["sessions"] = [c for c in corpus["sessions"] if c["id"] in ("mock-speak", "connection-lost")]
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    drifted["sessions"][0]["ops"][3] = ["json", {"type": "session.close"}]
    problems = g.diff(drifted, current)
    assert problems and "mock-speak" in problems[0] and "step 3" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded openai_rt output moved without a new baseline")
    fewer = dict(corpus, sessions=corpus["sessions"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["sessions"]] == ["mock-speak", "connection-lost"], grown["sessions"]


def test_openai_rt_bad_corpus_is_refused():
    from golden import openai_rt_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "server-closes-normally")
    bad = {
        "an unknown audio item": dict(base, id="bad", audio=["silence"]),
        "a finalize (OpenAI has none)": dict(base, id="bad", audio=["finalize"]),
        "audio after a hold": dict(base, id="bad", audio=["hold", {"pcm": 2, "seed": 0}]),
        "a step that never runs": dict(base, id="bad", server=[{"after": 9, "close": 1000}]),
        "an unknown step field": dict(base, id="bad", server=[{"after": 4, "close": 1000, "wait": 1}]),
        "an end before the audio is sent": dict(base, id="bad", server=[{"after": 1, "close": 1000}]),
        "a hold that nothing ends": dict(base, id="bad", audio=[{"pcm": 2, "seed": 0}, "hold"], server=[]),
        "a long drain": dict(base, id="bad", server=[], drain_s=15.0),
        "an int drain": dict(base, id="bad", drain_s=1),
        "an unknown field": dict(base, id="bad", voice="alloy"),
        "a float after": dict(base, id="bad", server=[{"after": 4.0, "close": 1000}]),
        "a bool after": dict(base, id="bad", server=[{"after": True, "send": []}, {"after": 4, "close": 1000}]),
        "a float close": dict(base, id="bad", server=[{"after": 4, "close": 1000.0}]),
        "drop false": dict(base, id="bad", server=[{"after": 4, "drop": False}]),
        "a missing field": {k: v for k, v in dict(base, id="bad").items() if k != "near_field"},
        "a step racing the close failing audio makes": dict(
            base, id="bad", audio=[{"pcm": 2, "seed": 0}, {"fail": "x"}], server=[{"after": 2, "close": 1000}]),
    }
    for what, case in bad.items():
        try:
            g.build(dict(corpus, sessions=[case]))
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a session with {what} was accepted")
    try:
        g.build(dict(corpus, sessions=[base, base]))
    except ValueError as e:
        assert "server-closes-normally" in str(e), e
    else:
        raise AssertionError("a repeated openai_rt case id was accepted")


LLM_CHAT_SCENARIOS = {"reply", "fast", "400", "401", "402", "403", "404", "429", "500", "503", "200-error", "not-json",
                      "not-utf8", "empty-reply", "no-usage", "timeout", "unreachable", "trailing-slashes", "redirect",
                      "vi-emoji", "error-object", "error-string", "non-json", "empty"}
LLM_FAST_SCENARIOS = {"deepseek": {"fast-400-retried", "fast-400-twice"}, "openrouter": {"fast-400-retried", "fast-400-twice"},
                      "openai": {"fast-400-no-fields"}, "gemini": {"fast-400-no-fields", "thought-parts"}}
LLM_ANTHROPIC_SCENARIOS = {
    "anthropic_chat": {"reply", "refusal", "max-tokens", "401", "403", "429", "500", "529", "timeout", "unreachable",
                       "retry-after", "x-should-retry", "retried", "redirect", "departure", "env-key", "dropped"},
    "summary": {"stream", "from-app-test", "refusal", "max-tokens", "fallback", "error-event", "401", "retried",
                "unreachable"}}


def test_llm_golden_matches_python_and_only_adds():
    from golden import llm_golden as g
    expected = json.loads(g.EXPECTED.read_text(encoding="utf-8"))
    problems = g.diff(expected, g.build())
    assert not problems, "\n".join(problems[:20])
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus["calls"] = [c for c in corpus["calls"] if c["id"] in ("openai-reply", "anthropic-401")]
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    drifted["calls"][0]["result"] = ["ok", "Revenue fell."]
    problems = g.diff(drifted, current)
    assert problems and "openai-reply" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded llm output moved without a new baseline")
    fewer = dict(corpus, calls=corpus["calls"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["calls"]] == ["openai-reply", "anthropic-401"], grown["calls"]


def test_llm_corpus_covers_the_scenarios_and_refuses_bad_ones():
    from golden import llm_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    for provider, extra in LLM_FAST_SCENARIOS.items():
        tags = {t for c in corpus["calls"] if c["provider"] == provider for t in c["tags"]}
        assert LLM_CHAT_SCENARIOS | extra <= tags, (provider, sorted(LLM_CHAT_SCENARIOS | extra - tags))
    for fn, want in LLM_ANTHROPIC_SCENARIOS.items():
        tags = {t for c in corpus["calls"] if c["fn"] == fn for t in c["tags"]}
        assert want <= tags, (fn, sorted(want - tags))
    base = next(c for c in corpus["calls"] if c["id"] == "openai-reply")
    an = next(c for c in corpus["calls"] if c["id"] == "anthropic-reply")
    reply = base["server"][0]
    bad = {
        "an unknown field": dict(base, id="bad", voice="x"),
        "a missing field": {k: v for k, v in dict(base, id="bad").items() if k != "fast"},
        "a step that never runs": dict(base, id="bad", server=[reply, reply]),
        "a request with no answer": dict(base, id="bad", server=[]),
        "an unknown step field": dict(base, id="bad", server=[dict(reply, wait=1)]),
        "two bodies": dict(base, id="bad", server=[dict(reply, text="x")]),
        "a followed redirect not tagged": dict(base, id="bad", server=[{"status": 302, "location": "/moved"}]),
        "a departure tag without one": dict(base, id="bad", tags=["departure"]),
        "a stream for chat": dict(base, id="bad", server=[{"status": 200, "sse": []}]),
        "a delay with no timeout": dict(base, id="bad", server=[dict(reply, delay=1.0)]),
        "a real base URL": dict(base, id="bad", base="default"),
        "an Anthropic provider for chat": dict(base, id="bad", provider="anthropic"),
        "an anthropic retry never asked": dict(an, id="bad", server=[{"status": 500, "text": ""}]),
        "a long retry-after": dict(an, id="bad", server=[dict(an["server"][0], status=429,
                                                              headers={"retry-after": "5"})] + an["server"]),
    }
    for what, case in bad.items():
        try:
            g.build(dict(corpus, calls=[case]))
        except (ValueError, KeyError) as e:
            assert "bad" in str(e) or what == "a missing field", (what, e)
        else:
            raise AssertionError(f"a call with {what} was accepted")
    try:
        g.build(dict(corpus, calls=[base, base]))
    except ValueError as e:
        assert "openai-reply" in str(e), e
    else:
        raise AssertionError("a repeated llm case id was accepted")


SONIOX_TTS_SCENARIOS = {"one-sentence", "cold", "from-mock-test", "sentences", "warm", "speed-clamp", "speed-round",
                        "voice-override", "language-override", "empty-voice", "other-stream", "no-stream-id",
                        "input-rounding", "keepalive", "idle", "wrong-voice", "server-error", "server-closes",
                        "before-audio", "mid-sentence", "retry", "connection-lost", "both-attempts", "error-event",
                        "keeper-reconnects", "repr", "close-unused"}


def test_soniox_tts_golden_matches_python():
    from golden.soniox_tts_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_soniox_tts_corpus_covers_the_scenarios():
    from golden.soniox_tts_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert SONIOX_TTS_SCENARIOS <= tags, f"missing: {sorted(SONIOX_TTS_SCENARIOS - tags)}"
    mock = (HERE / "mock_test.py").read_text(encoding="utf-8")
    said = {s["text"] for c in corpus["sessions"] for s in c["steps"] if s["do"] == "say"}
    for text in ("Hello everyone.", "Version 3.5 is ready"):  # what mock_test's fake TTS server is asked to read
        assert text in mock and text in said, text


def test_soniox_tts_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import soniox_tts_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus["sessions"] = [c for c in corpus["sessions"] if c["id"] in ("one-sentence", "close-unused")]
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    drifted["sessions"][0]["ops"][2] = ["json", 1, {"stream_id": "s1", "text": "Hullo", "text_end": True}]
    problems = g.diff(drifted, current)
    assert problems and "one-sentence" in problems[0] and "step 2" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded soniox_tts output moved without a new baseline")
    fewer = dict(corpus, sessions=corpus["sessions"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["sessions"]] == ["one-sentence", "close-unused"], grown["sessions"]


def test_soniox_tts_bad_corpus_is_refused():
    from golden import soniox_tts_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "one-sentence")
    say, close = base["steps"]
    bad = {
        "an unknown step": dict(base, id="bad", steps=[{"do": "wait"}, close]),
        "a say without its speed": dict(base, id="bad", steps=[{"do": "say", "text": "x", "voice": None,
                                                                "language": None}, close]),
        "an int speed": dict(base, id="bad", steps=[dict(say, speed=1), close]),
        "an int clock": dict(base, id="bad", steps=[dict(say, clock=5001), close]),
        "a tick before start": dict(base, id="bad", steps=[{"do": "tick"}, close]),
        "two starts": dict(base, id="bad", steps=[{"do": "start"}, {"do": "start"}, close]),
        "no close": dict(base, id="bad", steps=[say]),
        "a step after close": dict(base, id="bad", steps=[close, say]),
        "an unknown server field": dict(base, id="bad", server=[{"conn": 1, "after": 2, "wait": 1}]),
        "a close that is not an int": dict(base, id="bad", server=[{"conn": 1, "after": 2, "close": "1000"}]),
        "a reason without close": dict(base, id="bad", server=[
            {"conn": 1, "after": 2, "send": [{"stream_id": "s1", "terminated": True}], "reason": "x"}]),
        "a drop that is not true": dict(base, id="bad", server=[
            {"conn": 1, "after": 2, "send": [{"stream_id": "s1", "audio": {"pcm": 2, "seed": 0}}], "drop": False}]),
        "a server step that answers and closes": dict(base, id="bad", server=[
            {"conn": 1, "after": 2, "send": [{"stream_id": "s1", "terminated": True}], "close": 1000}]),
        "a close while the client waits for nothing": dict(base, id="bad", server=[
            {"conn": 1, "after": 1, "close": 1000},
            {"conn": 2, "after": 2, "send": [{"stream_id": "s2", "terminated": True}]}]),
    }
    for what, case in bad.items():
        try:
            g.build(dict(corpus, sessions=[case]))
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a session with {what} was accepted")
    try:
        g.build(dict(corpus, sessions=[base, base]))
    except ValueError as e:
        assert "one-sentence" in str(e), e
    else:
        raise AssertionError("a repeated soniox_tts case id was accepted")


SONIOX_SPEAK_SCENARIOS = {"one-voice", "endpoint-flush", "decimal-kept", "sentences-in-one-piece",
                          "from-test-voice-skips-fillers", "backchannel", "from-test-cut-off-repeats-read-once",
                          "from-test-voice-per-speaker", "late-translation", "one-voice-diarized",
                          "from-test-voice-by-gender-flow", "sentence-pitch", "other-kind", "speaker-verdict",
                          "settled", "pitch-log", "by-src", "by-dst", "speaker-flush", "idle-flush", "burst-flush",
                          "end-flush", "end-of-stream", "speak-same", "same-not-read", "translate-off", "voice-off",
                          "speed", "tts-error", "max-chars"}
SONIOX_SPEAK_PYTHON_TESTS = {"from-test-voice-skips-fillers": "test_voice_skips_fillers",
                             "from-test-cut-off-repeats-read-once": "test_cut_off_repeats_read_once",
                             "from-test-voice-per-speaker": "test_voice_per_speaker",
                             "from-test-voice-by-gender-flow": "test_voice_by_gender_flow"}


def test_soniox_speak_golden_matches_python():
    from golden.soniox_speak_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_soniox_speak_corpus_covers_the_scenarios_and_the_python_tests():
    from golden.soniox_speak_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert SONIOX_SPEAK_SCENARIOS <= tags, f"missing: {sorted(SONIOX_SPEAK_SCENARIOS - tags)}"
    for tag, name in SONIOX_SPEAK_PYTHON_TESTS.items():
        source = app_test_function(name)
        for case in (c for c in corpus["sessions"] if tag in c["tags"]):
            said = [t["text"] for step in case["stt"] for m in step["send"] for t in m["tokens"]
                    if t.get("translation_status") == "translation"]
            assert said and all(repr(text) in source for text in said), (case["id"], name, said)
    assert {"t0", "empty", "end"} <= {t for c in corpus["feeds"] for t in c["tags"]}
    assert {"open", "held", "empty"} <= {t for c in corpus["gates"] for t in c["tags"]}


def test_soniox_speak_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import soniox_speak_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus = {"sessions": [c for c in corpus["sessions"] if c["id"] in ("speed", "voice-off")],
              "feeds": corpus["feeds"][:1], "gates": corpus["gates"][:1]}
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    ops = next(s for s in drifted["sessions"] if s["id"] == "speed")["ops"]
    n = next(i for i, op in enumerate(ops) if op[0] == "tts" and "text" in op[2])
    ops[n] = ["tts", 1, dict(ops[n][2], text="Xin chao.")]
    problems = g.diff(drifted, current)
    assert problems and "speed" in problems[0] and f"step {n}" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded soniox_speak output moved without a new baseline")
    fewer = dict(corpus, sessions=corpus["sessions"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["sessions"]] == ["voice-off", "speed"], grown["sessions"]


def test_soniox_speak_bad_corpus_is_refused():
    from golden import soniox_speak_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "speed")
    step = base["stt"][0]
    bad_sessions = {
        "an unknown field": dict(base, id="bad", wait=1),
        "a missing voice": {k: v for k, v in dict(base, id="bad").items() if k != "voice"},
        "an unknown live field": dict(base, id="bad", live={"voice": True, "overlap": True}),
        "an int tts_speed": dict(base, id="bad", live={"voice": True, "tts_speed": 1}),
        "no STT step": dict(base, id="bad", stt=[]),
        "a step without send": dict(base, id="bad", stt=[{"after": 1}]),
        "an unknown step field": dict(base, id="bad", stt=[dict(step, wait_ms=5)]),
        "a float after": dict(base, id="bad", stt=[dict(step, after=1.5)]),
        "a tts error at stream 0": dict(base, id="bad", tts_errors=[0]),
        "an unknown pitch field": dict(base, id="bad", pitch={"voices": {}}),
        "a pitch speaker without hz": dict(base, id="bad", pitch={"speakers": {"1": {"gender": "m"}}}),
        "a pitch hz that is not a list": dict(base, id="bad", pitch={"speakers": {"1": {"gender": "m", "hz": 120}}}),
        "a float pitch hz": dict(base, id="bad", pitch={"speakers": {"1": {"gender": "m", "hz": [120.5]}}}),
        "a settled that is not a bool": dict(base, id="bad", pitch={"speakers": {"1": {"gender": "m", "hz": [120],
                                                                                       "settled": 1}}}),
        "a pitch sentence without frames": dict(base, id="bad", pitch={"sentences": [
            {"start_ms": 0, "gender": "m", "hz": 100}]}),
    }
    feed, gate = corpus["feeds"][0], corpus["gates"][0]
    bad_others = {
        "a feed not ending with null": {"feeds": [dict(feed, id="bad", ops=[{"put": 640}])], "gates": []},
        "an unknown feed op": {"feeds": [dict(feed, id="bad", ops=[{"put": 640, "at": 1.0}, {"put": None}])],
                               "gates": []},
        "an unknown gate op": {"feeds": [], "gates": [dict(gate, id="bad", ops=[["open"]])]},
        "a gate call to an unknown callback": {"feeds": [], "gates": [dict(gate, id="bad", ops=[["call", "c", 1]])]},
    }
    cases = {what: {"sessions": [c], "feeds": [], "gates": []} for what, c in bad_sessions.items()}
    cases |= {what: dict(c, sessions=[]) for what, c in bad_others.items()}
    for what, c in cases.items():
        try:
            g.build(c)
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a soniox_speak corpus with {what} was accepted")
    named = {  # the fields named are the wrong ones, not the valid ones the case has or leaves out
        "an unknown field": lambda m: "unknown session fields ['wait']" in m and "pitch" not in m,
        "a missing voice": lambda m: "missing ['voice']" in m,
        "an unknown pitch field": lambda m: "['voices']" in m and "speakers" not in m,
        "a step without send": lambda m: "without send" in m,
    }
    for what, ok in named.items():
        try:
            g.build({"sessions": [bad_sessions[what]], "feeds": [], "gates": []})
        except ValueError as e:
            assert ok(str(e)), (what, e)
        else:
            raise AssertionError(f"a soniox_speak corpus with {what} was accepted")
    try:
        g.build({"sessions": [], "feeds": [feed, feed], "gates": []})
    except ValueError as e:
        assert feed["id"] in str(e), e
    else:
        raise AssertionError("a repeated soniox_speak case id was accepted")


SONIOX_RELAY_SCENARIOS = {"from-test-speak-switch-language", "from-test-listen-switch-language",
                          "from-test-speak-replay-line", "from-test-replay-leaves-connection-language", "switch",
                          "old-waits", "every-frame-kept", "base-ms", "speakers-anew", "voice-per-speaker",
                          "pending-flushed", "chain", "no-switch", "replay", "replay-after-sentence", "replay-once",
                          "replay-once-voice-off", "connection-language-kept", "replay-dropped", "replay-error",
                          "replay-voice-off", "replay-after-switch"}
SONIOX_RELAY_PYTHON_TESTS = {"from-test-speak-switch-language": "test_speak_switch_language",
                             "from-test-listen-switch-language": "test_listen_switch_language",
                             "from-test-speak-replay-line": "test_speak_replay_line",
                             "from-test-replay-leaves-connection-language": "test_replay_leaves_connection_language"}


def test_soniox_relay_golden_matches_python():
    from golden.soniox_relay_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_soniox_relay_corpus_covers_the_scenarios_and_the_python_tests():
    from golden.soniox_relay_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert SONIOX_RELAY_SCENARIOS <= tags, f"missing: {sorted(SONIOX_RELAY_SCENARIOS - tags)}"
    for tag, name in SONIOX_RELAY_PYTHON_TESTS.items():
        source = app_test_function(name)
        cases = [c for c in corpus["sessions"] if tag in c["tags"]]
        assert cases, (tag, name)
        for case in cases:  # the languages switched to and the lines read again are the Python test's
            used = [s["langs"][1] for s in case.get("switches", [])]
            used += [r["text"] for r in case.get("replays", []) + case.get("once", [])]
            assert used and all(repr(u) in source for u in used), (case["id"], name, used)


def test_soniox_relay_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import soniox_relay_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    corpus = {"sessions": [c for c in corpus["sessions"] if c["id"] in ("replay-voice-off", "switch-language")]}
    current = g.regenerate(None, "b1", corpus)
    drifted = json.loads(json.dumps(current))
    ops = next(s for s in drifted["sessions"] if s["id"] == "switch-language")["ops"]
    n = next(i for i, op in enumerate(ops) if op[:2] == ["event", "target"])
    ops[n] = ["event", "target", ["vi", "ja"]]
    problems = g.diff(drifted, current)
    assert problems and "switch-language" in problems[0] and f"step {n}" in problems[0], problems
    try:
        g.regenerate(drifted, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded soniox_relay output moved without a new baseline")
    fewer = dict(corpus, sessions=corpus["sessions"][:1])
    grown = g.regenerate(g.regenerate(None, "b1", fewer), "b1", corpus)
    assert [c["id"] for c in grown["sessions"]] == ["switch-language", "replay-voice-off"], grown["sessions"]


def test_soniox_relay_bad_corpus_is_refused():
    from golden import soniox_relay_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "replay-voice-off")
    step = base["stt"][0][0]
    replay = base["replays"][0]
    bad = {
        "an unknown field": (dict(base, id="bad", wait=1), lambda m: "unknown fields ['wait']" in m),
        "a missing voice": ({k: v for k, v in dict(base, id="bad").items() if k != "voice"},
                            lambda m: "missing ['voice']" in m),
        "an unknown live field": (dict(base, id="bad", live={"overlap": True}), lambda m: "overlap" in m),
        "no connection": (dict(base, id="bad", stt=[]), lambda m: "per connection" in m),
        "a connection without steps": (dict(base, id="bad", stt=[[]]), lambda m: "per connection" in m),
        "a step without send": (dict(base, id="bad", stt=[[{"after": 1}]]), lambda m: "missing ['send']" in m),
        "an unknown step field": (dict(base, id="bad", stt=[[dict(step, at=1)]]), lambda m: "['at']" in m),
        "a float after": (dict(base, id="bad", stt=[[dict(step, after=1.5)]]), lambda m: "ints" in m),
        "a finalized that is not a bool": (dict(base, id="bad", stt=[[dict(step, finalized=1)]]),
                                           lambda m: "bool" in m),
        "a switch without langs": (dict(base, id="bad", switches=[{"at": 1}]), lambda m: "missing ['langs']" in m),
        "a switch to one language": (dict(base, id="bad", switches=[{"at": 1, "langs": ["vi"]}]),
                                     lambda m: "[source, target]" in m),
        "a replay without a token": (dict(base, id="bad", replays=[{k: v for k, v in replay.items() if k != "token"}]),
                                     lambda m: "missing ['token']" in m),
        "a token that is not a triple": (dict(base, id="bad", replays=[dict(replay, token=7)]),
                                         lambda m: "[count, entry id, language]" in m),
        "a once with an unknown live field": (dict(base, id="bad", once=[{"voice": "Maya", "text": "Hi", "lang": "en",
                                                                         "token": [1, 1, "en"],
                                                                         "live": {"x": 1}}]),
                                              lambda m: "['x']" in m),
        "a tts drop at stream 0": (dict(base, id="bad", tts_drops=[0]), lambda m: "tts_drops" in m),
    }
    for what, (case, named) in bad.items():
        try:
            g.build({"sessions": [case]})
        except ValueError as e:
            assert "bad" in str(e) and named(str(e)), (what, e)
        else:
            raise AssertionError(f"a soniox_relay corpus with {what} was accepted")
    try:
        g.build({"sessions": [base, base]})
    except ValueError as e:
        assert base["id"] in str(e), e
    else:
        raise AssertionError("a repeated soniox_relay case id was accepted")


def test_cli_golden_matches_python():
    from golden.cli_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_cli_corpus_replays_the_mock_test_soniox_runs():
    from golden.cli_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    source = (HERE / "mock_test.py").read_text(encoding="utf-8")
    for tag, cmd in (("mock-soniox-listen", "listen"), ("mock-soniox-speak", "speak")):
        cases = [c for c in corpus["sessions"] if tag in c["tags"]]
        assert cases, tag
        for case in cases:  # mock_test's script, input file and options, not a look-alike
            assert case["cmd"] == cmd and case["wav"] == {"rate": 48000, "channels": 2, "frames": 72000,
                                                          "frame": [16, 32]}, case["id"]
            texts = [t["text"] for step in case["stt"] for m in step["send"] for t in m["tokens"]]
            assert texts and all(repr(t).replace("'", '"') in source for t in texts), (case["id"], texts)
            assert all(repr(a).replace("'", '"') in source for a in case["args"]), (case["id"], case["args"])
            assert [s["after_bytes"] for s in case["stt"]] == [16000], case["id"]
    tags = {t for c in corpus["sessions"] for t in c["tags"]}
    assert {"flags", "pause", "language", "same", "two-utterances"} <= tags, tags


def test_cli_drift_names_the_case_and_regenerating_only_adds():
    from golden import cli_golden as g
    from golden import common
    current = json.loads(g.EXPECTED.read_text(encoding="utf-8"))
    drifted = json.loads(json.dumps(current))
    drifted["sessions"][1]["run"]["log"][3] = ["dst", "Hello everybody."]
    problems = g.diff(drifted, current)
    assert problems and drifted["sessions"][1]["id"] in problems[0], problems
    try:
        common.regenerate(drifted, current["baseline"], current, g.KINDS)
    except ValueError as e:
        assert current["baseline"] in str(e), e
    else:
        raise AssertionError("a recorded cli output moved without a new baseline")
    fewer = dict(current, sessions=current["sessions"][:1])
    grown = common.regenerate(fewer, current["baseline"], current, g.KINDS)
    assert [c["id"] for c in grown["sessions"]] == [c["id"] for c in current["sessions"]], grown["sessions"]


def test_cli_bad_corpus_is_refused():
    from golden import cli_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "soniox-speak")
    step = base["stt"][0]
    bad = {
        "an unknown field": (dict(base, id="bad", wait=1), lambda m: "unknown session fields ['wait']" in m),
        "a missing wav": ({k: v for k, v in dict(base, id="bad").items() if k != "wav"},
                          lambda m: "missing ['wav']" in m),
        "an unknown command": (dict(base, id="bad", cmd="devices"), lambda m: "listen or speak" in m),
        "an argument the harness gives": (dict(base, id="bad", args=["--log", "x.jsonl"]), lambda m: "--log" in m),
        "a frame of the wrong width": (dict(base, id="bad", wav=dict(base["wav"], frame=[1])),
                                       lambda m: "one frame of 2 samples" in m),
        "no STT step": (dict(base, id="bad", stt=[]), lambda m: "no STT step" in m),
        "a step out of order": (dict(base, id="bad", stt=[step, step]), lambda m: "order" in m),
        "a step after the file": (dict(base, id="bad", stt=[dict(step, after_bytes=10 ** 6)]),
                                  lambda m: "still sent" in m),
    }
    for what, (case, named) in bad.items():
        try:
            g.build({"sessions": [case]})
        except ValueError as e:
            assert "bad" in str(e) and named(str(e)), (what, e)
        else:
            raise AssertionError(f"a cli corpus with {what} was accepted")
    try:
        g.build({"sessions": [base, base]})
    except ValueError as e:
        assert base["id"] in str(e), e
    else:
        raise AssertionError("a repeated cli case id was accepted")
    shown = "\r\x1b[2KVI > Hello every\r\x1b[2KVI | Hello everyone.\n\x1b[2mEN | Xin chào.\x1b[0m\n\r\x1b[2K"
    assert g.caption_lines(shown) == ["VI | Hello everyone.", "\x1b[2mEN | Xin chào.\x1b[0m"]


def test_cli_corpus_replays_the_mock_test_openai_runs():
    from golden.cli_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    source = (HERE / "mock_test.py").read_text(encoding="utf-8")
    for tag, cmd in (("mock-openai-speak", "speak"), ("mock-openai-listen", "listen")):
        cases = [c for c in corpus["sessions"] if tag in c["tags"]]
        assert cases, tag
        for case in cases:  # mock_test's script, input file and options, not a look-alike
            assert case["engine"] == "openai" and case["cmd"] == cmd and case["args"] == [], case["id"]
            assert case["wav"] == {"rate": 48000, "channels": 2, "frames": 72000, "frame": [16, 32]}, case["id"]
            sent = [m for step in case["stt"] for m in step["send"]]
            deltas = [m["delta"] for m in sent if m["type"] != "session.output_audio.delta"]
            assert deltas and all(repr(d).replace("'", '"') in source for d in deltas), (case["id"], deltas)
            assert [m["type"] for m in sent if m["type"] == "session.output_audio.delta"] == \
                   ["session.output_audio.delta"] and "base64.b64encode(PCM_200MS)" in source, case["id"]
            assert [s["after_bytes"] for s in case["stt"]] == [24000], case["id"]


def test_cli_bad_engine_is_refused():
    from golden import cli_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = next(c for c in corpus["sessions"] if c["id"] == "openai-speak")
    for case, named in ((dict(base, id="bad", engine="azure"), "soniox or openai"),
                        (dict(base, id="bad", stt=[dict(base["stt"][0], after_bytes=200000)]), "still sent")):
        try:
            g.build({"sessions": [case]})
        except ValueError as e:
            assert "bad" in str(e) and named in str(e), e
        else:
            raise AssertionError(f"a cli corpus with {case} was accepted")


def test_display_golden_matches_python():
    from golden.display_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_display_corpus_covers_the_redraw():
    from golden.display_golden import build
    cases = build()["display"]
    writes = [w for c in cases for _, _, w in c["ops"]]
    assert any(w.startswith("\r\x1b[2K") and "\n" not in w and " > " in w for w in writes), "no live line drawn"
    assert any(w.startswith("\r\x1b[2K") and w.endswith("\n") for w in writes), "no live line wiped by a line"
    assert any(w == "" for c in cases for k, _, w in c["ops"] if k not in ("src_partial", "close")), "no ignored kind"
    assert {c["columns"] for c in cases} >= {10, 80}, "no narrow console"


def test_display_drift_names_the_case_and_step_and_regenerating_only_adds():
    from golden import display_golden as g
    from golden import common
    current = json.loads(g.EXPECTED.read_text(encoding="utf-8"))
    drifted = json.loads(json.dumps(current))
    drifted["display"][0]["ops"][2][2] += "x"
    problems = g.diff(drifted, current)
    assert problems and drifted["display"][0]["id"] in problems[0] and "step 2" in problems[0], problems
    try:
        common.regenerate(drifted, current["baseline"], current, g.KINDS)
    except ValueError as e:
        assert current["baseline"] in str(e), e
    else:
        raise AssertionError("a recorded display output moved without a new baseline")
    fewer = dict(current, display=current["display"][:1])
    grown = common.regenerate(fewer, current["baseline"], current, g.KINDS)
    assert [c["id"] for c in grown["display"]] == [c["id"] for c in current["display"]]


def test_display_bad_corpus_is_refused():
    from golden import display_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = corpus["display"][0]
    bad = {
        "an unknown field": dict(base, id="bad", width=3),
        "a zero width": dict(base, id="bad", columns=0),
        "a text that is not a string": dict(base, id="bad", events=[["dst", 3]]),
        "no event": dict(base, id="bad", events=[]),
    }
    for what, case in bad.items():
        try:
            g.build({"display": [case]})
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a display corpus with {what} was accepted")
    try:
        g.build({"display": [base, base]})
    except ValueError as e:
        assert base["id"] in str(e), e
    else:
        raise AssertionError("a repeated display case id was accepted")


def tier4_module(module: str):
    import importlib
    return importlib.import_module(f"golden.{module}_golden")


def check_tier4_golden_matches_python(module: str):
    g = tier4_module(module)
    expected = json.loads(g.EXPECTED.read_text(encoding="utf-8"))
    problems = g.diff(expected, g.build()) + g.file_problems(expected)
    assert not problems, "\n".join(problems[:20])


def check_tier4_drift_and_files_are_reported(module: str):
    import shutil
    import tempfile
    from golden import tier4
    g = tier4_module(module)
    kind = g.KINDS[0]
    got = g.build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted[kind] if c["out_len"] > 1)
    samples = tier4.read(g.AUDIO / case["out"]).copy()
    samples[len(samples) // 2] += 1
    case["out"] = tier4.name(samples)
    problems = g.diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone[kind].pop()
    assert f"{kind} {lost['id']}: in the golden file, not in the corpus" in g.diff(got, gone)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for f in g.AUDIO.iterdir():
            shutil.copy(f, folder / f.name)
        victim = got[kind][0]
        (folder / victim["out"]).unlink()
        (folder / "stray.f32").write_bytes(b"\0\0\0\0")
        other = next(c for c in got[kind] if c["out"] not in (victim["out"], victim["in"]) and c["out_len"])
        data = bytearray((folder / other["out"]).read_bytes())
        data[0] ^= 1
        (folder / other["out"]).write_bytes(bytes(data))
        problems = g.file_problems(got, folder)
    assert any(victim["id"] in p and "missing" in p for p in problems), problems
    assert any(other["id"] in p and "recorded samples" in p for p in problems), problems
    assert f"stray.f32: no {kind} case names it" in problems, problems


def check_tier4_regenerating_only_adds(module: str, keep, added: dict):
    g = tier4_module(module)
    kind = g.KINDS[0]
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    small = dict(corpus, **{kind: [c for c in corpus[kind] if keep(c)]})
    current = g.regenerate(None, "b1", small)
    small[kind].append(added)
    grown = g.regenerate(current, "b1", small)
    assert any(c["id"] == added["id"] for c in grown[kind])
    changed = json.loads(json.dumps(current))
    changed[kind][0]["out"] = "0000000000000000.f32"
    try:
        g.regenerate(changed, "b1", small)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError(f"a recorded {kind} output moved without a new baseline")
    assert g.regenerate(changed, "b2", small)[kind][0]["out"] != "0000000000000000.f32"


def check_tier4_refuses(module: str, base_case: dict, bad_cases: list, bad_signals: list):
    g = tier4_module(module)
    kind = g.KINDS[0]
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    for bad in bad_cases:
        try:
            g.build(dict(corpus, **{kind: [bad]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a case {bad} was accepted")
    for bad_sig in bad_signals:
        try:
            g.build(dict(corpus, signals=corpus["signals"] + [bad_sig], **{kind: [base_case]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a signal {bad_sig} was accepted")
    try:
        g.build(dict(corpus, **{kind: [base_case, base_case]}))
    except ValueError as e:
        assert base_case["id"] in str(e), e
    else:
        raise AssertionError(f"a repeated {kind} case id was accepted")


def check_tier4_stays_small_and_write_keeps_the_budget(module: str):
    import tempfile
    g = tier4_module(module)
    total = g.size()
    assert total > 0, f"the {module} golden is missing"
    assert g.size_problem(total) is None, g.size_problem(total)
    over = g.size_problem(g.BUDGET + 1)
    assert over and str(g.BUDGET + 1) in over, over
    with tempfile.TemporaryDirectory() as tmp:
        audio, expected = Path(tmp) / "audio", Path(tmp) / f"{module}.json"
        try:
            g.write("b1", audio=audio, expected=expected, budget=1000)
        except ValueError as e:
            assert "1000-byte budget" in str(e), e
        else:
            raise AssertionError("a golden past its budget was written")
        assert not expected.exists() and not audio.exists()
        g.write("b1", audio=audio, expected=expected)
        (audio / "stray.i16").write_bytes(b"\0\0")
        g.write("b1", audio=audio, expected=expected)
        written = json.loads(expected.read_text(encoding="utf-8"))
        assert not g.file_problems(written, audio), g.file_problems(written, audio)


RESAMPLE_BAD_SIGNALS = [
    {"id": "bad-kind", "kind": "chirp", "rate": 16000, "samples": 10},
    {"id": "bad-concat", "kind": "concat", "rate": 16000, "parts": ["nowhere"]},
    {"id": "bad-sum", "kind": "sum", "rate": 16000, "parts": ["tone-16k", "short-16k"]},
    {"id": "bad-interleave", "kind": "interleave", "rate": 16000, "parts": ["tone-16k", "tone-16k"]},
    {"id": "bad-const", "kind": "const", "rate": 16000, "samples": 10, "value": 40000},
    {"id": "bad-clicks", "kind": "clicks", "rate": 16000, "samples": 10, "every": 0, "value": 1},
    {"id": "bad-rate", "kind": "silence", "rate": 0, "samples": 10},
]


def test_resample_golden_matches_python():
    check_tier4_golden_matches_python("resample")


def test_resample_drift_and_files_are_reported():
    check_tier4_drift_and_files_are_reported("resample")


def test_resample_regenerating_only_adds_cases():
    check_tier4_regenerating_only_adds("resample", lambda c: c["signal"] == "tone-16k",
                                       {"id": "added-later", "signal": "tone-16k", "out_rate": 8000, "chunks": [80]})


def test_resample_bad_corpus_is_refused():
    base = {"id": "base", "signal": "tone-16k", "out_rate": 24000, "chunks": [160]}
    bad = [dict(base, signal="nowhere"), dict(base, out_rate=0), dict(base, out_rate="24000"),
           dict(base, out_rate=True), dict(base, chunks=[]), dict(base, chunks=[0]), dict(base, chunks=[-1]),
           dict(base, chunks="160")]
    check_tier4_refuses("resample", base, bad, RESAMPLE_BAD_SIGNALS + [dict(RESAMPLE_BAD_SIGNALS[3], channels=2,
                                                                          parts=["tone-16k", "short-16k"])])


def test_resample_corpus_covers_rates_chunks_and_edges():
    from golden import resample_golden, tier4
    corpus = json.loads(resample_golden.CASES.read_text(encoding="utf-8"))
    by_id, made = tier4.signals(corpus)
    cases = resample_golden.build()["resample"]
    pairs = {(c["in_rate"], c["out_rate"]) for c in cases}
    for a in (16000, 24000, 48000):
        for b in (16000, 24000, 48000):
            if a != b:
                assert (a, b) in pairs, f"no case from {a} to {b} Hz"
    assert (44100, 48000) in pairs and any(a == b for a, b in pairs), pairs

    def some(what, test):
        assert any(test(c, by_id[c["signal"]], made[c["signal"]]) for c in cases), f"no case where {what}"
    some("the input is silence", lambda c, s, x: s["kind"] == "silence")
    some("the input is noise", lambda c, s, x: s["kind"] == "noise")
    some("the input reaches -32768 and 32767", lambda c, s, x: x.min() == -32768 and x.max() == 32767)
    some("the input has two channels", lambda c, s, x: c["channels"] == 2 and c["in_rate"] != c["out_rate"])
    some("two channels at the same rate", lambda c, s, x: c["channels"] == 2 and c["in_rate"] == c["out_rate"])
    some("a chunk splits a frame", lambda c, s, x: c["channels"] == 2 and any(n % 2 for n in c["chunks"]))
    some("one-sample chunks", lambda c, s, x: c["chunks"] == [1])
    some("an empty chunk", lambda c, s, x: 0 in c["chunks"])
    some("the whole input in one chunk", lambda c, s, x: c["chunks"][0] >= len(x))
    some("an input shorter than 10 samples", lambda c, s, x: len(x) < 10)
    some("a call returns nothing until the filter fills", lambda c, s, x: c["lens"][0] == 0 and c["out_len"] > 0)


def test_resample_stays_small_and_write_keeps_the_budget():
    check_tier4_stays_small_and_write_keeps_the_budget("resample")


def test_levels_golden_matches_python():
    check_tier4_golden_matches_python("levels")


def test_levels_drift_and_files_are_reported():
    check_tier4_drift_and_files_are_reported("levels")


def test_levels_regenerating_only_adds_cases():
    check_tier4_regenerating_only_adds("levels", lambda c: c["signal"] == "capture-100",
                                       {"id": "added-later", "signal": "capture-100", "stages": ["amplify"],
                                        "blocks": [5], "gain": 2.0})


def test_levels_bad_corpus_is_refused():
    base = {"id": "base", "signal": "me-and-far-16k", "stages": ["voice_gate"], "blocks": [160]}
    gate = {"id": "gate", "signal": "tone-16k", "stages": ["gate"], "blocks": [160], "closed": [0], "dt": [0.01]}
    bad = [dict(base, signal="nowhere"), dict(base, stages=["auto_level", "voice_gate"]), dict(base, stages="gate"),
           dict(base, blocks=[]), dict(base, blocks=[0]), dict(base, blocks=[-1]), dict(base, blocks=[1.5]),
           dict(base, voice_gate={"below": 3.0}), dict(base, voice_gate={"cut_db": "24"}),
           dict(base, stages=["auto_level"], auto_level={"block_s": float("nan")}),
           dict(base, stages=["auto_level"], learn=[2]), dict(gate, closed=[]), dict(gate, closed=[True, 2]),
           dict(gate, dt=[-0.01]), dict(gate, dt="0.01"), dict(gate, gate={"fade": 0.01}),
           dict(base, stages=["amplify"]), dict(base, stages=["amplify"], gain="2"),
           dict(base, signal="stereo-in-levels")]
    stereo = {"id": "stereo-in-levels", "kind": "interleave", "rate": 16000, "channels": 2,
              "parts": ["me-16k", "far-16k"]}
    corpus = json.loads(tier4_module("levels").CASES.read_text(encoding="utf-8"))
    g = tier4_module("levels")
    try:
        g.build(dict(corpus, signals=corpus["signals"] + [stereo], levels=[bad[-1]]))
    except ValueError as e:
        assert "one channel" in str(e), e
    else:
        raise AssertionError("a two-channel signal was taken by the levels")
    check_tier4_refuses("levels", base, bad[:-1], RESAMPLE_BAD_SIGNALS[:1] + RESAMPLE_BAD_SIGNALS[4:])


def app_test_function(name: str) -> str:
    tree = ast.parse((HERE / "app_test.py").read_text(encoding="utf-8"))
    fn = next((n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == name), None)
    assert fn is not None, f"tests/app_test.py has no {name}"
    return ast.unparse(fn)


def test_levels_corpus_covers_the_python_tests_and_edges():
    from golden import levels_golden
    cases = {c["id"]: c for c in levels_golden.build()["levels"]}
    for test, ids in {"test_passthrough": ["test-passthrough-gate"],
                      "test_auto_level": ["test-auto-level-quiet", "test-auto-level-loud", "test-auto-level-room",
                                          "test-auto-level-clicks"],
                      "test_voice_gate": ["test-voice-gate-gated", "test-voice-gate-plain",
                                          "test-voice-gate-room-alone", "test-voice-gate-knock",
                                          "test-voice-gate-cough", "test-voice-gate-softer"],
                      "test_capture_compensation": ["test-capture-compensation"]}.items():
        app_test_function(test)
        for cid in ids:
            assert cid in cases, f"{test}'s case {cid} is not in the corpus"
    assert cases["test-capture-compensation"]["gain"] == "5.0"
    assert cases["test-passthrough-gate"]["gate"] == {"hold_s": 0.05}

    def some(what, test):
        assert any(test(c) for c in cases.values()), f"no case where {what}"
    for stages in levels_golden.STAGES:
        some(f"the stages are {stages}", lambda c, stages=stages: c["stages"] == stages)
    some("a block is empty", lambda c: 0 in c["blocks"] and c["stages"] != ["gate"])
    some("a block holds one sample", lambda c: 1 in c["blocks"])
    some("the gate ramps over more than one block", lambda c: c.get("gate", {}).get("fade_s", 0.015) * c["rate"]
         > c["blocks"][0])
    some("the gate has no fade", lambda c: c["stages"] == ["gate"] and int(0.015 * c["rate"]) == 0)
    some("the voice gate relaxes after 5 s shut", lambda c: "0" * 520 in c["state"].get("open", ""))
    some("the voice gate never opens", lambda c: set(c["state"].get("open", "1")) == {"0"})
    some("AutoLevel learns only on some blocks", lambda c: 0 in c.get("learn", [1]))
    some("AutoLevel hits its limiter", lambda c: c["id"] == "auto-level-limits-extremes")
    some("amplify leaves a gain within 1 % alone", lambda c: c["stages"] == ["amplify"]
         and abs(float(c["gain"]) - 1.0) < 0.01)
    some("amplify clips", lambda c: c["stages"] == ["amplify"] and c["signal"] == "square-16k")


def test_levels_stays_small_and_write_keeps_the_budget():
    check_tier4_stays_small_and_write_keeps_the_budget("levels")


def test_player_golden_matches_python():
    check_tier4_golden_matches_python("player")


def test_player_drift_and_files_are_reported():
    import shutil
    import tempfile
    from golden import player_golden, tier4
    got = player_golden.build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["player"] if c["out_len"] > 1)
    samples = tier4.read(player_golden.AUDIO / case["out"]).copy()
    samples[len(samples) // 2] += 1
    case["out"] = tier4.name(samples)
    problems = player_golden.diff(drifted, got)
    assert problems and case["id"] in problems[0], problems
    moved = json.loads(json.dumps(got))
    reported = next(c for c in moved["player"] if c["played"])
    reported["played"][0][2] = "0" * 16
    assert any(reported["id"] in p for p in player_golden.diff(moved, got))
    gone = json.loads(json.dumps(got))
    lost = gone["player"].pop()
    assert f"player {lost['id']}: in the golden file, not in the corpus" in player_golden.diff(got, gone)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for f in player_golden.AUDIO.iterdir():
            shutil.copy(f, folder / f.name)
        victim = got["player"][0]
        (folder / victim["out"]).unlink()
        (folder / "stray.i16").write_bytes(b"\0\0")
        other, fname = next((c, op[2]) for c in got["player"] for op in c["ops"]
                            if op[0] == "write" and op[3] and op[2] not in (victim["out"], victim["echo"],
                                                                            victim["rec"]))
        data = bytearray((folder / fname).read_bytes())
        data[0] ^= 1
        (folder / fname).write_bytes(bytes(data))
        problems = player_golden.file_problems(got, folder)
    assert any(victim["id"] in p and "missing" in p for p in problems), problems
    assert any(other["id"] in p and fname in p and "recorded samples" in p for p in problems), problems
    assert "stray.i16: no player case names it" in problems, problems


def test_player_regenerating_only_adds_cases():
    check_tier4_regenerating_only_adds("player", lambda c: c["id"] == "test-player-off",
                                       {"id": "added-later", "in_rate": 8000, "rate": 8000, "channels": 1,
                                        "ops": [["start", 0], ["write", 0, "a-8k"], ["end", 0]]})


def test_player_bad_corpus_is_refused():
    base = {"id": "base", "in_rate": 8000, "rate": 8000, "channels": 1,
            "ops": [["start", 0], ["write", 0, "a-8k"], ["end", 0]]}
    bad = [dict(base, ops=[["start", 0], ["write", 0, "nowhere"], ["end", 0]]),
           dict(base, ops=[["pause", 0]]), dict(base, ops=[["start", -1]]), dict(base, ops=[["start", "0"]]),
           dict(base, ops=[["start", True]]), dict(base, ops=[["write", 0]]), dict(base, ops=[]),
           dict(base, ops="start"), dict(base, ops=[["write", 0, "t-24k"]]),
           dict(base, in_rate=0), dict(base, rate=0), dict(base, rate="8000"), dict(base, rate=True),
           dict(base, channels=0), dict(base, channels=True), dict(base, gain="1"), dict(base, gain=float("inf")),
           dict(base, overlap=2), dict(base, overlap=True), dict(base, pacing={"max_speed": "1.3"}),
           dict(base, pacing={"speed": 1.3}), dict(base, pacing={"max_lag": float("nan")})]
    check_tier4_refuses("player", base, bad, RESAMPLE_BAD_SIGNALS[:1] + RESAMPLE_BAD_SIGNALS[4:])


def test_player_corpus_covers_the_python_tests_and_edges():
    from golden import player_golden, tier4
    cases = {c["id"]: c for c in player_golden.build()["player"]}
    for file, test, ids in (
            ("pace_test.py", "test_player", ["test-player-off", "test-player-sped", "test-player-skipped"]),
            ("pace_test.py", "test_player_streaming_sentence_not_slowed", ["test-player-streaming"]),
            ("app_test.py", "test_player_tracks_mix", ["test-player-tracks-mix", "test-player-tracks-mix-loud",
                                                       "test-player-tracks-mix-mono"]),
            ("app_test.py", "test_player_one_voice_unchanged", ["test-player-one-voice"]),
            ("app_test.py", "test_voice_gain", ["test-voice-gain-half", "test-voice-gain-clip"])):
        tree = ast.parse((HERE / file).read_text(encoding="utf-8"))
        assert any(isinstance(n, ast.FunctionDef) and n.name == test for n in tree.body), f"{file} has no {test}"
        for cid in ids:
            assert cid in cases, f"{test}'s case {cid} is not in the corpus"

    def tracks(c):
        return {op[1] for op in c["ops"]}

    def out(c):
        return tier4.read(player_golden.AUDIO / c["out"])

    def streaming(c):
        return any(op[0] == "start" and not any(o[0] == "end" and o[1] == op[1] for o in c["ops"][i + 1:])
                   for i, op in enumerate(c["ops"]))

    def gain(c):
        return float(c["gain"])

    def pacing(c):
        return [float(c["pacing"][k]) for k in ("target_lag", "max_speed", "max_lag")]

    def some(what, test):
        assert any(test(c) for c in cases.values()), f"no case where {what}"
    for ch in (1, 2, 4):
        some(f"the device has {ch} channels", lambda c, ch=ch: c["channels"] == ch)
    some("overlap on with two tracks", lambda c: c["overlap"] == 1 and len(tracks(c)) > 1)
    some("overlap off with two tracks", lambda c: c["overlap"] == 0 and len(tracks(c)) > 1)
    some("track 2 plays", lambda c: 2 in tracks(c))
    some("a volume within 1 %", lambda c: 0 < abs(gain(c) - 1.0) <= 0.01)
    some("a volume on the mixing path", lambda c: abs(gain(c) - 1.0) > 0.01 and c["overlap"] == 1
         and len(tracks(c)) > 1)
    some("the output clips", lambda c: out(c).max() == 32767 or out(c).min() == -32768)
    some("a sentence is skipped", lambda c: c["skipped"] > 0)
    some("a sentence is empty", lambda c: any(op[0] == "write" and op[3] == 0 for op in c["ops"]))
    some("a sentence is still streaming", streaming)
    some("pacing with three distinct non-zero settings", lambda c: len(set(pacing(c))) == 3 and all(pacing(c)))
    some("a voice comes back from DUCK", lambda c: c["overlap"] == 1 and len(tracks(c)) > 1 and any(
        sum(1 for op in c["ops"] if op[0] == "start" and op[1] == k) > 1 for k in tracks(c)))
    some("one voice resampled", lambda c: c["in_rate"] != c["rate"] and len(tracks(c)) == 1)
    some("two voices resampled and mixed", lambda c: c["in_rate"] != c["rate"] and c["overlap"] == 1
         and len(tracks(c)) > 1)
    some("a sentence plays faster", lambda c: any(tier4.bits(1.0) < p[1] for p in c["played"]))


def test_player_stays_small_and_write_keeps_the_budget():
    check_tier4_stays_small_and_write_keeps_the_budget("player")


def test_voices_golden_matches_python():
    from golden.voices_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_voices_drifted_golden_names_the_case():
    from golden.voices_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["voices"] if len(c["ops"]) > 3)
    case["ops"][2]["out"] = "Somebody"
    problems = diff(drifted, got)
    assert problems and case["id"] in problems[0] and "step 2" in problems[0], problems
    moved = json.loads(json.dumps(got))
    moved["tables"][0]["voice_gender"][0][1] = "f"
    assert any("tables tables" in p for p in diff(moved, got))
    gone = json.loads(json.dumps(got))
    lost = gone["check_voice"].pop()
    assert f"check_voice {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_voices_regenerating_only_adds_cases():
    from golden import voices_golden
    corpus = json.loads(voices_golden.CASES.read_text(encoding="utf-8"))
    current = voices_golden.regenerate(None, "b1", corpus)
    corpus["voices"].append({"id": "added-later", "voices": "Emma", "pool": None, "ops": [["get", "1", None]]})
    grown = voices_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["voices"])
    changed = json.loads(json.dumps(current))
    changed["check_voice"][0]["out"] = "stale"
    try:
        voices_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded voices output moved without a new baseline")
    assert voices_golden.regenerate(changed, "b2", corpus)["check_voice"][0]["out"] != "stale"


def test_voices_bad_corpus_is_refused():
    from golden import voices_golden
    corpus = json.loads(voices_golden.CASES.read_text(encoding="utf-8"))
    base = {"id": "bad", "voices": "Maya", "pool": None, "ops": [["get", "1", None]]}
    for bad in (dict(base, ops=[]), dict(base, ops=[["get", "1"]]), dict(base, ops=[["pick", "1", None]]),
                dict(base, ops=[["get", 1, None]]), dict(base, ops=[["get", "1", "?"]]),
                dict(base, ops=[["other_kind", "1", None]]), dict(base, ops=["get"]), dict(base, voices=None),
                dict(base, pool="Maya"), dict(base, pool=[1])):
        try:
            voices_golden.build(dict(corpus, voices=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a voices script {bad} was accepted")
    for kind in ("voice_list", "check_voice"):
        try:
            voices_golden.build(dict(corpus, **{kind: [{"id": "bad", "in": None}]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a {kind} case with no text was accepted")


def test_voices_corpus_covers_the_python_tests_and_edges():
    from golden import voices_golden
    got = voices_golden.build()
    scripts = {c["id"]: c for c in got["voices"]}
    tree = ast.parse((HERE / "app_test.py").read_text(encoding="utf-8"))
    for test, ids in (("test_voice_per_speaker", ["from-test-voice-per-speaker-maya",
                                                   "from-test-voice-per-speaker-empty-pool",
                                                   "from-test-voice-per-speaker-list",
                                                   "from-test-voice-per-speaker-speak"]),
                      ("test_speaker_names_by_gender", ["from-test-speaker-names-by-gender"])):
        assert any(isinstance(n, ast.FunctionDef) and n.name == test for n in tree.body), f"app_test.py has no {test}"
        for cid in ids:
            assert cid in scripts, f"{test}'s case {cid} is not in the corpus"
    for kind, cid in (("voice_list", "from-test-voice-per-speaker"), ("check_voice", "from-test-lower"),
                      ("check_voice", "from-test-misspelt"), ("check_voice", "from-test-uuid-mixed-case")):
        assert any(c["id"] == cid for c in got[kind]), f"test_voice_per_speaker's {kind} case {cid} is missing"

    def speakers(c):
        return {op["op"][1] for op in c["ops"] if op["op"][0] == "get" and op["op"][1] is not None}

    def gets(c):
        """(connection number, speaker, gender, voice before, voice after) of each `get` of a speaker."""
        conn, prev, out = 0, {}, []
        for op in c["ops"]:
            if op["op"] == ["reset"]:
                conn, prev = conn + 1, {}
            elif op["op"][0] == "get" and op["op"][1] is not None:
                spk = op["op"][1]
                out.append((conn, spk, op["op"][2], prev.get(spk), op["out"]))
                prev[spk] = op["out"]
        return out

    def first_given_without_gender_then_moved(c):
        unknown = set()
        for conn, spk, g, before, after in gets(c):
            if g is None and before is None:
                unknown.add((conn, spk))
            elif g is not None and (conn, spk) in unknown and before is not None and before != after:
                return True
        return False

    def kind_size(c, g):
        return len(set(voices_golden.GENDER_VOICES[g]) | {v for v in c["order"] if voices_golden.VOICE_GENDER.get(v) == g})

    def some(what, test):
        assert any(test(c) for c in scripts.values()), f"no case where {what}"
    some("more speakers than voices", lambda c: len(speakers(c)) > len(c["order"]))
    some("more speakers of one gender than voices of it", lambda c: any(
        len({(conn, spk) for conn, spk, gg, _, _ in gets(c) if gg == g}) > kind_size(c, g) for g in ("m", "f")))
    some("a speaker's voice changes once their gender is known", first_given_without_gender_then_moved)
    some("the user's voice is also in the pool", lambda c: c["pool"] is None and c["order"][0] in
         voices_golden.SPEAKER_VOICES)
    some("the user's voice is a pool voice in another case", lambda c: c["pool"] is None and any(
         v not in voices_golden.SPEAKER_VOICES and v.lower() in {p.lower() for p in voices_golden.SPEAKER_VOICES}
         for v in c["order"]))
    some("a new connection resets, then a speaker of the old one is heard again", lambda c: any(
        op["op"] == ["reset"] and not op["of"] and not op["alt"] for op in c["ops"]) and any(
        a[0] < b[0] and a[1] == b[1] for a in gets(c) for b in gets(c)))

    def other_kind_reuses(c):
        before = []
        for op in c["ops"]:
            if op["op"][0] == "other_kind" and len(op["alt"]) > len(before) and op["out"] in [v for _, v in before]:
                return True
            before = op["alt"]
        return False
    some("other_kind runs out of free voices", other_kind_reuses)
    some("a voice of unknown gender is kept for a known gender", lambda c: any(
        g is not None and before == after and after not in voices_golden.VOICE_GENDER
        for _, _, g, before, after in gets(c)))
    some("an empty pool", lambda c: c["pool"] == [])
    assert any(c["out"] is None for c in got["check_voice"]) and any(c["out"] and c["out"] != c["in"]
                                                                    for c in got["check_voice"])


def test_hotkeys_golden_matches_python():
    from golden.hotkeys_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_hotkeys_drifted_golden_names_the_case():
    from golden.hotkeys_golden import build, diff
    got = build()
    for kind, field, value in (("parse", "out", {"mods": 0, "vk": 1}), ("parse", "problem", "moved"),
                               ("parse", "spec", "Moved"), ("spec", "out", "Moved")):
        drifted = json.loads(json.dumps(got))
        case = drifted[kind][0]
        case[field] = value
        problems = diff(drifted, got)
        assert problems and f"{kind} {case['id']}" in problems[0], (kind, field, problems)
    failing = json.loads(json.dumps(got))
    case = next(c for c in failing["parse"] if "error" in c["out"])
    case["out"]["error"] = "another message"
    assert any(case["id"] in p for p in diff(failing, got))
    gone = json.loads(json.dumps(got))
    lost = gone["spec"].pop()
    assert f"spec {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)
    assert f"spec {lost['id']}: not in the golden file" in diff(gone, got)


def test_hotkeys_regenerating_only_adds_cases():
    from golden import hotkeys_golden
    corpus = json.loads(hotkeys_golden.CASES.read_text(encoding="utf-8"))
    current = hotkeys_golden.regenerate(None, "b1", corpus)
    corpus["parse"].append({"id": "added-later", "in": "Ctrl+Alt+F7"})
    grown = hotkeys_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["parse"])
    changed = json.loads(json.dumps(current))
    changed["spec"][0]["out"] = "stale"
    try:
        hotkeys_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded hotkeys output moved without a new baseline")
    assert hotkeys_golden.regenerate(changed, "b2", corpus)["spec"][0]["out"] != "stale"


def test_hotkeys_bad_corpus_is_refused():
    from golden import hotkeys_golden
    corpus = json.loads(hotkeys_golden.CASES.read_text(encoding="utf-8"))
    for bad in (None, 1, ["Ctrl+Y"], {"spec": "Ctrl+Y"}):
        try:
            hotkeys_golden.build(dict(corpus, parse=[{"id": "bad", "in": bad}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a parse case {bad!r} was accepted")
    for bad in (None, "3,89", [3], [3, 89, 0], [True, 89], [3, False], [-1, 89], [3, -1], [1 << 32, 89],
                [3, 1 << 32], [3.0, 89], [3, "89"]):
        try:
            hotkeys_golden.build(dict(corpus, spec=[{"id": "bad", "in": bad}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a spec case {bad!r} was accepted")
    corpus["spec"].append(dict(corpus["spec"][0]))
    try:
        hotkeys_golden.build(corpus)
    except ValueError as e:
        assert corpus["spec"][0]["id"] in str(e), e
    else:
        raise AssertionError("a repeated case id was accepted")


def test_hotkeys_corpus_covers_the_python_test_and_edges():
    from golden import hotkeys_golden
    from mt import winutil as w
    got = hotkeys_golden.build()
    tree = ast.parse((HERE / "app_test.py").read_text(encoding="utf-8"))
    assert any(isinstance(n, ast.FunctionDef) and n.name == "test_hotkey_specs" for n in tree.body), \
        "app_test.py has no test_hotkey_specs"
    parsed = {c["in"]: c for c in got["parse"]}
    labels = {tuple(c["in"]): c["out"] for c in got["spec"]}
    for spec in ("Ctrl+Alt+Y", "ctrl + shift + f8", "Ctrl+Alt+Up", "F8", "Pause", "Insert", "Shift+F9", "Win+Q",
                 "Alt+1", "Y", "Shift+A", "Space", "Ctrl+Nope", "Hyper+Y", "", "Ctrl+Alt+Shift+F24"):
        assert spec in parsed, f"test_hotkey_specs's {spec!r} is not a parse case"
    for pair in ((w.MOD_CONTROL | w.MOD_ALT, ord("Y")), (w.MOD_WIN | w.MOD_SHIFT, 0x13), (0, 0x91), (0, 0xFF)):
        assert pair in labels, f"test_hotkey_specs's hotkey_spec{pair} is not a spec case"
    keys = {(c["in"].split("+")[-1].strip().upper()) for c in got["parse"] if "vk" in c["out"]}
    assert set(w.VK) <= keys, f"key names never parsed: {sorted(set(w.VK) - keys)}"
    codes = {pair[1] for pair in labels}
    assert set(w.VK_NAME) <= codes, f"key codes never labelled: {sorted(set(w.VK_NAME) - codes)}"

    def some(what, test, cases):
        assert any(test(c) for c in cases), f"no case where {what}"
    p = got["parse"]
    some("the spec is empty after stripping", lambda c: c["out"] == {"error": "empty hotkey"} and c["in"], p)
    some("an empty part is dropped", lambda c: "++" in c["in"] and "vk" in c["out"], p)
    some("a modifier repeats", lambda c: any(c["in"].lower().count(m.lower() + "+") > 1
                                             for m, _ in w.MOD_NAMES), p)
    some("a modifier is unknown", lambda c: c["out"].get("error", "").startswith("unknown modifier"), p)
    some("a key is unknown", lambda c: c["out"].get("error", "").startswith("unknown key"), p)
    some("a modifier is the key", lambda c: c["out"].get("error", "").lower() in {
        f"unknown key: {m.lower()}" for m, _ in w.MOD_NAMES}, p)
    some("Python-only whitespace is stripped", lambda c: any("\x1c" <= ch <= "\x1f" for ch in c["in"])
         and "vk" in c["out"], p)
    some("a non-ASCII letter upper-cases to a key", lambda c: "vk" in c["out"] and not c["in"].isascii(), p)
    some("a non-ASCII letter lower-cases to no modifier", lambda c: not c["in"].split("+")[0].isascii()
         and "error" in c["out"], p)
    some("an F-number is at or past the u32 limit", lambda c: c["out"].get("error", "").startswith("unknown key: F")
         and c["out"]["error"][len("unknown key: F"):].isdigit()
         and int(c["out"]["error"][len("unknown key: F"):]) >= 0xFFFFFFFF, p)
    some("a hotkey needs a modifier", lambda c: c["problem"] and "vk" in c["out"], p)
    some("a spec is not a key", lambda c: c["problem"] and "error" in c["out"], p)
    some("a single key nobody types with", lambda c: c["problem"] is None and c["out"].get("mods") == 0, p)
    s = got["spec"]
    some("mods carries bits that are no modifier", lambda c: c["in"][0] & ~0xF and c["out"], s)
    some("a key code has no name", lambda c: c["out"] == "" and c["in"][0], s)


def test_echoguard_golden_matches_python():
    from golden.echoguard_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_echoguard_drifted_golden_names_the_case_and_step():
    from golden.echoguard_golden import build, diff
    got = build()
    for kind, field, value in (("gate", "mode", "hold?"), ("gate", "judged", [["x", 0.0, None, None]]),
                               ("guard", "out", "maybe")):
        drifted = json.loads(json.dumps(got))
        case = next(c for c in drifted[kind] if len(c["ops"]) > 3)
        case["ops"][2][field] = value
        problems = diff(drifted, got)
        assert len(problems) == 1 and f"{kind} {case['id']}" in problems[0] and "step 2" in problems[0], problems
    moved = json.loads(json.dumps(got))
    moved["covered"][0]["out"] += 1e-12
    assert any(f"covered {got['covered'][0]['id']}" in p for p in diff(moved, got))
    gone = json.loads(json.dumps(got))
    lost = gone["words"].pop()
    assert f"words {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_echoguard_regenerating_only_adds_cases():
    from golden import echoguard_golden
    corpus = json.loads(echoguard_golden.CASES.read_text(encoding="utf-8"))
    current = echoguard_golden.regenerate(None, "b1", corpus)
    corpus["guard"].append({"id": "added-later", "ops": [["recently_heard", 1.0]]})
    grown = echoguard_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["guard"])
    changed = json.loads(json.dumps(current))
    changed["words"][0]["out"] = ["stale"]
    try:
        echoguard_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded echoguard output moved without a new baseline")
    assert echoguard_golden.regenerate(changed, "b2", corpus)["words"][0]["out"] != ["stale"]


def test_echoguard_bad_corpus_is_refused():
    from golden import echoguard_golden
    corpus = json.loads(echoguard_golden.CASES.read_text(encoding="utf-8"))
    guard = {"id": "bad", "ops": [["boundary"]]}
    for bad in (dict(guard, ops=[]), dict(guard, ops=[["listen"]]), dict(guard, ops=["boundary"]),
                dict(guard, ops=[["heard", 1, 1.0]]), dict(guard, ops=[["heard", "a", "now"]]),
                dict(guard, ops=[["heard", "a", 1.0, 0.5]]), dict(guard, ops=[["is_echo", "a", 1.0, 0, None, None]]),
                dict(guard, ops=[["is_echo", "a", 1.0, False, None, [1.0]]]),
                dict(guard, ops=[["is_echo", "a", True, False, None, None]]),
                dict(guard, ops=[["say_timed", "", 1.0, 2.0]]), dict(guard, ops=[["set_heard", True]]),
                dict(guard, params={"hold_s": 1.0}), dict(guard, params={"tail_words": -1}),
                dict(guard, params={"tail_words": True}), dict(guard, params={"share": "0.6"})):
        try:
            echoguard_golden.build(dict(corpus, guard=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a guard script {bad} was accepted")
    gate = {"id": "bad", "guard": {"fake": {"heard": True}}, "ops": [["poll", 1.0]]}
    for bad in (dict(gate, ops=[]), dict(gate, ops=[["feed", "pause", "1", 1.0]]),
                dict(gate, ops=[["feed", "level", 1, 1.0]]), dict(gate, ops=[["feed", "audio", "", 1.0]]),
                dict(gate, ops=[["feed", "fin", "x", 1.0]]), dict(gate, ops=[["feed", "language", 1, 1.0]]),
                dict(gate, ops=[["feed", "src", None, 1.0]]), dict(gate, ops=[["feed", "endpoint", "x", 1.0]]),
                dict(gate, ops=[["feed", "span", "1-2", 1.0]]), dict(gate, ops=[["feed", "span", [1.0, 2.0, 3.0], 1.0]]),
                dict(gate, ops=[["feed", "src", "a"]]), dict(gate, ops=[["boundary"]]),
                dict(gate, ops=[["set_heard", "yes"]]), dict(gate, guard={"real": {}}, ops=[["set_heard", True]]),
                dict(gate, guard={"fake": {"prefix": "echo"}}), dict(gate, guard={"fake": {"heard": True, "after": 1}}),
                dict(gate, guard={"real": {}, "fake": {"heard": True}}), dict(gate, guard=None),
                dict(gate, hold_s="1"), dict(gate, switch_words=2.5)):
        try:
            echoguard_golden.build(dict(corpus, gate=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a gate script {bad} was accepted")
    for kind, bad in (("words", {"id": "bad", "in": None}), ("covered", {"id": "bad", "span": [1.0], "intervals": [],
                                                                         "pad": 0.0}),
                      ("covered", {"id": "bad", "span": [1.0, 2.0], "intervals": [[1.0, "2"]], "pad": 0.0}),
                      ("covered", {"id": "bad", "span": [1.0, 2.0], "intervals": [], "pad": None})):
        try:
            echoguard_golden.build(dict(corpus, **{kind: [bad]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a {kind} case {bad} was accepted")
    for kind in ("words", "covered", "guard", "gate"):
        try:
            echoguard_golden.build(dict(corpus, **{kind: corpus[kind] + corpus[kind][:1]}))
        except ValueError as e:
            assert corpus[kind][0]["id"] in str(e), e
        else:
            raise AssertionError(f"a repeated {kind} id was accepted")


def test_echoguard_corpus_covers_hard_cases_and_the_python_tests():
    from golden import echoguard_golden
    got = echoguard_golden.build()
    tree = ast.parse((HERE / "app_test.py").read_text(encoding="utf-8"))
    tests = [n.name for n in tree.body if isinstance(n, ast.FunctionDef)
             and (n.name.startswith("test_echo_guard") or n.name.startswith("test_echo_gate"))]
    assert len(tests) >= 8, tests
    ids = {c["id"] for kind in ("guard", "gate") for c in got[kind]}
    for test in tests:
        assert "from-" + test.replace("_", "-") in ids, f"{test} has no case from-{test.replace('_', '-')}"

    def some(kind, what, test):
        assert any(test(c) for c in got[kind]), f"no {kind} case where {what}"
    some("words", "decomposed Vietnamese", lambda c: any("̀" <= ch <= "ͯ" for ch in c["in"]))
    some("words", "CJK split into characters", lambda c: any(len(w) == 1 and "㐀" <= w <= "鿿" for w in c["out"]))
    some("words", "Hangul", lambda c: any("가" <= w[0] <= "힯" for w in c["out"]))
    some("words", "an apostrophe inside a word", lambda c: any("'" in w for w in c["out"]))
    some("words", "an apostrophe dropped", lambda c: "'" in c["in"] and not any("'" in w for w in c["out"]))
    some("words", "numbers", lambda c: any(w.isdigit() for w in c["out"]))
    some("words", "a number outside ASCII", lambda c: any(not w.isascii() and any(ch.isnumeric() for ch in w)
                                                         for w in c["out"]))
    some("words", "an underscore", lambda c: "_" in c["in"])
    some("covered", "nothing covered", lambda c: c["out"] == 0.0)
    some("covered", "all covered", lambda c: c["out"] == 1.0)
    some("covered", "a span shorter than 0.3 s", lambda c: c["span"][1] - c["span"][0] < 0.3)
    some("covered", "unsorted intervals", lambda c: c["intervals"] != sorted(c["intervals"]))

    def answers(c, by_span):
        return {o["out"] for o in c["ops"] if o["op"][0] == "is_echo" and (o["op"][5] is not None) == by_span}
    for by_span in (True, False):
        how = "audio times" if by_span else "arrival times"
        some("guard", f"an echo by {how}", lambda c: True in answers(c, by_span))
        some("guard", f"no echo by {how}", lambda c: False in answers(c, by_span))
    some("guard", "a whole phrase judged", lambda c: any(o["op"][0] == "is_echo" and o["op"][3] for o in c["ops"]))
    some("guard", "recently_heard both ways", lambda c: {o["out"] for o in c["ops"] if o["op"][0] == "recently_heard"}
         == {True, False})
    some("guard", "parameters given", lambda c: c["params"])

    def modes(c):
        return [o["mode"] for o in c["ops"]]
    some("gate", "a drop", lambda c: c["ops"][-1]["dropped"] > 0)
    some("gate", "pass, then drop, then pass in one utterance",
         lambda c: "pass,drop,pass" in ",".join(m for i, m in enumerate(modes(c)) if i == 0 or modes(c)[i - 1] != m))
    some("gate", "a flush releasing held events", lambda c: any(o["op"][0] == "flush" and o["out"] for o in c["ops"]))
    def held_endpoint(o):
        return o["op"][:2] == ["feed", "endpoint"] and o["mode"] == "hold"
    some("gate", "several endpoints during one hold", lambda c: any(
        held_endpoint(o) for i, p in enumerate(c["ops"]) if held_endpoint(p) for o in c["ops"][i + 1:i + 3]))
    some("gate", "span events", lambda c: any(o["op"][:2] == ["feed", "span"] for o in c["ops"]))
    others = ("pause", "fin", "same_echo", "language", "dst_speaker", "level", "error")
    for mode in ("hold", "drop"):
        some("gate", f"non-text events during {mode}", lambda c: {o["op"][1] for o in c["ops"] if o["op"][0] == "feed"
                                                                  and o["op"][1] in others and o["mode"] == mode}
             >= {"pause", "fin"})
    some("gate", "non-text events released by a pass", lambda c: any(
        o["op"][0] == "poll" and o["mode"] == "pass" and {k for k, _ in o["out"]} & set(others) for o in c["ops"]))
    some("gate", "a real guard", lambda c: "real" in c["guard"])
    some("gate", "a scripted guard", lambda c: "fake" in c["guard"])


def test_pitch_golden_matches_python():
    check_tier4_golden_matches_python("pitch")


def test_pitch_drift_and_files_are_reported():
    check_tier4_drift_and_files_are_reported("pitch")


def test_pitch_drifted_script_names_the_case_and_step():
    g = tier4_module("pitch")
    got = g.build()
    for kind in ("tape", "genders"):
        drifted = json.loads(json.dumps(got))
        case = drifted[kind][0]
        case["ops"][1]["op"] = ["flush", "stale"]
        problems = g.diff(drifted, got)
        assert problems and f"{kind} {case['id']}: step 1" in problems[0], problems


def test_pitch_regenerating_only_adds_cases():
    check_tier4_regenerating_only_adds("pitch", lambda c: c["signal"] == "voice-120",
                                       {"id": "added-later", "signal": "voice-210"})


PITCH_BAD_SIGNALS = RESAMPLE_BAD_SIGNALS[:2] + [
    {"id": "bad-voice", "kind": "voice", "rate": 16000, "seconds": 0.1},
    {"id": "bad-voice-f0", "kind": "voice", "rate": 16000, "seconds": 0.1, "f0": "120"},
    {"id": "bad-rumble", "kind": "rumble", "rate": 16000, "seconds": 0.1},
    {"id": "bad-voice-length", "kind": "voice", "rate": 16000, "f0": 120.0},
]


def test_pitch_bad_corpus_is_refused():
    g = tier4_module("pitch")
    base = {"id": "base", "signal": "voice-120"}
    check_tier4_refuses("pitch", base, [dict(base, signal="nowhere"), {"id": "no-signal"},
                                        dict(base, rate=8000)], PITCH_BAD_SIGNALS)
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    tape = {"id": "t", "keep_s": 1.0, "rate": 1000, "ops": [["write", 0, 10], ["get", 0, 5]]}
    genders = {"id": "g", "f0": [[0, 1000, 120.0]], "ops": [["speech", "1", 0, 500], ["flush"]]}
    g.build(dict(corpus, frames=[base], tape=[tape], genders=[genders]))
    bad = {"tape": [dict(tape, ops=[]), dict(tape, ops=[["seek", 0]]), dict(tape, ops=[["write", 0]]),
                    dict(tape, ops=[["write", 0, -1]]), dict(tape, ops=[["get", "0", 5]]), dict(tape, keep_s=0.0001),
                    dict(tape, rate=0), dict(tape, extra=1), dict(tape, ops=[["write", 0.5, 10]])],
           "genders": [dict(genders, ops=[]), dict(genders, ops=[["speak", "1", 0, 1]]),
                       dict(genders, ops=[["speech", 1, 0, 500]]), dict(genders, ops=[["speech", "1", 0]]),
                       dict(genders, f0=[[0, 1000]]), dict(genders, f0=[[0, "x", 120.0]]),
                       dict(genders, ops=[["words", "1", 0, 1000, 0]]), dict(genders, ops=[["gender", 1]]),
                       dict(genders, extra=1)]}
    for kind, cases in bad.items():
        for c in cases:
            try:
                g.build(dict(corpus, frames=[base], **{kind: [c]}))
            except ValueError:
                pass
            else:
                raise AssertionError(f"a {kind} case {c} was accepted")
        twice = [tape, tape] if kind == "tape" else [genders, genders]
        try:
            g.build(dict(corpus, frames=[base], **{kind: twice}))
        except ValueError as e:
            assert "repeats" in str(e), e
        else:
            raise AssertionError(f"a repeated {kind} case id was accepted")


def test_pitch_corpus_covers_the_python_tests_and_edges():
    from golden import pitch_golden
    from mt import pitch
    app_test_function("test_pitch_gender")
    got = pitch_golden.build()
    frames = {c["id"]: c for c in got["frames"]}
    for cid in ("from-test-pitch-gender-voice-100", "from-test-pitch-gender-voice-120",
                "from-test-pitch-gender-voice-140", "from-test-pitch-gender-voice-190",
                "from-test-pitch-gender-voice-210", "from-test-pitch-gender-voice-240",
                "from-test-pitch-gender-silence", "from-test-pitch-gender-rumble",
                "from-test-pitch-gender-between", "from-test-pitch-gender-yes", "from-test-pitch-gender-short-man",
                "from-test-pitch-gender-short-woman", "from-test-pitch-gender-short-between",
                "from-test-pitch-gender-empty"):
        assert cid in frames, f"test_pitch_gender's case {cid} is not in the corpus"
    assert frames["from-test-pitch-gender-rumble"]["out_len"] == 0
    assert frames["from-test-pitch-gender-silence"]["out_len"] == 0
    assert any(c["id"].startswith("from-test-pitch-gender") for c in got["tape"])
    assert any(c["id"].startswith("from-test-pitch-gender") for c in got["genders"])

    def some(kind, what, test):
        assert any(test(c) for c in got[kind]), f"no {kind} case where {what}"
    verdicts = {c["sentence"][0] for c in got["frames"]}
    assert verdicts == {"m", "f", None}, verdicts
    for edge in (pitch.THRESHOLD_HZ, pitch.SENTENCE_MALE_HZ, pitch.SENTENCE_FEMALE_HZ):
        for side in (-1, 1):
            some("frames", f"a sentence median within 3 Hz {'below' if side < 0 else 'above'} {edge}",
                 lambda c, e=edge, s=side: c["sentence"][1] is not None and 0 < (c["sentence"][1] - e) * s <= 3
                 and c["sentence"][2] >= pitch.MIN_FRAMES)
    for edge in (pitch.SHORT_MALE_HZ, pitch.SHORT_FEMALE_HZ):
        some("frames", f"a short sentence within 3 Hz of {edge}", lambda c, e=edge: c["sentence"][1] is not None
             and abs(c["sentence"][1] - e) <= 3 and pitch.SHORT_FRAMES <= c["sentence"][2] < pitch.MIN_FRAMES)
    some("frames", "fewer voiced frames than SHORT_FRAMES", lambda c: 0 < c["sentence"][2] < pitch.SHORT_FRAMES)
    some("frames", "a rate other than 16 kHz", lambda c: c["rate"] != pitch.RATE)
    some("frames", "a signal shorter than a frame", lambda c: 0 < c["in_len"] < pitch.FRAME)
    some("tape", "a chunk longer than the ring", lambda c: any(
        o["op"][0] == "write" and o["op"][2] > c["keep_s"] * c["rate"] for o in c["ops"]))
    some("tape", "an empty get", lambda c: any(o["op"][0] == "get" and o["out"] == [] for o in c["ops"]))
    some("tape", "a get across the ring's wrap", lambda c: any(
        o["op"][0] == "get" and len(o["out"]) > 1 for o in c["ops"]))
    some("tape", "fractional ms", lambda c: any(
        o["op"][0] == "get" and any(isinstance(t, float) and t != int(t) for t in o["op"][1:]) for o in c["ops"]))

    def stats(c):
        return [(spk, st) for o in c["ops"] for spk, st in o.get("stats", {}).items()]
    some("genders", "a verdict that flips past the hysteresis", lambda c: any(
        len({st[2] for s, st in stats(c) if s == spk and st[2]}) == 2 for spk in {s for s, _ in stats(c)}))
    some("genders", "a verdict kept within the hysteresis", lambda c: c["id"] == "hysteresis-keeps")
    some("genders", "a settled speaker", lambda c: any(st[3] for _, st in stats(c)))
    some("genders", "the KEEP_FRAMES window full", lambda c: any(st[1] == pitch.KEEP_FRAMES for _, st in stats(c)))
    some("genders", "a flush that measures no voiced frame",
         lambda c: any(o["op"] == ["flush"] and not o["out"] for o in c["ops"][1:]))
    some("genders", "a stretch measured once MEASURE_MS long", lambda c: any(
        o["op"][0] == "speech" and o["out"] == [o["op"][1]] for o in c["ops"]))
    some("genders", "gender and settled of no speaker", lambda c: {o["op"][1] for o in c["ops"]
                                                                   if o["op"][0] in ("gender", "settled")} >= {None, ""})


def test_pitch_stays_small_and_write_keeps_the_budget():
    check_tier4_stays_small_and_write_keeps_the_budget("pitch")


def test_echo_golden_matches_python():
    check_tier4_golden_matches_python("echo")


def test_echo_drift_and_files_are_reported():
    check_tier4_drift_and_files_are_reported("echo")
    import shutil
    import tempfile
    g = tier4_module("echo")
    got = g.build()
    drifted = json.loads(json.dumps(got))
    case = drifted["cancel"][0]
    case["out"] = "0000000000000000.i16"
    problems = g.diff(drifted, got)
    assert problems and f"cancel {case['id']}" in problems[0], problems
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for f in g.AUDIO.iterdir():
            shutil.copy(f, folder / f.name)
        victim = next(c for c in got["cancel"] if c["clean"])
        (folder / victim["clean"]).unlink()
        problems = g.file_problems(got, folder)
    assert any(victim["id"] in p and "clean file" in p and "missing" in p for p in problems), problems


def test_echo_drifted_op_names_the_case_and_step():
    g = tier4_module("echo")
    got = g.build()
    for kind in ("reference", "cancel"):
        drifted = json.loads(json.dumps(got))
        case = drifted[kind][0]
        case["ops"][1]["out"] = "stale"
        problems = g.diff(drifted, got)
        assert problems and f"{kind} {case['id']}: step 1" in problems[0], problems


def test_echo_regenerating_only_adds_cases():
    g = tier4_module("echo")
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    first = corpus["reference"][0]
    check_tier4_regenerating_only_adds("echo", lambda c: c["id"] == first["id"], dict(first, id="added-later"))
    small = dict(corpus, reference=[first], cancel=corpus["cancel"][-1:])
    current = g.regenerate(None, "b1", small)
    changed = json.loads(json.dumps(current))
    changed["cancel"][0]["out"] = "0000000000000000.i16"
    try:
        g.regenerate(changed, "b1", small)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded cancel output moved without a new baseline")


def test_echo_bad_corpus_is_refused():
    g = tier4_module("echo")
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    sig = corpus["reference"][0]["signal"]
    base = {"id": "base", "seconds": 0.05, "signal": sig, "ops": [["add", 0, 160, 16000, 10.0], ["get", 159000, 400]]}
    bad = [dict(base, signal="nowhere"), dict(base, ops=[]), dict(base, ops=[["seek", 0]]),
           dict(base, ops=[["add", 0, 160, 16000]]), dict(base, ops=[["add", 0, -1, 16000, 10.0]]),
           dict(base, ops=[["add", 0, 10 ** 9, 16000, 10.0]]), dict(base, ops=[["add", 0, 160, "16000", 10.0]]),
           dict(base, ops=[["get", "0", 5]]), dict(base, ops=[["get", 0, -5]]), dict(base, seconds=0.00001),
           dict(base, seconds="1"), dict(base, extra=1)]
    check_tier4_refuses("echo", base, bad, RESAMPLE_BAD_SIGNALS[:1] + RESAMPLE_BAD_SIGNALS[4:])
    scene = dict(corpus["cancel"][-1], id="scene")
    g.build(dict(corpus, reference=[base], cancel=[scene]))
    bad_scenes = [dict(scene, step=0), dict(scene, step=1.5), dict(scene, rate=0), dict(scene, seconds=-1),
                  dict(scene, delay="0.1"), dict(scene, pauses=[[0.5]]), dict(scene, pauses=[[0.6, 0.5]]),
                  dict(scene, params={"taps": 0}), dict(scene, params={"window": 0.5}), dict(scene, clean=1),
                  dict(scene, extra=1)]
    for c in bad_scenes:
        try:
            g.build(dict(corpus, reference=[base], cancel=[c]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a cancel scenario {c} was accepted")
    try:
        g.build(dict(corpus, reference=[base], cancel=[scene, scene]))
    except ValueError as e:
        assert "repeats" in str(e), e
    else:
        raise AssertionError("a repeated cancel case id was accepted")


def test_echo_stays_small_and_write_keeps_the_budget():
    check_tier4_stays_small_and_write_keeps_the_budget("echo")


def test_echo_corpus_covers_the_python_test_and_situations():
    import numpy as np
    from golden import echo_golden, tier4
    from mt import echo
    source = app_test_function("test_echo_cancel")
    for part in ("0.1503", "0.8 * np.interp", "R // 10", "removed > 25"):
        assert part in source, f"test_echo_cancel no longer has {part!r}: update the corpus"
    got = echo_golden.build()
    cancel = {c["id"]: c for c in got["cancel"]}
    test = cancel.get("from-test-echo-cancel")
    assert test is not None, "test_echo_cancel's scenario is not in the corpus"
    assert (test["rate"], test["delay"], test["gain"], test["step"]) == (48000, 0.1503, 0.8, 1600), test
    defaults = {"window_s": 0.5, "max_delay_s": 0.9, "taps": 8, "memory": 0.97, "recheck_chunks": 10}

    def some(what, test_fn, kind="cancel"):
        assert any(test_fn(c) for c in got[kind]), f"no {kind} case where {what}"

    def feeds(c):
        return [o for o in c["ops"] if o["op"][0] == "feed"]

    def chunks(c):
        cap, out = tier4.read(echo_golden.AUDIO / c["capture"]), tier4.read(echo_golden.AUDIO / c["out"])
        pos = 0
        for o in feeds(c):
            start, n = o["op"][1], o["op"][2]
            yield cap[start:start + n], out[pos:pos + n]
            pos += n

    some("100 ms chunks at 48 kHz", lambda c: c["rate"] == 48000 and c["step"] == 1600)
    some("the echo removed by more than 20 dB over the second half against clean",
         lambda c: c["clean"] and c["removed_db"] > 20)
    some("a scenario relocking after a wrong first offset, without a new run", lambda c: len(
        {o["out"][1] for o in feeds(c)} - {None}) > 1 and max(o["out"] for o in c["ops"] if o["op"][0] == "add") == 1)
    some("20 ms chunks", lambda c: c["step"] == 320)
    some("parameters other than the defaults", lambda c: c["params"] != defaults)
    some("a 16 kHz device", lambda c: c["rate"] == echo.RATE)
    some("a chunk passed through untouched", lambda c: any(
        np.any(a) and np.array_equal(a, b) for a, b in chunks(c)))
    some("a chunk muted while not located", lambda c: any(np.any(a) and not np.any(b) for a, b in chunks(c)))
    some("a new run relocating the voice", lambda c: len({o["out"][1] for o in feeds(c)} - {None}) > 1
         and max(o["out"] for o in c["ops"] if o["op"][0] == "add") > 1)
    some("chunks shorter than four filter lengths", lambda c: c["step"] < 4 * (2 * c["params"]["taps"] + 1))

    def adds(c):
        return [o for o in c["ops"] if o["op"][0] == "add"]

    def gets(c):
        return [o for o in c["ops"] if o["op"][0] == "get"]

    def ring(c):
        return int(c["seconds"] * echo.RATE)

    for rate in (16000, 24000, 48000):
        some(f"adds at {rate} Hz", lambda c, r=rate: any(o["op"][3] == r for o in adds(c)), "reference")
    some("a refused rate", lambda c: any(o["out"] == "error" for o in adds(c)), "reference")
    some("a new run after a gap and one after a rate change", lambda c: max(
        (o["out"] for o in adds(c) if o["out"] != "error"), default=0) >= 3, "reference")
    some("an empty chunk", lambda c: any(o["op"][2] == 0 for o in adds(c)), "reference")
    some("a chunk longer than the ring", lambda c: any(
        o["op"][2] * echo.RATE / o["op"][3] > ring(c) for o in adds(c) if o["op"][3] > 0), "reference")
    some("a get across the ring's wrap", lambda c: any(
        o["op"][1] // ring(c) != (o["op"][1] + o["op"][2] - 1) // ring(c) for o in gets(c)), "reference")
    some("a get of zero samples", lambda c: any(o["op"][2] == 0 for o in gets(c)), "reference")
    some("a get at a negative index", lambda c: any(o["op"][1] < 0 for o in gets(c)), "reference")


def test_devices_golden_matches_python():
    from golden.devices_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_devices_drifted_golden_names_the_case_and_step():
    from golden.devices_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    table = drifted["tables"][0]
    table["ops"][3]["out"] = {"index": 11, "name": "Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)"}
    problems = diff(drifted, got)
    assert problems and table["id"] in problems[0] and "step 3" in problems[0], problems
    moved = json.loads(json.dumps(got))
    moved["cable_key"][0]["out"] = "stale"
    assert any(f"cable_key {got['cable_key'][0]['id']}" in p for p in diff(moved, got))


def test_devices_regenerating_only_adds_cases():
    from golden import devices_golden
    corpus = json.loads(devices_golden.CASES.read_text(encoding="utf-8"))
    current = devices_golden.regenerate(None, "b1", corpus)
    corpus["same_device"].append({"id": "added-later", "loopback": "A [Loopback]", "out_name": "A"})
    grown = devices_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["same_device"])
    changed = json.loads(json.dumps(current))
    changed["best_match"][0]["out"] = 7
    try:
        devices_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded devices output moved without a new baseline")


def test_devices_bad_corpus_is_refused():
    from golden import devices_golden
    corpus = json.loads(devices_golden.CASES.read_text(encoding="utf-8"))
    table = corpus["tables"][0]
    for bad in (dict(table, ops=[["find_device", "speaker", None]]), dict(table, ops=[["open", "mic", None]]),
                dict(table, ops=[["find_device", "mic", 3]]), dict(table, default_in=99),
                dict(table, devices=table["devices"] + [dict(table["devices"][0], name="again")])):
        try:
            devices_golden.build(dict(corpus, tables=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"a bad table was accepted: {bad['ops'][:1]}")


def test_device_list_golden_matches_python():
    from golden.device_list_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_device_list_corpus_covers_marks_and_widths():
    from golden.device_list_golden import build
    printed = [t["printed"] for t in build()["tables"]]
    assert any(" *\n" in p for p in printed), "no default mark"
    assert any("12345  " in p for p in printed), "no index wider than its column"
    assert any(p.count("\n") == 3 for p in printed), "no empty table"


def test_device_list_bad_corpus_is_refused():
    from golden import device_list_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    base = corpus["tables"][0]
    for what, case in (("an unknown field", dict(base, id="bad", ops=[])),
                       ("a default that is no device", dict(base, id="bad", default_in=999)),
                       ("a repeated index", dict(base, id="bad", devices=base["devices"] + base["devices"][:1]))):
        try:
            g.build({"tables": [case]})
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a device_list corpus with {what} was accepted")


def test_settings_golden_matches_python():
    from golden.settings_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def settings_recorded_texts(golden: dict) -> list[tuple[str, str]]:
    """Every recorded text Python's save writes (not those it raises on)."""
    texts = [(c["id"], c["text"]) for kind in ("load", "built") for c in golden[kind]
             if "text" in c and "save_raises" not in c]
    for c in golden["profiles"]:
        texts.append((c["id"] + " base", c["base"]))
        if "text" in c["applied"] and "save_raises" not in c["applied"]:
            texts.append((c["id"] + " applied", c["applied"]["text"]))
    return texts


def test_settings_save_refusal_leaves_the_file():
    import tempfile
    from golden.settings_golden import CASES, EXPECTED
    from mt import settings
    golden = json.loads(EXPECTED.read_text(encoding="utf-8"))
    files = {c["id"]: c["file"] for c in json.loads(CASES.read_text(encoding="utf-8"))["load"] if "file" in c}
    refused = [c for c in golden["load"] if "save_raises" in c]
    assert len(refused) >= 8, [c["id"] for c in refused]
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "settings.json"
        for c in refused:
            p.write_bytes(files[c["id"]].encode("utf-8"))
            try:
                settings.save(settings.load(p), p)
            except Exception as e:
                assert type(e).__name__ == c["save_raises"], (c["id"], e)
            else:
                raise AssertionError(f"{c['id']}: Python saved settings the golden says it cannot")
            assert p.read_bytes() == files[c["id"]].encode("utf-8"), f"{c['id']}: the file changed"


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
    case = next(c for c in drifted["load"] if c["id"] == "alt-dst")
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


SETTINGS_JSON_CLASS = {"lone-low", "lone-high", "high-then-escape", "reversed-pair", "pair", "lone-dropped",
                       "lone-in-key-dropped", "lone-replaced", "lone-wrong-type", "lone-in-profile",
                       "lone-in-profile-key", "lone-in-list", "escaped-key", "escaped-duplicate", "noncharacter",
                       "noncharacter-and-lone", "nan-spellings", "big-float", "big-int", "duplicate", "bom",
                       "whitespace", "number-spellings", "trailing"}


def test_settings_corpus_covers_json_class():
    """Each row of the table of inputs Python's json.loads reads (change file, F1 class) has a case."""
    from golden import settings_golden
    corpus = json.loads(settings_golden.CASES.read_text(encoding="utf-8"))
    rows = {t.removeprefix("json:") for c in corpus["load"] for t in c["tags"] if t.startswith("json:")}
    assert rows == SETTINGS_JSON_CLASS, (sorted(SETTINGS_JSON_CLASS - rows), sorted(rows - SETTINGS_JSON_CLASS))
    got = {c["id"]: c for c in settings_golden.build(corpus)["load"]}
    assert got["lone-low-in-field"].get("save_raises") == "UnicodeEncodeError"
    assert "\\udc80" in got["lone-low-in-field"]["text"]
    assert "save_raises" not in got["lone-in-unknown-value"] and '"kept"' in got["lone-in-unknown-value"]["text"]


def test_usage_golden_matches_python():
    from golden.usage_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_usage_drift_and_regenerating():
    from golden import usage_golden
    got = usage_golden.build()
    drifted = json.loads(json.dumps(got))
    case = next(c for c in drifted["cost"] if c["id"] == "test-pricing-defaults")
    case["costs"][0] = "4.2"
    problems = usage_golden.diff(drifted, got)
    assert problems and "test-pricing-defaults" in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["paths"].pop()
    assert f"paths {lost['id']}: in the golden file, not in the corpus" in usage_golden.diff(got, gone)
    corpus = json.loads(usage_golden.CASES.read_text(encoding="utf-8"))
    current = usage_golden.regenerate(None, "b1", corpus)
    corpus["fmt"].append({"id": "added-later", "tags": [], "values": "[1.5]"})
    assert any(c["id"] == "added-later" for c in usage_golden.regenerate(current, "b1", corpus)["fmt"])
    changed = json.loads(json.dumps(current))
    changed["fmt"][0]["out"][0]["usd"] = "stale"
    try:
        usage_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded usage output moved without a new baseline")
    bad_cases = [("prices", {"id": "two-inputs", "file": "{}", "missing": True}),
                 ("fmt", {"id": "int-value", "values": "[1]"}),
                 ("convert", {"id": "unknown-fn", "fn": "mistral", "u": "{}"}),
                 ("entry", {"id": "bool-count", "provider": "p", "model": "m", "counts": "{\"input\": true}", "ms": 1}),
                 ("session", {"id": "unknown-op", "ops": [{"op": "sleep"}]}),
                 ("summarize", {"id": "two-sources", "entries": "[]", "file": ""}),
                 ("paths", {"id": "odd-env", "env": {"PATH": "C:\\"}}),
                 ("load", dict(corpus["load"][0]))]
    for kind, bad in bad_cases:
        try:
            usage_golden.build(dict(corpus, **{kind: corpus[kind] + [bad]}))
        except ValueError:
            pass
        else:
            raise AssertionError(f"the {kind} case {bad} was accepted")


USAGE_JSON_CLASS = {"lone", "noncharacter", "nan", "big-int", "big-float", "duplicate", "escaped-key", "bom",
                    "whitespace", "trailing", "number-spellings", "utf8", "depth"}


def test_usage_corpus_covers_hard_cases():
    from golden import usage_golden
    corpus = json.loads(usage_golden.CASES.read_text(encoding="utf-8"))
    tags = {kind: {t for c in corpus[kind] for t in c["tags"]} for kind in usage_golden.KINDS}
    every = set().union(*tags.values())
    need = {"from:test_pricing", "from:test_usage_counts_tokens_per_feature", "override", "invalid-entry", "peak",
            "time-zone", "iso-formats", "long", "cache", "openrouter", "soniox", "unknown-model", "dated-id",
            "wrong-type", "raises", "usd_vnd", "fmt", "rounding", "meter", "call", "feature", "retry", "error",
            "since", "broken-line", "missing-file", "empty-file", "non-object", "group-by", "share", "order",
            "float-sum", "latency", "average", "paths", "template"}
    assert need <= every, f"no case tagged {sorted(need - every)}"
    for kind in ("prices", "load"):
        rows = {t.removeprefix("json:") for t in tags[kind] if t.startswith("json:")}
        assert rows == USAGE_JSON_CLASS, (kind, sorted(USAGE_JSON_CLASS - rows), sorted(rows - USAGE_JSON_CLASS))
    got = usage_golden.build(corpus)
    costs = {c["id"]: c for c in got["cost"]}
    assert costs["test-pricing-defaults"]["costs"][-2:] == [None, "0.0"]
    load = {c["id"]: c for c in got["load"]}
    assert load["bad-utf8"]["raises"] == "UnicodeDecodeError" and load["deeper-line"]["raises"] == "RecursionError"
    assert "\\udc80" in load["json-classes"]["out"]
    session = next(c for c in got["session"] if c["id"] == "test-usage-session")
    assert "Hello" not in session["lines"] and [json.loads(r)["feature"] for r in session["lines"].splitlines()] == \
        ["other", "other", "summary", "summary"]
    rows = json.loads(session["rows"])
    assert [r["feature"] for r in rows] == ["summary", "other"] and rows[1]["retry_tokens"] == 150


def test_usage_recorded_lines_read_back_in_python():
    """Every line the golden says Python writes (which the Rust test proves Rust writes byte for byte) loads back."""
    import tempfile
    from golden.usage_golden import EXPECTED
    from mt import usage
    golden = json.loads(EXPECTED.read_text(encoding="utf-8"))
    texts = [c["out"] for c in golden["entry"] if "out" in c] + [c["lines"] for c in golden["session"]]
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "usage.jsonl"
        for text in texts:
            p.write_bytes(text.encode("utf-8"))
            assert len(usage.load(p)) == text.count("\n"), text


def test_volume_golden_matches_python():
    from golden.volume_golden import EXPECTED, build, diff
    expected = json.loads(EXPECTED.read_text(encoding="utf-8"))
    problems = diff(expected, build())
    assert not problems, "\n".join(problems[:20])


def test_volume_drifted_golden_names_the_step():
    from golden.volume_golden import build, diff
    got = build()
    drifted = json.loads(json.dumps(got))
    case = drifted["scenarios"][0]
    case["ops"][2]["pending"] = not case["ops"][2]["pending"]
    problems = diff(drifted, got)
    assert problems and case["id"] in problems[0] and "step 2" in problems[0], problems
    gone = json.loads(json.dumps(got))
    lost = gone["scenarios"].pop()
    assert f"scenarios {lost['id']}: in the golden file, not in the corpus" in diff(got, gone)


def test_volume_regenerating_only_adds_cases():
    from golden import volume_golden
    corpus = json.loads(volume_golden.CASES.read_text(encoding="utf-8"))
    current = volume_golden.regenerate(None, "b1", corpus)
    corpus["scenarios"].append({"id": "added-later", "ops": [["start", 9, "zoom.exe"], ["apply", 0.5, "all"]]})
    grown = volume_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["scenarios"])
    changed = json.loads(json.dumps(current))
    changed["scenarios"][0]["ops"][0]["pending"] = True
    try:
        volume_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded volume output moved without a new baseline")
    for bad in ([["jump", 1]], [["start", 9]], ["start"], [["apply", 0.5]]):
        try:
            volume_golden.build(dict(corpus, scenarios=[{"id": "bad", "ops": bad}]))
        except ValueError as e:
            assert "bad" in str(e), e
        else:
            raise AssertionError(f"a scenario with ops {bad} was accepted")


def test_volume_corpus_covers_the_python_test_and_old_files():
    from golden import volume_golden
    from mt import volume
    got = {c["id"]: c for c in volume_golden.build()["scenarios"]}
    tree = ast.parse((HERE / "app_test.py").read_text(encoding="utf-8"))
    assert any(isinstance(n, ast.FunctionDef) and n.name == "test_original_volume_logic" for n in tree.body)
    for cid in ("from-test-no-compound", "from-test-closed-while-lowered", "from-test-own-program",
                "from-test-user-changed", "from-test-only-matching", "from-test-crash-recover",
                "from-test-old-format"):
        assert cid in got, f"test_original_volume_logic's {cid} is not a scenario"
    files = [s["file"] for c in got.values() for s in c["ops"]]
    assert any(f and '"any"' in f for f in files), "no restore file with an \"any\" level"
    assert any(f is not None and not f.startswith("{") for f in files), "no restore file that is not an object"
    written = [json.loads(s["file"]) for c in got.values() for s in c["ops"]
               if s["op"][0] in ("apply", "restore") and s["file"]]
    assert written and all(isinstance(v, list) and len(v) == 2 for w in written for v in w.values())
    assert volume.OriginalVolume.SAME == 0.005


def test_proxy_golden_matches_python_and_only_adds():
    from golden import proxy_golden
    expected = json.loads(proxy_golden.EXPECTED.read_text(encoding="utf-8"))
    got = proxy_golden.build()
    problems = proxy_golden.diff(expected, got)
    assert not problems, "\n".join(problems[:20])
    corpus = json.loads(proxy_golden.CASES.read_text(encoding="utf-8"))
    current = proxy_golden.regenerate(None, "b1", corpus)
    corpus["fnmatch"].append({"id": "added-later", "in": ["a", "?"]})
    grown = proxy_golden.regenerate(current, "b1", corpus)
    assert any(c["id"] == "added-later" for c in grown["fnmatch"])
    changed = json.loads(json.dumps(current))
    changed["cases"][0]["out"]["getproxies"] = [["http", "moved"]]
    try:
        proxy_golden.regenerate(changed, "b1", corpus)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded proxy output moved without a new baseline")


def test_proxy_corpus_covers_the_cases_and_refuses_bad_ones():
    from golden import proxy_golden
    corpus = json.loads(proxy_golden.CASES.read_text(encoding="utf-8"))
    got = proxy_golden.build(corpus)
    regs = [c["reg"] for c in corpus["cases"] if c["reg"]]
    kinds = {v[0] for r in regs for v in r.values() if v}
    assert {"dword", "qword", "sz", "expand_sz", "multi_sz", "binary"} <= kinds, kinds
    overrides = " ".join(r["ProxyOverride"][1] for r in regs
                         if r.get("ProxyOverride") and r["ProxyOverride"][0] == "sz")
    for needle in ("*", "?", "[", "<local>", " "):
        assert needle in overrides, needle
    names = {n for c in corpus["cases"] for n, _ in c["env"]}
    assert {"REQUEST_METHOD", "NO_PROXY", "HTTPS_PROXY", "http_proxy"} <= names, names
    outs = [c["out"] for c in got["cases"]]
    assert any(o["environment"] and o["registry"] for o in outs), "no case where the environment beats the registry"
    assert any(not o["registry"] for c, o in zip(corpus["cases"], outs) if c["reg"] is None)
    assert any(e for o in outs for _, r in o["urllib"] if r and "error" in r for e in [r])
    assert any(r and r.get("parsed", {}).get("error") for o in outs for _, r in o["ws"])
    assert any(r and "error" in r for o in outs for _, r in o["sdk"])
    assert any(r and r.get("auth") for o in outs for _, r in o["urllib"] + o["sdk"])
    for bad in ({"id": "x", "env": [], "reg": None, "extra": 1}, {"id": "x", "env": [["A"]], "reg": None},
                {"id": "x", "env": [], "reg": {"ProxyEnable": ["word", 1]}},
                {"id": "x", "env": [], "reg": {"Other": ["sz", "a"]}},
                {"id": "x", "env": [], "reg": None, "hosts": [1]}):
        try:
            proxy_golden.build(dict(corpus, cases=[bad]))
        except ValueError:
            pass
        else:
            raise AssertionError(f"bad case accepted: {bad}")
    for broken in (dict(corpus, cases=corpus["cases"] + corpus["cases"][:1]), {"cases": [], "parse": []},
                   dict(corpus, parse=[{"id": "p", "in": 1}]), dict(corpus, fnmatch=[{"id": "f", "in": ["a"]}])):
        try:
            proxy_golden.build(broken)
        except ValueError:
            pass
        else:
            raise AssertionError("a broken corpus was accepted")


AI_REQUIRED = {
    "entries": {"dst-in-lang", "src-in-lang", "auto-src", "missing-fields", "null-fields", "padded", "repaired",
                "repaired-no-dst", "orig-dst", "same-text", "dst-only", "from-test-linetrans"},
    "terms": {"case-insensitive", "no-terms", "empty-source", "missing-source", "padded-source", "sharp-s", "ligature",
              "final-sigma", "dotted-i", "kelvin", "cherokee", "micro", "vi-decomposed", "newer-unicode",
              "from-test-linetrans"},
    "casefold": {"ascii", "sharp-s", "capital-sharp-s", "ligatures", "sigma", "dotted-i", "kelvin", "cherokee", "micro",
                 "greek-iota", "vi", "vi-decomposed", "armenian", "newer-unicode", "cjk-emoji"},
    "pick": {"none", "empty-key", "openrouter-only", "deepseek-and-openrouter", "all", "anthropic-only",
             "gemini-and-deepseek"},
    "summary": {"anthropic", "anthropic-model", "anthropic-env-key", "anthropic-thinking-block", "anthropic-refusal",
                "anthropic-empty", "anthropic-max-tokens", "openai", "gemini", "deepseek", "openrouter-model",
                "empty-transcript", "blank-transcript", "unknown-provider", "from-test-summary-request"},
    "line": {"from-test-linetrans", "paragraph", "ref-same-lang", "ref-blank", "no-ref", "unknown-lang",
             "glossary-keep", "chosen", "chosen-no-key", "no-key", "anthropic-first", "quotes-only", "curly-quotes",
             "unicode-spaces", "gemini", "deepseek"},
    "mishear": {"from-test-mishear-prompt", "before", "langs-dedup", "langs-empty", "dst-in-langs", "unknown-codes",
                "openai", "anthropic", "no-key", "quotes-only", "multiline"},
}


def test_ai_golden_matches_python_and_only_adds():
    from golden import ai_golden as g
    expected = json.loads(g.EXPECTED.read_text(encoding="utf-8"))
    problems = g.diff(expected, g.build())
    assert not problems, "\n".join(problems[:20])
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    small = {k: v[:1] for k, v in corpus.items()}
    current = g.regenerate(None, "b1", small)
    drifted = json.loads(json.dumps(current))
    drifted["line"][0]["result"] = {"ok": "stale"}
    problems = g.diff(drifted, current)
    assert problems and corpus["line"][0]["id"] in problems[0], problems
    try:
        g.regenerate(drifted, "b1", small)
    except ValueError as e:
        assert "b1" in str(e), e
    else:
        raise AssertionError("a recorded ai output moved without a new baseline")
    grown = g.regenerate(current, "b1", dict(small, line=corpus["line"][:2]))
    assert [c["id"] for c in grown["line"]] == [c["id"] for c in corpus["line"][:2]], grown["line"]


def test_ai_corpus_covers_the_scenarios_and_refuses_bad_ones():
    from golden import ai_golden as g
    corpus = json.loads(g.CASES.read_text(encoding="utf-8"))
    for kind, want in AI_REQUIRED.items():
        have = {c["id"] for c in corpus[kind]}
        assert want <= have, (kind, sorted(want - have))
    line = next(c for c in corpus["line"] if c["id"] == "from-test-linetrans")
    summ = next(c for c in corpus["summary"] if c["id"] == "anthropic")
    terms = corpus["terms"][0]
    bad = {
        "an unknown field": ("line", dict(line, id="bad", voice=1)),
        "a missing field": ("line", {k: v for k, v in dict(line, id="bad").items() if k != "dst"}),
        "a term without a target": ("terms", dict(terms, id="bad", terms=[{"source": "a"}])),
        "a call without a reply": ("line", dict(line, id="bad", reply=None)),
        "a reply never asked": ("line", dict(line, id="bad", keys={})),
        "a blank reply": ("line", dict(line, id="bad", reply="  \n")),
        "an unknown key variable": ("line", dict(line, id="bad", keys={"FOO_API_KEY": "k"})),
        "a chat reply for the stream": ("summary", dict(summ, id="bad", reply="text")),
    }
    for what, (kind, case) in bad.items():
        try:
            g.build(dict(corpus, **{kind: [case]}))
        except ValueError as e:
            assert "bad" in str(e), (what, e)
        else:
            raise AssertionError(f"a case with {what} was accepted")
    try:
        g.build(dict(corpus, line=[line, line]))
    except ValueError as e:
        assert "from-test-linetrans" in str(e), e
    else:
        raise AssertionError("a repeated ai case id was accepted")


GOLDEN_MODULES = ("text", "fillers", "events", "pace", "stretch", "captions", "transcript", "soniox", "soniox_client",
                  "resample", "levels", "player", "voices", "soniox_tts", "soniox_speak", "soniox_relay", "cli",
                  "echoguard", "pitch", "echo", "devices", "hotkeys", "openai_rt", "display",
                  "device_list", "settings", "usage", "volume", "llm", "proxy", "ai")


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

"""Parity tier 1, golden outputs: the Python modules run on fictional inputs and their results are the JSON that the Rust
tests compare against, character for character. `python tests/golden_test.py --write <baseline>` regenerates
tests/golden/text.json: under the recorded baseline label it may only add cases; changing or dropping a recorded output
needs a new label, given only when the parity baseline moves by a recorded decision, never to make a Rust test pass."""
import json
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


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] == ["--write"]:
        if len(args) != 2:
            sys.exit("usage: python tests/golden_test.py --write <baseline label>")
        from golden.text_golden import write
        print("wrote", write(args[1]))
        sys.exit(0)
    sys.exit(run(globals()))

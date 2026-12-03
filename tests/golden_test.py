"""Parity tier 1, golden outputs: the Python modules run on fictional inputs and their results are the JSON that the Rust
tests compare against, character for character. `python tests/golden_test.py --write` rewrites the files; do that only
when the parity baseline moves by a recorded decision, never to make a Rust test pass."""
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


def test_text_corpus_covers_hard_cases():
    from golden.text_golden import CASES
    corpus = json.loads(CASES.read_text(encoding="utf-8"))
    tags = {t for item in corpus["texts"] for t in item["tags"]}
    assert HARD_CASES <= tags, f"missing: {sorted(HARD_CASES - tags)}"


if __name__ == "__main__":
    if "--write" in sys.argv[1:]:
        from golden.text_golden import write
        print("wrote", write())
        sys.exit(0)
    sys.exit(run(globals()))

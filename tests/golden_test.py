"""Parity tier 1, golden outputs: the Python modules run on fictional inputs and their results are the JSON that the Rust
tests compare against, character for character. `python tests/golden_test.py --write <baseline>` regenerates
tests/golden/text.json: under the recorded baseline label it may only add cases; changing or dropping a recorded output
needs a new label, given only when the parity baseline moves by a recorded decision, never to make a Rust test pass."""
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
        if len(args) != 2:
            sys.exit("usage: python tests/golden_test.py --write <baseline label>")
        from golden.text_golden import write
        print("wrote", write(args[1]))
        sys.exit(0)
    sys.exit(run(globals()))

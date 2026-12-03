# C01 · Classify the Python tests for the Rust core port

## Why

**Request (verbatim):** Phân loại mọi hàm test của bản Python để các change port lõi Rust biết phải mang test nào theo. Track đề xuất: S, chỉ tài liệu.
Spec: meeting-translator-spec handoff/loi-rust.md, change C01 và mục "Quy tắc chung"; architecture/parity.md mục "Dữ liệu kiểm".
Phạm vi: một file bảng trong docs của repo này, mỗi dòng là một hàm `test_` của tests/app_test.py (hiện 121 hàm), tests/pace_test.py và các ca trong tests/mock_test.py. Cột: tên test, hành vi nó kiểm, mã F-xx, phân loại (chuyển thành test Rust, chuyển thành test giao diện, bỏ vì chỉ kiểm chi tiết Tkinter), crate đích, tầng parity, mã change trong handoff nhận nó.
Bằng chứng: một test nhỏ đếm số hàm `test_` trong ba file và so với số dòng của bảng, để bảng không lệch khi bản Python thêm test.
Ngoài phạm vi: viết hay sửa bất kỳ test nào.
Dừng và hỏi: test nào không xếp được vào ba loại.

The spec (`meeting-translator-spec@5e57783:architecture/parity.md`, "Dữ liệu kiểm") says the Python tests are the ready-made list of cases for the Rust port, and that each is classified: Rust test, UI test, or dropped. The 40 port changes in `meeting-translator-spec@5e57783:handoff/loi-rust.md` name some of these tests in their evidence; this table names every one, so no Python test is left without an owner and each port change can look up what it must carry over.

**The user's words:** Two tests fit none of the three classes (`test_runner_names_failures` checks the Python test runner, `test_approute_lint_clean` runs pyflakes). Asked how to file them, the product lead chose a fourth class: dropped because it checks the Python version's own tooling, whose Rust counterpart already exists (`cargo test`, `cargo clippy -D warnings`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The table lives in `docs/parity/python-tests.md`, one row per test, the test named as `` `tests/<file> › <name>` ``; mock_test's four numbered cases are rows `` `tests/mock_test.py › test_cli_engines › <case>` `` named by their `ok` line | One row for `test_cli_engines` | The request asks for the cases; each case goes to a different change (C19, C38, C39) |
| The check compares the sets of names, not only the counts, and lives in `tests/golden_test.py` | A count-only check; a new test script | A count hides a renamed test; golden_test is the parity harness and already runs in `test`, so no command changes, and the check is not itself a row of the table |
| "Test" means a top-level `test_*` function, as `tests/runner.py` runs them | Every `def test_` in the file | The four `test_*` helpers nested inside `test_runner_names_failures` are fixtures, not tests |
| A test named by a change in the handoff goes to that change; a test it names twice lists both, the main one first; one it does not name goes to the change whose scope holds the module | Re-deriving every owner from the code | The handoff is the plan the port follows; the table must agree with it |
| Fourth class `drop-tool` (the product lead's answer) | Forcing the two tooling tests into `drop-tk` or `rust` | They check neither Tk nor product behaviour |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/app_test.py`, `tests/pace_test.py` and `tests/mock_test.py` as they are, when `python tests/golden_test.py` runs, then the check passes because `docs/parity/python-tests.md` has exactly one row for each top-level `test_*` function of the first two and each numbered case of mock_test.
- **AC-002** Given a table that lacks a row for an existing test, or has a row for a test that no longer exists, when the check compares them, then it fails and the message names each missing and each stale test.
- **AC-003** Every row's class is one of `rust`, `ui`, `drop-tk`, `drop-tool`, and every `rust` or `ui` row names a target crate and a receiving change (`C01`–`C40`, or `UI` for the interface changes outside the handoff); a row that breaks this fails the check, naming the test.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/golden_test.py › test_python_test_map_matches_the_tests | `python -c "import sys; sys.path[:0]=['tests']; import golden_test as g; g.test_python_test_map_matches_the_tests()"` |
| AC-002 | tests/golden_test.py › test_python_test_map_names_missing_and_stale_rows | `python -c "import sys; sys.path[:0]=['tests']; import golden_test as g; g.test_python_test_map_names_missing_and_stale_rows()"` |
| AC-003 | tests/golden_test.py › test_python_test_map_rows_are_complete | `python -c "import sys; sys.path[:0]=['tests']; import golden_test as g; g.test_python_test_map_rows_are_complete()"` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes (a docs table and a test)
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- No existing test, `app.py`, `main.py` or `mt/**` file changes (handoff "Quy tắc chung" 1; request: out of scope).
- The `test` command in `.sdlc/config.json` stays as it is.

## Out of scope

- Writing, porting or changing any test.
- Replacing the real-meeting lines in `test_fillers` and `test_transcript_pairs_by_segment`: the table flags them for the port changes (C02, C08), which must use fictional data.

## Review

- **Recommended and chosen:** none, because no trigger fired (risk low, no path in `areas.ui` or `areas.sensitive`, no public surface); chosen by the trigger list (S)
- **Verdicts:** `/sdlc:review-pr` on the PR, at the user's request: code-simplifier, code-reviewer PASS (no high), pr-test-analyzer (two gaps rated 6–7)
- **Fixed:**
  - The mock_test case reader took only `print("ok  <lowercase>")` lines, so a fifth case printed another way would be missed with no missing row; `mock_cases` now names any `print("ok  …")` case and fails on an "ok" line it cannot name.
  - The repeated-row and column-count checks had no test; `test_python_test_map_names_repeated_and_broken_rows` pins both.
  - `test_typer` also checks `Captions` (C07); its row now names that part and F-31.
  - Imports hoisted; a real-table check already covered by `test_python_test_map_matches_the_tests` dropped.
- **Tickets:**
  - Review leftovers, low: `test_live_caption_fillers` and `test_cut_off_repeats_read_once` list C02 before the change the handoff names (C07, C16); `test_overlay_place` and `test_toast_long_note_stays_readable` are pure functions, so tier `test` fits better than `screenshot`; the guard checks only the first change code of a cell and not crate names.
  - `tests/app_test.py › test_passthrough` is flaky (2 of 8 standalone runs failed "fades back in" on unchanged code; it also failed the first full verify of this change, the second passed). Likely cause: `audio.Gate(hold_s=0.05)` reads the wall clock and the test sleeps only 0.06 s, a 10 ms margin under Windows' ~15.6 ms clock tick. Fix in its own S change (a wider margin or an injected clock); not in this change, which must not touch tests. Owner: product lead to schedule.
  - Handoff (`meeting-translator-spec@5e57783:handoff/loi-rust.md`) gives `pace_test.py › test_sentence_end` to C13, but it checks `SentenceBuffer.at_sentence_end`, already ported with `mt_core::text`; and its `test_transcript*` would take in two interface tests and `test_transcript_settings` (C06). The table follows the handoff and notes both; the spec owner may correct the handoff.
- **Drift and manual checks:** None. The row descriptions come from each test's docstring, imports and, where it had none, its first lines; they were not checked line by line against all ~6,500 lines of `app_test.py`.

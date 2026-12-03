# Clear the setup baseline: unused `store`, overlay test, named test failures

Owner: Product Owner

## Why

`ship.py` refuses the ready design change because of the two items in `.sdlc/baseline.md`: lint failures can't be waived, and `--waive-baseline` can't match the failing test because the test runner's output "named 0 failing test(s) and no summary count". Request: clear the two items in `.sdlc/baseline.md` so `ship.py` can pass.

- Lint: pyflakes reports `mt/approute.py:101:18: local variable 'store' is assigned to but never used`. The right-hand side is `c_void_p()`, a plain constructor with no side effect, so the assignment can go.
- `test_overlay_sentences` fails at the "narrow" case. Proof: on this display (2560×1440, Tk scaling 1.33) the three long sentences in a 300 px box need more than the 677 px above the box's bottom edge (y 500 + 177). `_grow_to_content` grows the box up to its cap (0.6 × 1440 = 864 px), the top stops at the screen edge (`max(0, …)`), so the bottom moves down from 677 to 864 and the assert "bottom kept within 2 px" fails. Root cause: the test puts the box at a fixed y = 500, which leaves enough room above it only on a smaller font scale. The overlay code does what it should when there is no room (it stays on screen).
- The runner prints `FAIL name` and `N failed: …`, which match no runner format `ship.py` reads (pytest's `FAILED <name>` lines and `N failed, M passed in Xs` summary).

## Decisions

- Fix the test's setup, not the overlay: the box starts 190 px above the screen bottom, so the room above it (screen height − 40) is always more than the growth cap (0.6 × screen height). The assertions are unchanged. Ruled out: a Skip on high-DPI displays (the behaviour is measurable on every display) and capping growth at the screen top in `mt/overlay.py` (a UI behaviour change nobody asked for).
- One shared runner, `tests/runner.py` (`Skip` and `run`), used by app_test, pace_test and mock_test, printing pytest-style `FAILED <name>` lines and a `N failed, M passed, K skipped in Xs` summary. pace_test stopped at its first failure with no name, and mock_test printed a bare traceback: same class of defect, fixed together.
- Lint: drop `store` from the tuple assignment; nothing else in `endpoints()` changes.

## Acceptance criteria

- AC-001: `test_overlay_sentences` passes on this machine: the narrowed overlay grows taller and keeps its bottom edge within 2 px.
- AC-002: the runner keeps going after a failure, prints `FAILED <name>` for each failing test and a pytest-style summary line counting failed, passed and skipped tests, and returns exit code 1 when anything failed.
- AC-003: `python -m pyflakes app.py main.py mt tests tools` reports nothing; `mt/approute.py` in particular is pyflakes-clean.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/app_test.py › test_overlay_sentences | `python -c "import runpy; runpy.run_path('tests/app_test.py')['test_overlay_sentences']()"` |
| AC-002 | tests/app_test.py › test_runner_names_failures | `python -c "import runpy; runpy.run_path('tests/app_test.py')['test_runner_names_failures']()"` |
| AC-003 | tests/app_test.py › test_approute_lint_clean | `python -c "import runpy; runpy.run_path('tests/app_test.py')['test_approute_lint_clean']()"` |

## Must never break

- `endpoints()` in `mt/approute.py` still lists every active device and releases each COM pointer.
- Every test still runs; skips are reported as skips, never as passes.
- `python tests/app_test.py` etc. still exit 1 on any failure.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changed (a lint fix, test setup and the test runner's output)
- [x] Screenshots of every window a UI change touches — n/a: no UI file changed; `test_overlay_sentences` only moves where its test window starts
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset changed in the shipped app (`tests/runner.py` is not bundled)
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing new is sent

## Out of scope

- `ui/`, `docs/sdlc/design-system.md` and the `2026-12-03-l-ui-v2-design` change.
- Overlay growth behaviour when the box can't grow upwards.

## Review

No review ran: no trigger fired.

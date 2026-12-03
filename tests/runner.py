"""The runner the plain-script tests share. Its output follows pytest's report (`FAILED <name>` lines and a
`1 failed, 3 passed, 1 skipped in 2.10s` summary) so that sdlc's ship.py can match failures to .sdlc/baseline.md."""
import sys
import time
import traceback


class Skip(Exception):
    """The machine lacks what the test needs: reported as skipped, not ok."""


def run(namespace: dict) -> int:
    """Run every test_* function in namespace in order; a failure does not stop the run. Returns the exit code."""
    start = time.monotonic()
    passed, skipped, failed = 0, 0, []
    for name, fn in list(namespace.items()):
        if not name.startswith("test_") or not callable(fn):
            continue
        try:
            fn()
        except Skip as e:
            print("skip", name, f"({e})")
            skipped += 1
            continue
        except Exception:
            sys.stdout.flush()
            traceback.print_exc()
            sys.stderr.flush()  # the traceback must not split the FAILED line
            print("FAILED", name, flush=True)
            failed.append(name)
            continue
        print("ok", name)
        passed += 1
    if failed:
        print()
        for name in failed:
            print("FAILED", name)
    counts = ([f"{len(failed)} failed"] if failed else []) + [f"{passed} passed"] + ([f"{skipped} skipped"] if skipped else [])
    print(f"{', '.join(counts)} in {time.monotonic() - start:.2f}s", flush=True)
    return 1 if failed else 0

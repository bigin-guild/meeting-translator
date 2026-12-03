# C04 · Port `pace.decide` to `mt_core::pace`, with goldens

## Why

**Request (verbatim):** Port hàm `decide` của mt/pace.py sang crates/mt-core (module `pace`) với golden. Track đề xuất: S.
Spec: meeting-translator-spec handoff/loi-rust.md, change C04 và mục "Quy tắc chung"; mã F-25.
Phạm vi: `decide(sentence_s, backlog_s, newer, target_lag, max_speed, max_lag)` trả về tốc độ hoặc "bỏ câu". Golden trên một lưới đầu vào có đủ biên: `max_lag` bằng 0, `newer` bằng 0, `excess` bằng và lớn hơn `sentence_s`, `max_speed` bằng 1.0, `sentence_s` bằng 0, số âm.
Bằng chứng: so từng giá trị f64 theo bit với golden; các ca của `test_decide` trong tests/pace_test.py có mặt trong corpus.
Ngoài phạm vi: `stretch` (C05), `Player` (C13).

`decide` is how the player keeps translated speech close to live (F-25, `meeting-translator-spec@5e57783:product/feature-inventory.md`): for each queued sentence it picks a speed-up, or drops the sentence when the backlog is past `max_lag` and a newer one waits. The Rust `Player` (C13) needs the same answers as `mt/pace.py` at tag `python-baseline-2026-12-03` (unchanged since). Evidence is parity tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `pub fn decide(sentence_s: f64, backlog_s: f64, newer: usize, target_lag: f64, max_speed: f64, max_lag: f64) -> Option<f64>`; `None` drops the sentence | A settings struct; `i64` for `newer` | The handoff names these six arguments; `newer` is a count of queued sentences (`mt/audio.py` sums the markers), so negative values cannot occur and the golden script refuses them |
| `min` and `max` follow Python's builtins (keep the first argument unless the second is strictly smaller or larger), not `f64::min`/`max` | `f64::min`/`max`, `clamp` | They differ when an input is NaN (Python's `max(1.0, nan)` is 1.0, `min(nan, x)` is nan); golden cases `nan-*` and `inf-*` pin it |
| The golden records every argument as Python's `repr` string and the result as `repr` plus its 64 bits in hex | JSON numbers | `json.dumps` writes `NaN`/`Infinity`, which is not JSON; the hex bits make the comparison independent of float parsing |
| A grid of 336 cases (4 × 7 × 2 × 1 × 3 × 2 values) in `pace_cases.json` plus 31 named cases (the six of `test_decide`, NaN, infinities, `-0.0`, int arguments, values one ulp past each boundary) | Hand-picked cases only | The grid reaches every branch from many sides; the named cases hold the exact edges |
| A result Python returns as an `int` (an int `max_speed` that caps the speed) is recorded as its float | Recording the int | The player only uses it as a float; case `int-max-speed-caps` |
| `tests/golden_test.py` reads `test_decide`'s calls from `tests/pace_test.py` with `ast` and checks each is a corpus case | A copied list | A case added to `test_decide` then fails the check until the corpus has it |
| Remove `crates/mt-core/tests/smoke.rs` (handoff rule 12, open ticket since C02) | Leaving it | mt-core has had real tests since `text`; the run log lists it as open |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/pace.json`, when `cargo test` runs, then `mt_core::pace::decide` returns `None` exactly where Python dropped the sentence and otherwise a speed whose 64 bits equal Python's, for every case.
- **AC-002** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/pace.json` matches what `mt/pace.py` produces now, case by case.
- **AC-003** A drifted golden case, or one missing from the corpus, is reported by its id.
- **AC-004** Regenerating under the recorded baseline label only adds cases; a moved output needs a new label; a case with a wrong argument count, a non-number or a non-count `newer` is refused.
- **AC-005** The corpus holds every `pace.decide` call of `test_decide` and cases where `max_lag` is 0, `newer` is 0 past `max_lag`, a sentence is dropped, the excess equals and exceeds `sentence_s` on the speed-up path, `max_speed` is 1.0, `sentence_s` is 0, each float argument but `max_speed` is negative, the speed lies strictly between 1.0 and `max_speed`, and an input is NaN or infinite.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_pace.rs › decide_matches_python_golden | `cargo test -p mt-core --test golden_pace decide_matches_python_golden` |
| AC-002 | tests/golden_test.py › test_pace_golden_matches_python | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_pace_drifted_golden_names_the_case | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_pace_regenerating_only_adds_cases | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_pace_corpus_covers_edges_and_test_decide | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/pace.py`, `tests/pace_test.py` and every other Python file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of `text.json`, `fillers.json` and `events.json` do not change.
- No new crate (serde_json, already a dependency of mt-core, reads the golden).

## Out of scope

- `stretch` (C05) and `Player` (C13).

## Review

- **What fired and ran:** code review (the change exports `mt_core::pace::decide`), built-in `code-review` at `high --max-findings all`, round 1. Security and UI did not fire (risk low, no path in `areas.sensitive` or `areas.ui`).
- **Verdict:** round 1 PASS: six findings, all low, none a bug in the port (`.sdlc/.work/findings/2026-12-04-s-pace-decide/code-reviewer-r1.md`).
- **Fixed:** case `int-max-speed-caps` added (an int result, which `int-arguments` did not produce); `neg-zero-excess` now really has a `-0.0` excess (its old inputs kept as `neg-zero-max-lag`); the golden script refuses an int argument above 2**53; the named-case count in Decisions corrected; the reader of `test_decide`'s calls fails with a message naming a call it cannot read.
- **Mutants (by hand, each applied to `pace.rs` and `cargo test --test golden_pace` run):** `py_min` → `f64::min` fails `nan-max-speed`; `backlog_s > max_lag` → `>=` fails `backlog-at-max-lag`; `newer > 0` → `newer > 1` fails a grid drop case; half an ulp added to `need` fails a grid case on the bits (1.1111111111111112 vs 1.111111111111111). `excess < sentence_s` → `<=`, `excess <= 0` → `< 0` and `max_speed <= 1.0` → `< 1.0` give the same results on every input (the changed branch yields the same number), so no case can tell them apart.
- **Tickets:**
  - C13: `target_lag`, `max_speed`, `max_lag` are adjacent positional `f64`s in Rust (keyword-only in Python); the Player call site needs a test that pins their order, or a settings struct then (review F4).
- **Manual checks:** none for this change (no hardware, no window).
- **Test runs:** the first full verify failed only on the known flaky `tests/app_test.py › test_passthrough` ("fades back in"); the rerun passed.

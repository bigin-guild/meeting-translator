# C20 · Port the echo guard `mt/echoguard.py` to `mt_core::echoguard`, with goldens

## Why

**Request (verbatim):** Port mt/echoguard.py sang crates/mt-core (module `echoguard`) với golden. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C20 và mục "Quy tắc chung"; knowledge/decisions/2026-12-echo-guard.md; mã F-16.
Phạm vi: `words`, `covered`, `EchoGuard` (heard, heard_speech, activity, boundary, is_echo, recently_heard), `EchoGate` (feed, poll, flush, xét lại).
Bằng chứng: golden cho `words` và `covered` (tiếng Việt có dấu và tách dấu, CJK, dấu nháy trong từ, số); kịch bản có mốc thời gian đưa vào `EchoGuard` và `EchoGate` ở cả hai bản, so từng quyết định. Các ca `test_echo_guard*`, `test_echo_gate*` có mặt.
Lưu ý: `WORD = [^\W_]+(?:'[^\W_]+)*` dựa vào `\w` của Python (Quy tắc chung 8); 7 chỗ đọc đồng hồ; `Counter` và thứ tự; bản Python có khóa luồng.
Ngoài phạm vi: nối vào phiên (C36), giữ dòng trong transcript (đã ở C08).

The echo guard keeps the meeting's own speech, heard by the microphone through the speakers, out of the speak direction: out of its voice, its captions and its transcript lines (F-16, `meeting-translator-spec@5e57783:product/feature-inventory.md`; `knowledge/decisions/2026-12-echo-guard.md`). The Rust session (C34, C36) needs the same decisions as `mt/echoguard.py` at tag `python-baseline-2026-12-03` (unchanged since). Evidence is parity tier 1 for `words` and `covered` and timed scripts (tier 1/2, event replay) for `EchoGuard` and `EchoGate` (`meeting-translator-spec@5e57783:architecture/parity.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The clock is a `now: f64` argument on every `EchoGuard` method that reads it (`heard`, `heard_speech`, `activity`, `is_echo`, `recently_heard`) and on `EchoGate::feed`, `poll`, `flush`. The code at the tag reads the clock in 8 places (5 defaults `time.monotonic()` in `EchoGuard`, `self.clock()` in `feed`, `poll`, `flush`); the handoff's "7" undercounts | An injected clock object; `Option<f64>` defaulting to a clock | Rule 7. Every caller in the session has its own time already; the golden fixes the gate's clock from outside |
| `EchoGuard` keeps its state behind a `Mutex` and every method takes `&self`, so one guard is shared (`Arc`) by the gate, the voice and the transcript across threads, as Python's `threading.Lock` allows. `words(text)` of the judged phrase is computed before the lock, as in Python | `&mut self` with an outer lock | Python's guard is fed on the session loop and asked from the UI thread; the lock belongs to the guard |
| `EchoGate<G: Judge>`: a trait `Judge` (`recently_heard`, `is_echo` without `whole`) implemented by `EchoGuard`, `&J` and `Arc<J>` | A gate tied to `EchoGuard` | Written reason for a trait with one product implementation: the Python tests judge the gate with scripted guards, and the golden replays those scripts (and records every guard call) through the same seam |
| The gate takes and returns C03 events (`mt_core::events::Event`); `Event::Span(a, b)` is the `span` event, the text kinds are `src`, `same`, `dst`. The golden feeds each event as its log line (`LogRecord::parse`) | String kinds and untyped payloads | Same contract as the captions port (C07) |
| `words`: Python's `[^\W_]` is `[\p{L}\p{N}]` minus the characters assigned after Unicode 15.0, after Python's `str.lower` (`fillers::lower`, final sigma and Unicode 15.0 exceptions); `CJK` is the same range as `text` (U+3040–30FF, U+3400–9FFF, U+AC00–D7AF). Both shared from `fillers` / `text` as `pub(crate)` | Rust's `\w` and `to_lowercase` | `knowledge/gotchas/python-rust-text-parity.md`: Rust's `\w` keeps combining marks, so decomposed Vietnamese would split differently |
| `Counter` and `set`: `HashMap` counts and a `HashSet`; only the sum of `min(n, have[w])` and membership are read, so no order matters. The deques that are ordered (`active`, `speech`, `recent`) are `VecDeque` | An ordered map | Rule 7 asks for order only where Python depends on it; here nothing iterates the counter or set |
| Python quirks kept (rule 1, Q8): `tail_words = 0` judges the whole phrase (`[-0:]`); the activity marks' `>= 0.1` is a float comparison (`100.1 - 100.0 < 0.1`, so that mark is skipped); `heard` with only one of `start`/`end` records no times; `_rejudge` keeps `since` growing when the verdict does not change | "Fixing" them | Parity; none changes behaviour at the defaults the app uses except the float mark, which the golden covers |
| Golden: `tests/golden/echoguard_golden.py` over `echoguard_cases.json`: `words` and `covered` cases; `guard` scripts of timed ops on one `EchoGuard` recording each `is_echo` / `recently_heard` answer; `gate` scripts of timed events on an `EchoGate` whose guard is a real `EchoGuard` (fed by the same guard ops) or a scripted one like the Python tests' fakes, recording after every op the events out, `mode`, `dropped` and each guard call (text, now, since, span). The corpus may write `say_timed` (as `tests/app_test.py`'s `_say_timed`); the golden records the expanded ops. All times recorded as floats | Snapshots of internal state | Comparing every decision and every guard call localises a divergence without exposing the guard's internals |
| No new crate | | `regex`, `serde`, `serde_json` are already dependencies of mt-core |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/echoguard.json`, when `cargo test` runs, then `mt_core::echoguard::words` returns Python's word list for every case: Vietnamese precomposed and decomposed, upper case, CJK (Japanese, Chinese, Korean, mixed with Latin, range edges), apostrophes inside and around words, curly apostrophes, numbers (ASCII, decimals, `½`, superscripts, other scripts), `_`, `İ`, final sigma, the Kelvin sign, characters assigned after Unicode 15.0, empty and punctuation-only text.
- **AC-002** Given the golden, `covered` returns Python's float exactly for every case: no intervals, full and partial cover, unsorted and overlapping intervals, padding, a span shorter than 0.3 s, zero and negative spans, intervals that touch the span only at the padded edge.
- **AC-003** Given the recorded `guard` scripts, when each op runs on one `EchoGuard` (default or given parameters), then every `is_echo` and `recently_heard` answer equals Python's: with audio times (`span`) and with arrival times, short phrases, the tail of a long phrase and `whole`, repeated words, the 0.6 share at its edge, pieces of words, the word still pending, pruning after `keep_s`, and the activity marks.
- **AC-004** Given the recorded `gate` scripts, when each event, `poll` and `flush` runs at its time on an `EchoGate` over a real or scripted guard, then after every op the events let through, `mode`, `dropped` and the guard calls (text, now, since, span) equal Python's: hold and release, drop, judging again at a word start, `span` unions, endpoints during a hold (nested), `flush`, and a quiet meeting.
- **AC-005** One `EchoGuard` shared through `Arc` is fed from one thread while another asks it, and the answers match the same ops run on one thread.
- **AC-006** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/echoguard.json` matches what `mt/echoguard.py` produces now, case by case.
- **AC-007** A drifted golden step is reported by its case id and step, a missing case by its id; regenerating under the recorded baseline label only adds cases; a malformed corpus (no ops, unknown op or event kind, wrong argument types, a span not of two numbers, an unknown parameter, `set_heard` on a real guard or a guard op on a scripted one, a repeated id) is refused.
- **AC-008** The corpus has a `from-test-…` case for every `test_echo_guard*` and `test_echo_gate*` in `tests/app_test.py`, and the hard cases of AC-001–AC-004 (decomposed Vietnamese, CJK, apostrophes, numbers; echoes found and not found by audio and by arrival times; a gate drop, a switch from pass to drop and back, a nested hold, a `flush` that releases held events).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_echoguard.rs › words_match_python_golden | `cargo test -p mt-core --test golden_echoguard words_match_python_golden` |
| AC-002 | crates/mt-core/tests/golden_echoguard.rs › covered_matches_python_golden | `cargo test -p mt-core --test golden_echoguard covered_matches_python_golden` |
| AC-003 | crates/mt-core/tests/golden_echoguard.rs › guard_scripts_match_python_golden | `cargo test -p mt-core --test golden_echoguard guard_scripts_match_python_golden` |
| AC-004 | crates/mt-core/tests/golden_echoguard.rs › gate_scripts_match_python_golden | `cargo test -p mt-core --test golden_echoguard gate_scripts_match_python_golden` |
| AC-005 | crates/mt-core/tests/golden_echoguard.rs › guard_shared_across_threads_answers_as_on_one | `cargo test -p mt-core --test golden_echoguard guard_shared_across_threads_answers_as_on_one` |
| AC-006 | tests/golden_test.py › test_echoguard_golden_matches_python | `python tests/golden_test.py` |
| AC-007 | tests/golden_test.py › test_echoguard_drifted_golden_names_the_case_and_step, test_echoguard_regenerating_only_adds_cases, test_echoguard_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-008 | tests/golden_test.py › test_echoguard_corpus_covers_hard_cases_and_the_python_tests | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/echoguard.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of every existing golden file in `tests/golden/` do not change; `fillers` and `text` behave as before after sharing their classes.
- No new crate; corpus text is fictional (no real names or meeting content).

## Failure modes

- Concurrent use: the guard is fed and asked from different threads (AC-005); no method holds the lock while calling out.

## Out of scope

- Wiring the guard and gate into the session (C34, C36); the transcript's echo wait and kept lines (C08).
- `test_echo_gate_and_transcript_audio_times`' transcript half (C08 ported `Transcript`); its gate half is in the corpus.

## Review

- **What fired and ran:** code review (the change exports `mt_core::echoguard`), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive` or `areas.ui`; no untrusted input reaches a shell, path or database).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-echoguard-port/code-reviewer-r1.md`), five findings, none high; the reviewer found no correctness bug in the port itself:
  - F1 (medium): with `Judge` in scope, `Arc<EchoGuard>` resolved `is_echo` to the trait's 4-argument method, hiding the guard's own `is_echo(…, whole, …)`. The trait method is now `Judge::judge`; AC-005's test asks through `Arc<EchoGuard>` with `Judge` imported and failed to compile first (E0061). (The Decisions row above still says the trait has `is_echo`; read `judge`.)
  - F2 (low): `HOLD_S` / `SWITCH_WORDS` sat in the generic impl; now module-level constants (deviation logged: two exports beyond the planned surface).
  - F3 (low, bug: missing test): the gate golden refused every non-text kind except `speaker`, `endpoint`, `span`. It now takes text, empty, `pause` and `level` kinds; new case `other-kinds-through-hold`; coverage and bad-corpus tests failed first.
  - F4 (low, bug: missing test): AC-005 discarded the concurrent answers. Both threads now start at a barrier and every answer read while feeding must be one that some prefix of the feed gives.
  - F5 (low): `fillers::NOT_WORD` is now built from `ALNUM`, one copy of Python's `[^\W_]`.
- **Round 2: PASS** (`code-reviewer-r2.md`), five low findings, none high:
  - R2-2 (low, rated bug, unconfirmed): "a NaN speech time panics in `covered`'s sort". A test feeding NaN times passed before any fix: `covered`'s filter is false for NaN and `f64::max`/`min` drop NaN, so no NaN reaches the sort. Dropped, test removed.
  - R2-1, R2-3, R2-4, R2-5: tickets below.
- **Tickets:**
  - R2-1: the gate corpus still refuses `mishear`, `pitch`, `voice_pick`, `target`, `replayed`, `played`, `config`; the app feeds the gate only src/dst/same/partials/endpoint/fin/span. Add them if C36 feeds more.
  - R2-3: the probe's comment in `crates/mt-core/tests/golden_echoguard.rs` says it records `is_echo` calls (it implements `judge`).
  - R2-4: AC-005's barrier does not force reads to land mid-feed; interleave on purpose if the guard's locking ever changes.
  - R2-5: `HOLD_S`, `SWITCH_WORDS` are exports outside the plan's surface (recorded as a deviation).
  - Handoff note: C20 says 7 clock reads; the code at the tag has 8 (see Decisions).
- **Verify:** passing after the fixes; the first full run after round 1 failed only `tests/app_test.py › test_passthrough` (known flaky, "fades back in"), the rerun passed.
- **Drift:** deviations in the state file (three locked-test changes with a fresh red at Base: a `cargo fmt` rewrap, F1/F4, F3; the two constants).
- **Manual checks:** none for this change (no hardware, no window).
- **Golden:** `tests/golden/echoguard.json` is new (label `python-baseline-2026-12-03`; 27 `words`, 17 `covered`, 20 guard scripts and 15 gate scripts, 428 steps; about 90 KB); no other golden file changed.
- **Lessons filed:** None.

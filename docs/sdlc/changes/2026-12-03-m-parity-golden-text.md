# Parity tier 1 (golden outputs), first module: `mt/text.py`

## Why

**Request (verbatim):** Bắt đầu change parity tầng 1 + port mt/text.py

The spec (`meeting-translator-spec`, `architecture/parity.md`, "Bốn tầng kiểm", tier 1) says a pure-logic module of the Rust core is done when it reproduces the Python module's outputs character for character: a Python script runs the original module on a set of inputs and writes the results to JSON, and a Rust test reads the same inputs and compares. The roadmap (`architecture/lo-trinh.md`) ports `text` first. This change builds that tier-1 harness and proves it with `mt/text.py` ported into `mt-core`, so the next pure modules (`fillers`, `pace`, `captions`, …) only add a corpus and a port.

**The user's words:** None asked.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The golden JSON (`tests/golden/text.json`) is committed; `tests/golden_test.py` regenerates it in memory from `mt/text.py` and fails on any difference; `--write` rewrites it | `cargo test` calling Python to produce the outputs | Rust tests stay Python-free; a change to the Python module shows up as a failing check, so the baseline moves only on purpose (spec: "Khi bản Python thay đổi") |
| The corpus (`tests/golden/text_cases.json`) holds fictional texts; the generator feeds each to `SentenceBuffer` whole, word by word, char by char (short texts) and with a 40-char limit, recording every result and `pending` after each step | Hand-listing every buffer script | One text covers the streaming paths the engine really takes (tokens arrive word by word) |
| Port `words`, `SentenceBuffer`, `split_sentences`; `Display` (console redraw for `main.py`) waits for the CLI port (roadmap step 8) | Porting `Display` into `mt-core` | It writes ANSI to a terminal; `mt-core` is platform-free logic, and its only caller is the CLI |
| Whitespace follows Python's `str.isspace`: Unicode White_Space plus U+001C–U+001F, in the regexes and in `strip` | Rust's `\s` / `trim()` as they are | They omit U+001C–U+001F, which Python's `\s` and `strip()` include |
| Lengths and cut positions count Unicode code points, as Python's `len` and slicing do | Byte offsets | Vietnamese and CJK are multi-byte in UTF-8 |
| `regex` crate as a runtime dependency of `mt-core`; `serde_json` as a dev-dependency only | Hand-written scanners; a serde derive stack | The Rust patterns then mirror the Python ones line for line; the tests only need to read JSON |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given the committed `tests/golden/text.json`, when `python tests/golden_test.py` runs on an unchanged `mt/text.py`, then the check passes because every output it regenerates is equal, character for character.
- **AC-002** Given a golden file whose recorded output differs from what `mt/text.py` produces, when the check compares them, then it fails and the message names the case id.
- **AC-003** The text corpus covers the spec's hard cases, each tagged: Vietnamese with diacritics (precomposed and decomposed), CJK, a language switch mid-text, text already in the target language, a run-on sentence over the 220-char limit, fillers and stutters, decimals and version numbers, whitespace beyond ASCII, and quick turns between speakers.
- **AC-004** For every golden case, `mt_core::text::words` returns the same words, with their leading whitespace, as Python's `words`.
- **AC-005** For every golden case, `mt_core::text::split_sentences` returns the same sentences as Python's `split_sentences` ("3.5" and "v2.1" stay whole).
- **AC-006** For every golden buffer script, `mt_core::text::SentenceBuffer` returns the same result for each `push`, `at_sentence_end` and `flush` as Python's, and holds the same `pending` text after each step, including the run-on cuts at the char limit.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/golden_test.py › test_text_golden_matches_python | `python tests/golden_test.py` |
| AC-002 | tests/golden_test.py › test_drifted_golden_names_the_case | `python tests/golden_test.py` |
| AC-003 | tests/golden_test.py › test_text_corpus_covers_hard_cases | `python tests/golden_test.py` |
| AC-004 | crates/mt-core/tests/golden_text.rs › words_match_python_golden | `cargo test -p mt-core --test golden_text words_match_python_golden` |
| AC-005 | crates/mt-core/tests/golden_text.rs › split_sentences_match_python_golden | `cargo test -p mt-core --test golden_text split_sentences_match_python_golden` |
| AC-006 | crates/mt-core/tests/golden_text.rs › sentence_buffer_matches_python_golden | `cargo test -p mt-core --test golden_text sentence_buffer_matches_python_golden` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes; README's Tests section lists the golden check
- [x] Screenshots of every window a UI change touches — n/a: no window changed
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no Python dependency, import or asset the build packages changed; the new crates are Rust-only
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- The Python app is the shipping app: no file it runs (`app.py`, `main.py`, `mt/**`) changes in this change.
- Golden inputs are fictional: no real meeting text, names or logs in the repo (constitution III).
- The golden file is never regenerated to make a failing Rust test pass; it moves only when the parity baseline moves by a recorded decision.

## Out of scope

- `Display` (console rendering): with the CLI port.
- `mt/fillers.py` and the other pure modules: next changes, one module each, on this harness.
- Tiers 2–4 and the classification of the 119 `tests/app_test.py` functions. The two Python tests that touch `mt/text.py` (`test_overlay_sentences`'s `split_sentences` assertion, `pace_test.test_sentence_end`) have their cases in the corpus; their Tk parts stay Python.

## Review

- **Recommended and chosen:** code, because `## Public Surface` is not none (new `mt_core::text` exports, the `regex` and `serde_json` dependencies, `commands.test`); chosen by the trigger list (low risk, not asked). Security and UI did not fire (no sensitive area, no UI path, no untrusted input reaching a shell, path or database).
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-03-m-parity-golden-text/code-reviewer-r1.md` → FAIL — F1, F2 (bugs, medium); round 2 closing check → `code-reviewer-r2.md` → PASS.
- **Fixed:** F1 a repeated case id collapsed in the drift check's id map, so one golden case went unchecked → `build`/`diff` refuse repeated ids (`test_repeated_case_id_is_refused`). F2 an unknown buffer op ran as `flush` → refused with the case named (`test_unknown_buffer_op_is_refused`). In passing: F3 `words` doc claimed leading whitespace is dropped (it is kept); F4 the drift message now names the first differing step (`test_drift_report_shows_the_differing_step`); F5 the untested `Default` for `SentenceBuffer` removed (no caller).
- **Extra round (asked by the product lead, `/sdlc:review-pr`, five agents):** no critical finding; code-reviewer PASS. Fixed all the others:
  - **Corpus gaps** (a broken port still passed): CJK range edges (`cjk-range-edges`), one cut per push (`one-cut-per-push`), the cut falls back to an ASCII space only (`cut-at-ascii-space-only`), code points vs graphemes at the limit (`nfd-code-points-at-limit`), the exact limit with multi-byte text (`exact-limit-multibyte`), blank results dropped (`cut-leaves-blank`), U+001E and the rest of `\s` (`info-separators`). Each is re-proven by a mutant of `text.rs` failing its case (`\x{4E00}` start; `while` with `break`).
  - **Golden guard:** `--write` now takes a baseline label; under the recorded label it may only add cases, so a changed or dropped output needs a new label (`test_regenerating_under_the_same_baseline_only_adds_cases`, `test_a_new_baseline_takes_changed_outputs`). Empty buffer scripts are refused on both sides. Tests added for both `diff` directions and for a repeated id in the golden file; the hard-case test also checks `vi-decomposed` is really decomposed and `run-on` passes 220 chars.
  - **Comments and tidy-ups:** the CJK doc (Hangul uses spaces), byte cut indices (module doc, gotcha), `--write` docstring, `diff` docstring, why `build` calls `_by_id`; `flush` uses `mem::take`, the Rust tests compare `words` directly and return a slice.
- **Tickets:** `mt/text.py` has the same Hangul comment slip and its `words` docstring says leading whitespace is dropped (it is kept); left alone because this change must not touch `mt/**`. F7 a malformed op (`[]`, `["push"]` without text) raises IndexError instead of a ValueError naming the case; it still fails loudly. F6 the previous feature's state file edit (`2026-12-03-l-ui-v2-design.md`, its Shipped line) is left out of this change's commit.
- **Drift and manual checks:** two test-change deviations, each re-proven failing at Base: `crates/mt-core/tests/golden_text.rs` (rustfmt wrapping only) and `tests/golden_test.py` (three tests added for F1, F2, F4). Extra check by hand: two mutations of the port (Rust's own whitespace rules; byte length instead of code points) each failed the golden tests. No `manual` AC.
- **Lessons filed:** [knowledge/gotchas/python-rust-text-parity.md](../../../knowledge/gotchas/python-rust-text-parity.md)

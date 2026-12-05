# C09 · Port `mt/pricing.py` and `mt/usage.py` to `mt_core::pricing` and `mt_core::usage`, with goldens

## Why

**Request (verbatim):** Port mt/pricing.py và mt/usage.py sang crates/mt-core với golden. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C09 và mục "Quy tắc chung"; mã F-56.
Phạm vi: bảng giá mặc định và `PRICES_DATE`, ghi đè bằng prices.json, `write_template`, `Prices.find/cost/vnd`, `fmt_usd`, `fmt_vnd`; `Call`, `Meter`, `record`, `load`, `summarize`, `feature`/`set_feature`/`retry`, `from_anthropic`/`from_openai`/`from_gemini`; `MT_USAGE_PATH`, `MT_PRICES_PATH`.
Bằng chứng (golden): file usage.jsonl hư cấu và prices.json ghi đè → chi phí, tổng hợp theo tính năng, model, nhà cung cấp và chuỗi định dạng tiền giống bản Python; một dòng usage bản Rust ghi giống từng byte. Các ca của `test_pricing`, `test_usage_counts_tokens_per_feature` có mặt.
Lưu ý: ngày giờ và múi giờ; làm tròn tiền; không lưu nội dung, chỉ lưu số.
Ngoài phạm vi: cửa sổ lượng dùng; gọi AI (C31).

Added by the coordinator: C06's lesson (F1, `docs/sdlc/recurring-defects.md`): a JSON reader must read as Python's `json.loads` does; reuse `crates/mt-core/src/pyjson.rs` and apply its table of input classes to prices.json and usage.jsonl.

F-56 (`meeting-translator-spec@5e57783:product/feature-inventory.md`) counts every AI call and estimates its cost. While both apps exist they share `usage.jsonl` and `prices.json` next to `settings.json`, so the Rust core must write the same lines and read both files to the same numbers. Behaviour is `mt/pricing.py` and `mt/usage.py` at tag `python-baseline-2026-12-03` (unchanged since); evidence is parity tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`). C31 (AI providers) is the first caller.

**The user's words:** none asked (unattended run, `.sdlc/.work/a2-rules.md`).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| Entries, price entries and `prices.json` stay `pyjson::Json` values, and the functions apply Python's rules to them: truthiness, `int()` (whitespace, sign, `_`, Unicode decimal digits, `ValueError`/`TypeError`/`OverflowError` as Python raises them), `float()`, `str()` of a non-string name, `isinstance(x, (int, float))` taking `bool`, and int-versus-float arithmetic and comparison (`mt_core::pyval`) | Typed structs with serde | A hand-edited file holds any JSON; Python prices or refuses each shape in its own way, and the golden checks each |
| `cost`, `summarize`, `Prices::load`, `fmt_vnd`, `record` and the `from_*` conversions return `Result<_, PyError>`, `Err` naming the exception wherever Python's function raises (an `inf` token count: `OverflowError`; a word for a number in `cost`: `ValueError`; a list as a feature: `TypeError`; a 400-digit `usd_vnd`: `OverflowError`; bad UTF-8 in usage.jsonl: `UnicodeDecodeError`; nesting past the limit: `RecursionError`); the golden records the exception name | Defaults or skipping the entry | Q8: port Python's behaviour as is; where Python raises, the usage window shows nothing, and so will the port |
| Integers are `i128`. Past it (Python keeps them exactly) the port returns `PyError::Unsupported` instead of a different number; int/int division is correctly rounded as Python's, at any size within `i128` | A big-integer crate | Not in Q5 (D7); the app writes token counts, never near `i128`. The golden holds 20- and 30-digit integers (exact in `i128`); `integers_past_i128_are_refused_not_misread` checks the refusal |
| Float sums follow Python 3.12's `sum()`: Neumaier-compensated (`sum([0.1] * 10) == 1.0`), the compensation not added when it is not finite | Plain `+` | Python 3.12 changed `sum()` of floats; case `neumaier-sum` (`1e16 + 1 - 1e16` is `1.0`) and `inf-sums` |
| Rows are sorted with CPython's algorithm for lists under 64 (count the first run, then binary insertion) on `(cost, total)` with `reverse=True`, so rows whose cost is NaN land where Python puts them; 64 groups or more with a NaN cost: `Unsupported`; without NaN any stable sort gives Python's order | A plain stable sort | NaN compares false both ways, so the order depends on the algorithm; cases `nan-cost-order`, `nan-cost-first`, `many-groups` (70 groups, no NaN) |
| Rows are `Json` objects with Python's keys in Python's order, ints as ints (`retry_cost` is the integer `0` when a group has no retry, as Python's `sum` of nothing) | A `Row` struct | The golden compares the whole row text; the window (out of scope) reads it as Python reads the dict |
| The time zone and the clock come from the caller: `pricing::Zone` gives the UTC offset of a local time without a zone, `usage::Clock` gives the local time now and `perf_counter`; the golden fixes both from outside the Python modules (`_Zone`, `_Clock` in `tests/golden/usage_golden.py`) | Reading the OS clock and zone in `mt-core` | Rule 7 (clock as a parameter); `mt-core` is platform-free and has no time-zone crate (Q5). The system clock and zone are a ticket for the first caller (C31) |
| `datetime.fromisoformat` is ported as CPython 3.12's C parser behaves (calendar and week dates, basic and extended forms, any one ASCII separator, a non-ASCII character at position 7, 8 or 10 read as `T`, fraction `.`/`,` after any component cut at 6 digits, offsets `Z`, `±HH[[:]MM[[:]SS[.f]]]`), checked against ~90 spellings in case `peak-times` and the same on an off-peak hour in `peak-times-offpeak-base` | `_pydatetime`'s pure-Python parser | Python runs the C one, which refuses non-ASCII digits and finds the zone sign leftmost |
| The current feature and retry flag are thread-locals with guards (`usage::feature`, `usage::retry`) and `set_feature` for the rest of the thread | A context argument on every call | Same shape as Python's context variables used per worker thread; an async caller sets it in the task (C31, C35) |
| `record_in`, `Call::finish` and `Meter::add/flush` take the environment lookup (`settings::Env`) as `path_in` does in C06; `record` reads the process environment. The line ends in `\r\n` on Windows (text mode) | Rust's `\n` | Byte-identical lines (the request) |
| The `usage.load` nesting limit is `pyjson::MAX_DEPTH` (2997 containers), measured for both files: `prices.json` with 2997 parses and 2998 raises, a usage line likewise | A separate limit | Measured by cases `deep-2996`/`deep-2997` and `deep-line`/`deeper-line`; Python's limit depends on its C stack, so it stays approximate (C06 ticket F5) |

**Inputs Python's `json.loads` reads (F1, by class).** Each row is a case tagged `json:<row>` in both `prices` and `load` kinds of `tests/golden/usage_cases.json`; `test_usage_corpus_covers_hard_cases` keeps rows and cases together: `lone` (lone surrogates in keys and values), `noncharacter` (raw and escaped U+FDD0), `nan` (`NaN`, `Infinity`), `big-int`, `big-float` (`1e400`), `duplicate` (last value wins, first place kept), `escaped-key`, `bom` (Python refuses: defaults, or the line skipped), `whitespace` (CRLF, tabs, NBSP and U+2028 outside or inside strings), `trailing` (a NUL after the value), `number-spellings` (a non-ASCII digit), `utf8` (bad UTF-8: defaults for prices.json, `UnicodeDecodeError` for usage.jsonl, as Python), `depth`. usage.jsonl lines are split as Python's text mode splits them (`\n`, `\r\n`, a lone `\r`). Nothing is written back to prices.json, so no reader here can lose the user's data; `record` only appends.

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** `pricing::write_template` writes byte for byte the file Python writes (the default table, `PRICES_DATE`, `usd_vnd`, two-space indent, `\r\n` on Windows) into a folder it creates, and leaves an existing file alone.
- **AC-002** For every prices.json case (overrides, invalid entries, broken, empty or missing files, non-objects, `usd_vnd` shapes, each JSON input class), `Prices::load` gives Python's table and `usd_vnd`, or the exception Python raises.
- **AC-003** For every cost case, `Prices::cost` gives Python's cost (same `repr`), `None` or exception, and `Prices::find` Python's entry: cache, long prompts, DeepSeek's off-peak hours in a fixed time zone across ~90 time spellings, OpenRouter's reported cost and vendor prices, Soniox audio time, dated ids, unknown models, wrong types and non-string names.
- **AC-004** `fmt_usd`, `fmt_vnd` and `vnd` give Python's strings and numbers (rounding half to even, thousands separators, NaN and infinities, `fmt_vnd`'s exceptions).
- **AC-005** `from_anthropic`, `from_openai` and `from_gemini` give Python's counts, in Python's key order, or its exception.
- **AC-006** A usage line Rust records (`record_in`) is byte for byte the line Python writes for the same counts, feature, retry flag, time and error: numbers only, the error cut at 200 characters, audio seconds rounded to 0.1 and `cost_usd` to 1e-6.
- **AC-007** A scripted run of `Call`, `Meter` (periodic and final flush, nothing recorded when nothing was counted), `feature`, `set_feature` and `retry` writes Python's lines, which load and summarize to Python's entries and rows; it includes `test_usage_counts_tokens_per_feature`'s calls.
- **AC-008** For every usage.jsonl case (cut and broken lines, non-objects, lines without a feature, CRLF and lone CR, each JSON input class, `since`), `usage::load` gives Python's entries in order, or its exception.
- **AC-009** For every summary case (by feature, model, provider, two keys, a missing key), `usage::summarize` gives Python's rows in Python's order: calls, errors, retries and their tokens and cost, token totals, averages over successful calls, p50/p95, audio, cost, unknown costs and share, or Python's exception.
- **AC-010** `usage::path_in` and `pricing::path_in` give Python's paths for `MT_USAGE_PATH`, `MT_PRICES_PATH`, an empty value, `APPDATA` and the home folder, spelled as Python spells them, and none where Python finds no home.
- **AC-011** Given the corpus, `tests/golden/usage.json` matches what the Python modules produce now; a drifted or missing case is reported by id; regenerating under the recorded label only adds cases; a malformed case is refused; every line recorded in the golden loads back in Python.
- **AC-012** The corpus has the cases of `test_pricing` and `test_usage_counts_tokens_per_feature`, and one case for each row of the JSON input table in both prices.json and usage.jsonl.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_usage.rs › template_matches_python | `cargo test -p mt-core --test golden_usage template_matches_python` |
| AC-002 | crates/mt-core/tests/golden_usage.rs › prices_load_matches_python | `cargo test -p mt-core --test golden_usage prices_load_matches_python` |
| AC-003 | crates/mt-core/tests/golden_usage.rs › cost_matches_python | `cargo test -p mt-core --test golden_usage cost_matches_python` |
| AC-004 | crates/mt-core/tests/golden_usage.rs › fmt_matches_python | `cargo test -p mt-core --test golden_usage fmt_matches_python` |
| AC-005 | crates/mt-core/tests/golden_usage.rs › convert_matches_python | `cargo test -p mt-core --test golden_usage convert_matches_python` |
| AC-006 | crates/mt-core/tests/golden_usage.rs › entry_lines_match_python_bytes | `cargo test -p mt-core --test golden_usage entry_lines_match_python_bytes` |
| AC-007 | crates/mt-core/tests/golden_usage.rs › session_matches_python | `cargo test -p mt-core --test golden_usage session_matches_python` |
| AC-008 | crates/mt-core/tests/golden_usage.rs › load_matches_python | `cargo test -p mt-core --test golden_usage load_matches_python` |
| AC-009 | crates/mt-core/tests/golden_usage.rs › summarize_matches_python | `cargo test -p mt-core --test golden_usage summarize_matches_python` |
| AC-010 | crates/mt-core/tests/golden_usage.rs › paths_match_python | `cargo test -p mt-core --test golden_usage paths_match_python` |
| AC-011 | tests/golden_test.py › test_usage_golden_matches_python, test_usage_drift_and_regenerating, test_usage_recorded_lines_read_back_in_python | `python tests/golden_test.py` |
| AC-012 | tests/golden_test.py › test_usage_corpus_covers_hard_cases | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: a library port, the app still runs the Python modules
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no new crate, no Python import changed
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent; usage lines hold numbers only

## Must never break

- `mt/**`, `app.py`, `main.py` and the other files of handoff rule 1 stay as they are; no recorded golden output of another module changes.
- A usage line holds numbers and names only: no prompt, reply or meeting text (constitution III).
- No new crate (Q5, D7); no constant changed (rule 5: prices, `PRICES_DATE`, `USD_VND`, env names).
- Nothing writes to prices.json but `write_template`, and only when the file does not exist.

## Failure modes

- Hand-edited or broken prices.json and usage.jsonl, a line cut by a crash → AC-002, AC-008, AC-012.
- Two threads recording at once → one process-wide lock around the append, as Python's `_lock` (not separately tested: same as Python, appends of whole lines).

## Out of scope

- The usage window, `FEATURE_LABELS`, `clear` and the window's `listeners` (UI).
- Calling providers and where calls are metered (C31, C35); a system `Clock` and `Zone` for Windows (ticket for C31).
- Integers past `i128` (Decisions: refused as `Unsupported`).

## Review

Code review (built-in `code-review high --max-findings all`), 2 rounds, the repo's cap. No security review: risk low, no auth, secrets or shell. No UI review: no UI.

- Round 1: a peak-hour bound past `i128` in prices.json was taken as off-peak instead of refused (fixed in Python's short-circuit order; test `price_bounds_past_i128_are_refused_not_misread` covers the peak bound and the long-prompt threshold, the two bounds read there); `feature`/`retry` guards made `#[must_use]`.
- Round 2: `int()`/`float()` of strings read U+001C..U+001F as spaces where CPython keeps every code point below 127 (fixed; the whole class, each control character in counts, audio seconds and summaries, added as golden cases).
- Tickets (not fixed, parity edges outside what the app writes):
  - T1 Windows `astimezone` raises `OSError` for naive times at or before 1970; `Zone` cannot express it (for C31's system zone).
  - T2 `usage::load` decodes the whole file before parsing, Python in 8 KiB chunks: a too-deep line before a bad byte gives `UnicodeDecodeError` instead of `RecursionError`.
  - T3 `record`'s stdout text for an io error is Rust's, not Python's `[Errno n] ...`.
  - T4 The session harness and the Python read-back assume sessions never raise.
  - T5 `pricing::LocalTime` (u32 year) duplicates `transcript::LocalTime` (i32): unify in C31.
  - T6 A container model under `openrouter` with a provider key starting `[` or `{` gives `None` where Python may find a price.

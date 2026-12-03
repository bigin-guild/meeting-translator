---
type: gotcha
title: Python and Rust disagree on whitespace, length, \w, isdigit and ignore-case
description: Porting text logic from mt/*.py to Rust breaks parity unless whitespace, lengths and character classes follow Python's rules.
tags: [rust, parity, unicode]
updated: 2026-12-04
---

# Python and Rust disagree on whitespace, length, `\w`, `isdigit` and ignore-case

- **Whitespace.** Python's `str.isspace`, regex `\s` and `strip()` accept Unicode White_Space plus U+001C–U+001F. Rust's `char::is_whitespace`, regex `\s` and `trim()` accept White_Space only. Use the class `[\s\x1C-\x1F]` in Rust regexes and `trim_matches` with a matching predicate; `crates/mt-core/src/text.rs` has both (`SPACE`, `is_space`).
- **Length and positions.** Python's `len`, slicing and `rfind` count code points; Rust's `len`, slicing and `rfind` count UTF-8 bytes. Compare lengths with `chars().count()`. `rfind` returns a byte index on a char boundary; Python's `cut + 1` maps to `..=cut` only because the found character (',' or ' ') is one byte.
- **Regex `$`.** Python's `$` also matches before a final `\n`; Rust's `$` (without multi-line) and `\z` match only at the end. Check whether the pattern before it can end in whitespace.
- **`\w`.** Python's `\w` (str patterns) is exactly `[\p{L}\p{N}_]` (checked over every code point, Unicode 15.0). Rust's `\w` adds combining marks (so decomposed Vietnamese tokenizes differently) and leaves out `No` (`½`, `²`). Write `[\p{L}\p{N}_]`; `[\W_]` becomes `[^\p{L}\p{N}]`. Case `vi-nfd-stutter` in `tests/golden/fillers_cases.json`.
- **`str.isdigit`.** `Nd` plus 128 `No` digits (superscripts, circled digits), not `Nl` or fractions; neither `char::is_numeric` nor `is_ascii_digit` matches it. `crates/mt-core/src/fillers.rs` lists the ranges (`DIGIT`). Cases `py-isdigit-fraction`, `py-isdigit-roman`, `py-isdigit-superscript`.
- **`re.IGNORECASE`.** Python's `i` also matches `İ` (U+0130) and `ı` (U+0131); the `regex` crate's `(?i)` (simple case folding) does not. Both match the Kelvin sign for `k`. Spell the variants out as classes. Case `py-ignorecase-dotless-i`.
- **`str.split()` with no argument** splits on Python whitespace (U+001C–U+001F too); `split_whitespace` does not. Case `py-space-unit-sep`.
- **Lookahead.** `(?=\s*\S)` after a match only asks that something other than whitespace is left; a check on the rest of the text does it without `fancy-regex` (`drop_kieu_nhu_mid`). Case `kieu-nhu-twice-at-end`.
- **Unicode version.** Python 3.12 has Unicode 15.0 tables; Rust's `std` (case) and `regex` (`\p{L}`, `\p{Nd}`) have newer ones. Characters assigned since are unassigned to Python (no word, digit or case), and a few old letters gained an uppercase (`ɤ`, `ƛ`). `crates/mt-core/src/fillers.rs` lists both (`newer!`, `RECASED`) from a comparison of every code point; redo it when the Rust toolchain or `regex` moves to a newer Unicode. Cases tagged `py-unicode-15`.
- **Otherwise the same:** `str.isupper`/`islower` on one character use the Uppercase/Lowercase properties like `char::is_uppercase`/`is_lowercase` (except U+0295, lowercase to Python only); `str.lower`/`upper` per character use full case mapping like `char::to_lowercase`/`to_uppercase`. Final sigma is not the same: `str::to_lowercase` decides it with the newer Cased and Case_Ignorable tables, so `fillers.rs` applies Python's rule itself (`final_sigma`). Cases `sigma-*`.
- **Floats in JSON.** Python's `json.dumps` writes `repr`: fixed notation from 1e-4 up to below 1e16, else `1e-05` / `1e+16`, and `NaN`/`Infinity`; serde_json writes `1e-5`, `1e16` and `null` for non-finite. Both pick shortest digits, but of two shortest spellings Rust's `{:e}` may give either and Python gives the nearest (`-659309805582788.2`, not `.3`); `mt_core::events::py_float_repr` takes the correctly rounded one at that length when it reads back. `round(x, 3)` is `format!("{x:.3}")` parsed back (ties to even). Separators are `", "` and `": "`; `ensure_ascii=False` escapes like serde_json. Case `py-nearest-of-two-shortest` in `tests/golden/events_cases.json`.

Golden cases that catch each mistake (`tests/golden/text_cases.json`): `unicode-whitespace` and `info-separators` (whitespace rules), `run-on-vi` and `exact-limit-multibyte` (byte lengths), `nfd-code-points-at-limit` (counting graphemes), `cjk-range-edges` (CJK range typos).

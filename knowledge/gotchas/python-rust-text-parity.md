---
type: gotcha
title: Python and Rust disagree on whitespace and string length
description: Porting text logic from mt/*.py to Rust breaks parity unless whitespace and lengths follow Python's rules.
tags: [rust, parity, unicode]
updated: 2026-12-03
---

# Python and Rust disagree on whitespace and string length

- **Whitespace.** Python's `str.isspace`, regex `\s` and `strip()` accept Unicode White_Space plus U+001C–U+001F. Rust's `char::is_whitespace`, regex `\s` and `trim()` accept White_Space only. Use the class `[\s\x1C-\x1F]` in Rust regexes and `trim_matches` with a matching predicate; `crates/mt-core/src/text.rs` has both (`SPACE`, `is_space`).
- **Length and positions.** Python's `len`, slicing and `rfind` count code points; Rust's `len`, slicing and `rfind` count UTF-8 bytes. Compare lengths with `chars().count()`. `rfind` returns a byte index on a char boundary; Python's `cut + 1` maps to `..=cut` only because the found character (',' or ' ') is one byte.
- **Regex `$`.** Python's `$` also matches before a final `\n`; Rust's `$` (without multi-line) and `\z` match only at the end. Check whether the pattern before it can end in whitespace.

Golden cases that catch each mistake (`tests/golden/text_cases.json`): `unicode-whitespace` and `info-separators` (whitespace rules), `run-on-vi` and `exact-limit-multibyte` (byte lengths), `nfd-code-points-at-limit` (counting graphemes), `cjk-range-edges` (CJK range typos).

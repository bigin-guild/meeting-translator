# Recurring defects

Defects found in review that are likely to come back. Reviewers check each entry and rate a hit as it says.

| Defect | How to spot it | Rating | First seen |
|---|---|---|---|
| Custom Tailwind token utility not registered with tailwind-merge | A new `text-*`, `rounded-*` (or other) role in `ui/src/styles/globals.css` `@theme` with no matching entry in `extendTailwindMerge` in `ui/src/lib/utils.ts`, or a `!` used to force it | medium (bug) | 2026-12-03-l-ui-v2-design |
| Real names or personal branding in mock data, scaffold text or screenshots (public repo) | A person's name, the owner's name or method branding in `ui/src/mock`, `ui/src/playground` or captures; templates from skills carry such strings | high (must-never-break) | 2026-12-03-l-ui-v2-design |
| Arithmetic on a number parsed from user input before its range check (Rust) | `parse::<u32>()` (or similar) on typed text, then `+`/`-`/`*` before the bound is checked, e.g. in a `then_some(a + n)` argument; panics with overflow in debug and test builds where Python just rejects the input | high (bug) | 2026-12-04-m-hotkey-parse |
| A hardware test that sends real sound somewhere (Rust) | A test opening a real mic, cable or speakers with a gain, level or `closed` that lets the mic reach the cable or the cable reach the speakers; open devices silently (gain 0, level 0, closed) and SKIP when a default device is the cable | high (must-never-break) | 2026-12-04-m-relay-passthrough |
| Scaffold leftovers shipped with a generated tool | Unused components and their dependencies, stub previews for another library, template README, a hand-copied snapshot of a source file | high when a dependency, else low | 2026-12-03-l-ui-v2-design |
| A libsoxr call outside `mt_dsp`'s `Soxr` (Rust) | `soxr_sys::soxr_create`/`soxr_process` called anywhere but `crates/mt-dsp/src/resample.rs`, or a `soxr_create` there without the `FFT_TABLE` write lock: libsoxr grows a process-wide FFT table unlocked (no OpenMP), so concurrent use crashes (0xC0000005, 0xC0000374) | high (bug) | 2026-12-05-m-soxr-thread-safety |

---
type: decision
title: Resampling in Rust with libsoxr (soxr-sys), not rubato
description: Why mt_dsp::Resampler binds libsoxr and replays Python soxr's int16 dither, with the measured gaps.
tags: [rust, dsp, parity, resample]
updated: 2026-12-05
---

# Resampling in Rust with libsoxr (soxr-sys), not rubato

Status: accepted by handoff rule Q4 (smaller deviation from Python's `soxr` wins); the tolerance of 2 is provisional (ngưỡng tạm, chờ duyệt). Change C12, `docs/sdlc/changes/2026-12-04-m-resample-levels.md`.

## Context
The Python app resamples with `soxr` 1.2.0, whose wheel bundles the libsoxr fork dofuuz/soxr@88eeb1a (SIMD engine, deterministic int16 dither). The allowed Rust crates are `rubato` or a libsoxr binding. The `soxr` crate needs pkg-config and does not build here; `soxr-sys` 0.1.3 builds upstream libsoxr 0.1.3 with `cc`.

## Decision
- `mt_dsp::Resampler` uses `soxr-sys`, high quality, float output, and does the fork's int16 step in Rust: its dither seed from the rates, salted per `soxr_process` call, and its rounding.
- It calls libsoxr exactly as python-soxr's `ResampleStream` does (an output buffer that only grows, a loop while it fills, a flush with no input), so the samples per call match.
- Measured on the 28-case golden corpus: largest difference 2, 19 528 of 88 419 samples differ, lengths and lag equal; silent input matches exactly, dither included (a -0.0 from the plain engine is salted as +0.0). The remaining gap is the engine (upstream builds the scalar `cr32` with fft4g, the wheel `cr32s` with PFFFT).

## Alternatives considered
- `rubato` 5.1: differs by up to 11 (FFT, tones), 35 830 (FFT, square and noise) and 48 364 (sinc), with 2.6–8 ms of extra delay and a 1-sample lag for sinc.
- Building libsoxr with its SIMD engine: needs patching soxr-sys's build, outside the allowed crates as published.

## Consequences
- libsoxr is LGPL-2.1 C code that soxr-sys links statically into the Rust binary. A static link obliges more than a notice (LGPL-2.1 §6: users must be able to relink, e.g. from shipped object files), or the library must be linked dynamically; the packaging change of the Rust app has to settle which, before it ships. Python's wheel loads it as a separate extension module.
- Getting below 2 needs the SIMD engine; revisit if the threshold review asks for it.
- libsoxr as soxr-sys builds it (no OpenMP) grows one process-wide FFT table without a lock in `soxr_create`; `Soxr` in `resample.rs` holds a process-wide `RwLock` (write for create, read for process). Every libsoxr call goes through `Soxr`. Change A2-1, `docs/sdlc/changes/2026-12-05-m-soxr-thread-safety.md`.

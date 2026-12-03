# Parity tier 4: audio samples

Tier 4 of `meeting-translator-spec@5e57783:architecture/parity.md` compares the samples a Rust DSP module produces with those of the Python module at tag `python-baseline-2026-12-03`, on the same generated input. The threshold is open question T10; handoff Q3 sets the target at sample-exact and, where a module cannot reach it, a provisional threshold equal to the largest difference measured on the corpus, marked "ngưỡng tạm, chờ duyệt" until it is settled after milestone M1.

## How a module's suite is laid out

| File | What it holds |
|---|---|
| `tests/golden/<module>_cases.json` | Signals (generated: tones, harmonics, LCG noise, silence, gaps, int16 extremes; never recorded speech) and the cases that run the module on them |
| `tests/golden/<module>_golden.py` | Generates the signals, runs the Python module, writes the manifest and the audio files |
| `tests/golden/<module>.json` | The manifest: per case the rate, the parameters (floats as `repr` plus their 64 bits), the input and output file and their lengths |
| `tests/golden/audio/<module>/` | Raw little-endian int16 samples, one file per distinct signal, named by the first 16 hex digits of its SHA-256 |
| `crates/<crate>/tests/golden_<module>.rs` | Reads the same files with `std`, runs the Rust module, prints per case the largest absolute difference, the number of differing samples, both lengths and the first differing sample, and fails past its `MAX_ABS_DIFF` constant |

`python tests/golden_test.py` checks that the manifest and every file match what the Python module produces now, that no file is left that no case names, and that the module's files stay within their size budget. `python tests/golden_test.py --write <module> <baseline>` regenerates them; as for tier 1, under the recorded label it may only add cases. The tolerance lives in the Rust test, not in the manifest, so regenerating can never loosen it. `.gitattributes` marks `tests/golden/audio/` binary so that line-ending conversion never touches the samples.

## Measurements

| Module | Cases | Samples compared | Largest difference | Differing samples | Lengths | Tolerance | Size |
|---|---|---|---|---|---|---|---|
| `stretch` (`mt_dsp::stretch`, C05) | 32 | 198 762 | 0 | 0 | all equal | 0 (sample-exact) | 491 515 bytes of a 512 KiB budget |

`stretch` matches sample for sample because it does what numpy does in the same order: the correlation sums int16 products, which are exact in f64 whatever the summation order; the Hann window is computed as `np.hanning` writes it; the frames are added in the same order; `np.round` is `round_ties_even`. Each of these was checked by changing it: rounding half away from zero moves one sample by 1, taking the last instead of the first maximum of the correlation moves 5 750 samples by up to 15 875, normalising wherever the window sum is above 0 instead of 0.1 moves 1 777 samples. Computing the window as `0.5 - 0.5*cos(2πk/(M-1))` changes most window values in their last bits but no output sample on this corpus.

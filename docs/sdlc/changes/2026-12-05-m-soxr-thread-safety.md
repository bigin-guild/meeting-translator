# A2-1 · libsoxr: fix the memory fault when several threads use it at once

## Why

**Request (verbatim):** Sửa gốc lỗi bộ nhớ khi nhiều luồng dùng libsoxr lần đầu cùng lúc, trong `Soxr` của crates/mt-dsp. Track đề xuất: M.
Spec: meeting-translator-spec handoff/dot-a2.md, change A2-1; handoff/loi-rust.md mục "Quy tắc chung"; báo cáo đợt A mục 4.1.
Hiện trạng: libsoxr dựng bộ nhớ đệm FFT ở lần dùng đầu mà không khoá; test chạy song song có lúc crash (STATUS_ACCESS_VIOLATION, 0xc0000409), nghi là nguyên nhân `golden_echo` crash. Đang chặn tạm bằng `Once` (`WARM`) trong `Session::new` của mt-engine, tức là chỉ che cho đường đi qua phiên.
Phạm vi:
- Trước khi sửa: một test tái hiện được crash (nhiều luồng tạo và chạy `Soxr` lần đầu cùng lúc, lặp nhiều tiến trình), thấy nó đỏ. Xác nhận cơ chế bằng nguồn của libsoxr trong `soxr-sys`, ghi dòng và hàm vào Decisions. Nếu cơ chế khác với mô tả trên thì sửa theo cơ chế thật.
- Sửa ở mt-dsp để mọi nơi dùng `Soxr` đều an toàn, không chỉ phiên. Gỡ `WARM` khỏi `Session::new` khi không còn cần.
- Kiểm cả đường huỷ (`soxr_delete`) và đường xử lý, không chỉ lần tạo đầu.
Bằng chứng: test tái hiện chạy 200 lần liên tiếp không crash; `golden_echo` chạy 100 lần liên tiếp không crash; mọi golden tầng 4 (resample, player, echo) không đổi một mẫu nào; nêu số đo thời gian tạo `Soxr` trước và sau.
Không bao giờ: đổi đầu ra golden; đổi thư viện resample (Q4 đã chốt).
Ghi một dòng vào docs/sdlc/recurring-defects.md.
Dừng và hỏi: nếu cách sửa cần vá nguồn của libsoxr hoặc đổi cách link (đụng câu hỏi LGPL).
Ngoài phạm vi: giấy phép LGPL và cách link.

Spec: `meeting-translator-spec@5e57783:handoff/dot-a2.md` (A2-1), `meeting-translator-spec@5e57783:handoff/loi-rust.md` ("Quy tắc chung"). The player, the recorder, the relay, the echo filter and the passthrough each resample on their own thread; every `Resampler`, `FloatStream` and every crate built on them must be safe to use from several threads at once, not only inside a `Session`.

**The user's words:** None asked (unattended run; handoff D1–D7 and Q1–Q8 answer the stops).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| One process-wide `RwLock` in `mt-dsp`'s `Soxr`: `soxr_create` holds it for writing, `soxr_process` for reading | A `Mutex` around every libsoxr call | The table only grows inside `soxr_create` (below), so processing can stay parallel across the player, recorder and relay threads; a mutex would serialise all resampling |
| Same | Warming the table once to its largest size (a wider `WARM`) | The largest FFT depends on the rate pairs in use; a pair not warmed would still grow the table under a reader. Only a lock covers every pair |
| Same | Patching libsoxr (build with OpenMP, or a lock in `fft4g_cache.h`) | Stop in the request: patching the source or changing the link is the LGPL question, out of scope |
| `soxr_delete` and `soxr_delay` take no lock | Holding the read lock in `Drop` and around `soxr_delay` | `soxr_delete` → `soxr_delete0` (`soxr.c:493`) → `_soxr_close` (`cr.c:549`) frees only the handle's own stages, coefficients and FIFOs; `rdft_delete_setup` is `nothing` for fft4g (`fft4g32.c:16`). It never touches the shared table; `soxr_delay` (`soxr.c:511`) reads only the handle's counters (`cr.c:578`) |
| Remove `warm_soxr` (`WARM`) from `Session::new` | Keeping it as a second guard | With the lock in `Soxr` it protects nothing more and its comment would be wrong |
| A poisoned lock is taken anyway | Propagating the poison as an error | It guards no Rust data (`RwLock<()>`); a panic on another thread leaves libsoxr's table as consistent as the C code left it |

**Bug:** `crates/mt-dsp/tests/resample_threads.rs` starts 20 fresh processes; in each, 24 threads (12 rate pairs, int16 and float) wait at a barrier, then create, use and drop converters three times, and compare their samples with the same conversions run alone. Before the fix it fails in 5 of 5 runs, at process 1 to 14, with `0xC0000005` (access violation) or `0xC0000374` (heap corruption).

Root cause, in soxr-sys 0.1.3's libsoxr (`~/.cargo/registry/src/*/soxr-sys-0.1.3/src/`):
- `fft4g_cache.h:4–7`: one process-wide FFT table per float type (`lsx_fft_br_f`, `lsx_fft_sc_f`, `fft_len_f`), included into `filter.c:31–45`.
- `fft4g_cache.h:31–57` `update_fft_cache_f`: whenever a call needs a longer FFT than any before, it `realloc`s both arrays (`:43–44`) and sets `br[0] = 0`, so the next `rdft` (`fft4g.c:345–357`) rebuilds the cos/sin tables in place (`makewt`, `makect`). Every FFT reads the table through `lsx_safe_rdft_f` (`fft4g_cache.h:66–71`).
- `ccrw2.h:13–73`: the reader/writer lock around that growth exists only `#if defined _OPENMP`; soxr-sys's `build.rs` builds without OpenMP, so `ccrw2_become_writer` and the rest are `(void)(x)`. The growth is unlocked.
- `lsx_init_fft_cache_f` (`fft4g_cache.h:9–18`) is itself an unlocked check-then-set.
- So the fault is not only on the very first use: any converter whose filter needs a longer FFT than any converter before it reallocates the table, while another thread in `soxr_process` may be reading the old one (use after free) or two threads `realloc` the same pointer (double free, heap corruption).
- Growth happens only in `soxr_create`: `soxr_create` → `soxr_set_io_ratio` → `initialise` (`soxr.c:527`) → `_soxr_init` (`cr.c:264`) → `dft_stage_init` (`cr.c:184`), which transforms the filter at its full `dft_length` (`cr.c:219–228`). `soxr_process` then uses that length or shorter ones (`cr.c:139–166`), so it only reads the table. Hence the write lock on create and the read lock on process.

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given fresh processes whose first libsoxr users are many threads at once (12 rate pairs, int16 and float, each making, using and dropping converters), when they all start together, then no process crashes and every thread's samples equal the same conversion run alone.
- **AC-002** Given the fix, when the reproducing test runs 200 times in a row and `golden_echo` 100 times in a row, then none crashes or fails (repetition evidence, recorded in `## Review`).

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-dsp/tests/resample_threads.rs › first_use_of_libsoxr_on_many_threads_at_once_neither_crashes_nor_changes_samples | `cargo test -p mt-dsp --test resample_threads` |
| AC-002 | manual | repetition counts are evidence, not a test: two loops in Git Bash, the counts and the command in `## Review` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: no user-visible behaviour changes; the Rust core is not shipped yet
- [x] Screenshots of every window a UI change touches — n/a: no UI
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat packages the Python app; no dependency, import or asset of it changed
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- Every tier-4 golden (`golden_resample`, `golden_player`, `golden_echo`) gives the same samples as before; no golden file changes.
- The resample library stays libsoxr through soxr-sys 0.1.3, built and linked as today (Q4; LGPL out of scope).
- `Resampler`, `FloatStream` and their callers keep their signatures.

## Failure modes

- Concurrent use (several threads creating, processing and dropping converters at once) → AC-001.
- A creation waiting on a long `soxr_process` elsewhere: creation is measured before and after (`## Review`); one call processes one chunk, a few ms at most.

## Out of scope

- The LGPL licence and how libsoxr is linked.
- Building libsoxr with OpenMP or SIMD, or any patch to its source.
- Other flaky tests (A2-2).

## Measurements before the fix

`Resampler::new` then drop, release build, 500 times after a first one, three runs: 48 000→16 000 first 71–80 µs, mean 22–24 µs; 16 000→48 000 first 22–23 µs, mean 23–24 µs; 44 100→16 000 first 66–70 µs, mean 38–47 µs.

## Review

- **Recommended and chosen:** code, because the failure modes name concurrent use; chosen by the trigger list (low risk, not asked). Security and UI did not fire (no `areas.sensitive`, no `areas.ui`, no untrusted input).
- **Verdicts:** built-in `code-review high --max-findings all` → `.sdlc/.work/findings/2026-12-05-m-soxr-thread-safety/code-reviewer-r1.md` → FAIL — CR-1; closing check → `code-reviewer-r2.md` → PASS (CR-1 gone in every instance; two low test bugs fixed without another round, below). Both rounds confirmed the mechanism against the soxr-sys source: the table grows only in `soxr_create`, `soxr_process` reads FFTs no longer than the handle's own, `soxr_delay`/`soxr_delete` never touch it, no `atexit` (`SOXR_LIB=0`), and nothing outside `resample.rs` calls libsoxr.
- **Fixed:**
  - CR-1 (medium, bug): the reproducing test's parent checked only each child's exit status, so a child whose `--exact` filter matched no test passed having raced nothing. The name is now one `NAME` const and each child must report libtest's `test result: ok. 1 passed;` (R2-3 tightened the match). Checked by renaming the const: red with "ran no race".
  - R2-1 (low, bug): the reference samples were computed inside the racing child, after the race, from the same table; a table left wrong for good would make both sides wrong alike. Each child now prints a digest of its raced samples and the parent compares it with the same conversions run one at a time in the parent, where nothing races. Checked by flipping one digest bit: red with "samples differ".
  - The test now starts 50 processes, not 20: at Base the 20-process version was red in 27 of 30 runs (one `verify.py red --at` run passed), the 50-process version in 30 of 30.
- **Evidence (AC-002, run in Git Bash on the built test binaries, `for i in $(seq 1 N); do <exe> -q || …; done`):**
  - Reproducing test, final version (50 fresh processes per run): 200 of 200 runs green, 750 s (10 000 racing processes). Earlier versions: 200/200 with 20 processes, 200/200 with 50.
  - `golden_echo`: 100 of 100 runs green.
  - Before the fix: red in 5 of 5 runs, then 27/30 (20 processes) and 30/30 (50 processes), exit codes `0xC0000005` and `0xC0000374`.
  - Tier-4 goldens: `golden_resample`, `golden_player`, `golden_echo` pass in each of three full `verify.py` runs; no file under `tests/golden/` changed (`git diff --stat f0aae22 -- tests/golden` is empty).
  - Creation time after the fix (same measurement as before): 48 000→16 000 first 68–79 µs, mean 22–25 µs; 16 000→48 000 first 23–25 µs, mean 22 µs; 44 100→16 000 first 61–64 µs, mean 37–46 µs. No measurable change without contention.
  - One `soxr_process` holding the read lock, release build, 10 s of audio in one call: 24 000→48 000 36 ms (with the Rust dither), 48 000→16 000 4.5 ms; debug 15–43 ms. A create waits at most for the calls in flight.
- **Tickets:**
  - R2-2 (low): `soxr_create` takes the write lock even when the table is already long enough, so a converter created mid-session (a new track in `Player`, the recorder opening) pauses processing on other threads for the create (22–80 µs) plus any call in flight. Take the write lock only when the FFT must grow, if a dropout is ever heard (M1).
  - R2-4 (low): the reproducing test takes 5–15 s of every full `cargo test`; fewer rounds or a shorter tone if suite time matters.
- **Drift and manual checks:**
  - Deviation: `knowledge/decisions/2026-12-resample-libsoxr.md`, one Consequences line on the unlocked table and the lock (Learn).
  - Deviations: three test changes to `resample_threads.rs` (CR-1; 50 processes; R2-1 and R2-3), each re-proven red at Base with `verify.py red --at f0aae22 AC-001`.
  - `WARM` (`warm_soxr`) removed from `Session::new`; the `mt-engine` session tests pass in every verify run.
  - AC-002 manual: checked by the loops above.
  - Hand checks owed: none (no device, no UI).
- **Lessons filed:** [knowledge/decisions/2026-12-resample-libsoxr.md](../../../knowledge/decisions/2026-12-resample-libsoxr.md) (Consequences), and one line in [recurring-defects.md](../recurring-defects.md).

# C07 · Port the caption model `mt/captions.py` to `mt_core::captions`, with goldens

## Why

**Request (verbatim):** Port mô hình phụ đề mt/captions.py sang crates/mt-core (module `captions`) với golden. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C07 và mục "Quy tắc chung"; mã F-30, F-31, F-32, F-40 (phần mô hình).
Phạm vi: `speaker_name`, `Line`, `Captions` (từng dòng, từng câu), `Paragraph`, `Paragraphs` (đoạn liền), nhận sự kiện theo kiểu của hợp đồng (C03).
Bằng chứng (golden): kịch bản sự kiện hư cấu đưa vào cả hai bản, sau mỗi sự kiện ghi `lines()`, phần đang nói, nhãn người nói. Phải có: bản dịch tới muộn, lời đã ở ngôn ngữ đích (`same`, `same_partial`), đổi người nói giữa câu, kết nối mới (`new_connection`), `clear`, nói dài không ngắt, hai chiều xen nhau. Các ca của `test_captions`, `test_caption_speakers`, `test_caption_paragraphs`, `test_caption_paragraphs_late_translation`, `test_live_caption_fillers` có mặt.
Lưu ý: module đọc đồng hồ ở 3 chỗ (Quy tắc chung 7); id phụ đề là một bộ đếm cho cả lần chạy app.
Ngoài phạm vi: cửa sổ nổi, `Typer`, bố cục (thuộc giao diện).

The caption model turns engine events into what the floating captions show: sentence pairs with a live line (`Captions`) and flowing paragraphs per turn (`Paragraphs`), each labelled with its speaker (F-30, F-31, F-32, F-40 model part, `meeting-translator-spec@5e57783:product/feature-inventory.md`). The Tauri UI will draw from the Rust model, so it must show exactly what `mt/captions.py` at tag `python-baseline-2026-12-03` shows (unchanged since). Evidence is parity tier 1 (`meeting-translator-spec@5e57783:architecture/parity.md`); rules from `meeting-translator-spec@5e57783:handoff/loi-rust.md` "Quy tắc chung".

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| `feed(&mut self, event: &Event, now: f64) -> bool` on both models, taking C03's `mt_core::events::Event`; events a model does not read return `false` and leave `updated` alone | String kinds and payloads; reading a clock inside | The request asks for the contract's types; rule 7 passes the clock in. The golden script fixes `mt.captions.time.monotonic` from outside the module |
| The clock: `mt/captions.py` reads `time.monotonic()` in two places (`Captions.feed`, `Paragraphs.feed`), both become `now`; the handoff's "3" counts the comment on `updated` | Looking for a third | Read from the code at the tag; the overlay's own reads (hide timer, deferred redraw) are UI |
| No caption id: `mt/captions.py` at the tag has no id or counter, so nothing is ported for the handoff's note on a run-wide id | Inventing one | Rule 1: behaviour comes from the code; the run-wide entry id is `mt/transcript.py`'s (C08) |
| The paragraph waiting for a late translation is held by its running number while kept and moved out when the deque of 8 drops it, so it keeps taking the translation as Python's object reference does; `paras()` and `waiting()` hand out copies | `Rc<RefCell<Paragraph>>` (makes the model `!Send`); a plain deque index (wrong after eviction) | An evicted waiting paragraph must still be compared and appended to; case `paragraph-waiting-evicted` |
| `lines(history: usize, partials: bool)`; `total(Stream::Src / Stream::Dst)`; `Captions::new(keep)` with `Default` = 12, `keep()` is Python's `pairs.maxlen` | Python's negative `history` (clamped to 0) and string stream names | Rust types make those inputs impossible instead of clamping them |
| `strip`, length and whitespace follow Python (`text::strip`, `chars().count()` for `MAX_CHARS`, `\x1C`–`\x1F` as whitespace); speakers seen are a `BTreeSet` (only its size is read) | Rust's `trim`, byte lengths, `HashSet` | `knowledge/gotchas/python-rust-text-parity.md`; case `python-whitespace` |
| Golden: 28 fictional scripts fed to `Captions` and `Paragraphs` of the listen and speak directions; each event goes in as its C03 log line, which the Rust test reads with `LogRecord::parse`. After every step the golden records, per model: the return of `feed`, `lines(keep)` with and without partials, `lines(0)` (what is being said), totals, `same_tail`, `hearing`, `empty`, `labelled`, `speaker`, `updated`; per paragraph and the waiting one: speaker, texts, done. Each line and paragraph also records `fillers::live` of its translation, which is what the overlay shows | Snapshots of a few chosen steps | Every step catches a divergence where it starts. About 540 KB of JSON |
| `tests/golden_test.py` reads the events and `live` texts of the five named Python tests with `ast` and checks each is in a script tagged for that test | A copied list | A case added to those tests then fails the check until the corpus has it |
| No new crate | | `serde_json` and `regex` are already dependencies of mt-core |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given `tests/golden/captions.json`, when `cargo test` runs, then `mt_core::captions::speaker_name` returns Python's label ("Nam 2", "Nữ 3", "Người 1") for every case.
- **AC-002** Given the recorded scripts, when `cargo test` feeds each event (read from its log line) to `Captions` and `Paragraphs` of its direction, or calls `new_connection` / `clear`, then after every step each model shows what Python's showed: lines with and without partials, the live line, speaker labels, totals, tails, flags, paragraphs, the waiting paragraph and `updated`.
- **AC-003** Given the corpus, when `python tests/golden_test.py` runs, then `tests/golden/captions.json` matches what `mt/captions.py` produces now, case by case.
- **AC-004** A drifted golden step is reported by its script id and step; a case missing from the corpus by its id.
- **AC-005** Regenerating under the recorded baseline label only adds cases; a moved output needs a new label; a script with no ops, an unknown kind, a payload of the wrong type, a bad direction or `keep`, or a repeated id is refused.
- **AC-006** The corpus has a late translation, `same` and `same_partial`, a speaker change mid-sentence, `new_connection`, `clear`, a long talk with no break (past `SentenceBuffer`'s 220 and `MAX_CHARS` 600), two directions interleaved, eviction (`keep` and the 8 paragraphs), Python-only whitespace, and every event and `live` text of `test_captions`, `test_caption_speakers`, `test_caption_paragraphs`, `test_caption_paragraphs_late_translation` and `test_live_caption_fillers`.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-core/tests/golden_captions.rs › speaker_name_matches_python_golden | `cargo test -p mt-core --test golden_captions speaker_name_matches_python_golden` |
| AC-002 | crates/mt-core/tests/golden_captions.rs › captions_and_paragraphs_match_python_golden | `cargo test -p mt-core --test golden_captions captions_and_paragraphs_match_python_golden` |
| AC-003 | tests/golden_test.py › test_captions_golden_matches_python | `python tests/golden_test.py` |
| AC-004 | tests/golden_test.py › test_captions_drifted_golden_names_the_case_and_step | `python tests/golden_test.py` |
| AC-005 | tests/golden_test.py › test_captions_regenerating_only_adds_cases, test_captions_bad_corpus_is_refused | `python tests/golden_test.py` |
| AC-006 | tests/golden_test.py › test_captions_corpus_covers_hard_cases_and_the_python_tests | `python tests/golden_test.py` |

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched and the Rust crate is not shipped
- [x] Screenshots of every window a UI change touches — n/a: no window changes (`mt/captions.py` is only read)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import or asset of the Python app changes; verify ran `build.bat` anyway and it passed
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `mt/captions.py`, `app.py`, `main.py` and every other file under `mt/` stay as they are (handoff rule 1).
- The recorded outputs of `text.json`, `fillers.json`, `events.json`, `pace.json` and `stretch.json` do not change.
- No new crate; corpus text is fictional (no real names or meeting content).

## Out of scope

- The floating window, `Typer`, layouts and drawing, the per-speaker gender map the overlay keeps (`CaptionOverlay.genders`): UI.
- Which event calls `new_connection` (the session and overlay decide; C35).

## Review

- **What fired and ran:** code review (the change exports `mt_core::captions`), built-in `code-review` at `high --max-findings all`, chosen without asking (low risk). Security and UI did not fire (risk low; no path in `areas.sensitive`; `mt/captions.py`, the only `areas.ui` path involved, is read, not changed).
- **Round 1: FAIL** (`.sdlc/.work/findings/2026-12-04-m-captions-port/code-reviewer-r1.md`), five findings, none high:
  - F1 (medium, bug): `Captions::lines(usize::MAX, _)` overflowed `history + 1` with nobody speaking. Fixed with `saturating_add`; test `crates/mt-core/tests/captions_history.rs › unbounded_history_with_nobody_speaking_returns_every_pair` failed first.
  - F2 (low, bug): the AC-006 reader missed events fed in a loop over constants (`for s in (...): c.feed("same", s)` in `test_captions`). F3 (low, bug): `live` texts were matched against all payloads joined, so a text could match across two ops. Both fixed in `caption_inputs` / `uncovered_texts`; `test_caption_inputs_reads_loops_and_checks_single_payloads` failed first.
  - F4, F5 (low, style): `///` on private items became `//`; comments no longer cite a change id.
- **Round 2: PASS** (`code-reviewer-r2.md`): F1–F3 gone; four low findings, none a bug, all tickets below.
- **Tickets:**
  - R2-F1/R2-F2: the AC-006 reader ignores `feed` calls with arguments it cannot resolve, and could take a non-fed constant tuple as an event (fails loud). Harden when a caption test is written another way.
  - R2-F3: `live` texts are checked as substrings of payloads; the fillers golden already records `live` of each exact text of `test_live_caption_fillers`.
  - R2-F4 (for the Tauri overlay): `Paragraphs::paras()` and `Captions::lines()` return copies; choose borrowing accessors if a per-word redraw makes the copies matter.
  - Handoff note: C07's "3 clock reads" and "run-wide caption id" do not match `mt/captions.py` at the tag (two reads, no id); see Decisions. The run-wide id belongs to `transcript` (C08).
- **Drift:** three deviations in the state file (two locked tests changed for F2, F3, F5 with a fresh red at Base; one new test file for F1).
- **Manual checks:** none for this change (no hardware, no window).
- **Golden:** `tests/golden/captions.json` is new (label `python-baseline-2026-12-03`, 28 scripts, 304 steps, about 540 KB); no other golden file changed.
- **Lessons filed:** None.

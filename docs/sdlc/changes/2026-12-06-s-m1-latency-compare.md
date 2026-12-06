# A2-7 · M1 latency compare: one command compares the Python and Rust speak logs

## Why

**Request (verbatim):** Thêm công cụ so độ trễ giữa hai log JSONL (bản Python và bản Rust) để mốc M1 chỉ còn là hai lệnh chạy và một lệnh so. Track đề xuất: S, chỉ thêm file dưới tools/ và test của nó.
Spec: meeting-translator-spec handoff/dot-a2.md, change A2-7; handoff/loi-rust.md mục M1.
Phạm vi: đọc hai log cùng một WAV đầu vào; với mỗi câu, đo khoảng từ lúc có lời nghe được tới `audio_start`; in bảng theo câu, trung vị, p90 và chênh lệch giữa hai bản; báo câu chỉ có ở một bản. Thêm vào docs một trang "Cách chạy M1": ba lệnh, WAV hư cấu nào, ước lượng số giây âm thanh gửi đi, kết quả ghi vào đâu.
Bằng chứng: test với hai log hư cấu có độ trễ biết trước; log thiếu sự kiện và log rỗng báo lỗi rõ.
Không bao giờ: gọi API; commit log hay WAV của lần chạy thật.
Ngoài phạm vi: chạy M1.

Milestone M1 compares the speak direction of `main.py` and `mt-cli` on the same WAV with a real Soniox key. The product lead runs it at the machine; this change makes it two runs and one compare, so the session spends its time listening, not counting timestamps by hand.

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| A sentence is a stretch of speech in the WAV (20 ms frames above -40 dBFS, split at 0.7 s of silence; both tunable) | Sentences from the logs' `src` text | The logs say when text was recognised, not when it was heard; only the WAV has the moment speech is audible. Both runs read the same WAV, so the sentences are the same for both |
| A sentence's latency is the first `audio_start` at or after its onset and before the next onset; the page asks for ~4 s pauses between sentences so that window holds the answer | Assigning each `audio_start` to the latest or earliest unanswered onset | One rule with no guessing; a voice later than the next sentence shows as "not answered" instead of a wrong number |
| p90 by nearest rank | Interpolated percentile | With 8 sentences an interpolated p90 is a value no sentence had |
| Log `t` and WAV time are compared as they are; the page names the connection time inside every latency as a limit | An offset flag | Neither log marks when streaming starts; the offset is constant within a run and visible as a near-constant difference column |
| Tests in `tests/app_test.py`, as `tools/usage_report.py`'s are | A new test file | The `test` command runs `app_test.py`; a new file would not run (config is not changed) |
| Output ASCII only (`-`, `n/a`) | `−`, `—` | Redirecting to a file on Windows uses cp1252, which has no `−` |
| The page is `docs/parity/m1.md`, in Vietnamese, with a fictional eight-sentence script read aloud and converted with ffmpeg | Windows TTS | This machine has no Vietnamese SAPI voice |

**Proposals not asked for:** None.

## Acceptance criteria

- **AC-001** Given a fictional WAV with four tones and two logs whose `audio_start` times give known latencies, the tool returns each sentence's latency per run, median and p90 per run and for the difference, the sentences only one run answered, and prints them as a table with exit 0.
- **AC-002** An empty log, a log with no `audio_start`, a broken line, a missing log and a silent WAV each end with exit 2 and a message naming the file and the problem, no traceback.
- **AC-003** `docs/parity/m1.md` gives the three commands, the fictional WAV, the seconds of audio sent and where results go; no log or WAV is committed.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | tests/app_test.py › test_m1_latency_compares_two_runs | `python -c "import sys; sys.path.insert(0, 'tests'); import app_test as t; t.test_m1_latency_compares_two_runs()"` |
| AC-002 | tests/app_test.py › test_m1_latency_refuses_unusable_logs | `python -c "import sys; sys.path.insert(0, 'tests'); import app_test as t; t.test_m1_latency_refuses_unusable_logs()"` |
| AC-003 | manual | A document: read `docs/parity/m1.md`; `git ls-files logs '*.wav' '*.jsonl'` lists nothing |

## Must never break

- The tool reads files only: no network, no API key.
- No product code changes (`main.py`, `mt/**`, `apps/**`, `crates/**`).

## Out of scope

- Running M1.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: a developer tool, no app behaviour changes; its page is `docs/parity/m1.md`
- [x] Screenshots of every window a UI change touches — n/a: no UI change
- [x] build.bat still builds when dependencies, imports or assets change — n/a: no dependency, import of the app or asset changes; `tools/m1_latency.py` uses the standard library only and is not packaged
- [x] User guide notes any new meeting data sent to a third party — n/a: the tool reads local files and sends nothing; the page states the audio M1 itself sends

## Review

No review ran: no trigger fired (risk low, no sensitive or UI path, no public surface).

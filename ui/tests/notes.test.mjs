// Acceptance tests for the notes window (docs/sdlc/changes/2026-12-10-m-notes-summary.md): AC-009, AC-010, AC-011.
// Run from the repo root: node --test ui/tests/notes.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  NOTE_BASE, isNote, lineAt, lineTexts, metaOf, parseSummary, readAsked, readEvent, readRefused, readSent, readStatus,
  saveLabel, saveFailed, noReads, copyText, caretLine, ticksFor,
} from '../src/engine/notes.ts'
import { decodeEnvelope } from '../src/engine/events.ts'

process.env.TZ = 'UTC'

// ---- AC-009: the AI's minutes as the approved card shows them

const MINUTES = `## Tóm tắt
- Bản dựng thử 2.4 đã qua kiểm thử hồi quy.
- Dự kiến phát hành **thứ Sáu**.

## Quyết định
Không có

## Việc cần làm
| Việc | Người phụ trách | Hạn |
|---|---|---|
| Sửa hai lỗi ở màn hình cài đặt | Nhóm giao diện | ? |
| Gửi lịch kiểm thử | Người 2 (có thể là Sarah) | thứ Sáu |
| Chuẩn bị ghi chú phát hành | ? | ? |

## Câu hỏi còn mở
- Có thử tiếng Hàn không?

## Điểm cần kiểm tra lại
- "phát hành" có thể là "phát sóng".`

test('the summary, the to-dos and the other sections', () => {
  const v = parseSummary(MINUTES)
  assert.deepEqual(v.summary, ['Bản dựng thử 2.4 đã qua kiểm thử hồi quy.', 'Dự kiến phát hành thứ Sáu.'])
  assert.deepEqual(v.todos, [
    { text: 'Sửa hai lỗi ở màn hình cài đặt', owner: 'Nhóm giao diện' },
    { text: 'Gửi lịch kiểm thử', owner: 'Người 2 (có thể là Sarah) · thứ Sáu' },
    { text: 'Chuẩn bị ghi chú phát hành', owner: null },
  ])
  assert.deepEqual(v.todoNotes, [])
  assert.deepEqual(v.others, [
    { title: 'Quyết định', items: ['Không có'] },
    { title: 'Câu hỏi còn mở', items: ['Có thử tiếng Hàn không?'] },
    { title: 'Điểm cần kiểm tra lại', items: ['"phát hành" có thể là "phát sóng".'] },
  ])
})

test('to-dos written as a list, numbered lists, a cut summary', () => {
  const v = parseSummary('## Tóm tắt\n1. Một\n2) Hai\n* Ba\n\n## Việc cần làm\n- Gọi khách\n\n_(Bản tóm tắt bị cắt vì quá dài.)_')
  assert.deepEqual(v.summary, ['Một', 'Hai', 'Ba'])
  assert.deepEqual(v.todos, [{ text: 'Gọi khách', owner: null }])
  assert.deepEqual(v.todoNotes, ['(Bản tóm tắt bị cắt vì quá dài.)'], 'text that is no to-do stays text')
  assert.deepEqual(v.others, [])
})

test('no heading at all: the whole text is the summary', () => {
  const v = parseSummary('Cuộc họp ngắn.\n- Chốt ngày.')
  assert.deepEqual(v.summary, ['Cuộc họp ngắn.', 'Chốt ngày.'])
  assert.deepEqual(v.todos, [])
  assert.deepEqual(v.others, [])
})

test('the line under the title: day, from–to, speakers', () => {
  const at = (iso) => Date.parse(iso) / 1000
  const now = new Date('2026-12-10T15:00:00Z')
  assert.equal(metaOf(at('2026-12-10T10:40:05Z'), at('2026-12-10T11:05:59Z'), 4, now), 'Hôm nay · 10:40–11:05 · 4 người nói')
  assert.equal(metaOf(at('2026-12-09T09:00:00Z'), at('2026-12-09T09:30:00Z'), 1, now), '09/12/2026 · 09:00–09:30 · 1 người nói')
})

// ---- AC-010: a note line read into the meeting

const ev = (kind, text, dir = 'speak') => decodeEnvelope({ dir, kind, track: 0, text })
const replayed = (n, id, text = 'Ask Morgan.') => ev('replayed', { token: [n, id, 'en'], text, lang: 'en' })
const failed = (n, id, error) => ev('replayed', { token: [n, id, 'en'], error })
const ID = NOTE_BASE + 1

test('note ids are told from the transcript rows', () => {
  assert.equal(isNote(ID), true)
  assert.equal(isNote(42), false)
})

test('busy, then speaking, then read', () => {
  let r = readAsked(noReads, '- Hỏi Morgan', 'en')
  const ask = r.cur.ask
  assert.deepEqual(readStatus(r.cur), { text: 'Đang chuẩn bị đọc vào cuộc họp…', error: false, busy: true })
  assert.equal(readAsked(r, '- Hỏi Morgan', 'en'), null, 'clicked again while on its way: nothing')
  r = readSent(r, ask, [1, ID, 'en'], 'Ask Morgan.')
  assert.deepEqual(readStatus(r.cur), { text: 'Đang đọc vào cuộc họp', error: false, busy: true })
  r = readEvent(r, replayed(1, ID))
  assert.deepEqual(readStatus(r.cur), { text: 'Đã đọc vào cuộc họp (EN): Ask Morgan.', error: false, busy: false })
  assert.equal(readEvent(r, failed(1, ID, 'late')), r, 'ended once')
  assert.notEqual(readAsked(r, '- Hỏi Morgan', 'en'), null, 'ended: it can be read again')
})

test('replayed before the command answered', () => {
  let r = readAsked(noReads, 'Một', 'en')
  r = readEvent(r, replayed(4, ID, 'One.'))
  r = readSent(r, r.cur.ask, [4, ID, 'en'], 'One.')
  assert.equal(r.cur.state, 'done')
  assert.equal(readStatus(r.cur).text, 'Đã đọc vào cuộc họp (EN): One.')
})

test('refused, and an older click answering late', () => {
  let r = readAsked(noReads, 'Một', 'en')
  const first = r.cur.ask
  r = readRefused(r, first, 'Bật đường Nói để phát vào cuộc họp')
  assert.deepEqual(readStatus(r.cur), { text: 'Không đọc được: Bật đường Nói để phát vào cuộc họp', error: true, busy: false })
  r = readAsked(r, 'Hai', 'en')
  const second = r.cur.ask
  const before = r
  assert.equal(readSent(r, first, [7, ID, 'en'], 'One.'), before, "an older click's answer is not this one's")
  assert.equal(readRefused(r, first, 'x'), before)
  r = readSent(r, second, [8, ID + 1, 'en'], 'Two.')
  assert.equal(readEvent(r, replayed(7, ID)).cur.state, 'speaking', "the older click's end is not this one's")
  assert.equal(readEvent(r, failed(8, ID + 1, 'AI không trả lời kịp.')).cur.text, 'AI không trả lời kịp.')
})

test("the transcript's rows are not the notes'", () => {
  let r = readAsked(noReads, 'Một', 'en')
  r = readEvent(r, replayed(1, 3))
  r = readSent(r, r.cur.ask, [2, ID, 'en'], 'One.')
  assert.equal(r.cur.state, 'speaking')
  assert.equal(readEvent(r, replayed(2, 3)).cur.state, 'speaking')
})

// ---- AC-011: the line under the mouse, what the save says

test('lines are what is between two Enters', () => {
  assert.deepEqual(lineTexts('Một\n\n- Hai rất dài\n'), ['Một', '', '- Hai rất dài', ''])
})

test('the line under the mouse and its row', () => {
  // three lines: the second wraps to two rows of 20 px
  const boxes = [{ top: 8, height: 20 }, { top: 28, height: 40 }, { top: 68, height: 20 }]
  assert.deepEqual(lineAt(boxes, 10, 20), { index: 0, rowTop: 8 })
  assert.deepEqual(lineAt(boxes, 50, 20), { index: 1, rowTop: 48 })
  assert.deepEqual(lineAt(boxes, 28, 20), { index: 1, rowTop: 28 })
  assert.equal(lineAt(boxes, 4, 20), null, 'in the padding')
  assert.equal(lineAt(boxes, 100, 20), null, 'below the text')
})

test('the save label', () => {
  assert.equal(saveLabel({ pending: false, saved: true, error: null }), 'Đã lưu')
  assert.equal(saveLabel({ pending: true, saved: true, error: null }), 'Đang lưu…')
  assert.equal(saveLabel({ pending: false, saved: false, error: null }), 'Đang lưu…')
  assert.equal(saveLabel({ pending: false, saved: false, error: 'Không lưu được ghi chú (x)' }), 'Chưa lưu được')
  // a file set aside when the window opened: nothing waits to be saved, the message says what happened
  assert.equal(saveLabel({ pending: false, saved: true, error: 'Không đọc được ghi chú (x)' }), 'Đã lưu')
})

test('the save label is red only when it says the notes were not saved', () => {
  assert.equal(saveFailed({ pending: false, saved: false, error: 'Không lưu được ghi chú (x)' }), true)
  assert.equal(saveFailed({ pending: true, saved: false, error: 'Không lưu được ghi chú (x)' }), false, 'Đang lưu…')
  assert.equal(saveFailed({ pending: false, saved: true, error: 'Không đọc được ghi chú (x)' }), false, 'Đã lưu')
  assert.equal(saveFailed({ pending: false, saved: true, error: null }), false)
})

test('the copied notes have no empty part', () => {
  assert.equal(copyText('Biên bản dịch họp', '', null, new Set(), ''), 'Biên bản dịch họp')
  assert.equal(copyText('T', '', null, new Set(), 'a'), 'T\n\nGhi chú\na')
})

test('the line under the caret, for the keyboard', () => {
  assert.equal(caretLine('ab\ncd\nef', 0), 0)
  assert.equal(caretLine('ab\ncd\nef', 3), 1)
  assert.equal(caretLine('ab\ncd\nef', 5), 1)
  assert.equal(caretLine('ab\ncd\nef', 8), 2)
})

test('ticked to-dos belong to the summary they were ticked on', () => {
  const a = parseSummary('## Việc cần làm\n- [ ] Một')
  const b = parseSummary('## Việc cần làm\n- [ ] Hai')
  const t = { of: a, done: new Set([0]) }
  assert.deepEqual([...ticksFor(t, a)], [0])
  assert.deepEqual([...ticksFor(t, b)], [], 'a new summary starts unticked')
  assert.deepEqual([...ticksFor(t, null)], [])
})

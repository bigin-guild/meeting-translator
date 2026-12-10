// Acceptance tests for the live transcript window (docs/sdlc/changes/2026-12-10-m-live-transcript.md): AC-012, AC-013,
// AC-014, AC-015. Run from the repo root: node --test ui/tests/lines.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  MAX_ROWS, again, apply, asked, copyText, empty, filterRows, liveRow, merge, onEvent, refused, rowView, sent,
  sessionView, readAsked,
} from '../src/engine/lines.ts'
import { decodeEnvelope } from '../src/engine/events.ts'

process.env.TZ = 'UTC'

const entry = (id, over = {}) => ({
  direction: 'listen', who: 'Người 2', speaker: '2', time: 1765360912 + id, src: `Line ${id}.`, dst: `Dòng ${id}.`,
  src_lang: 'en', dst_lang: 'vi', repaired: false, id, ...over,
})
const row = (seq, id, over) => ({ kind: 'row', seq, row: entry(id, over) })
const live = (seq, over = {}) => ({ kind: 'live', seq, line: { live: 'listen', who: 'Người 3', src: 'I will', dst: 'Mình sẽ', time: 1765360990, ...over } })
const ev = (kind, text, dir = 'speak') => decodeEnvelope({ dir, kind, track: 0, text })
const replayed = (n, id, text = 'We ship on Friday.') => ev('replayed', { token: [n, id, 'en'], text, lang: 'en' })
const failed = (n, id, error) => ev('replayed', { token: [n, id, 'en'], error })

test('rows arrive in order and a changed row replaces its own', () => {
  let v = empty
  v = apply(v, row(1, 1))
  v = apply(v, row(2, 2))
  v = apply(v, row(3, 1, { dst: 'Dòng một.' }))
  assert.deepEqual(v.rows.map((r) => [r.id, r.dst]), [[1, 'Dòng một.'], [2, 'Dòng 2.']])
  assert.equal(v.seq, 3)
  assert.equal(apply(v, row(2, 9)), v, 'an update older than the view is dropped')
})

test('500 rows at most (AC-013)', () => {
  let v = empty
  for (let i = 1; i <= MAX_ROWS + 7; i++) v = apply(v, row(i, i))
  assert.equal(MAX_ROWS, 500)
  assert.equal(v.rows.length, 500)
  assert.equal(v.rows[0].id, 8)
  const dropped = apply(v, row(600, 3, { dst: 'late' }))
  assert.equal(dropped.rows.length, 500)
  assert.ok(!dropped.rows.some((r) => r.id === 3), 'a row already dropped does not come back')
})

test('a late view merges with earlier updates (AC-013)', () => {
  // the window listened first: updates 5 and 6 came before the answer read at 5
  const view = { seq: 5, rows: [entry(1), entry(2)], live: [] }
  const v = merge(view, [row(5, 2), row(6, 3), live(7)])
  assert.deepEqual(v.rows.map((r) => r.id), [1, 2, 3])
  assert.equal(v.live.length, 1)
  assert.equal(v.seq, 7)
  const newer = merge({ seq: 9, rows: [entry(1), entry(2), entry(3)], live: [] }, [row(6, 3)])
  assert.equal(newer.seq, 9)
})

test('the line being said comes last, faint, without buttons (AC-012)', () => {
  let v = apply(empty, row(1, 1))
  v = apply(v, live(2))
  assert.equal(v.live.length, 1)
  const l = liveRow(v.live[0])
  assert.equal(l.text, 'Mình sẽ…')
  assert.equal(l.clock, '10:03:10')
  assert.equal(l.who, 'Người 3')
  assert.equal(l.dot, 3)
  assert.equal(l.faint, true)
  v = apply(v, live(3, { src: '', dst: '' }))
  assert.equal(v.live.length, 0, 'a written line leaves no line in progress')
  const speak = apply(v, live(4, { live: 'speak', who: 'Tôi', src: 'Tôi sẽ', dst: '' }))
  assert.equal(liveRow(speak.live[0]).text, 'Tôi sẽ…')
  assert.equal(liveRow(speak.live[0]).dot, 'self')
})

test('a row shows its translation over its original, its time and speaker', () => {
  const r = rowView(entry(1))
  assert.equal(r.clock, '10:01:53')
  assert.equal(r.text, 'Dòng 1.')
  assert.equal(r.source, 'Line 1.')
  assert.equal(r.who, 'Người 2')
  assert.equal(r.dot, 2)
  assert.equal(rowView(entry(2, { speaker: '8' })).dot, 2, 'six colours, then again')
  const same = rowView(entry(3, { dst: 'Line 3.' }))
  assert.equal(same.source, null, 'the same words once')
  const mine = rowView(entry(4, { direction: 'speak', who: 'Tôi', speaker: null }))
  assert.equal(mine.dot, 'self')
})

test('a replay: asked, sent, read (AC-014)', () => {
  let s = asked({}, 7, 'en')
  assert.equal(s[7].state, 'busy')
  s = sent(s, [1, 7, 'en'], 'We ship on Friday.')
  assert.equal(s[7].state, 'speaking')
  s = onEvent(s, replayed(1, 7))
  assert.equal(s[7].state, 'done')
  assert.equal(s[7].text, 'We ship on Friday.')
})

test("replayed before the command's answer is kept (AC-014)", () => {
  let s = asked({}, 7, 'en')
  s = onEvent(s, replayed(1, 7))
  s = sent(s, [1, 7, 'en'], 'We ship on Friday.')
  assert.equal(s[7].state, 'done', 'the late answer does not bring back "speaking"')
})

test('replayed after stopped is still shown (D1, AC-014)', () => {
  let s = asked({}, 7, 'en')
  s = sent(s, [1, 7, 'en'], 'We ship on Friday.')
  s = onEvent(s, ev('stopped', ''))
  assert.equal(s[7].state, 'speaking', 'stopped alone ends nothing')
  s = onEvent(s, failed(1, 7, 'Đường Nói chưa chạy'))
  assert.equal(s[7].state, 'error')
  assert.equal(s[7].text, 'Đường Nói chưa chạy')
})

test('a replayed for a line not asked from this window changes nothing (AC-014)', () => {
  const s = onEvent({}, replayed(1, 7))
  assert.deepEqual(s, {})
})

test('a second answer for the same request changes nothing (AC-014)', () => {
  let s = sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x')
  s = onEvent(s, replayed(1, 7))
  const after = onEvent(s, failed(1, 7, 'late'))
  assert.equal(after[7].state, 'done')
})

test("an older request's answer does not replace a newer one (AC-014)", () => {
  let s = sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x')
  s = onEvent(s, replayed(1, 7))
  s = sent(asked(s, 7, 'en'), [4, 7, 'en'], 'y')
  s = onEvent(s, failed(1, 7, 'stale'))
  assert.equal(s[7].state, 'speaking')
  assert.equal(s[7].n, 4)
})

test("a clicked-again row ignores the earlier request's late answer (AC-014)", () => {
  let s = asked({}, 7, 'en')
  s = onEvent(s, failed(1, 7, 'Đường Nói chưa chạy'))
  s = asked(s, 7, 'en')
  s = sent(s, [1, 7, 'en'], 'x')
  assert.equal(s[7].state, 'busy', 'the first request already ended')
  s = refused(s, 7, 'Bật đường Nói để phát vào cuộc họp')
  assert.equal(s[7].state, 'error', 'the new request ends')
})

test('a refused command is an error, and a second click while busy or reading does nothing (AC-014)', () => {
  const s = asked({}, 7, 'en')
  assert.equal(asked(s, 7, 'en'), null, 'busy')
  const speaking = sent(s, [1, 7, 'en'], 'x')
  assert.equal(asked(speaking, 7, 'en'), null, 'reading')
  const err = refused(s, 7, 'Bật đường Nói để phát vào cuộc họp')
  assert.equal(err[7].state, 'error')
  assert.equal(err[7].text, 'Bật đường Nói để phát vào cuộc họp')
  assert.notEqual(asked(err, 7, 'en'), null, 'after an error it can be asked again')
})

test("what a row says while it is read, after and on an error", () => {
  const busy = rowView(entry(7), asked({}, 7, 'en')[7])
  assert.equal(busy.replaying, false)
  assert.equal(busy.status?.text, 'Đang chuẩn bị đọc vào cuộc họp…')
  const reading = rowView(entry(7), sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x')[7])
  assert.equal(reading.replaying, true)
  assert.equal(reading.status?.text, 'Đang đọc vào cuộc họp')
  const done = rowView(entry(7), onEvent(sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x'), replayed(1, 7, 'We ship.'))[7])
  assert.equal(done.status?.text, 'Đã đọc vào cuộc họp (EN): We ship.')
  const err = rowView(entry(7), refused(asked({}, 7, 'en'), 7, 'AI lỗi')[7])
  assert.equal(err.status?.text, 'Không đọc được: AI lỗi')
  assert.equal(err.status?.error, true)
})

test('translated again: the AI text in place of the translation (AC-015)', () => {
  const busy = rowView(entry(7), null, again.busy())
  assert.equal(busy.text, 'Dòng 7.')
  assert.equal(busy.status?.text, 'Đang dịch lại bằng AI…')
  const done = rowView(entry(7), null, again.done('Dòng bảy.'))
  assert.equal(done.text, 'Dòng bảy.')
  const err = rowView(entry(7), null, again.error('Chưa có khoá AI nào'))
  assert.equal(err.text, 'Dòng 7.')
  assert.equal(err.status?.text, 'Không dịch lại được: Chưa có khoá AI nào')
})

test('translating again a row already read shows its progress and its error (AC-015)', () => {
  const read = onEvent(sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x'), replayed(1, 7, 'We ship.'))[7]
  assert.equal(rowView(entry(7), read, again.busy()).status?.text, 'Đang dịch lại bằng AI…')
  assert.equal(rowView(entry(7), read, again.error('AI lỗi')).status?.text, 'Không dịch lại được: AI lỗi')
  const failed = refused(asked({}, 7, 'en'), 7, 'Bật đường Nói')[7]
  assert.equal(rowView(entry(7), failed, again.busy()).status?.text, 'Đang dịch lại bằng AI…')
  const reading = sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x')[7]
  assert.equal(rowView(entry(7), reading, again.busy()).status?.text, 'Đang đọc vào cuộc họp', 'the reading shows first')
})

test('search and copy see the rows shown', () => {
  const rows = [entry(1), entry(2, { dst: 'Phát hành thứ Sáu.' }), entry(3, { who: 'Tôi', direction: 'speak' })]
  assert.deepEqual(filterRows(rows, '  thứ sáu ').map((r) => r.id), [2])
  assert.deepEqual(filterRows(rows, 'LINE 1').map((r) => r.id), [1])
  assert.deepEqual(filterRows(rows, 'tôi').map((r) => r.id), [3])
  assert.equal(filterRows(rows, '').length, 3)
  assert.equal(copyText([entry(1)]), '10:01:53 Người 2: Dòng 1.\nLine 1.')
  assert.equal(copyText([entry(1)], { 1: again.done('Dòng một.') }), '10:01:53 Người 2: Dòng một.\nLine 1.',
    'the translation shown')
})

test("the session as the window shows it, before and without the app's status", () => {
  const waiting = sessionView(null, false)
  assert.equal(waiting.startable, false, 'no Start before the status is known')
  assert.equal(waiting.listening, false)
  assert.equal(waiting.replayOff, 'Đang đọc trạng thái phiên…')
  const failed = sessionView(null, true)
  assert.equal(failed.startable, true, 'a status that never comes still leaves Start')
  assert.equal(failed.listening, false)
  assert.equal(failed.replayOff, 'Không đọc được trạng thái phiên')
  const idle = sessionView({ active: false, paused: false, replay_off: 'Bật đường Nói để phát vào cuộc họp', replay_lang: 'en' }, false)
  assert.deepEqual(idle, { startable: true, listening: false, replayOff: 'Bật đường Nói để phát vào cuộc họp', replayLang: 'en' })
  const paused = sessionView({ active: false, paused: true, replay_off: null, replay_lang: 'en' }, false)
  assert.deepEqual(paused, { startable: false, listening: false, replayOff: null, replayLang: 'en' })
  const on = sessionView({ active: true, paused: false, replay_off: null, replay_lang: 'ja' }, true)
  assert.deepEqual(on, { startable: false, listening: true, replayOff: null, replayLang: 'ja' })
})

test('reading a row whose translating again failed drops that error, so the reading shows (AC-015)', () => {
  const agains = { 7: again.error('AI lỗi'), 8: again.done('Dòng tám.'), 9: again.busy() }
  const left = readAsked(agains, 7)
  assert.equal(left[7], undefined)
  assert.deepEqual(left[8], again.done('Dòng tám.'), 'a done translation stays')
  assert.equal(readAsked(agains, 9), agains, 'nothing to drop: the same object')
  const read = onEvent(sent(asked({}, 7, 'en'), [1, 7, 'en'], 'x'), replayed(1, 7, 'We ship.'))[7]
  assert.equal(rowView(entry(7), read, left[7] ?? null).status?.text, 'Đã đọc vào cuộc họp (EN): We ship.')
})

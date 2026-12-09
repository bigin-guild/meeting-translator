// Acceptance tests for the caption overlay (docs/sdlc/changes/2026-12-09-m-captions-overlay.md): AC-010.
// Run from the repo root: node --test ui/tests/overlay.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { overlayLines, speakerClass } from '../src/engine/overlay.ts'

const row = (kind, text, over = {}) => ({ kind, text, block: 0, now: false, who: null, join: false, ...over })
const view = (layout, rows) => ({ dir: 'listen', layout, editing: false, font_px: 24, src_px: 17, opacity: 0.82, rows })
const kenji = { name: 'Người 2', color: 2 }

test('lines: the speaker on a row of its own above, older sentences dim, the newest bright (AC-010)', () => {
  const lines = overlayLines(view('lines', [
    row('dst', 'Còn hai lỗi nhỏ.', { who: kenji }),
    row('dst', 'Đồng ý.', { now: true }),
    row('tail', 'cảm ơn', { join: true }),
  ]))
  assert.deepEqual(lines, [
    { source: false, label: kenji, inline: false, parts: [{ text: 'Còn hai lỗi nhỏ.', tone: 'old' }] },
    { source: false, label: null, inline: false, parts: [{ text: 'Đồng ý.', tone: 'now' }, { text: ' cảm ơn', tone: 'partial' }] },
  ])
})

test('sentences: the original goes under its translation, the label stays on top (AC-010)', () => {
  const lines = overlayLines(view('sentences', [
    row('src', 'Agreed.', { who: kenji }),
    row('dst', 'Đồng ý.', { now: true }),
    row('src_live', 'Next', { block: 1 }),
  ]))
  assert.deepEqual(lines, [
    { source: false, label: kenji, inline: false, parts: [{ text: 'Đồng ý.', tone: 'now' }] },
    { source: true, label: null, inline: false, parts: [{ text: 'Agreed.', tone: 'source' }] },
    { source: true, label: null, inline: false, parts: [{ text: 'Next', tone: 'source' }] },
  ])
})

test('sentences: a translation of the next block with no original of its own stays with the original before it (AC-010)', () => {
  const lines = overlayLines(view('sentences', [
    row('src', 'Agreed. The caption needs one more round.', { who: kenji }),
    row('dst', 'Đồng ý.'),
    row('dst', 'Phụ đề cần thêm một vòng.', { block: 1, now: true }),
  ]))
  assert.deepEqual(lines, [
    { source: false, label: kenji, inline: false, parts: [{ text: 'Đồng ý.', tone: 'old' }] },
    { source: false, label: null, inline: false, parts: [{ text: 'Phụ đề cần thêm một vòng.', tone: 'now' }] },
    { source: true, label: null, inline: false, parts: [{ text: 'Agreed. The caption needs one more round.', tone: 'source' }] },
  ])
})

test('paragraph: the label starts the translation, not the original above it (AC-010)', () => {
  const lines = overlayLines(view('paragraph', [
    row('src', 'Agreed.', { who: kenji }),
    row('dst', 'Đồng ý.', { now: true }),
  ]))
  assert.deepEqual(lines, [
    { source: true, label: null, inline: true, parts: [{ text: 'Agreed.', tone: 'source' }] },
    { source: false, label: kenji, inline: true, parts: [{ text: 'Đồng ý.', tone: 'now' }] },
  ])
})

test('paragraph: each turn one paragraph, its label inline, a faint mark while the translation comes (AC-010)', () => {
  const lines = overlayLines(view('paragraph', [
    row('dst', 'Chào buổi sáng.', { who: { name: 'Người 1', color: 1 } }),
    row('dst', '', { block: 1, now: true, who: kenji }),
    row('tail', '…', { block: 1, join: true }),
  ]))
  assert.deepEqual(lines, [
    { source: false, label: { name: 'Người 1', color: 1 }, inline: true, parts: [{ text: 'Chào buổi sáng.', tone: 'old' }] },
    { source: false, label: kenji, inline: true, parts: [{ text: '…', tone: 'partial' }] },
  ])
})

test('six speaker colours, from the overlay tokens (AC-010)', () => {
  assert.deepEqual([1, 2, 3, 4, 5, 6].map(speakerClass),
    ['text-speaker-1', 'text-speaker-2', 'text-speaker-3', 'text-speaker-4', 'text-speaker-5', 'text-speaker-6'])
  assert.equal(speakerClass(0), 'text-speaker-1')
})

// Acceptance tests for the compact bar (docs/sdlc/changes/2026-12-09-m-compact-tray.md): AC-009.
// Run from the repo root: node --test ui/tests/compact.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { compactBar, liveControls, pairLabel } from '../src/engine/live.ts'

const dir = (over = {}) => ({
  enabled: true, src: 'en', dst: 'vi', source: 'system', device: '', mode: 'always', captions: true, voice: false,
  voice_out: 'CABLE Input', quick_langs: ['en', '', ''], ...over,
})
const config = (listen = {}, speak = {}) => ({
  listen: dir(listen), speak: dir({ enabled: false, src: 'vi', dst: 'en', ...speak }), ptt_label: 'Ctrl phải', profile: '',
})

test('language pairs as the approved bar writes them', () => {
  assert.equal(pairLabel('en', 'vi'), 'EN → VI')
  assert.equal(pairLabel('vi', 'en'), 'VI → EN')
  assert.equal(pairLabel('auto', 'vi'), 'Tự động → VI')
  const c = liveControls(config({ src: 'auto' }), null, null)
  assert.equal(c.listen.pair, 'Tự động → VI')
  assert.equal(c.speak.pair, 'VI → EN')
})

test('idle: Bắt đầu only', () => {
  const b = compactBar({ running: false, paused: false })
  assert.deepEqual(b, { live: false, pause: null })
})

test('running: the level, the timer, Tạm dừng and Dừng', () => {
  const b = compactBar({ running: true, paused: false })
  assert.deepEqual(b, { live: true, pause: { icon: 'pause', label: 'Tạm dừng' } })
})

test('paused: Tiếp tục beside Dừng (app.py CompactBar.update_state)', () => {
  const b = compactBar({ running: false, paused: true })
  assert.deepEqual(b, { live: true, pause: { icon: 'play', label: 'Tiếp tục' } })
})

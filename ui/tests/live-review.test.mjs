// The main window's session: the order of statuses and both silence hints (docs/sdlc/changes/2026-12-09-m-main-window-session.md).
// Run from the repo root: node --test ui/tests/live-review.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { liveView, newer } from '../src/engine/live.ts'

const status = (over = {}) => ({
  mode: 'replay', active: true, paused: false, listen: 'on', speak: 'on', elapsed_s: 0,
  error: null, no_audio: null, no_signal: null, note: null, seq: 0, ...over,
})

test("a command's answer overtaken by a newer event is not shown", () => {
  assert.equal(newer(null, status({ seq: 3 })), true)
  assert.equal(newer(status({ seq: 4 }), status({ seq: 3 })), false)
  assert.equal(newer(status({ seq: 4 }), status({ seq: 4 })), true, 'an answer carries the last number sent')
  assert.equal(newer(status({ seq: 4 }), status({ seq: 5 })), true)
})

test('both cards show their silence hint at once', () => {
  const view = liveView(status({
    no_audio: { kind: 'no_audio', dir: 'listen', text: 'Teams chưa phát…' },
    no_signal: { kind: 'no_audio', dir: 'speak', text: 'Micro chưa có tín hiệu…' },
  }), 0)
  assert.equal(view.noAudio, true)
  assert.equal(view.noAudioText, 'Teams chưa phát…')
  assert.equal(view.speakNoAudio, 'Micro chưa có tín hiệu…')
})

// The engine window says why it cannot start (the real mode, a replay that failed) instead of only logging it.
// Run from the repo root: node --test ui/tests/engine-review.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { engineNote } from '../src/engine/session.ts'

test('a replay that cannot start, or the real mode, is said in the window', () => {
  const failed = 'D:\\logs\\x.jsonl, dòng 3: not a log line'
  assert.equal(engineNote('replay', failed), failed)
  assert.equal(engineNote('real', failed), failed, 'an error wins')
  assert.match(engineNote('real', null), /--engine replay/)
  assert.equal(engineNote('replay', null), null)
  assert.equal(engineNote(null, null), null, 'nothing while the status is on its way')
})

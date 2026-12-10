// Review round 1 of the key fields (docs/sdlc/changes/2026-12-09-m-key-entry.md, AC-010): an answer belongs to the
// key that was checked, and an accepted key says so.
// Run from the repo root: node --test ui/tests/keys-review.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SONIOX, aiService, answered, checking, emptyField, help, stepDone, typed } from '../src/engine/keys.ts'

test('nothing typed while a key is being checked: its answer cannot land on another key', () => {
  const f = checking(typed(emptyField(), 'bad-first'))
  assert.equal(typed(f, 'second').draft, 'bad-first')
  assert.equal(typed(f, 'second').phase, 'checking')
  const after = answered(typed(f, 'second'), { name: 'SONIOX_API_KEY', present: false, checked: 'rejected' })
  assert.equal(after.draft, 'bad-first')
})

test('an accepted AI key says it was saved', () => {
  const f = answered(checking(typed(emptyField(), 'k')), { name: 'OPENAI_API_KEY', present: true, checked: 'valid' })
  assert.deepEqual(help(f, aiService({ id: 'openai', name: 'OpenAI (GPT)' })), {
    text: 'Đã kiểm tra và lưu key vào Windows Credential Manager.', error: false,
  })
  // Soniox's own help already says where its key is kept, and its badge turns "Hợp lệ"
  assert.deepEqual(help(f, SONIOX), { text: 'Key được lưu trong Windows Credential Manager, không lưu vào tệp.', error: false })
})

test('the first run\'s key step is done by a key saved and checked in this run, wherever it was typed', () => {
  assert.equal(stepDone(emptyField(), undefined), false)
  assert.equal(stepDone(emptyField(), { name: 'SONIOX_API_KEY', present: true, checked: null }), false)
  assert.equal(stepDone(emptyField(), { name: 'SONIOX_API_KEY', present: true, checked: 'valid' }), true)
  assert.equal(stepDone({ draft: '', phase: 'valid', error: null }, undefined), true)
})

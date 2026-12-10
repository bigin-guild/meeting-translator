// Acceptance tests for the key entry (docs/sdlc/changes/2026-12-09-m-key-entry.md): AC-010.
// Run from the repo root: node --test ui/tests/keys.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  MASK, SONIOX, aiService, answered, cableView, checking, emptyField, failed, help, keyOf, placeholder, sonioxBadge, typed,
} from '../src/engine/keys.ts'

const CANARY = 'CANARY-k3y-9QzX'

test('key field state: a saved key leaves nothing of itself behind (AC-010)', () => {
  let f = typed(emptyField(), CANARY)
  assert.equal(f.draft, CANARY)
  f = checking(f)
  assert.equal(f.phase, 'checking')
  f = answered(f, { name: 'SONIOX_API_KEY', present: true, checked: 'valid' })
  assert.equal(f.phase, 'valid')
  assert.equal(f.draft, '')
  assert.ok(!JSON.stringify(f).includes(CANARY), JSON.stringify(f))
  assert.deepEqual(help(f, SONIOX), { text: 'Key được lưu trong Windows Credential Manager, không lưu vào tệp.', error: false })
})

test('key field state: a rejected key stays to be corrected, with the design\'s help (AC-010)', () => {
  const f = answered(checking(typed(emptyField(), 'not-a-real-key-000000')), { name: 'SONIOX_API_KEY', present: false, checked: 'rejected' })
  assert.equal(f.phase, 'rejected')
  assert.equal(f.draft, 'not-a-real-key-000000')
  assert.deepEqual(help(f, SONIOX), {
    text: 'Soniox không nhận key này. Kiểm tra key còn hạn trong console.soniox.com rồi dán lại.',
    error: true,
  })
  // typing again clears the verdict
  assert.equal(typed(f, 'x').phase, 'idle')
  const ai = aiService({ id: 'openai', name: 'OpenAI (GPT)' })
  assert.equal(ai.name, 'OPENAI_API_KEY')
  assert.deepEqual(help(f, ai), { text: 'OpenAI (GPT) không nhận key này. Kiểm tra key rồi dán lại.', error: true })
  assert.deepEqual(help(emptyField(), ai), {
    text: 'Không bắt buộc. Thiếu key thì các tính năng AI tắt, phần dịch vẫn chạy.', error: false,
  })
})

test('key field state: an error keeps the draft and shows the app\'s words (AC-010)', () => {
  const f = failed(checking(typed(emptyField(), 'abc')), 'Dán key trước khi kiểm tra.')
  assert.equal(f.phase, 'error')
  assert.equal(f.draft, 'abc')
  assert.deepEqual(help(f, SONIOX), { text: 'Dán key trước khi kiểm tra.', error: true })
})

test('a saved key is shown masked, never by any of its characters (AC-010)', () => {
  assert.equal(MASK, '••••••••••••')
  assert.equal([...MASK].length, 12)
  const view = { first_run: false, keys: [
    { name: 'SONIOX_API_KEY', present: true, checked: null },
    { name: 'OPENAI_API_KEY', present: false, checked: null },
  ] }
  assert.equal(placeholder(keyOf(view, 'SONIOX_API_KEY'), SONIOX), `${MASK} đã lưu`)
  assert.equal(placeholder(keyOf(view, 'OPENAI_API_KEY'), aiService({ id: 'openai', name: 'OpenAI (GPT)' })), 'Dán key của nhà cung cấp')
  assert.equal(placeholder(undefined, SONIOX), 'Dán key từ console.soniox.com')
})

test('the Soniox badge says what is known without asking the network (AC-010)', () => {
  assert.deepEqual(sonioxBadge({ name: 'SONIOX_API_KEY', present: true, checked: 'valid' }), { label: 'Hợp lệ', tone: 'success' })
  assert.deepEqual(sonioxBadge({ name: 'SONIOX_API_KEY', present: true, checked: null }), { label: 'Đã lưu', tone: 'outline' })
  assert.deepEqual(sonioxBadge({ name: 'SONIOX_API_KEY', present: false, checked: null }), { label: 'Chưa có', tone: 'missing' })
  assert.deepEqual(sonioxBadge(undefined), { label: 'Chưa có', tone: 'missing' })
})

test('the cable step reads the device names as the design words them (AC-010)', () => {
  assert.deepEqual(cableView(null), { label: 'Chưa kiểm tra', found: false, text: 'Cần cho chiều Nói. Chỉ nghe và xem phụ đề thì có thể bỏ qua.', retry: false })
  assert.deepEqual(
    cableView({ state: 'found', play: 'CABLE Input (VB-Audio Virtual Cable)', record: 'CABLE Output (VB-Audio Virtual Cable)' }),
    { label: 'Đã tìm thấy', found: true, text: 'CABLE Input và CABLE Output có sẵn. Trong Teams hoặc Zoom, chọn CABLE Output làm micro.', retry: false },
  )
  const missing = cableView({ state: 'missing' })
  assert.equal(missing.label, 'Chưa có')
  assert.equal(missing.retry, true)
  assert.match(missing.text, /vb-audio\.com\/Cable/)
  const error = cableView({ state: 'error', message: 'Không đọc được danh sách thiết bị âm thanh.' })
  assert.equal(error.text, 'Không đọc được danh sách thiết bị âm thanh.')
  assert.equal(error.retry, true)
})

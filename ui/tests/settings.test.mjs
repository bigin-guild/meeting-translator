// Acceptance tests for the settings window (docs/sdlc/changes/2026-12-09-m-settings-window.md): AC-009.
// Run from the repo root: node --test ui/tests/settings.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { hotkeyPress, keysOf, outputChoices, profileDetail } from '../src/engine/settings.ts'

const key = (keyCode, mods = {}) => ({ keyCode, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods })

test('a key pressed becomes (mods, vk) as winutil.hotkey_spec takes them (AC-009)', () => {
  assert.deepEqual(hotkeyPress(key(0x52, { ctrlKey: true, altKey: true })), { kind: 'send', mods: 3, vk: 0x52 })
  assert.deepEqual(hotkeyPress(key(0x77, { shiftKey: true })), { kind: 'send', mods: 4, vk: 0x77 })
  assert.deepEqual(hotkeyPress(key(0x31, { metaKey: true, ctrlKey: true })), { kind: 'send', mods: 10, vk: 0x31 })
  for (const vk of [0x10, 0x11, 0x12, 0x5b, 0x5c]) {
    assert.deepEqual(hotkeyPress(key(vk, { ctrlKey: true })), { kind: 'wait' }, `modifier ${vk}`)
  }
  assert.deepEqual(hotkeyPress(key(0x1b)), { kind: 'cancel' })
  assert.deepEqual(hotkeyPress(key(0x1b, { ctrlKey: true })), { kind: 'send', mods: 2, vk: 0x1b })
  assert.deepEqual(hotkeyPress(key(0x2e)), { kind: 'send', mods: 0, vk: 0x2e })
  assert.deepEqual(hotkeyPress(key(0x08)), { kind: 'send', mods: 0, vk: 0x08 })
})

test('a hotkey spec is split into the keys shown (AC-009)', () => {
  assert.deepEqual(keysOf('Ctrl+Alt+S'), ['Ctrl', 'Alt', 'S'])
  assert.deepEqual(keysOf('F8'), ['F8'])
  assert.deepEqual(keysOf('Ctrl+Alt+Up / Down'), ['Ctrl', 'Alt', '↑ ↓'])
  assert.deepEqual(keysOf(''), [])
})

test('a profile is described by its directions and captions (AC-009)', () => {
  assert.equal(
    profileDetail({ listen: { enabled: true, src: 'en', dst: 'vi' }, speak: { enabled: false }, listen_overlay: { layout: 'lines' } }),
    'Nghe EN → VI · Nói tắt · Phụ đề từng dòng',
  )
  assert.equal(
    profileDetail({ listen: { enabled: true, src: 'auto', dst: 'vi' }, speak: { enabled: true, src: 'vi', dst: 'ja' }, listen_overlay: { layout: 'paragraph' } }),
    'Nghe tự nhận diện → VI · Nói VI → JA · Phụ đề chạy liên tục',
  )
  assert.equal(profileDetail({ listen: { enabled: false } }), 'Nghe tắt · Nói tắt · Phụ đề từng dòng')
  assert.equal(profileDetail('text'), 'Hồ sơ không đọc được')
})

test('the outputs offered: none, the default, then each device; a saved one unplugged is still shown (AC-009)', () => {
  const outs = [{ value: 'Loa (Fictional Audio)', label: 'Loa (Fictional Audio)' }]
  assert.deepEqual(outputChoices(outs, 'speakers'), {
    value: 'speakers',
    options: [
      { value: 'none', label: 'Không phát' },
      { value: 'speakers', label: 'Mặc định của Windows' },
      ...outs,
    ],
  })
  assert.equal(outputChoices(outs, '').value, 'speakers')
  assert.equal(outputChoices(outs, 'none').value, 'none')
  assert.equal(outputChoices(outs, 'loa (fictional').value, 'Loa (Fictional Audio)', 'best_match: a part of the name')
  const gone = outputChoices(outs, 'CABLE Input')
  assert.equal(gone.value, 'CABLE Input')
  assert.deepEqual(gone.options.at(-1), { value: 'CABLE Input', label: 'CABLE Input (chưa thấy)' })
})

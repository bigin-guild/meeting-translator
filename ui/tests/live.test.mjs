// Acceptance tests for the main window's session (docs/sdlc/changes/2026-12-09-m-main-window-session.md): AC-011.
// Run from the repo root: node --test ui/tests/live.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { changeOf, DEFAULT_MIC, liveControls, liveView } from '../src/engine/live.ts'

const status = (over = {}) => ({
  mode: 'real', active: false, paused: false, listen: 'off', speak: 'off', elapsed_s: 0,
  error: null, no_audio: null, no_signal: null, note: null, seq: 0, ...over,
})
const dir = (over = {}) => ({
  enabled: true, src: 'auto', dst: 'vi', source: 'system', device: '', mode: 'always', captions: true, voice: false,
  voice_out: 'CABLE Input', quick_langs: ['en', '', ''], ...over,
})
const config = (listen = {}, speak = {}) => ({
  listen: dir(listen), speak: dir({ enabled: false, src: 'vi', dst: 'en', ...speak }), ptt_label: 'Ctrl phải', profile: '',
})
const devices = {
  sources: [{ value: 'system', label: 'Toàn bộ âm thanh hệ thống' }, { value: 'app:ms-teams.exe', label: 'Ứng dụng: Microsoft Teams' }],
  mics: [{ value: '', label: 'Mặc định của Windows' }, { value: 'Micro A', label: 'Micro A' }],
  voice_out_found: true,
}

test('idle, running and the key refused are the approved three states (AC-011)', () => {
  const idle = liveView(status(), 0)
  assert.equal(idle.running, false)
  assert.equal(idle.keyRejected, false)
  assert.equal(idle.elapsed, '00:00:00')

  const running = liveView(status({ active: true, listen: 'on', speak: 'on', elapsed_s: 763 }), 1500)
  assert.equal(running.running, true)
  assert.equal(running.speakOn, true)
  assert.equal(running.elapsed, '00:12:44', 'the timer runs between two statuses')

  const key = liveView(status({ listen: 'error', error: { kind: 'key', dir: 'listen', text: 'Soniox STT 401' } }), 0)
  assert.equal(key.keyRejected, true)
  assert.equal(key.problem, null, 'the key has its own alert')
})

test('silence and the other errors show where the approved screens put them (AC-011)', () => {
  const quiet = liveView(status({ active: true, listen: 'on', no_audio: { kind: 'no_audio', dir: 'listen', text: 'Teams chưa phát…' } }), 0)
  assert.equal(quiet.noAudio, true)
  assert.equal(quiet.noAudioText, 'Teams chưa phát…')
  assert.equal(quiet.speakNoAudio, null)

  const lost = liveView(status({ active: true, error: { kind: 'connection', dir: 'speak', text: 'received 1006' } }), 0)
  assert.deepEqual(lost.problem, {
    title: 'Mất kết nối với dịch vụ dịch', text: 'Chiều Nói không nối được với Soniox.', detail: 'received 1006',
  }, "the engine's own words under a sentence of the window's")
  const other = liveView(status({ active: true, error: { kind: 'other', dir: 'speak', text: 'x' } }), 0)
  assert.equal(other.problem.title, 'Chiều Nói gặp lỗi')
  assert.equal(liveView(status({ paused: true, elapsed_s: 5 }), 9000).elapsed, '00:00:05', 'paused: the timer stops')
})

test('the cards show the session choices and what they do now (AC-011)', () => {
  const idle = liveControls(config({ source: 'app:ms-teams.exe' }), devices, status())
  assert.equal(idle.listen.source, 'app:ms-teams.exe')
  assert.equal(idle.listen.meterLabel, 'Chưa nghe')
  assert.equal(idle.speak.meterLabel, 'Đang tắt')
  assert.equal(idle.speak.mic, DEFAULT_MIC, 'Windows default mic under a value Radix accepts')
  assert.equal(idle.mics[0].value, DEFAULT_MIC)
  assert.deepEqual(idle.speakTargets, [{ value: 'en', label: '1 · English' }])
  assert.deepEqual(idle.speak.cable, { ready: true, label: 'CABLE Input sẵn sàng' })
  assert.equal(idle.fromLangs[0].label, 'Tự nhận diện')
  assert.equal(idle.toLangs.length, 10)
  assert.match(idle.idleHint, /Nghe đang bật, Nói đang tắt/)

  const on = liveControls(config({ source: 'app:ms-teams.exe' }, { enabled: true, mode: 'key' }), devices,
    status({ active: true, listen: 'on', speak: 'on' }))
  assert.equal(on.listen.meterLabel, 'Đang nghe Microsoft Teams')
  assert.equal(on.speak.meterLabel, 'Giữ Ctrl phải để dịch')
  const missing = liveControls(config(), { ...devices, voice_out_found: false }, null)
  assert.equal(missing.speak.cable.ready, false)
})

test('a pick goes to session_set as the command takes it (AC-011)', () => {
  assert.deepEqual(changeOf('speak', 'device', DEFAULT_MIC), { dir: 'speak', key: 'device', value: '' })
  assert.deepEqual(changeOf('listen', 'dst', 'ja'), { dir: 'listen', key: 'dst', value: 'ja' })
  assert.deepEqual(changeOf('listen', 'voice', true), { dir: 'listen', key: 'voice', value: true })
})

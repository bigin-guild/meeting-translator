// Acceptance tests for the desktop shell change (docs/sdlc/changes/2026-12-09-l-desktop-shell.md): AC-003, AC-009.
// Run from the repo root: node --test ui/tests/engine.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { decodeEnvelope } from '../src/engine/events.ts'
import { initialSession, mainView, reduce } from '../src/engine/session.ts'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const read = (p) => fs.readFileSync(path.join(ROOT, p), 'utf8')
const lines = (p) => read(p).split('\n').filter((l) => l.trim()).map((l) => JSON.parse(l))

test('decodes every bridge envelope field by field (AC-003)', () => {
  const logged = lines('apps/desktop/fixtures/contract.jsonl')
  const { envelopes } = JSON.parse(read('apps/desktop/fixtures/bridge-contract.json'))
  assert.equal(envelopes.length, logged.length + 4)
  envelopes.forEach((env, i) => {
    const ev = decodeEnvelope(env)
    assert.equal(ev.kind, env.kind)
    assert.equal(ev.dir, env.dir)
    assert.equal(ev.track, env.track)
    const want = i < logged.length ? logged[i].text : env.text
    if (i < logged.length) assert.equal(ev.kind, logged[i].kind)
    if (want !== null && typeof want === 'object' && !Array.isArray(want)) {
      assert.deepEqual(Object.keys(ev.text).sort(), Object.keys(want).sort(), env.kind)
      for (const key of Object.keys(want)) assert.deepEqual(ev.text[key], want[key], `${env.kind}.${key}`)
    } else {
      assert.deepEqual(ev.text, want, env.kind)
    }
  })
  const kinds = new Set(envelopes.map((e) => e.kind))
  assert.equal(kinds.size, 33, 'every kind but audio')
})

test('refuses envelopes that break the contract (AC-003)', () => {
  const ok = { dir: 'listen', kind: 'src', track: 0, text: 'hi' }
  assert.equal(decodeEnvelope(ok).text, 'hi')
  const bad = [
    [{ ...ok, kind: 'nope' }, /nope/],
    [{ ...ok, kind: 'audio' }, /audio/],
    [{ ...ok, dir: 'both' }, /src/],
    [{ ...ok, track: '0' }, /src/],
    [{ ...ok, text: 3 }, /src/],
    [{ dir: 'listen', kind: 'pause', track: 0, text: '12' }, /pause/],
    [{ dir: 'listen', kind: 'endpoint', track: 0, text: 'x' }, /endpoint/],
    [{ dir: 'listen', kind: 'target', track: 0, text: ['vi'] }, /target/],
    [{ dir: 'listen', kind: 'pitch', track: 0, text: { speaker: '1', hz: null, frames: 1, gender: null } }, /pitch/],
    [{ dir: 'listen', kind: 'pitch', track: 0, text: { speaker: '1', hz: null, frames: 1, gender: null, voice: null, extra: 1 } }, /pitch/],
    [{ dir: 'listen', kind: 'replayed', track: 0, text: { token: [1, 2], error: 'x' } }, /replayed/],
    [null, /envelope/],
  ]
  for (const [raw, msg] of bad) assert.throws(() => decodeEnvelope(raw), msg, JSON.stringify(raw))
})

test('the demo replay drives the main view from idle to running to stopped (AC-009)', () => {
  const tagged = (p, dir) => lines(p).map((r) => ({ t: r.t, env: { dir, kind: r.kind, track: 0, text: r.text } }))
  const all = [
    ...tagged('apps/desktop/replay/demo-listen.jsonl', 'listen'),
    ...tagged('apps/desktop/replay/demo-speak.jsonl', 'speak'),
  ].sort((a, b) => a.t - b.t)

  let s = initialSession
  const idle = mainView(s, 0)
  assert.equal(idle.running, false)
  assert.equal(idle.lastLine, null)

  let seenRunning = false
  let lastDst = null
  for (const { t, env } of all) {
    const ev = decodeEnvelope(env)
    s = reduce(s, ev, t * 1000)
    if (ev.dir === 'listen' && ev.kind === 'dst') lastDst = ev.text
    if (t > 40 && t < 41 && !seenRunning) {
      const v = mainView(s, t * 1000)
      assert.equal(v.running, true)
      assert.equal(v.speakOn, true)
      assert.match(v.elapsed, /^00:00:4[01]$/)
      assert.equal(v.lastLine.text, lastDst)
      assert.match(v.lastLine.name, /^Người nói [1-9]$/)
      assert.ok(v.lastLine.speaker >= 1 && v.lastLine.speaker <= 6)
      seenRunning = true
    }
  }
  assert.ok(seenRunning, 'a running moment')
  const end = mainView(s, 100_000)
  assert.equal(end.running, false)
  assert.equal(end.speakOn, false)
})

test('the design route still reads the mock (AC-009)', () => {
  const main = read('ui/src/screens/Main.tsx')
  assert.match(main, /from '@\/mock'/)
  assert.match(main, /export function MainScreen\(\{ state \}: \{ state: string \}\)/)
})

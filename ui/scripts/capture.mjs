// Captures the Token Playground and every key-screen state into the change's evidence folder.
// Usage (from ui/): node scripts/capture.mjs [playground|screens|all]   — builds first, serves dist with vite preview.
import { spawn, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from '@playwright/test'

const UI = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const OUT = path.resolve(UI, '..', '.sdlc', 'state', '2026-12-03-l-ui-v2-design', 'ui')
const PORT = 4791
const BASE = `http://localhost:${PORT}/`
const WINDOW = { 1280: 800, 960: 640 }

// Mirrors MATRIX in tests/design.test.mjs; that test checks every file below exists.
const SCREENS = {
  'first-run': { states: ['empty', 'key-invalid', 'ready'], widths: [1280, 960], themes: ['light', 'dark'] },
  main: { states: ['idle', 'running', 'error-no-audio', 'error-key'], widths: [1280, 960], themes: ['light', 'dark'] },
  settings: { states: ['devices', 'voices', 'captions', 'ai', 'hotkeys', 'profiles'], widths: [1280, 960], themes: ['light', 'dark'] },
  'captions-overlay': { states: ['line', 'running', 'sentence', 'edit-position'], widths: [1280], themes: ['dark'] },
  'live-transcript': { states: ['empty', 'live', 'replaying'], widths: [1280, 960], themes: ['light', 'dark'] },
  notes: { states: ['default'], widths: [1280, 960], themes: ['light', 'dark'] },
  'compact-bar': { states: ['idle', 'running'], widths: [1280], themes: ['dark'] },
}

const what = process.argv[2] ?? 'all'
const run = (cmd, args) => {
  const r = spawnSync(cmd, args, { cwd: UI, stdio: 'inherit', shell: true })
  if (r.status !== 0) process.exit(r.status ?? 1)
}

run('npm', ['run', 'build'])
fs.mkdirSync(OUT, { recursive: true })
const server = spawn('npx', ['vite', 'preview', '--port', String(PORT), '--strictPort'], { cwd: UI, shell: true })
let browser

async function waitForServer() {
  for (let i = 0; i < 50; i++) {
    try { if ((await fetch(BASE)).ok) return } catch { /* not up yet */ }
    await new Promise((r) => setTimeout(r, 200))
  }
  throw new Error(`vite preview did not start on ${BASE}`)
}

async function shot(query, file, viewport, fullPage) {
  const page = await browser.newPage({ viewport })
  await page.goto(`${BASE}?${query}`, { waitUntil: 'networkidle' })
  await page.evaluate(() => document.fonts.ready)
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)
  await page.screenshot({ path: path.join(OUT, file), fullPage })
  await page.close()
  return overflow ? `${file} (horizontal overflow)` : null
}

const problems = []
try {
  // The installed Edge avoids downloading Playwright's own Chromium.
  browser = await chromium.launch({ channel: 'msedge' })
  await waitForServer()
  if (what === 'playground' || what === 'all') {
    for (const w of [1440, 768]) for (const th of ['light', 'dark']) {
      problems.push(await shot(`screen=playground&theme=${th}`, `playground-tokens-${w}-${th}.png`, { width: w, height: 3900 }, true))
    }
  }
  if (what === 'screens' || what === 'all') {
    for (const [id, m] of Object.entries(SCREENS)) {
      for (const s of m.states) for (const w of m.widths) for (const th of m.themes) {
        problems.push(await shot(`screen=${id}&state=${s}&theme=${th}`, `${id}-${s}-${w}-${th}.png`, { width: w, height: WINDOW[w] }, false))
      }
    }
  }
} finally {
  await browser?.close()
  server.kill()
  if (process.platform === 'win32') spawnSync('taskkill', ['/pid', String(server.pid), '/T', '/F'], { stdio: 'ignore' })
}
const found = problems.filter(Boolean)
console.log(`screenshots in ${OUT}${found.length ? `\noverflow:\n${found.join('\n')}` : ''}`)

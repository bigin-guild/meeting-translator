// Acceptance tests for the UI v2 design change (docs/sdlc/changes/2026-12-03-l-ui-v2-design.md).
// Run from the repo root: node --test ui/tests/design.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const UI = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ROOT = path.resolve(UI, '..');
const SHOTS = path.join(ROOT, '.sdlc', 'state', '2026-12-03-l-ui-v2-design', 'ui');
// git may check text out with CRLF (core.autocrlf on Windows): the checks below match on LF
const read = (p) => fs.readFileSync(path.join(ROOT, p), 'utf8').replace(/\r\n/g, '\n');

export const SCREENS = ['first-run', 'main', 'settings', 'captions-overlay', 'live-transcript', 'notes', 'compact-bar'];

// screen -> { states, widths, themes }: the capture matrix the change's Decisions name.
export const MATRIX = {
  'first-run': { states: ['empty', 'key-invalid', 'ready'], widths: [1280, 960], themes: ['light', 'dark'] },
  main: { states: ['idle', 'running', 'error-no-audio', 'error-key'], widths: [1280, 960], themes: ['light', 'dark'] },
  settings: { states: ['devices', 'voices', 'captions', 'ai', 'hotkeys', 'profiles'], widths: [1280, 960], themes: ['light', 'dark'] },
  'captions-overlay': { states: ['line', 'running', 'sentence', 'edit-position'], widths: [1280], themes: ['dark'] },
  'live-transcript': { states: ['empty', 'live', 'replaying'], widths: [1280, 960], themes: ['light', 'dark'] },
  notes: { states: ['default'], widths: [1280, 960], themes: ['light', 'dark'] },
  'compact-bar': { states: ['idle', 'running'], widths: [1280], themes: ['dark'] },
};

const SHADCN_TOKENS = [
  'background', 'foreground', 'card', 'card-foreground', 'popover', 'popover-foreground',
  'primary', 'primary-foreground', 'secondary', 'secondary-foreground', 'muted', 'muted-foreground',
  'accent', 'accent-foreground', 'destructive', 'destructive-foreground', 'border', 'input', 'ring',
  'chart-1', 'chart-2', 'chart-3', 'chart-4', 'chart-5',
  'sidebar', 'sidebar-foreground', 'sidebar-primary', 'sidebar-primary-foreground',
  'sidebar-accent', 'sidebar-accent-foreground', 'sidebar-border', 'sidebar-ring',
];
const OVERLAY_TOKENS = [
  'caption-bg', 'caption-fg', 'caption-partial', 'caption-old', 'caption-source',
  'speaker-1', 'speaker-2', 'speaker-3', 'speaker-4', 'speaker-5', 'speaker-6',
];
const TEXT_PAIRS = [
  ['foreground', 'background'], ['muted-foreground', 'background'], ['card-foreground', 'card'],
  ['popover-foreground', 'popover'], ['primary-foreground', 'primary'], ['secondary-foreground', 'secondary'],
  ['muted-foreground', 'muted'], ['accent-foreground', 'accent'], ['destructive-foreground', 'destructive'],
  ['sidebar-foreground', 'sidebar'], ['sidebar-primary-foreground', 'sidebar-primary'],
  ['sidebar-accent-foreground', 'sidebar-accent'],
  ['caption-fg', 'caption-bg'], ['caption-partial', 'caption-bg'], ['caption-old', 'caption-bg'],
  ['caption-source', 'caption-bg'],
  ...[1, 2, 3, 4, 5, 6].map((i) => [`speaker-${i}`, 'caption-bg']),
];

// ---- token parsing -------------------------------------------------------------------------

function block(css, selector) {
  const re = new RegExp(`(^|\\n)\\s*${selector.replace('.', '\\.')}\\s*\\{([^}]*)\\}`);
  const m = css.match(re);
  return m ? m[2] : null;
}

function vars(body) {
  const out = {};
  for (const m of body.matchAll(/--([\w-]+)\s*:\s*([^;]+);/g)) out[m[1]] = m[2].trim();
  return out;
}

function resolve(name, scope, base) {
  let v = scope[name] ?? base[name];
  for (let i = 0; i < 10 && v && v.startsWith('var('); i++) {
    const ref = v.match(/var\(--([\w-]+)\)/)[1];
    v = scope[ref] ?? base[ref];
  }
  return v;
}

function srgbFromOklch(l, c, h) {
  const hr = (h * Math.PI) / 180;
  const a = c * Math.cos(hr), b = c * Math.sin(hr);
  const l_ = l + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = l - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = l - 0.0894841775 * a - 1.291485548 * b;
  const L = l_ ** 3, M = m_ ** 3, S = s_ ** 3;
  return [
    4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S,
    -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S,
    -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S,
  ].map((x) => Math.min(1, Math.max(0, x))); // linear sRGB, clipped
}

function linearRgb(value) {
  const v = value.trim().toLowerCase();
  let m = v.match(/^oklch\(\s*([\d.]+)(%?)\s+([\d.]+)\s+([\d.]+)(?:deg)?\s*(?:\/\s*[\d.%]+)?\s*\)$/);
  if (m) return srgbFromOklch(m[2] ? Number(m[1]) / 100 : Number(m[1]), Number(m[3]), Number(m[4]));
  m = v.match(/^#([0-9a-f]{6})$/);
  if (m) {
    return [0, 2, 4].map((i) => parseInt(m[1].slice(i, i + 2), 16) / 255)
      .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  }
  throw new Error(`unsupported colour: ${value}`);
}

function contrast(fg, bg) {
  const lum = (rgb) => 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
  const [a, b] = [lum(linearRgb(fg)), lum(linearRgb(bg))].sort((x, y) => y - x);
  return (a + 0.05) / (b + 0.05);
}

function themes() {
  const css = read('ui/src/styles/globals.css');
  const root = block(css, ':root');
  const dark = block(css, '.dark');
  assert.ok(root, ':root block missing in ui/src/styles/globals.css');
  assert.ok(dark, '.dark block missing in ui/src/styles/globals.css');
  const light = vars(root);
  return { light, dark: { ...light, ...vars(dark) }, darkOnly: vars(dark) };
}

// ---- tests ---------------------------------------------------------------------------------

test('research lists references for every key screen (AC-001)', () => {
  const doc = read('knowledge/design/research.md');
  const sections = doc.split(/\n## Screen: /).slice(1);
  const byId = Object.fromEntries(sections.map((s) => [s.split('\n')[0].trim(), s]));
  for (const id of SCREENS) {
    assert.ok(byId[id], `research.md has no "## Screen: ${id}" section`);
    const links = byId[id].match(/https:\/\/mobbin\.com\/\S+/g) || [];
    assert.ok(links.length >= 2, `${id}: ${links.length} Mobbin references, need at least 2`);
  }
  assert.match(doc, /\n## Shadcn Studio Pro\n[\s\S]*Theme:\s*\S+/, 'the chosen Shadcn Studio Pro theme is not named');
  assert.match(doc, /\n## Shadcn Studio Pro\n[\s\S]*Blocks:\s*\S+/, 'the chosen Shadcn Studio Pro blocks are not named');
});

test('shadcn ready: installed and configured in ui/ (AC-002)', () => {
  const cfg = JSON.parse(read('ui/components.json'));
  assert.ok(cfg.aliases?.ui || cfg.aliases?.components, 'components.json has no component alias');
  const pkg = JSON.parse(read('ui/package.json'));
  const deps = { ...pkg.dependencies, ...pkg.devDependencies };
  for (const d of ['react', 'react-dom', 'tailwindcss', 'clsx', 'tailwind-merge', 'class-variance-authority']) {
    assert.ok(deps[d], `ui/package.json lacks ${d}`);
  }
  assert.ok(Object.keys(deps).some((d) => d === 'radix-ui' || d.startsWith('@radix-ui/')), 'no Radix dependency');
  const dir = path.join(UI, 'src', 'components', 'ui');
  for (const c of ['button', 'card', 'input', 'select', 'switch', 'checkbox', 'badge', 'tabs', 'dialog',
    'dropdown-menu', 'slider', 'label', 'separator', 'tooltip', 'avatar', 'table']) {
    assert.ok(fs.existsSync(path.join(dir, `${c}.tsx`)), `component ${c} not installed in ui/src/components/ui`);
  }
});

test('tokens defined in light and dark (AC-003)', () => {
  const t = themes();
  for (const name of [...SHADCN_TOKENS, ...OVERLAY_TOKENS]) {
    assert.ok(t.light[name], `--${name} missing in :root`);
    assert.ok(t.darkOnly[name] || OVERLAY_TOKENS.includes(name), `--${name} missing in .dark`);
  }
  for (const name of OVERLAY_TOKENS) assert.ok(t.dark[name], `--${name} missing for dark`);
});

test('token pairs pass contrast in light and dark (AC-004)', () => {
  const t = themes();
  const fails = [];
  for (const [mode, scope] of [['light', t.light], ['dark', t.dark]]) {
    for (const [fg, bg] of TEXT_PAIRS) {
      const r = contrast(resolve(fg, scope, t.light), resolve(bg, scope, t.light));
      if (r < 4.5) fails.push(`${mode}: --${fg} on --${bg} = ${r.toFixed(2)}:1`);
    }
    const ring = contrast(resolve('ring', scope, t.light), resolve('background', scope, t.light));
    if (ring < 3) fails.push(`${mode}: --ring on --background = ${ring.toFixed(2)}:1`);
  }
  assert.deepEqual(fails, [], `pairs under WCAG AA:\n${fails.join('\n')}`);
});

test('ui builds with playground and screens (AC-005)', () => {
  const routes = read('ui/src/routes.tsx');
  for (const id of [...SCREENS, 'playground']) assert.match(routes, new RegExp(`['"]${id}['"]`), `no route for ${id}`);
  const r = spawnSync('npm', ['--prefix', UI, 'run', 'build'], { encoding: 'utf8', shell: true });
  assert.equal(r.status, 0, `build failed:\n${(r.stdout + r.stderr).slice(-2000)}`);
  assert.ok(fs.existsSync(path.join(UI, 'dist', 'index.html')), 'ui/dist/index.html not produced');
});

test('screenshots exist for every screen state (AC-007)', () => {
  const missing = [];
  for (const [id, m] of Object.entries(MATRIX)) {
    for (const s of m.states) for (const w of m.widths) for (const th of m.themes) {
      const f = `${id}-${s}-${w}-${th}.png`;
      if (!fs.existsSync(path.join(SHOTS, f))) missing.push(f);
    }
  }
  assert.deepEqual(missing, [], `missing screenshots in ${SHOTS}:\n${missing.join('\n')}`);
});

test('design system points at approved tokens (AC-009)', () => {
  const ds = read('docs/sdlc/design-system.md');
  for (const p of ['ui/src/styles/globals.css', 'ui/src/components/ui', 'knowledge/design/research.md',
    'knowledge/design/tokens/TOKENS-NOTES.md']) {
    assert.ok(ds.includes(p), `design-system.md does not point at ${p}`);
  }
  const index = read('knowledge/index.md');
  assert.ok(index.includes('design/research.md'), 'knowledge/index.md does not link design/research.md');
  assert.ok(index.includes('design/tokens/TOKENS-NOTES.md'), 'knowledge/index.md does not link TOKENS-NOTES.md');
  const notes = read('knowledge/design/tokens/TOKENS-NOTES.md');
  assert.match(notes, /Approved by:\s*\S+/, 'TOKENS-NOTES.md has no approver');
});

// Token parameters contract and validation (schemaVersion 1), the same contract as the design-prototype skill's
// token-parameters.mjs. Messages are Vietnamese because they show in the playground window.

export interface TokenBundle {
  schemaVersion: 1;
  source: {
    id: string;
    hashes: Record<string, string>;
  };
  tokens: {
    light: Record<string, string>;
    dark: Record<string, string>;
  };
}

function canonical(value: any): any {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((k) => [k, canonical(value[k])])
    );
  }
  return value;
}

/** The top-level rule bodies of a stylesheet, keyed by selector (nested blocks stay inside their parent's body). */
function topLevelBlocks(css: string): Map<string, string> {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const blocks = new Map<string, string>();
  let depth = 0;
  let start = 0;
  let selector = '';
  let last = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === '{') {
      if (depth === 0) {
        selector = text.slice(last, i).trim();
        start = i + 1;
      }
      depth++;
    } else if (ch === '}') {
      depth--;
      if (depth === 0) {
        blocks.set(selector, (blocks.get(selector) ?? '') + text.slice(start, i));
        last = i + 1;
      }
    } else if (ch === ';' && depth === 0) {
      last = i + 1;
    }
  }
  return blocks;
}

function customProperties(body = ''): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of body.matchAll(/(?:^|[;{\s])(--[\w-]+)\s*:\s*([^;{}]+);/g)) out[m[1]] = m[2].trim();
  return out;
}

/** FNV-1a: identifies the token file a bundle was made from, so a bundle from another version is refused. */
function fingerprint(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16).padStart(8, '0');
}

/** The editable token set as globals.css declares it now: light is @theme, @theme inline and :root; dark adds .dark. */
export function baselineFromCss(css: string, id: string): TokenBundle {
  const blocks = topLevelBlocks(css);
  const light = {
    ...customProperties(blocks.get('@theme')),
    ...customProperties(blocks.get('@theme inline')),
    ...customProperties(blocks.get(':root')),
  };
  return {
    schemaVersion: 1,
    source: { id, hashes: { 'src/styles/globals.css': fingerprint(css) } },
    tokens: { light, dark: { ...light, ...customProperties(blocks.get('.dark')) } },
  };
}

export function validateBundle(bundle: any, baseline: any = bundle): TokenBundle {
  if (!bundle || bundle.schemaVersion !== 1) {
    throw new Error('Phiên bản tệp token không được hỗ trợ (cần schemaVersion 1)');
  }
  if (!bundle.source?.id || !bundle.source?.hashes || !Object.keys(bundle.source.hashes).length) {
    throw new Error('Tệp thiếu nguồn gốc (source)');
  }
  if (JSON.stringify(canonical(bundle.source)) !== JSON.stringify(canonical(baseline.source))) {
    throw new Error('Tệp được tạo từ một phiên bản globals.css khác; xuất lại từ playground hiện tại');
  }
  if (!bundle.tokens || Object.keys(bundle.tokens).sort().join(',') !== 'dark,light') {
    throw new Error('Tệp cần đủ hai chế độ sáng và tối');
  }

  for (const mode of ['light', 'dark'] as const) {
    const values = bundle.tokens[mode];
    const expected = baseline.tokens?.[mode];
    if (!values || typeof values !== 'object' || Array.isArray(values) || !expected) {
      throw new Error('Chế độ token không hợp lệ');
    }
    if (Object.keys(values).sort().join(',') !== Object.keys(expected).sort().join(',')) {
      throw new Error('Danh sách token khác với bộ token đang có');
    }
    for (const [name, value] of Object.entries(values)) {
      if (!/^--[a-zA-Z][\w-]*$/.test(name)) {
        throw new Error(`Tên token không hợp lệ: ${name}`);
      }
      if (
        typeof value !== 'string' ||
        !value.trim() ||
        value.length > 500 ||
        /[;{}<>\r\n\x00-\x1f]|(?:url|image-set|image|cross-fade|src|paint|element|expression)\s*\(|(?:https?|data|file|blob):|!important|\/\*|\\|@/i.test(
          value
        )
      ) {
        throw new Error(`Giá trị token không hợp lệ: ${name}`);
      }
    }
  }

  return JSON.parse(JSON.stringify(bundle));
}

export function parseBundle(text: string, baseline: any): TokenBundle {
  const value = text.trim();
  const json = value.startsWith('{') ? value : value.match(/```json\s*\n([\s\S]*?)\n```/)?.[1];
  if (!json) {
    throw new Error('Cần tệp JSON, hoặc Markdown có một khối ```json');
  }
  let data: unknown;
  try {
    data = JSON.parse(json);
  } catch {
    throw new Error('Tệp không phải JSON hợp lệ');
  }
  return validateBundle(data, baseline);
}

export function toMarkdown(bundle: TokenBundle): string {
  validateBundle(bundle);
  return (
    '# Design token parameters · proposal\n\n' +
    'Source: ' +
    bundle.source.id +
    '\n\nApprove before applying to the design system.\n\n```json\n' +
    JSON.stringify(bundle, null, 2) +
    '\n```\n'
  );
}

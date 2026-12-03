import React, { useState, useEffect, useMemo, useRef } from 'react';
import globalsCss from '@/styles/globals.css?raw';
import { baselineFromCss, validateBundle, parseBundle, toMarkdown, type TokenBundle } from './token-parameters';
import { ThemeControls, type ThemeMode } from './controls/ThemeControls';
import { ShadcnPreview } from './preview/ShadcnPreview';
import { ContrastGrid } from './preview/ContrastGrid';
import { TypographyScale } from './preview/TypographyScale';

// Read from the token file itself, so the playground always starts from what globals.css declares now.
const baseline: TokenBundle = baselineFromCss(globalsCss, 'meeting-translator-ui');

function tokensToCssRules(selector: string, tokenMap: Record<string, string>, important = false): string {
  const entries = Object.entries(tokenMap)
    .filter(([_, v]) => Boolean(v))
    .map(([k, v]) => `  ${k}: ${v}${important ? ' !important' : ''};`)
    .join('\n');
  return `${selector} {\n${entries}\n}`;
}

function edited(tokenMap: Record<string, string>, base: Record<string, string>): Record<string, string> {
  return Object.fromEntries(Object.entries(tokenMap).filter(([k, v]) => v !== base[k]));
}

export function TokenPlayground() {
  const [tokens, setTokens] = useState<{ light: Record<string, string>; dark: Record<string, string> }>(() =>
    structuredClone(baseline.tokens)
  );

  const [mode, setMode] = useState<ThemeMode>(() => {
    if (typeof window !== 'undefined') {
      const q = new URLSearchParams(window.location.search).get('theme');
      if (q === 'dark' || q === 'light') return q;
      if (document.documentElement.classList.contains('dark')) return 'dark';
    }
    return 'light';
  });

  const [statusMessage, setStatusMessage] = useState<string>('Sẵn sàng điều chỉnh token.');
  const [activeTab, setActiveTab] = useState<'shadcn' | 'contrast'>('shadcn');

  const [cssModalOpen, setCssModalOpen] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // Only edited tokens are injected, so untouched ones keep globals.css's own rules (prefers-contrast included).
  useEffect(() => {
    let styleEl = document.getElementById('playground-token-overrides');
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.id = 'playground-token-overrides';
      document.head.appendChild(styleEl);
    }
    // A light edit lands in :root with !important, which would also win under .dark on the same element, so every
    // key edited in either theme is restated in .dark with its dark value.
    const lightEdits = edited(tokens.light, baseline.tokens.light);
    const darkKeys = new Set([...Object.keys(lightEdits), ...Object.keys(edited(tokens.dark, baseline.tokens.dark))]);
    const darkEdits = Object.fromEntries([...darkKeys].map((k) => [k, tokens.dark[k]]));
    styleEl.textContent = [
      tokensToCssRules(':root', lightEdits, true),
      tokensToCssRules('.dark', darkEdits, true),
    ].join('\n\n');

    // Side-by-side keeps the root light; its dark column carries the .dark class.
    const dark = mode === 'dark';
    document.documentElement.classList.toggle('dark', dark);
    document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
  }, [tokens, mode]);

  const activeThemeName: 'light' | 'dark' = mode === 'dark' ? 'dark' : 'light';
  const activeTokens = tokens[activeThemeName];
  const declaredTokens = baseline.tokens[activeThemeName];

  const handleTokenChange = (name: string, value: string) => {
    const nextTokens = structuredClone(tokens);
    nextTokens[activeThemeName][name] = value;

    try {
      validateBundle({ schemaVersion: 1, source: baseline.source, tokens: nextTokens }, baseline);
      setTokens(nextTokens);
      setStatusMessage(`Đã cập nhật ${name} = ${value}`);
    } catch (err: any) {
      setStatusMessage(`Lỗi giá trị token: ${err.message}`);
    }
  };

  const handleReset = () => {
    setTokens(structuredClone(baseline.tokens));
    setStatusMessage('Đã khôi phục về globals.css.');
  };

  const handleExportJson = () => {
    try {
      const bundle: TokenBundle = { schemaVersion: 1, source: baseline.source, tokens };
      validateBundle(bundle, baseline);
      downloadFile(JSON.stringify(bundle, null, 2) + '\n', 'token-parameters.json', 'application/json');
      setStatusMessage('Đã xuất token-parameters.json.');
    } catch (err: any) {
      setStatusMessage(`Lỗi xuất JSON: ${err.message}`);
    }
  };

  const handleExportMd = () => {
    try {
      const bundle: TokenBundle = { schemaVersion: 1, source: baseline.source, tokens };
      downloadFile(toMarkdown(bundle), 'token-parameters.md', 'text/markdown');
      setStatusMessage('Đã xuất token-parameters.md.');
    } catch (err: any) {
      setStatusMessage(`Lỗi xuất Markdown: ${err.message}`);
    }
  };

  const handleImportFile = async (event: React.ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    if (!file) return;

    try {
      const imported = parseBundle(await file.text(), baseline);
      setTokens(imported.tokens);
      setStatusMessage(`Đã nạp đề xuất từ ${file.name}.`);
    } catch (err: any) {
      setStatusMessage(`Lỗi nạp file: ${err.message}`);
    }
    event.target.value = '';
  };

  const handleCopyCss = async () => {
    try {
      await navigator.clipboard.writeText(generatedCssText);
      setStatusMessage('Đã sao chép CSS vào clipboard.');
      setCssModalOpen(false);
    } catch {
      setStatusMessage('Không sao chép được vào clipboard; hãy tải file tokens.css.');
    }
  };

  const generatedCssText = useMemo(() => {
    return `/* Design Tokens · Proposal */\n${tokensToCssRules(':root', tokens.light)}\n\n${tokensToCssRules('.dark', tokens.dark)}`;
  }, [tokens]);

  function downloadFile(content: string, filename: string, mime: string) {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }

  const tabClass = (on: boolean) =>
    `rounded-lg px-3 py-1.5 transition-all ${
      on ? 'bg-primary text-primary-foreground font-semibold shadow-sm' : 'bg-card text-muted-foreground hover:text-foreground border'
    }`;

  return (
    <div className="flex h-screen w-screen flex-col bg-background text-foreground antialiased overflow-hidden font-sans">
      <header className="flex h-14 shrink-0 items-center justify-between border-b px-4 bg-card/80 backdrop-blur z-20">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-2">
            <span className="h-6 w-6 rounded-md bg-primary flex items-center justify-center text-primary-foreground font-black text-xs">
              T
            </span>
            <h1 className="text-sm font-bold tracking-tight">Design Token Playground</h1>
          </div>
          <span className="rounded bg-muted px-2 py-0.5 text-[10px] font-mono text-muted-foreground border">
            {baseline.source.id}
          </span>
        </div>

        <div className="hidden md:flex items-center px-2">
          <output
            role="status"
            aria-live="polite"
            className="text-xs text-muted-foreground font-mono bg-muted/50 px-3 py-1 rounded-full border"
          >
            {statusMessage}
          </output>
        </div>

        <div className="flex items-center gap-1.5 text-xs">
          <button
            type="button"
            onClick={handleReset}
            className="rounded-md border bg-background px-2.5 py-1.5 font-medium hover:bg-muted transition-colors focus-visible:ring-2 focus-visible:ring-primary"
            title="Khôi phục về globals.css"
          >
            Khôi phục
          </button>

          <button
            type="button"
            onClick={() => setCssModalOpen(true)}
            className="rounded-md border bg-background px-2.5 py-1.5 font-medium hover:bg-muted transition-colors focus-visible:ring-2 focus-visible:ring-primary"
            title="Xem và sao chép CSS"
          >
            Xuất CSS
          </button>

          <button
            type="button"
            onClick={handleExportJson}
            className="rounded-md border bg-background px-2.5 py-1.5 font-medium hover:bg-muted transition-colors focus-visible:ring-2 focus-visible:ring-primary"
            title="Xuất JSON đề xuất (schemaVersion 1)"
          >
            Xuất JSON
          </button>

          <button
            type="button"
            onClick={handleExportMd}
            className="rounded-md border bg-background px-2.5 py-1.5 font-medium hover:bg-muted transition-colors focus-visible:ring-2 focus-visible:ring-primary"
            title="Xuất Markdown đề xuất"
          >
            Xuất MD
          </button>

          <label className="cursor-pointer rounded-md bg-primary text-primary-foreground px-2.5 py-1.5 font-medium hover:bg-primary/90 transition-colors focus-within:ring-2 focus-within:ring-primary">
            Nhập JSON/MD
            <input
              ref={fileInputRef}
              type="file"
              accept=".json,.md,application/json,text/markdown"
              onChange={handleImportFile}
              className="sr-only"
            />
          </label>
        </div>
      </header>

      <div className="flex flex-1 overflow-hidden">
        <ThemeControls
          mode={mode}
          onModeChange={setMode}
          activeTokens={activeTokens}
          declaredTokens={declaredTokens}
          onTokenChange={handleTokenChange}
          currentTheme={activeThemeName}
        />

        <main className="flex-1 overflow-y-auto p-6 bg-muted/20">
          <div className="max-w-6xl mx-auto space-y-6">
            <div className="flex items-center justify-between border-b pb-3">
              <div className="flex gap-2 text-xs font-medium">
                <button type="button" className={tabClass(activeTab === 'shadcn')} onClick={() => setActiveTab('shadcn')}>
                  shadcn/ui
                </button>
                <button type="button" className={tabClass(activeTab === 'contrast')} onClick={() => setActiveTab('contrast')}>
                  Tương phản & Kiểu chữ
                </button>
              </div>

              <div className="text-xs text-muted-foreground">
                Hiển thị: <span className="font-semibold capitalize">{mode}</span>
              </div>
            </div>

            {mode === 'side-by-side' ? (
              <div className="grid grid-cols-1 xl:grid-cols-2 gap-6">
                <div className="space-y-6 rounded-2xl border bg-background p-6 shadow-sm">
                  <div className="border-b pb-2 flex justify-between items-center">
                    <span className="font-bold text-sm">Chế độ sáng</span>
                  </div>
                  {activeTab === 'shadcn' && <ShadcnPreview />}
                  {activeTab === 'contrast' && (
                    <div className="space-y-6">
                      <ContrastGrid tokens={tokens.light} themeName="Light" />
                      <TypographyScale />
                    </div>
                  )}
                </div>

                <div
                  className="dark space-y-6 rounded-2xl border bg-background text-foreground p-6 shadow-sm"
                  style={{
                    backgroundColor: tokens.dark['--background'] || '#0a0a0a',
                    color: tokens.dark['--foreground'] || '#fafafa',
                  }}
                >
                  <div className="border-b pb-2 flex justify-between items-center">
                    <span className="font-bold text-sm">Chế độ tối</span>
                  </div>
                  {activeTab === 'shadcn' && <ShadcnPreview />}
                  {activeTab === 'contrast' && (
                    <div className="space-y-6">
                      <ContrastGrid tokens={tokens.dark} themeName="Dark" />
                      <TypographyScale />
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <div className="space-y-8">
                {activeTab === 'shadcn' && <ShadcnPreview />}
                {activeTab === 'contrast' && (
                  <div className="space-y-8">
                    <ContrastGrid tokens={activeTokens} themeName={activeThemeName.toUpperCase()} />
                    <TypographyScale />
                  </div>
                )}
              </div>
            )}
          </div>
        </main>
      </div>

      {cssModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
          <div className="w-full max-w-2xl rounded-xl border bg-card p-6 shadow-2xl space-y-4">
            <div className="flex items-center justify-between border-b pb-2">
              <h3 className="font-bold text-base">Xuất CSS custom properties (:root và .dark)</h3>
              <button
                type="button"
                onClick={() => setCssModalOpen(false)}
                aria-label="Đóng"
                className="text-muted-foreground hover:text-foreground text-sm font-bold"
              >
                ✕
              </button>
            </div>
            <textarea
              readOnly
              rows={12}
              aria-label="CSS đề xuất"
              className="w-full rounded-md border bg-muted p-3 font-mono text-xs text-foreground focus:outline-none"
              value={generatedCssText}
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={handleCopyCss}
                className="rounded-md bg-secondary text-secondary-foreground px-3 py-1.5 text-xs font-medium hover:bg-secondary/80"
              >
                Sao chép
              </button>
              <button
                type="button"
                onClick={() => {
                  downloadFile(generatedCssText, 'tokens.css', 'text/css');
                  setCssModalOpen(false);
                }}
                className="rounded-md bg-primary text-primary-foreground px-3 py-1.5 text-xs font-medium hover:bg-primary/90"
              >
                Tải file tokens.css
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default TokenPlayground;

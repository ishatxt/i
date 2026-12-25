/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import { useEffect, useMemo, useState } from 'react';
import { Check, Copy, Download, Moon, Play, Sparkles, Sun, Trash2 } from 'lucide-react';
import {
  compileAndRun,
  EXAMPLE_PROGRAMS,
  type CompileResult,
  type RunResult,
} from './compiler';
import { AstTree } from './components/AstTree';
import { AssistantView, type AssistantMessage } from './components/AssistantView';
import { CodeEditor } from './components/CodeEditor';
import { CodeViewer } from './components/CodeViewer';
import { CompilerSourceView } from './components/CompilerSourceView';
import { LanguageGuideView } from './components/LanguageGuideView';

type ViewId = 'playground' | 'source' | 'guide' | 'assistant';
type OutputTab = 'output' | 'llvm' | 'tokens' | 'ast' | 'symbols';

const STORAGE_CODE_KEY = 'i_studio_code_v1';
const STORAGE_THEME_KEY = 'i_studio_theme_v1';
const STORAGE_CHAT_KEY = 'i_studio_chat_v1';

function downloadText(content: string, filename: string) {
  const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

export default function App() {
  const [view, setView] = useState<ViewId>('playground');
  const [activeTab, setActiveTab] = useState<OutputTab>('output');
  const [selectedExample, setSelectedExample] = useState<string>('milestone2');
  const [copiedIr, setCopiedIr] = useState(false);
  const [pendingAssistantPrompt, setPendingAssistantPrompt] = useState<string | null>(null);

  const [darkMode, setDarkMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem(STORAGE_THEME_KEY) === 'dark';
    } catch {
      return false;
    }
  });

  const [code, setCode] = useState<string>(() => {
    try {
      const saved = localStorage.getItem(STORAGE_CODE_KEY);
      if (saved && saved.trim().length > 0) return saved;
    } catch {
      // ignore storage errors
    }
    return EXAMPLE_PROGRAMS[0].code;
  });

  const [messages, setMessages] = useState<AssistantMessage[]>(() => {
    try {
      const raw = localStorage.getItem(STORAGE_CHAT_KEY);
      if (raw) return JSON.parse(raw) as AssistantMessage[];
    } catch {
      // ignore storage errors
    }
    return [];
  });

  const [lastExecution, setLastExecution] = useState<{ compile: CompileResult; run: RunResult }>(() =>
    compileAndRun(code),
  );

  useEffect(() => {
    const root = document.documentElement;
    if (darkMode) root.classList.add('dark');
    else root.classList.remove('dark');
    try {
      localStorage.setItem(STORAGE_THEME_KEY, darkMode ? 'dark' : 'light');
    } catch {
      // ignore
    }
  }, [darkMode]);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_CODE_KEY, code);
    } catch {
      // ignore
    }
  }, [code]);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_CHAT_KEY, JSON.stringify(messages.slice(-40)));
    } catch {
      // ignore
    }
  }, [messages]);

  const handleRun = (sourceOverride?: string) => {
    const target = sourceOverride ?? code;
    const result = compileAndRun(target);
    setLastExecution(result);
    if (view !== 'playground') setView('playground');
  };

  const handleExampleChange = (id: string) => {
    const ex = EXAMPLE_PROGRAMS.find((e) => e.id === id);
    if (!ex) return;
    setSelectedExample(id);
    setCode(ex.code);
    setLastExecution(compileAndRun(ex.code));
  };

  const handleLoadFromGuide = (snippet: string) => {
    setCode(snippet + '\n');
    setSelectedExample('custom');
    setLastExecution(compileAndRun(snippet + '\n'));
    setActiveTab('output');
    setView('playground');
  };

  const handleCopyIr = async () => {
    if (!lastExecution.compile.llvmIr) return;
    try {
      await navigator.clipboard.writeText(lastExecution.compile.llvmIr);
      setCopiedIr(true);
      setTimeout(() => setCopiedIr(false), 1800);
    } catch {
      // ignore
    }
  };

  const handleExplainIr = () => {
    setPendingAssistantPrompt('Explain this generated LLVM IR line by line, focusing on opaque pointers (ptr), alloca/load/store, and what clang -O3 will optimize.');
    setView('assistant');
  };

  const { compile: compileResult, run: runResult } = lastExecution;
  const errorCount = compileResult.diagnostics.filter((d) => d.severity === 'error').length;
  const warningCount = compileResult.diagnostics.filter((d) => d.severity === 'warning').length;

  const diagnosticsText = useMemo(
    () =>
      compileResult.diagnostics
        .map((d) => `${d.severity.toUpperCase()} [line ${d.line}:${d.col}] ${d.message}`)
        .join('\n'),
    [compileResult.diagnostics],
  );

  const navItems: Array<{ id: ViewId; label: string }> = [
    { id: 'playground', label: 'Playground' },
    { id: 'source', label: 'Compiler Source' },
    { id: 'guide', label: 'Language Guide' },
    { id: 'assistant', label: 'Assistant' },
  ];

  const outputTabs: Array<{ id: OutputTab; label: string }> = [
    { id: 'output', label: 'Output' },
    { id: 'llvm', label: 'LLVM IR (.ll)' },
    { id: 'tokens', label: 'Tokens' },
    { id: 'ast', label: 'AST' },
    { id: 'symbols', label: 'Symbol Table' },
  ];

  return (
    <div className="min-h-screen h-full flex flex-col bg-[#f7f8fa] dark:bg-[#0f141b] text-slate-900 dark:text-slate-100">
      {/* Top Bar Contract: 3 zones separated by gap-8 */}
      <header className="sticky top-0 z-30 h-14 px-4 md:px-6 flex items-center justify-between gap-8 bg-white dark:bg-[#161c24] border-b border-slate-200 dark:border-slate-800 shrink-0">
        <button
          type="button"
          onClick={() => setView('playground')}
          className="text-lg font-semibold tracking-tight text-slate-900 dark:text-slate-100 whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-blue-600 rounded"
        >
          I Studio
        </button>

        <nav aria-label="Primary navigation" className="hidden md:flex items-center gap-6 text-sm font-medium text-slate-600 dark:text-slate-400">
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setView(item.id)}
              className={`py-1 border-b-2 transition-colors whitespace-nowrap shrink-0 ${
                view === item.id
                  ? 'border-blue-700 dark:border-blue-500 text-slate-900 dark:text-slate-100'
                  : 'border-transparent hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <button
          type="button"
          onClick={() => handleRun()}
          className="inline-flex items-center gap-2 px-4 py-1.5 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 dark:bg-blue-600 dark:hover:bg-blue-500 rounded-md transition-colors whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-600"
        >
          <Play className="w-3.5 h-3.5 fill-current" />
          Run Code
        </button>
      </header>

      {/* Mobile Navigation */}
      <nav
        aria-label="Mobile navigation"
        className="flex md:hidden items-center gap-1 overflow-x-auto px-3 py-1.5 bg-white dark:bg-[#161c24] border-b border-slate-200 dark:border-slate-800 shrink-0"
      >
        {navItems.map((item) => (
          <button
            key={item.id}
            type="button"
            onClick={() => setView(item.id)}
            className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 transition-colors ${
              view === item.id
                ? 'bg-slate-100 dark:bg-slate-800 text-slate-900 dark:text-slate-100'
                : 'text-slate-600 dark:text-slate-400'
            }`}
          >
            {item.label}
          </button>
        ))}
      </nav>

      {/* Main Content */}
      <main className="flex-1 flex flex-col min-h-0">
        {view === 'playground' && (
          <div className="flex flex-col flex-1 min-h-0">
            {/* Workspace Toolbar */}
            <div className="px-4 md:px-6 py-2.5 flex flex-wrap items-center justify-between gap-3 bg-[#f7f8fa] dark:bg-[#0f141b] border-b border-slate-200 dark:border-slate-800 shrink-0">
              <div className="flex flex-wrap items-center gap-3">
                <label htmlFor="example-select" className="text-xs font-medium text-slate-500 dark:text-slate-400">
                  Example
                </label>
                <select
                  id="example-select"
                  value={selectedExample}
                  onChange={(e) => handleExampleChange(e.target.value)}
                  className="text-xs font-medium bg-white dark:bg-[#161c24] text-slate-800 dark:text-slate-200 border border-slate-200 dark:border-slate-700 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-2 focus:ring-blue-600"
                >
                  {EXAMPLE_PROGRAMS.map((ex) => (
                    <option key={ex.id} value={ex.id}>
                      {ex.title} ({ex.filename})
                    </option>
                  ))}
                  {selectedExample === 'custom' && <option value="custom">Custom snippet</option>}
                </select>

                <span className="hidden sm:inline text-xs text-slate-500 dark:text-slate-400 tabular-nums">
                  {errorCount === 0 ? 'Compiled clean' : `${errorCount} error${errorCount > 1 ? 's' : ''}`}
                  {warningCount > 0 ? ` · ${warningCount} warning${warningCount > 1 ? 's' : ''}` : ''}
                  {' · '}
                  {compileResult.stats.irLines} IR lines
                  {' · '}
                  {compileResult.stats.symbols} symbols
                </span>
              </div>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => downloadText(code, 'program.i')}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-300 bg-white dark:bg-[#161c24] border border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800 rounded-md whitespace-nowrap"
                >
                  <Download className="w-3.5 h-3.5" />
                  .i
                </button>
                <button
                  type="button"
                  disabled={!compileResult.llvmIr}
                  onClick={() => downloadText(compileResult.llvmIr, 'program.ll')}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-300 bg-white dark:bg-[#161c24] border border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800 disabled:opacity-45 rounded-md whitespace-nowrap"
                >
                  <Download className="w-3.5 h-3.5" />
                  .ll
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setCode('');
                    setSelectedExample('custom');
                  }}
                  aria-label="Clear editor"
                  className="p-1.5 text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-100 rounded-md hover:bg-slate-200/60 dark:hover:bg-slate-800"
                >
                  <Trash2 className="w-4 h-4" />
                </button>
                <button
                  type="button"
                  onClick={() => setDarkMode((d) => !d)}
                  aria-label={darkMode ? 'Switch to light theme' : 'Switch to dark theme'}
                  className="p-1.5 text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-100 rounded-md hover:bg-slate-200/60 dark:hover:bg-slate-800"
                >
                  {darkMode ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
                </button>
              </div>
            </div>

            {/* Split Workbench */}
            <div className="grid grid-cols-1 lg:grid-cols-2 flex-1 min-h-0">
              {/* Left: Editor Pane */}
              <section className="flex flex-col min-w-0 min-h-[340px] lg:min-h-0 border-b lg:border-b-0 lg:border-r border-slate-200 dark:border-slate-800">
                <div className="px-4 py-2 flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-[#161c24] shrink-0">
                  <span className="text-xs font-medium text-slate-700 dark:text-slate-300 font-mono">
                    {EXAMPLE_PROGRAMS.find((e) => e.id === selectedExample)?.filename ?? 'program.i'}
                  </span>
                  <span className="text-xs text-slate-500 dark:text-slate-400">
                    Tab inserts 4 spaces · Ctrl/Cmd+Enter runs
                  </span>
                </div>

                <CodeEditor
                  value={code}
                  onChange={(next) => {
                    setCode(next);
                  }}
                  onRun={() => handleRun()}
                  diagnostics={compileResult.diagnostics}
                />

                {compileResult.diagnostics.length > 0 && (
                  <div
                    role="region"
                    aria-label="Compiler diagnostics"
                    className="border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-[#131820] max-h-40 overflow-y-auto code-scroll divide-y divide-slate-200 dark:divide-slate-800 shrink-0"
                  >
                    {compileResult.diagnostics.map((d, idx) => (
                      <div key={idx} className="px-4 py-2 text-xs flex flex-col gap-0.5">
                        <div className="flex items-center gap-2">
                          <span
                            className={`font-semibold uppercase tracking-wide text-[11px] ${
                              d.severity === 'error'
                                ? 'text-red-700 dark:text-red-400'
                                : 'text-amber-700 dark:text-amber-400'
                            }`}
                          >
                            {d.severity}
                          </span>
                          <span className="text-slate-500 dark:text-slate-400 font-mono tabular-nums">
                            {d.phase} · {d.line}:{d.col}
                          </span>
                        </div>
                        <p className="text-slate-800 dark:text-slate-200">{d.message}</p>
                        {d.hint && <p className="text-slate-500 dark:text-slate-400">Hint: {d.hint}</p>}
                      </div>
                    ))}
                  </div>
                )}
              </section>

              {/* Right: Inspector & Output Pane */}
              <section className="flex flex-col min-w-0 min-h-[340px] lg:min-h-0 bg-white dark:bg-[#161c24]">
                <div className="px-3 py-1.5 flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-[#161c24] shrink-0 overflow-x-auto">
                  <div role="tablist" aria-label="Compiler output views" className="flex items-center gap-1">
                    {outputTabs.map((tab) => (
                      <button
                        key={tab.id}
                        type="button"
                        role="tab"
                        aria-selected={activeTab === tab.id}
                        onClick={() => setActiveTab(tab.id)}
                        className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 ${
                          activeTab === tab.id
                            ? 'bg-slate-100 dark:bg-slate-800 text-slate-900 dark:text-slate-100'
                            : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-100'
                        }`}
                      >
                        {tab.label}
                      </button>
                    ))}
                  </div>

                  {activeTab === 'llvm' && compileResult.llvmIr && (
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        onClick={handleExplainIr}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 dark:text-blue-400 hover:bg-blue-50 dark:hover:bg-blue-950/40 rounded-md whitespace-nowrap"
                      >
                        <Sparkles className="w-3.5 h-3.5" />
                        Explain IR
                      </button>
                      <button
                        type="button"
                        onClick={handleCopyIr}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 rounded-md whitespace-nowrap"
                      >
                        {copiedIr ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                        {copiedIr ? 'Copied' : 'Copy'}
                      </button>
                    </div>
                  )}
                </div>

                {/* Output Tab */}
                {activeTab === 'output' && (
                  <div className="flex-1 flex flex-col min-h-0 overflow-y-auto code-scroll p-5 space-y-6">
                    <div className="space-y-2">
                      <div className="flex items-center justify-between text-xs text-slate-500 dark:text-slate-400">
                        <span className="font-medium text-slate-700 dark:text-slate-300">Program stdout</span>
                        <span className="font-mono tabular-nums">
                          exit {runResult.exitCode} · {runResult.steps} steps
                        </span>
                      </div>

                      <div
                        data-testid="program-output"
                        className={`rounded-lg border p-4 font-mono text-[13.5px] leading-relaxed min-h-[120px] whitespace-pre-wrap ${
                          runResult.exitCode === 0
                            ? 'bg-slate-50 dark:bg-[#11161d] border-slate-200 dark:border-slate-800 text-slate-900 dark:text-slate-100'
                            : 'bg-red-50/70 dark:bg-red-950/30 border-red-200 dark:border-red-900 text-red-800 dark:text-red-300'
                        }`}
                      >
                        {runResult.output.length > 0 ? runResult.output.join('\n') : runResult.exitCode === 0 ? '(no output)' : ''}
                        {runResult.error && (
                          <div className={runResult.output.length > 0 ? 'mt-3 pt-3 border-t border-red-200 dark:border-red-900 text-xs' : 'text-xs'}>
                            {runResult.error}
                          </div>
                        )}
                      </div>
                    </div>

                    <div className="space-y-2 border-t border-slate-200 dark:border-slate-800 pt-4">
                      <div className="text-xs font-medium text-slate-700 dark:text-slate-300">
                        Compile to native binary locally
                      </div>
                      <pre className="p-3 rounded-lg bg-slate-50 dark:bg-[#11161d] border border-slate-200 dark:border-slate-800 font-mono text-xs leading-6 text-slate-700 dark:text-slate-300 overflow-x-auto">
                        {`# Using the standalone Rust i-lang compiler\ni build program.i -o program\n\n# Or compile the exported .ll directly with clang\nclang -O3 program.ll -o program && ./program`}
                      </pre>
                    </div>
                  </div>
                )}

                {/* LLVM IR Tab */}
                {activeTab === 'llvm' && (
                  compileResult.llvmIr ? (
                    <CodeViewer code={compileResult.llvmIr} language="llvm" className="flex-1 min-h-0" />
                  ) : (
                    <div className="p-6 text-sm text-slate-500 dark:text-slate-400">
                      Fix the compiler errors in the editor to generate modern LLVM IR (.ll).
                    </div>
                  )
                )}

                {/* Tokens Tab */}
                {activeTab === 'tokens' && (
                  <div className="flex-1 min-h-0 overflow-auto code-scroll">
                    <table className="w-full text-left text-xs border-collapse font-mono tabular-nums">
                      <thead className="sticky top-0 bg-slate-50 dark:bg-[#131820] border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400 font-sans">
                        <tr>
                          <th className="py-2 px-4 text-right w-16">Line</th>
                          <th className="py-2 px-3 text-right w-16">Col</th>
                          <th className="py-2 px-3">Kind</th>
                          <th className="py-2 px-4">Lexeme</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
                        {compileResult.tokens
                          .filter((t) => t.kind !== 'EOF')
                          .map((tok, idx) => (
                            <tr key={idx} className="hover:bg-slate-50 dark:hover:bg-slate-800/30">
                              <td className="py-1.5 px-4 text-right text-slate-400">{tok.line}</td>
                              <td className="py-1.5 px-3 text-right text-slate-400">{tok.col}</td>
                              <td className="py-1.5 px-3 text-blue-700 dark:text-blue-400">{tok.kind}</td>
                              <td className="py-1.5 px-4 text-slate-800 dark:text-slate-200 whitespace-pre">
                                {tok.lexeme || '·'}
                              </td>
                            </tr>
                          ))}
                      </tbody>
                    </table>
                  </div>
                )}

                {/* AST Tab */}
                {activeTab === 'ast' && <AstTree ast={compileResult.ast} />}

                {/* Symbol Table Tab */}
                {activeTab === 'symbols' && (
                  <div className="flex-1 min-h-0 overflow-auto code-scroll">
                    {compileResult.symbols.length === 0 ? (
                      <div className="p-6 text-sm text-slate-500 dark:text-slate-400">
                        No variables or functions declared yet.
                      </div>
                    ) : (
                      <table className="w-full text-left text-xs border-collapse font-mono tabular-nums">
                        <thead className="sticky top-0 bg-slate-50 dark:bg-[#131820] border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400 font-sans">
                          <tr>
                            <th className="py-2 px-4">Name</th>
                            <th className="py-2 px-3">Scope</th>
                            <th className="py-2 px-3">I Type</th>
                            <th className="py-2 px-3">LLVM</th>
                            <th className="py-2 px-3">Origin</th>
                            <th className="py-2 px-4 text-right">Line</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
                          {compileResult.symbols.map((sym, idx) => (
                            <tr key={idx} className="hover:bg-slate-50 dark:hover:bg-slate-800/30">
                              <td className="py-2 px-4 text-slate-900 dark:text-slate-100 font-medium">{sym.name}</td>
                              <td className="py-2 px-3 text-slate-500 dark:text-slate-400">{sym.scope}</td>
                              <td className="py-2 px-3 text-teal-700 dark:text-teal-400">{sym.iType}</td>
                              <td className="py-2 px-3 text-blue-700 dark:text-blue-400">{sym.llvmType}</td>
                              <td className="py-2 px-3 font-sans text-slate-500 dark:text-slate-400">{sym.origin}</td>
                              <td className="py-2 px-4 text-right text-slate-400">{sym.line}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    )}
                  </div>
                )}
              </section>
            </div>
          </div>
        )}

        {view === 'source' && <CompilerSourceView />}
        {view === 'guide' && <LanguageGuideView onLoadExample={handleLoadFromGuide} />}
        {view === 'assistant' && (
          <AssistantView
            source={code}
            llvmIr={compileResult.llvmIr}
            diagnosticsText={diagnosticsText}
            messages={messages}
            onMessagesChange={setMessages}
            pendingPrompt={pendingAssistantPrompt}
            onClearPendingPrompt={() => setPendingAssistantPrompt(null)}
          />
        )}
      </main>
    </div>
  );
}

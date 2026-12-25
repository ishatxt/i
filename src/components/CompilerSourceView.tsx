import { useState } from 'react';
import { Check, Copy, Download, FileCode, FolderArchive } from 'lucide-react';
import { RUST_PROJECT_FILES } from '../data/rustProject';
import { buildZipArchive } from '../utils/zip';
import { CodeViewer } from './CodeViewer';

function triggerDownload(content: BlobPart, filename: string, mime: string) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

export function CompilerSourceView() {
  const [selectedPath, setSelectedPath] = useState<string>('src/codegen.rs');
  const [copied, setCopied] = useState(false);

  const activeFile = RUST_PROJECT_FILES.find((f) => f.path === selectedPath) ?? RUST_PROJECT_FILES[0];

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(activeFile.content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // clipboard blocked in restricted context
    }
  };

  const handleDownloadZip = () => {
    const archive = buildZipArchive(
      RUST_PROJECT_FILES.map((file) => ({
        name: `i-lang/${file.path}`,
        content: file.content,
      })),
    );
    const buffer = archive.buffer.slice(archive.byteOffset, archive.byteOffset + archive.byteLength) as ArrayBuffer;
    triggerDownload(buffer, 'i-lang-v0.1.zip', 'application/zip');
  };

  const handleDownloadFile = () => {
    const filename = activeFile.path.split('/').pop() ?? 'file.txt';
    triggerDownload(activeFile.content, filename, 'text/plain;charset=utf-8');
  };

  return (
    <div className="flex flex-col flex-1 min-h-0 max-w-[1440px] w-full mx-auto px-4 md:px-6 py-5 gap-4">
      <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-4">
        <div className="space-y-1">
          <h1 className="text-xl font-semibold tracking-tight text-slate-900 dark:text-slate-100">
            Rust Compiler Project (i-lang)
          </h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            Zero-dependency Rust 2021 crate emitting modern opaque-pointer LLVM IR (<code className="font-mono text-xs">ptr</code>) and invoking <code className="font-mono text-xs">clang -O3</code>.
          </p>
        </div>
        <button
          type="button"
          onClick={handleDownloadZip}
          className="inline-flex items-center justify-center gap-2 px-4 py-2 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 dark:bg-blue-600 dark:hover:bg-blue-500 rounded-md transition-colors whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-600"
        >
          <FolderArchive className="w-4 h-4" />
          Download i-lang.zip
        </button>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-[260px_1fr] flex-1 min-h-[520px] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden bg-white dark:bg-[#161c24]">
        {/* File Tree */}
        <aside className="border-b lg:border-b-0 lg:border-r border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-[#131820] flex flex-col">
          <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400">
            i-lang/ · {RUST_PROJECT_FILES.length} files
          </div>
          <nav aria-label="Rust project files" className="p-2 flex flex-col gap-0.5 overflow-y-auto code-scroll">
            {RUST_PROJECT_FILES.map((file) => {
              const isSelected = file.path === activeFile.path;
              return (
                <button
                  key={file.path}
                  type="button"
                  onClick={() => setSelectedPath(file.path)}
                  className={`flex items-center gap-2 px-3 py-2 text-left text-xs font-mono rounded-md transition-colors whitespace-nowrap ${
                    isSelected
                      ? 'bg-white dark:bg-slate-800 text-blue-700 dark:text-blue-400 font-medium border border-slate-200 dark:border-slate-700'
                      : 'text-slate-700 dark:text-slate-300 hover:bg-slate-200/50 dark:hover:bg-slate-800/50 border border-transparent'
                  }`}
                >
                  <FileCode className="w-3.5 h-3.5 shrink-0 opacity-70" />
                  <span className="truncate">{file.path}</span>
                </button>
              );
            })}
          </nav>
          <div className="mt-auto p-4 border-t border-slate-200 dark:border-slate-800 space-y-2">
            <div className="text-xs font-medium text-slate-700 dark:text-slate-300">Build locally</div>
            <pre className="text-[11px] leading-5 font-mono text-slate-600 dark:text-slate-400 whitespace-pre overflow-x-auto code-scroll pb-1">
              cargo build --release{'\n'}./target/release/i build examples/hello.i
            </pre>
            <p className="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
              Note: rustc/cargo and clang are not installed in this preview container; download the archive to compile native binaries locally.
            </p>
          </div>
        </aside>

        {/* Source Viewer */}
        <section className="flex flex-col min-w-0 min-h-0">
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-[#161c24]">
            <div className="min-w-0">
              <div className="text-sm font-mono font-medium text-slate-900 dark:text-slate-100 truncate">
                {activeFile.path}
              </div>
              <div className="text-xs text-slate-500 dark:text-slate-400 truncate">{activeFile.description}</div>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={handleCopy}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 bg-slate-100 dark:bg-slate-800 hover:bg-slate-200 dark:hover:bg-slate-700 rounded-md transition-colors whitespace-nowrap"
              >
                {copied ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                {copied ? 'Copied' : 'Copy'}
              </button>
              <button
                type="button"
                onClick={handleDownloadFile}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 bg-slate-100 dark:bg-slate-800 hover:bg-slate-200 dark:hover:bg-slate-700 rounded-md transition-colors whitespace-nowrap"
              >
                <Download className="w-3.5 h-3.5" />
                Download
              </button>
            </div>
          </div>

          <CodeViewer
            code={activeFile.content}
            language={activeFile.language}
            className="flex-1 min-h-0"
          />
        </section>
      </div>
    </div>
  );
}

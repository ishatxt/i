import { useMemo, useRef, type KeyboardEvent } from 'react';
import type { Diagnostic } from '../compiler';
import { highlightClass, highlightLine } from '../utils/highlight';

interface CodeEditorProps {
  value: string;
  onChange: (next: string) => void;
  onRun: () => void;
  diagnostics: Diagnostic[];
}

export function CodeEditor({ value, onChange, onRun, diagnostics }: CodeEditorProps) {
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const highlightRef = useRef<HTMLDivElement>(null);
  const gutterRef = useRef<HTMLDivElement>(null);

  const lines = useMemo(() => value.split('\n'), [value]);
  const errorLines = useMemo(() => {
    const map = new Map<number, 'error' | 'warning'>();
    for (const d of diagnostics) {
      if (d.severity === 'error') map.set(d.line, 'error');
      else if (!map.has(d.line)) map.set(d.line, 'warning');
    }
    return map;
  }, [diagnostics]);

  const syncScroll = () => {
    const ta = textareaRef.current;
    if (!ta) return;
    if (highlightRef.current) {
      highlightRef.current.scrollTop = ta.scrollTop;
      highlightRef.current.scrollLeft = ta.scrollLeft;
    }
    if (gutterRef.current) {
      gutterRef.current.scrollTop = ta.scrollTop;
    }
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
      onRun();
      return;
    }

    if (e.key === 'Tab') {
      e.preventDefault();
      const ta = e.currentTarget;
      const start = ta.selectionStart;
      const end = ta.selectionEnd;
      const next = `${value.slice(0, start)}    ${value.slice(end)}`;
      onChange(next);
      requestAnimationFrame(() => {
        ta.selectionStart = start + 4;
        ta.selectionEnd = start + 4;
      });
    }
  };

  return (
    <div className="relative flex flex-1 min-h-0 bg-white dark:bg-[#161c24] overflow-hidden">
      {/* Gutter */}
      <div
        ref={gutterRef}
        aria-hidden="true"
        className="w-12 shrink-0 overflow-hidden select-none bg-slate-50/70 dark:bg-[#131820] border-r border-slate-200 dark:border-slate-800 py-3"
      >
        {lines.map((_, idx) => {
          const lineNum = idx + 1;
          const status = errorLines.get(lineNum);
          return (
            <div
              key={lineNum}
              className={`editor-layer pr-3 text-right tabular-nums ${
                status === 'error'
                  ? 'text-red-600 dark:text-red-400 font-semibold'
                  : status === 'warning'
                    ? 'text-amber-600 dark:text-amber-400'
                    : 'text-slate-400 dark:text-slate-500'
              }`}
            >
              {lineNum}
            </div>
          );
        })}
      </div>

      {/* Synced highlight backdrop + accessible textarea */}
      <div className="relative flex-1 min-w-0 min-h-0">
        <div
          ref={highlightRef}
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 overflow-hidden py-3 px-4"
        >
          {lines.map((line, idx) => {
            const segments = highlightLine(line, 'i');
            const status = errorLines.get(idx + 1);
            return (
              <div
                key={idx}
                className={`editor-layer whitespace-pre ${
                  status === 'error'
                    ? 'bg-red-50/80 dark:bg-red-950/30 -mx-4 px-4'
                    : status === 'warning'
                      ? 'bg-amber-50/70 dark:bg-amber-950/25 -mx-4 px-4'
                      : ''
                }`}
              >
                {segments.length === 0 || (segments.length === 1 && segments[0].text === '')
                  ? ' '
                  : segments.map((seg, sIdx) => (
                      <span key={sIdx} className={highlightClass(seg.kind)}>
                        {seg.text}
                      </span>
                    ))}
              </div>
            );
          })}
        </div>

        <textarea
          ref={textareaRef}
          aria-label="I source code editor"
          data-testid="i-code-editor"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onScroll={syncScroll}
          onKeyDown={handleKeyDown}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          autoComplete="off"
          className="editor-layer code-scroll relative z-10 w-full h-full resize-none bg-transparent text-transparent caret-slate-900 dark:caret-slate-100 py-3 px-4 outline-none overflow-auto selection:bg-blue-200/70 dark:selection:bg-blue-800/50"
        />
      </div>
    </div>
  );
}

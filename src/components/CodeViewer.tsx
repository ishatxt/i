import { highlightClass, highlightLine } from '../utils/highlight';

interface CodeViewerProps {
  code: string;
  language: 'i' | 'llvm' | 'rust' | 'toml' | 'markdown' | 'yaml';
  className?: string;
}

export function CodeViewer({ code, language, className = '' }: CodeViewerProps) {
  const lines = code.replace(/\n$/, '').split('\n');

  return (
    <div className={`overflow-auto code-scroll bg-white dark:bg-[#161c24] ${className}`}>
      <pre className="editor-layer m-0 py-3 min-w-max">
        {lines.map((line, idx) => {
          const segments = highlightLine(line, language);
          return (
            <div key={idx} className="flex hover:bg-slate-50 dark:hover:bg-slate-800/40 px-4">
              <span
                aria-hidden="true"
                className="w-10 pr-4 text-right select-none text-slate-400 dark:text-slate-500 tabular-nums shrink-0"
              >
                {idx + 1}
              </span>
              <code className="flex-1 whitespace-pre">
                {segments.length === 0 || (segments.length === 1 && segments[0].text === '')
                  ? ' '
                  : segments.map((seg, sIdx) => (
                      <span key={sIdx} className={highlightClass(seg.kind)}>
                        {seg.text}
                      </span>
                    ))}
              </code>
            </div>
          );
        })}
      </pre>
    </div>
  );
}

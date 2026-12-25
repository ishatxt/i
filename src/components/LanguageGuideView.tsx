import { ArrowUpRight } from 'lucide-react';
import { LANGUAGE_GUIDE } from '../compiler';
import { CodeViewer } from './CodeViewer';

interface LanguageGuideViewProps {
  onLoadExample: (code: string) => void;
}

const TYPE_MAPPINGS = [
  { iType: 'int32', llvm: 'i32', size: '4 bytes', example: 'score: int32 = 0' },
  { iType: 'int64', llvm: 'i64', size: '8 bytes', example: 'total: int64 = 0 (default integer)' },
  { iType: 'float32', llvm: 'float', size: '4 bytes', example: 'gain: float32 = 0.5' },
  { iType: 'float64', llvm: 'double', size: '8 bytes', example: 'rate: float64 = 1.5 (default float)' },
  { iType: 'bool', llvm: 'i1', size: '1 bit', example: 'active = true' },
  { iType: 'str', llvm: 'ptr', size: 'opaque ptr', example: 'name = "Alex"' },
  { iType: 'list<T>', llvm: 'ptr (%IList)', size: '{ ptr, i64, i64 }', example: 'nums = [10, 20, 30]' },
  { iType: 'group G', llvm: '%G', size: 'packed fields', example: 'hero = Player(...)' },
  { iType: 'memory', llvm: 'ptr', size: 'auto-freed bytes', example: 'memory 1024 bytes as box:' },
  { iType: 'void', llvm: 'void', size: '—', example: 'define greet():' },
];

export function LanguageGuideView({ onLoadExample }: LanguageGuideViewProps) {
  return (
    <div className="max-w-[1040px] w-full mx-auto px-4 md:px-6 py-8 space-y-10">
      <header className="space-y-2 border-b border-slate-200 dark:border-slate-800 pb-6">
        <h1 className="text-2xl md:text-3xl font-semibold tracking-tight text-slate-900 dark:text-slate-100 [text-wrap:balance]">
          I Language Specification — Milestone 2
        </h1>
        <p className="text-[15px] leading-relaxed text-slate-600 dark:text-slate-400 max-w-2xl">
          Designed to read more cleanly than Python while lowering straight to modern opaque-pointer LLVM IR compiled with <code className="font-mono text-[13px]">clang -O3</code>.
        </p>
      </header>

      <div className="space-y-10">
        {LANGUAGE_GUIDE.map((section) => (
          <section
            key={section.id}
            className="grid grid-cols-1 lg:grid-cols-[1fr_1.15fr] gap-6 items-start pb-10 border-b border-slate-200 dark:border-slate-800 last:border-b-0"
          >
            <div className="space-y-3">
              <h2 className="text-lg font-semibold text-slate-900 dark:text-slate-100">
                {section.title}
              </h2>
              <p className="text-sm leading-relaxed text-slate-600 dark:text-slate-400">
                {section.description}
              </p>
              <ul className="space-y-1.5 text-sm text-slate-600 dark:text-slate-400 list-disc pl-5">
                {section.notes.map((note, idx) => (
                  <li key={idx}>{note}</li>
                ))}
              </ul>
              <button
                type="button"
                onClick={() => onLoadExample(section.snippet)}
                className="inline-flex items-center gap-1.5 pt-1 text-sm font-medium text-blue-700 dark:text-blue-400 hover:underline whitespace-nowrap"
              >
                Try in Playground
                <ArrowUpRight className="w-4 h-4" />
              </button>
            </div>

            <div className="border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden bg-white dark:bg-[#161c24]">
              <CodeViewer code={section.snippet} language="i" />
            </div>
          </section>
        ))}
      </div>

      <section className="space-y-4">
        <h2 className="text-lg font-semibold text-slate-900 dark:text-slate-100">
          LLVM IR Type Mapping
        </h2>
        <div className="border border-slate-200 dark:border-slate-800 rounded-lg overflow-x-auto bg-white dark:bg-[#161c24]">
          <table className="w-full text-left text-sm border-collapse">
            <thead>
              <tr className="border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-[#131820] text-xs font-medium text-slate-500 dark:text-slate-400">
                <th className="py-2.5 px-4">I Type</th>
                <th className="py-2.5 px-4">LLVM IR</th>
                <th className="py-2.5 px-4">Width</th>
                <th className="py-2.5 px-4">Example</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-200 dark:divide-slate-800 font-mono text-[13px]">
              {TYPE_MAPPINGS.map((row) => (
                <tr key={row.iType} className="hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
                  <td className="py-2.5 px-4 text-teal-700 dark:text-teal-400 font-medium">{row.iType}</td>
                  <td className="py-2.5 px-4 text-blue-700 dark:text-blue-400">{row.llvm}</td>
                  <td className="py-2.5 px-4 text-slate-600 dark:text-slate-400 font-sans text-xs tabular-nums">{row.size}</td>
                  <td className="py-2.5 px-4 text-slate-700 dark:text-slate-300">{row.example}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}

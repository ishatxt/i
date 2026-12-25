import { useEffect, useRef, useState, type FormEvent } from 'react';
import { ChevronDown, ChevronRight, Send, Trash2 } from 'lucide-react';

export interface AssistantMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  mode?: 'deep' | 'fast';
  model?: string;
  thoughtSummary?: string;
  isError?: boolean;
}

interface AssistantViewProps {
  source: string;
  llvmIr: string;
  diagnosticsText: string;
  messages: AssistantMessage[];
  onMessagesChange: (next: AssistantMessage[]) => void;
  pendingPrompt?: string | null;
  onClearPendingPrompt?: () => void;
}

const QUICK_PROMPTS = [
  {
    label: 'Review emitted LLVM IR',
    prompt: 'Review my generated LLVM IR for correctness, opaque pointer usage, and opportunities clang -O3 will optimize.',
    mode: 'deep' as const,
  },
  {
    label: 'Diagnose & fix errors',
    prompt: 'Explain any compiler diagnostics in my current .i program and show the corrected code.',
    mode: 'fast' as const,
  },
  {
    label: 'Design string concat pass',
    prompt: 'How should I extend src/codegen.rs in the Rust i-lang compiler to support heap-allocated or stack-buffered string concatenation cleanly?',
    mode: 'deep' as const,
  },
  {
    label: 'Translate Python to I',
    prompt: 'Show a concise example comparing a recursive factorial function in Python vs idiomatic I v0.1.',
    mode: 'fast' as const,
  },
];

function MessageBubble({ msg }: { msg: AssistantMessage }) {
  const [showThoughts, setShowThoughts] = useState(false);

  return (
    <div
      className={`flex flex-col gap-2 ${
        msg.role === 'user' ? 'items-end' : 'items-start'
      }`}
    >
      <div className="flex items-center gap-2 text-xs text-slate-500 dark:text-slate-400">
        <span>{msg.role === 'user' ? 'You' : 'Compiler Assistant'}</span>
        {msg.model && (
          <>
            <span aria-hidden="true">·</span>
            <span className="font-mono">{msg.model}</span>
          </>
        )}
        {msg.mode && (
          <>
            <span aria-hidden="true">·</span>
            <span>{msg.mode === 'deep' ? 'High reasoning' : 'Fast'}</span>
          </>
        )}
      </div>

      <div
        className={`max-w-3xl w-full sm:w-auto rounded-lg px-4 py-3 text-sm leading-relaxed whitespace-pre-wrap break-words ${
          msg.role === 'user'
            ? 'bg-blue-700 text-white'
            : msg.isError
              ? 'bg-red-50 dark:bg-red-950/40 text-red-800 dark:text-red-300 border border-red-200 dark:border-red-900'
              : 'bg-white dark:bg-[#161c24] text-slate-900 dark:text-slate-100 border border-slate-200 dark:border-slate-800'
        }`}
      >
        {msg.thoughtSummary && (
          <div className="mb-3 pb-2 border-b border-slate-200 dark:border-slate-700">
            <button
              type="button"
              onClick={() => setShowThoughts((s) => !s)}
              className="inline-flex items-center gap-1 text-xs font-medium text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
            >
              {showThoughts ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
              Reasoning summary
            </button>
            {showThoughts && (
              <p className="mt-2 text-xs text-slate-600 dark:text-slate-400 whitespace-pre-wrap leading-relaxed">
                {msg.thoughtSummary}
              </p>
            )}
          </div>
        )}
        {msg.content}
      </div>
    </div>
  );
}

export function AssistantView({
  source,
  llvmIr,
  diagnosticsText,
  messages,
  onMessagesChange,
  pendingPrompt,
  onClearPendingPrompt,
}: AssistantViewProps) {
  const [input, setInput] = useState('');
  const [mode, setMode] = useState<'deep' | 'fast'>('deep');
  const [includeContext, setIncludeContext] = useState(true);
  const [loading, setLoading] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);

  const sendPrompt = async (promptText: string, selectedMode: 'deep' | 'fast') => {
    const trimmed = promptText.trim();
    if (!trimmed || loading) return;

    const userMsg: AssistantMessage = {
      id: `u-${Date.now()}`,
      role: 'user',
      content: trimmed,
    };
    const nextHistory = [...messages, userMsg];
    onMessagesChange(nextHistory);
    setInput('');
    setLoading(true);

    try {
      const res = await fetch('/api/gemini/assist', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          prompt: trimmed,
          mode: selectedMode,
          source: includeContext ? source : '',
          llvmIr: includeContext ? llvmIr : '',
          diagnostics: includeContext ? diagnosticsText : '',
        }),
      });
      const data = (await res.json()) as {
        answer?: string;
        model?: string;
        mode?: 'deep' | 'fast';
        thoughtSummary?: string;
        error?: string;
      };

      if (!res.ok || !data.answer) {
        onMessagesChange([
          ...nextHistory,
          {
            id: `e-${Date.now()}`,
            role: 'assistant',
            content: data.error ?? 'Unable to complete the request.',
            isError: true,
          },
        ]);
      } else {
        onMessagesChange([
          ...nextHistory,
          {
            id: `a-${Date.now()}`,
            role: 'assistant',
            content: data.answer,
            model: data.model,
            mode: data.mode,
            thoughtSummary: data.thoughtSummary,
          },
        ]);
      }
    } catch {
      onMessagesChange([
        ...nextHistory,
        {
          id: `e-${Date.now()}`,
          role: 'assistant',
          content: 'Network error while reaching the compiler assistant endpoint.',
          isError: true,
        },
      ]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (pendingPrompt) {
      setInput(pendingPrompt);
      onClearPendingPrompt?.();
    }
  }, [pendingPrompt, onClearPendingPrompt]);

  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages, loading]);

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    void sendPrompt(input, mode);
  };

  return (
    <div className="flex flex-col flex-1 min-h-0 max-w-[1040px] w-full mx-auto px-4 md:px-6 py-5 gap-4">
      <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-3 border-b border-slate-200 dark:border-slate-800 pb-4">
        <div className="space-y-1">
          <h1 className="text-xl font-semibold tracking-tight text-slate-900 dark:text-slate-100">
            Compiler Assistant
          </h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            Deep reasoning via <code className="font-mono text-xs">gemini-helium</code> (high thinking) or quick answers via <code className="font-mono text-xs">gemini-3.5-flash-lite</code>.
          </p>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <div className="flex items-center gap-1 p-1 bg-slate-100 dark:bg-slate-800 rounded-md" role="group" aria-label="Reasoning mode">
            <button
              type="button"
              onClick={() => setMode('deep')}
              className={`px-3 py-1.5 text-xs font-medium rounded transition-colors whitespace-nowrap ${
                mode === 'deep'
                  ? 'bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              High Reasoning
            </button>
            <button
              type="button"
              onClick={() => setMode('fast')}
              className={`px-3 py-1.5 text-xs font-medium rounded transition-colors whitespace-nowrap ${
                mode === 'fast'
                  ? 'bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              Fast
            </button>
          </div>

          {messages.length > 0 && (
            <button
              type="button"
              onClick={() => onMessagesChange([])}
              aria-label="Clear conversation"
              className="p-2 text-slate-500 hover:text-red-600 dark:hover:text-red-400 rounded-md hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            >
              <Trash2 className="w-4 h-4" />
            </button>
          )}
        </div>
      </div>

      {/* Messages */}
      <div className="flex-1 min-h-[260px] overflow-y-auto code-scroll space-y-5 pr-1">
        {messages.length === 0 ? (
          <div className="py-8 space-y-5">
            <p className="text-sm text-slate-600 dark:text-slate-400">
              Ask about I v0.1 syntax, LLVM IR opaque-pointer code generation, or extending the Rust <code className="font-mono text-xs">i-lang</code> compiler.
            </p>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              {QUICK_PROMPTS.map((item) => (
                <button
                  key={item.label}
                  type="button"
                  onClick={() => {
                    setMode(item.mode);
                    void sendPrompt(item.prompt, item.mode);
                  }}
                  className="text-left p-4 border border-slate-200 dark:border-slate-800 rounded-lg bg-white dark:bg-[#161c24] hover:border-blue-400 dark:hover:border-blue-600 transition-colors space-y-1"
                >
                  <div className="text-sm font-medium text-slate-900 dark:text-slate-100">{item.label}</div>
                  <div className="text-xs text-slate-500 dark:text-slate-400 line-clamp-2">{item.prompt}</div>
                </button>
              ))}
            </div>
          </div>
        ) : (
          messages.map((msg) => <MessageBubble key={msg.id} msg={msg} />)
        )}

        {loading && (
          <div className="text-sm text-slate-500 dark:text-slate-400 py-2">
            {mode === 'deep' ? 'Analyzing compiler context with high reasoning...' : 'Drafting response...'}
          </div>
        )}
        <div ref={endRef} />
      </div>

      {/* Composer */}
      <form onSubmit={handleSubmit} className="space-y-2 border-t border-slate-200 dark:border-slate-800 pt-3">
        <div className="flex items-center justify-between gap-3">
          <label className="inline-flex items-center gap-2 text-xs text-slate-600 dark:text-slate-400 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={includeContext}
              onChange={(e) => setIncludeContext(e.target.checked)}
              className="rounded border-slate-300 dark:border-slate-700 accent-blue-700"
            />
            Attach active .i source, LLVM IR, and diagnostics
          </label>
        </div>
        <div className="flex gap-2">
          <input
            type="text"
            aria-label="Ask the compiler assistant"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder="Ask about I syntax, LLVM IR passes, or Rust codegen..."
            className="flex-1 min-w-0 px-3.5 py-2.5 text-sm bg-white dark:bg-[#161c24] border border-slate-200 dark:border-slate-700 rounded-md text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-blue-600"
          />
          <button
            type="submit"
            disabled={loading || !input.trim()}
            className="inline-flex items-center gap-2 px-4 py-2.5 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 disabled:bg-slate-200 dark:disabled:bg-slate-800 disabled:text-slate-500 dark:disabled:text-slate-500 disabled:cursor-not-allowed rounded-md transition-colors whitespace-nowrap shrink-0"
          >
            <Send className="w-4 h-4" />
            Send
          </button>
        </div>
      </form>
    </div>
  );
}

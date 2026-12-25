import 'dotenv/config';
import express, { type Request, type Response } from 'express';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { GoogleGenAI } from '@google/genai';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const isProd = process.env.NODE_ENV === 'production';
const PORT = Number.parseInt(process.env.PORT ?? '3000', 10);

const ai = new GoogleGenAI({
  apiKey: process.env.GEMINI_API_KEY,
  httpOptions: { headers: { 'User-Agent': 'aistudio-build' } },
});

const SYSTEM_INSTRUCTION = `You are a senior compiler engineer specializing in the I programming language (v0.2, file extension .i), its zero-dependency Rust compiler (i-lang, binary name i), and modern LLVM IR (.ll) with opaque pointers (ptr) compiled via clang -O3.

I v0.2 language summary:
- Comments: # comment
- Indentation-based blocks (4 spaces), no curly braces, no semicolons
- Variables: automatic inference (x = 10 -> int64/i64, pi = 3.14 -> float64/double, name = "Alex" -> str/ptr, flag = true -> bool/i1)
- Explicit low-level types: int32 (i32), int64 (i64), float32 (float), float64 (double), bool (i1), str (ptr)
- Output: say "Hello, {name}" lowered directly to @printf with typed arguments
- Functions: define name(a: int64, b: int64) -> int64: with return/give
- Lists: nums = [10, 20, 30], nums.add(40), nums[0], nums.len, repeat item in nums: (lowered to %IList = type { ptr, i64, i64 } with @malloc/@realloc)
- Data Groups: group Player: with named constructors Player(name: "Alex", hp: 100, speed: 5.5) and compound field updates hero.hp -= 10 (lowered to %Player = type { ... })
- Scoped Memory Blocks: memory 1024 bytes as box: with box[0] = 255 and automatic @free on block exit or return (lowered to @calloc/@free with zext i8 to i64 byte reads)
- Control flow: if / elif / else if / else, while, for i in 0..10 and 0..=10
- CI: .github/workflows/test.yml runs cargo build --release and tests hello.i, speed.i, and milestone2.i with clang -O3
- Codegen rule: never recommend inkwell, llvm-sys, or legacy typed pointers (i8*). Always use modern opaque ptr.

Respond clearly, concisely, and practically. Use plain markdown and code blocks when showing .i, .ll, or Rust snippets.`;

const ALLOWED_MODES = new Set(['deep', 'fast']);

interface AssistBody {
  prompt?: unknown;
  mode?: unknown;
  source?: unknown;
  llvmIr?: unknown;
  diagnostics?: unknown;
}

function extractThoughtSummary(steps: unknown): string {
  if (!Array.isArray(steps)) return '';
  const parts: string[] = [];
  for (const step of steps) {
    if (step && typeof step === 'object' && 'type' in step && step.type === 'thought') {
      const summary = (step as { summary?: unknown }).summary;
      if (Array.isArray(summary)) {
        const text = summary
          .filter((c): c is { type: string; text: string } => Boolean(c && typeof c === 'object' && c.type === 'text' && typeof c.text === 'string'))
          .map((c) => c.text)
          .join('');
        if (text.trim()) parts.push(text.trim());
      }
    }
  }
  return parts.join('\n\n');
}

async function startServer() {
  const app = express();
  app.use(express.json({ limit: '256kb' }));

  app.get('/api/health', (_req: Request, res: Response) => {
    res.json({ ok: true, hasGeminiKey: Boolean(process.env.GEMINI_API_KEY) });
  });

  app.post('/api/gemini/assist', async (req: Request, res: Response) => {
    if (!process.env.GEMINI_API_KEY) {
      res.status(503).json({
        error: 'Gemini API key is not configured. Add GEMINI_API_KEY in Settings > Secrets to enable the assistant.',
      });
      return;
    }

    const body = (req.body ?? {}) as AssistBody;
    const rawPrompt = typeof body.prompt === 'string' ? body.prompt.trim() : '';
    const mode = typeof body.mode === 'string' && ALLOWED_MODES.has(body.mode) ? body.mode : 'deep';
    const source = typeof body.source === 'string' ? body.source.slice(0, 16_000) : '';
    const llvmIr = typeof body.llvmIr === 'string' ? body.llvmIr.slice(0, 16_000) : '';
    const diagnostics = typeof body.diagnostics === 'string' ? body.diagnostics.slice(0, 4_000) : '';

    if (!rawPrompt) {
      res.status(400).json({ error: 'Please enter a question or compiler task.' });
      return;
    }
    if (rawPrompt.length > 4_000) {
      res.status(400).json({ error: 'Prompt is too long (maximum 4,000 characters).' });
      return;
    }

    const contextSections: string[] = [`User request:\n${rawPrompt}`];
    if (source) contextSections.push(`Current .i source:\n\`\`\`i\n${source}\n\`\`\``);
    if (llvmIr) contextSections.push(`Generated LLVM IR (.ll):\n\`\`\`llvm\n${llvmIr}\n\`\`\``);
    if (diagnostics) contextSections.push(`Compiler diagnostics:\n${diagnostics}`);

    const model = mode === 'fast' ? 'gemini-3.5-flash-lite' : 'gemini-helium';
    const generationConfig = mode === 'fast' ? { thinking_level: 'minimal' as const } : { thinking_level: 'high' as const };

    try {
      const interaction = await ai.interactions.create({
        model,
        input: contextSections.join('\n\n'),
        system_instruction: SYSTEM_INSTRUCTION,
        generation_config: generationConfig,
        store: false,
      });

      const answer = interaction.output_text ?? '';
      const thoughtSummary = extractThoughtSummary(interaction.steps);

      if (!answer) {
        res.status(502).json({ error: 'The model returned an empty response. Please try again.' });
        return;
      }

      res.json({
        model,
        mode,
        answer,
        thoughtSummary,
      });
    } catch (err) {
      const message = err instanceof Error ? err.message : 'Gemini request failed.';
      const status =
        message.includes('PERMISSION_DENIED') || message.includes('API_KEY_INVALID')
          ? 403
          : message.includes('RESOURCE_EXHAUSTED') || message.includes('429')
            ? 429
            : 502;
      res.status(status).json({ error: message });
    }
  });

  if (!isProd) {
    const { createServer: createViteServer } = await import('vite');
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  } else {
    const distDir = path.resolve(__dirname, 'dist');
    if (fs.existsSync(distDir)) {
      app.use(express.static(distDir));
      app.get('*', (_req: Request, res: Response) => {
        res.sendFile(path.join(distDir, 'index.html'));
      });
    }
  }

  app.listen(PORT, '0.0.0.0', () => {
    console.log(`I Studio server listening on http://0.0.0.0:${PORT}`);
  });
}

startServer().catch((err) => {
  console.error('Failed to start server:', err);
  process.exit(1);
});

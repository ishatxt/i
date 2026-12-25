import { generateLlvmIr } from './codegen';
import { evaluate } from './evaluator';
import { tokenize } from './lexer';
import { parse } from './parser';
import { typeCheck } from './typecheck';
import type { CompileResult, RunResult } from './types';

export * from './types';
export * from './examples';

export function compile(source: string): CompileResult {
  const lex = tokenize(source);
  const parsed = parse(lex.tokens);
  const checked = typeCheck(parsed.ast);
  const diagnostics = [...lex.diagnostics, ...parsed.diagnostics, ...checked.diagnostics].sort(
    (a, b) => a.line - b.line || a.col - b.col,
  );

  const hasErrors = diagnostics.some((d) => d.severity === 'error');
  const llvmIr = hasErrors ? '' : generateLlvmIr(parsed.ast);
  const irLines = llvmIr ? llvmIr.split('\n').length : 0;

  return {
    source,
    tokens: lex.tokens,
    ast: parsed.ast,
    symbols: checked.symbols,
    llvmIr,
    diagnostics,
    ok: !hasErrors,
    stats: {
      tokens: lex.tokens.filter((t) => t.kind !== 'NEWLINE' && t.kind !== 'EOF').length,
      statements: parsed.ast.statements.length,
      irLines,
      symbols: checked.symbols.length,
    },
  };
}

export function compileAndRun(source: string): { compile: CompileResult; run: RunResult } {
  const result = compile(source);
  if (!result.ok || !result.ast) {
    return {
      compile: result,
      run: {
        output: [],
        exitCode: 1,
        steps: 0,
        error: 'Compilation failed. Fix the diagnostics above before running.',
      },
    };
  }
  const run = evaluate(result.ast);
  return { compile: result, run };
}

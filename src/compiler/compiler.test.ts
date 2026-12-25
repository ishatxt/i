import test from 'node:test';
import assert from 'node:assert/strict';
import { compile, compileAndRun, EXAMPLE_PROGRAMS } from './index';

test('lexes comments, indentation, explicit types, and interpolated strings', () => {
  const src = `# header comment
name = "Alex"
score: int32 = 10
define hi():
    say "Hi {name}"
`;
  const res = compile(src);
  assert.equal(res.ok, true, JSON.stringify(res.diagnostics));
  assert.ok(res.tokens.some((t) => t.kind === 'INDENT'));
  assert.ok(res.tokens.some((t) => t.kind === 'DEDENT'));
  assert.ok(res.tokens.some((t) => t.kind === 'TYPE' && t.lexeme === 'int32'));
  assert.ok(res.tokens.some((t) => t.kind === 'INTERP_STRING'));
});

test('emits modern opaque-pointer LLVM IR with printf and clang hint', () => {
  const src = `name = "Alex"
score: int32 = 7
total: int64 = 100
rate: float64 = 1.5
say "Hello, {name} ({score}, {total}, {rate})"
`;
  const res = compile(src);
  assert.equal(res.ok, true, JSON.stringify(res.diagnostics));
  assert.match(res.llvmIr, /declare i32 @printf\(ptr nocapture readonly, \.\.\.\)/);
  assert.match(res.llvmIr, /alloca i32/);
  assert.match(res.llvmIr, /alloca i64/);
  assert.match(res.llvmIr, /alloca double/);
  assert.match(res.llvmIr, /load i32, ptr/);
  assert.match(res.llvmIr, /define i32 @main\(\)/);
  assert.ok(!res.llvmIr.includes('i8*'), 'must use opaque ptr instead of legacy i8*');
});

test('detects type mismatches and undefined variables cleanly', () => {
  const res = compile(`score: int32 = "not-a-number"\nsay missing_var\n`);
  assert.equal(res.ok, false);
  assert.equal(res.diagnostics.length, 2);
  assert.match(res.diagnostics[0].message, /Cannot assign str to "score" declared as int32/);
  assert.match(res.diagnostics[1].message, /Undefined variable "missing_var"/);
});

test('evaluates all bundled Milestone 1 example programs cleanly', () => {
  for (const ex of EXAMPLE_PROGRAMS) {
    const { compile: c, run } = compileAndRun(ex.code);
    assert.equal(c.ok, true, `${ex.id} failed compile: ${JSON.stringify(c.diagnostics)}`);
    assert.equal(run.exitCode, 0, `${ex.id} failed run: ${run.error}`);
    assert.ok(run.output.length > 0, `${ex.id} produced no output`);
  }
});

test('executes recursive Fibonacci and for ranges accurately', () => {
  const fib = EXAMPLE_PROGRAMS.find((e) => e.id === 'fib');
  assert.ok(fib);
  const { run } = compileAndRun(fib.code);
  assert.equal(run.exitCode, 0);
  assert.equal(run.output[0], 'fib(0) = 0');
  assert.equal(run.output[1], 'fib(1) = 1');
  assert.equal(run.output[10], 'fib(10) = 55');
});

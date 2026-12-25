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

test('compiles and runs Milestone 2 lists, groups, and memory blocks', () => {
  const m2 = EXAMPLE_PROGRAMS.find((e) => e.id === 'milestone2');
  assert.ok(m2);
  const { compile: c, run } = compileAndRun(m2.code);
  assert.equal(c.ok, true, JSON.stringify(c.diagnostics));
  assert.equal(run.exitCode, 0, run.error);
  assert.deepEqual(run.output, ['10', '4', '10', '20', '30', '40', 'Alex has 90 HP', '255', '42']);

  // Validate LLVM IR invariants for clang -O3
  assert.ok(!c.llvmIr.includes('i8*'), 'must never emit legacy i8* pointers');
  assert.match(c.llvmIr, /%IList = type \{ ptr, i64, i64 \}/);
  assert.match(c.llvmIr, /%Player = type \{ ptr, i32, double \}/);
  assert.match(c.llvmIr, /declare ptr @malloc\(i64\)/);
  assert.match(c.llvmIr, /declare ptr @realloc\(ptr, i64\)/);
  assert.match(c.llvmIr, /declare ptr @calloc\(i64, i64\)/);
  assert.match(c.llvmIr, /declare void @free\(ptr\)/);
  assert.match(c.llvmIr, /zext i8 %t\d+ to i64/);
  assert.match(c.llvmIr, /call void @free\(ptr %t\d+\)/);
});

test('evaluates all bundled Milestone 1 and 2 example programs cleanly', () => {
  for (const ex of EXAMPLE_PROGRAMS) {
    const { compile: c, run } = compileAndRun(ex.code);
    assert.equal(c.ok, true, `${ex.id} failed compile: ${JSON.stringify(c.diagnostics)}`);
    assert.equal(run.exitCode, 0, `${ex.id} failed run: ${run.error}`);
    assert.ok(run.output.length > 0, `${ex.id} produced no output`);
  }
});

test('executes recursive Fibonacci and speed benchmark accurately', () => {
  const fib = EXAMPLE_PROGRAMS.find((e) => e.id === 'fib');
  assert.ok(fib);
  const fibRun = compileAndRun(fib.code).run;
  assert.equal(fibRun.output[10], 'fib(10) = 55');

  const speed = EXAMPLE_PROGRAMS.find((e) => e.id === 'speed');
  assert.ok(speed);
  const speedRun = compileAndRun(speed.code).run;
  assert.equal(speedRun.output[0], 'Sum 1..=10000 = 50005000');
});

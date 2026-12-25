export interface ExampleProgram {
  id: string;
  title: string;
  filename: string;
  summary: string;
  code: string;
}

export const EXAMPLE_PROGRAMS: ExampleProgram[] = [
  {
    id: 'hello',
    title: 'Hello World',
    filename: 'hello.i',
    summary: 'Variables, string interpolation, comments, and functions',
    code: `# Welcome to I v0.1 — clean syntax, LLVM native speed
name = "Alex"
score: int32 = 42
pi = 3.14159

define greet(person: str, pts: int32):
    say "Hello, {person}! Current score: {pts}"

greet(name, score)
say "Approximation of pi is {pi}"
`,
  },
  {
    id: 'math',
    title: 'Math & Types',
    filename: 'math.i',
    summary: 'Explicit int32, int64, float64 types and typed returns',
    code: `# Exact low-level types map directly to LLVM primitives
total: int64 = 0
rate: float64 = 1.5
bonus: int32 = 25

define compute_pay(hours: int64, hourly: float64) -> float64:
    return hours * hourly

base_pay = compute_pay(40, rate * 30.0)
total = 1000 + bonus

say "Base pay: {base_pay}"
say "Total points: {total}"
say "Bonus: {bonus}"
`,
  },
  {
    id: 'fib',
    title: 'Fibonacci',
    filename: 'fib.i',
    summary: 'Recursive typed function compiled to native SSA calls',
    code: `# Recursive Fibonacci sequence using int64
define fib(n: int64) -> int64:
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

for i in 0..=10:
    value = fib(i)
    say "fib({i}) = {value}"
`,
  },
  {
    id: 'temp',
    title: 'Temperature',
    filename: 'temperature.i',
    summary: 'Float arithmetic and conditional branching',
    code: `# Convert Celsius to Fahrenheit and classify weather
define to_fahrenheit(c: float64) -> float64:
    return (c * 1.8) + 32.0

celsius = 24.5
fahrenheit = to_fahrenheit(celsius)

say "{celsius} C equals {fahrenheit} F"

if fahrenheit >= 85.0:
    say "Weather: Hot"
elif fahrenheit >= 65.0:
    say "Weather: Pleasant"
else:
    say "Weather: Cool"
`,
  },
  {
    id: 'loop',
    title: 'Counter Loop',
    filename: 'counter.i',
    summary: 'While loop, modulo checks, and variable reassignment',
    code: `# Sum even numbers from 1 to 20
n: int64 = 1
sum: int64 = 0

while n <= 20:
    if n % 2 == 0:
        sum = sum + n
    n = n + 1

say "Sum of even numbers (1..=20): {sum}"
`,
  },
];

export interface GuideSection {
  id: string;
  title: string;
  description: string;
  snippet: string;
  notes: string[];
}

export const LANGUAGE_GUIDE: GuideSection[] = [
  {
    id: 'comments',
    title: '1. Comments & Formatting',
    description: 'I uses indentation instead of curly braces and newlines instead of semicolons. Comments begin with #.',
    snippet: `# Single-line comment
x = 10  # Inline comment
say "x is {x}"`,
    notes: ['Use 4 spaces per indentation level.', 'Blank lines and comment-only lines are ignored by the lexer.'],
  },
  {
    id: 'types',
    title: '2. Variables & Types',
    description: 'Variables infer their type automatically by default, or accept optional low-level annotations that lower directly to LLVM IR.',
    snippet: `# Automatic inference
count = 10          # int64 -> i64
pi = 3.14           # float64 -> double
name = "Alex"       # str -> ptr
ready = true        # bool -> i1

# Optional explicit low-level types
score: int32 = 0    # i32
total: int64 = 100  # i64
rate: float64 = 1.5 # double

say "score={score}, total={total}, rate={rate}"`,
    notes: ['int32 maps to i32, int64 to i64, float32 to float, float64 to double, bool to i1, and str to ptr (opaque pointer).'],
  },
  {
    id: 'output',
    title: '3. Output with say',
    description: 'The say statement prints values with a newline. Strings support inline {expr} interpolation lowered directly to @printf.',
    snippet: `name = "Maya"
a = 7
b = 6

say "Hello, {name}"
say "Product: {a * b}"
say 42
say true`,
    notes: ['Zero heap string concatenation: the compiler emits a single static format string and calls @printf with typed arguments.'],
  },
  {
    id: 'functions',
    title: '4. Functions',
    description: 'Declare functions with define (or fn). Parameters can be typed explicitly, and return types follow ->.',
    snippet: `define add(a: int64, b: int64) -> int64:
    return a + b

define announce(msg: str):
    say "[info] {msg}"

result = add(19, 23)
announce("Result is {result}")`,
    notes: ['Functions without -> default to void.', 'Both return and give are accepted keywords.', 'Forward and recursive calls are supported.'],
  },
  {
    id: 'control',
    title: '5. Control Flow',
    description: 'Clean Python-inspired branches and loops with explicit range operators .. and ..=.',
    snippet: `for i in 1..=5:
    if i % 2 == 0:
        say "{i} is even"
    else:
        say "{i} is odd"`,
    notes: ['0..5 iterates 0, 1, 2, 3, 4 (half-open).', '0..=5 iterates 0 through 5 (inclusive).', 'Supports if, elif / else if, else, and while.'],
  },
];

# I Programming Language (`v2.0.0` — AI-Era Edition)

**I** is a standalone systems programming language with clean, plain-English syntax, native LLVM `-O3` speed, and **AI-era safety** built in—zero semicolons, zero curly braces, zero GC, and a **100% pure Rust** compiler with **zero external crates**.

The `i` compiler emits modern **opaque-pointer LLVM IR (`.ll`)** and compiles directly to native machine code (or **WebAssembly**) using `clang`.

---

## Requirements

Install **`clang`** (LLVM) once to compile `.i` programs to native executables:

- **Ubuntu / Debian:** `sudo apt install clang`
- **macOS:** `xcode-select --install`
- **Windows:** `winget install LLVM.LLVM`

For WebAssembly builds (`--wasm`), also ensure `lld` (`wasm-ld`) is installed (`sudo apt install clang lld` or `brew install llvm lld`).

---

## Build from Source

```bash
cargo build --release
```

Binary location: `target/release/i` (`target\release\i.exe` on Windows).

---

## Quick Start

```bash
i new hello_app
cd hello_app
i run main.i
```

---

## CLI Commands

| Command | Description |
| --- | --- |
| `i new <name>` | Create a starter folder (`main.i`, `.gitattributes`, `README.md`) |
| `i run <file.i>` | Compile with `clang -O3` in your temp folder and execute (ignores `test`/`fuzz`) |
| `i build <file.i> [-o <out>] [--debug\|--wasm]` | Build a native binary (`-O3` / `-O0 -g`) or WebAssembly module (`.wasm`) |
| `i test <file.i> [--no-cache]` | Run built-in `test` blocks (cached in `.i-cache/`) |
| `i fuzz <file.i> [--runs N]` | Fuzz built-in `fuzz` blocks with edge-case seeds (default `N=200`) |
| `i check <file.i> [--json] [--no-cache]` | Verify syntax, types, effects, errors & moves (strict JSON for agents) |
| `i ir <file.i>` | Print generated opaque-pointer LLVM IR to stdout |
| `i ast <file.i>` | Pretty-print the parsed AST to stdout |
| `i fmt <file.i>` | Format `.i` source with clean 4-space indentation |
| `i prompt` | Print a 1-page copy-pasteable I v2.0.0 specification for LLMs |
| `i --version` | Print `I Programming Language v2.0.0` |
| `i --help` | Show colored usage guide |

> Set `NO_COLOR=1` to disable ANSI colors in diagnostics and CLI output.

---

## What's New in v2.0.0 (AI-Era Edition)

### 1. Plain-English Typed Effects (`needs`)

Functions are **pure by default**. Side effects must be declared explicitly and propagate across callers:

- `io` — `say`, `ask`
- `files` — `write_file`, `append_file`, `read_file`, `file_exists`
- `memory` — `memory` blocks, `address of`, `value at`
- `ffi` — calling `external to` C functions

Top-level `main`, `test`, and `fuzz` blocks allow all effects implicitly.

```python
to greet(person: str, pts: int32) needs io:
    say "Hello, {person}! Score: {pts}"
```

### 2. Checked Error Handling (`can fail`, `fail`, `try`, `or`)

Errors are explicit values (`{ i1, T, ptr }` in LLVM IR) — no hidden exceptions:

```python
to divide(a: int64, b: int64) -> int64 can fail:
    if b == 0:
        fail "cannot divide by zero"
    give a / b

safe = divide(10, 0) or 0

to calc(x: int64) -> int64 can fail:
    v = try divide(100, x)
    give v + 1

ans = try calc(5)
```

### 3. Lifetime-Free Ownership (`move`) & Escape Guard

Transfer ownership of `list`, `memory`, or `group` values without lifetime annotations:

```python
nums = [10, 20, 30]
owned = move nums
# using `nums` here is a compile error citing the move line!
nums = [99]  # reassignment restores ownership
```

Returning a pointer to a local variable or local `memory` block (`give address of local`) is rejected at compile time.

### 4. Built-in Tests & Property Fuzzing (`test`, `fuzz`, `expect`)

```python
test "addition works":
    expect add(2, 3) == 5

fuzz "clamp stays bounded" with x: int64:
    c = clamp_int(x, 0, 100)
    expect c >= 0 and c <= 100
```

Supported fuzz parameter types: `int64`, `int32`, `uint8`, `float64`, `bool`. Uses an inline `xorshift64*` PRNG seeded with edge cases (`0`, `1`, `-1`, `MAX`, `MIN`) and prints exact failing counterexamples.

### 5. Instant Cache, Agent Mode & WebAssembly

- **`.i-cache/`:** Pure-Rust 64-bit FNV-1a digest over compiler version, mode, and resolved sources skips redundant `i check` and `i test` runs (override with `--no-cache`).
- **`i check <file.i> --json`:** Emits machine-readable diagnostics JSON for AI coding agents.
- **`i prompt`:** Prints a compact 1-page language spec to paste into any LLM context.
- **`i build <file.i> --wasm [-o out.wasm]`:** Emits `wasm32-unknown-unknown` LLVM IR and links via `clang --target=wasm32`.

---

## Core Language Overview

### Variables, Constants, and Low-Level Types

```python
const MAX_HP = 100
name = "Alex"
score: int32 = 42
mask = 0xFF
flags = 0b1010
big = 1_000_000

say "Hello, {name}! Score: {score}"
```

Built-in types: `int8`, `int16`, `int32`, `int64`, `uint8`, `uint32`, `uint64`, `float32`, `float64`, `bool`, `str`, `void`, `ptr`, `ptr of T`.

### Lists, Groups, Scoped Memory, Imports & FFI

```python
use "math_utils.i"
link "m"
external to sqrt(x: float64) -> float64

group Player:
    name: str
    hp: int32

nums = [10, 20, 30]
nums.add(40)
hero = Player(name: "Alex", hp: 100)

memory 1024 bytes as box:
    box[0] = 255
    say box[0]

score: int64 = 42
p: ptr of int64 = address of score
value at p = 99
say score
```

Built-ins: `ask`, `write_file`, `append_file`, `read_file`, `file_exists`, `to_int`, `to_float`, `to_str`, `abs`, `min`, `max`, `exit`, `time_ms`, plus `s.len` and `str + str`.

---

## Testing & Releases

- Run the full test suite locally (requires Rust + `clang`):
  ```bash
  cargo test --all-targets
  ```
- **CI (`.github/workflows/test.yml`):** Runs `cargo test --all-targets`, `cargo build --release`, `i --version`, `i check` on all examples (including `--json` twice for cache verification), `i run` on all examples including `v2_ai_era.i`, `i test examples/v2_ai_era.i`, `i fuzz examples/v2_ai_era.i --runs 200`, `i prompt`, and `i new demo_app && i run demo_app/main.i`.
- **CD (`.github/workflows/release.yml`):** Pushing a tag like `v2.0.0` (or triggering `workflow_dispatch`) builds and publishes release binaries for Linux, Windows, and macOS.

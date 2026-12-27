# I Programming Language (`v1.0.0`)

**I** is a standalone programming language with clean, plain-English syntax and native LLVM `-O3` speed—zero semicolons, zero curly braces, zero GC, and a **100% pure Rust** compiler with **zero external crates**.

The `i` compiler emits modern **opaque-pointer LLVM IR (`.ll`)** and compiles directly to native machine code using `clang`.

---

## Requirements

Install **`clang`** (LLVM) once to compile `.i` programs to native executables:

- **Ubuntu / Debian:** `sudo apt install clang`
- **macOS:** `xcode-select --install`
- **Windows:** `winget install LLVM.LLVM`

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
| `i run <file.i>` | Compile with `clang -O3` in your temp folder and execute |
| `i build <file.i> [-o <out>] [--debug]` | Build a native executable (`-O3`, or `-O0 -g` with `--debug`) |
| `i ir <file.i>` | Print generated opaque-pointer LLVM IR to stdout |
| `i ast <file.i>` | Pretty-print the parsed AST to stdout |
| `i check <file.i>` | Run lexer, resolver, parser, and type checker (no `clang` needed) |
| `i fmt <file.i>` | Format `.i` source with clean 4-space indentation |
| `i --version` | Print `I Programming Language v1.0.0` |
| `i --help` | Show colored usage guide |

> Set `NO_COLOR=1` to disable ANSI colors in diagnostics and CLI output.

---

## Language Overview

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

### Functions, Conditions, and Loops

```python
to add(a: int64, b: int64) -> int64:
    give a + b

if add(20, 22) == 42:
    say "It works!"
else if false:
    say "Nope"
else:
    say "Unexpected"

repeat 3 times:
    say "Go!"

total: int64 = 0
repeat i from 1 to 100_000_000:
    total += i
say "Sum = {total}"
```

Supports `while`, `break`, `continue`, short-circuit `and` / `or`, `as` casts, and `sizeof(Type)`.

### Lists (`add`, `pop`, `len`, bounds checks)

```python
nums = [10, 20, 30]
nums.add(40)
last = nums.pop()
say nums[0]
say nums.len

repeat item in nums:
    say item
```

### Custom Data Groups (`group`)

```python
group Player:
    name: str
    hp: int32
    speed: float64

hero = Player(speed: 5.5, name: "Alex", hp: 100)
hero.hp -= 10
say "{hero.name} has {hero.hp} HP"
```

### Scoped Memory Blocks (`memory`)

Automatically freed on every exit path (normal end, `break`, `continue`, and `give`).

```python
memory 1024 bytes as box:
    box[0] = 255
    box[1] = 42
    say box[0]
```

### Multi-File Imports, Input, Files, and Standard Helpers

```python
use "math_utils.i"

name = ask "What is your name? "
say "Welcome, {name}!"

write_file("notes.txt", "Saved by I!")
if file_exists("notes.txt"):
    say read_file("notes.txt")
```

Built-ins: `ask`, `write_file`, `append_file`, `read_file`, `file_exists`, `to_int`, `to_float`, `to_str`, `abs`, `min`, `max`, `exit`, `time_ms`, plus `s.len` and `str + str`.

### External C Libraries (FFI) and Raw Pointers

```python
link "m"
external to sqrt(x: float64) -> float64
external to memset(dest: ptr, val: int32, count: int64) -> ptr

say sqrt(144.0)

score: int64 = 42
p: ptr of int64 = address of score
value at p = 99
say score
say p[0]

memory 16 bytes as buf:
    memset(buf, 65, 16)
    say buf[0]
```

---

## Testing & Releases

- Run the full test suite locally (requires Rust + `clang`):
  ```bash
  cargo test --all-targets
  ```
- **CI (`.github/workflows/test.yml`):** Runs `cargo test --all-targets`, `cargo build --release`, `i --version`, `i check` & `i run` on all examples (`hello.i`, `speed.i`, `milestone2.i`, `milestone3.i`, `milestone4.i`, `showcase.i`), and `i new demo_app && i run demo_app/main.i`.
- **CD (`.github/workflows/release.yml`):** Pushing a tag like `v1.0.0` (or triggering `workflow_dispatch`) builds and publishes:
  - `i-v1.0.0-linux-x86_64.tar.gz`
  - `i-v1.0.0-windows-x86_64.zip`
  - `i-v1.0.0-macos-arm64.tar.gz`

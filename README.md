# I Programming Language (`v4.0.0`)

**I** is a standalone systems programming language with clean, plain-English syntax, native LLVM `-O3` speed, and Blood-level systems features built in—zero semicolons, zero curly braces, zero GC, and a **100% pure Rust** compiler with **zero external crates**.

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
| `i run <file.i>` | Compile with `clang -O3` in your temp folder and execute |
| `i build <file.i> [-o <out>] [--debug\|--wasm]` | Build a native binary (`-O3` / `-O0 -g`) or WebAssembly module (`.wasm`) |
| `i test <file.i> [--no-cache]` | Run built-in `test` blocks (cached in `.i-cache/`) |
| `i fuzz <file.i> [--runs N]` | Fuzz built-in `fuzz` blocks with edge-case seeds (default `N=200`) |
| `i check <file.i> [--json] [--no-cache]` | Verify syntax, types, effects, errors & moves (strict JSON for agents) |
| `i add <name> --path <dir>` | Add a local path dependency to `i.toml` and `i.lock` |
| `i add <git_url>` | Clone a git package into `.i-packages/` and lock its commit hash |
| `i remove <name>` | Remove a dependency from `i.toml`, `i.lock`, and `.i-packages/` |
| `i ir <file.i>` | Print generated opaque-pointer LLVM IR to stdout |
| `i ast <file.i>` | Pretty-print the parsed AST to stdout |
| `i fmt <file.i>` | Format `.i` source with clean 4-space indentation |
| `i prompt` | Print a 1-page copy-pasteable I v4.0.0 specification for LLMs |
| `i --version` | Print `I Programming Language v4.0.0` |
| `i --help` | Show colored usage guide |

> Set `NO_COLOR=1` to disable ANSI colors in diagnostics and CLI output.

---

## What's New in v4.0.0

### 1. Effect Mocking (`with mock files` / `with mock io`)

Swap real disk and terminal I/O for deterministic in-memory mocks inside `test`, `fuzz`, or `main`:

```python
test "save_score writes without touching disk":
    with mock files:
        save_score("score.txt", 42)
        expect file_exists("score.txt")
        expect read_file("score.txt") == "42"
    with mock io:
        greet_user("Ada")
        expect contains(mock_output(), "Hello, Ada!")
```

Mock state automatically resets on normal exit, `break`, `continue`, `give`, `fail`, `try` error, and `expect` failure—including nested mock blocks.

### 2. Compile-Time `@derive(eq, show, json)`

Generate equality, display formatting, and JSON serialization directly from group definitions:

```python
@derive(eq, show, json)
group User:
    name: str
    age: int64

u1 = User(name: "Ada", age: 20)
u2 = User(name: "Ada", age: 20)
expect u1 == u2
say "User: {u1}"        # User(name: Ada, age: 20)
say to_json(u1)         # {"name":"Ada","age":20}
```

Using `==`, `!=`, `to_str`, `{u}`, or `to_json` on a group without the required derive produces a colored compile error with a direct hint.

### 3. Structured Concurrency (`parallel:` & `task`)

Run pure tasks concurrently across native threads (Unix `pthreads`, auto-linking `-lpthread`; Windows `CreateThread`):

```python
parallel:
    task left = sum_range(100)
    task right = sum_range(50)
say left + right
```

The typechecker enforces purity (no `needs` effects), rejects duplicate task names, and prevents conflicting `move` or `address of` across sibling tasks. All tasks auto-join at the end of the block.

### 4. Batteries-Included Stdlib

- `contains(s, sub) -> bool`
- `starts_with(s, prefix) -> bool`
- `ends_with(s, suffix) -> bool`
- `trim(s) -> str`
- `replace(s, old, new) -> str`
- `split(s, delim) -> list of str`
- `match_pattern(text, pattern) -> bool` (`*`, `?`, `^`, `$`, literals)
- `json_get(json, key) -> str can fail` (`"key not found"` / `"invalid json"`)

### 5. Built-in Package Manager (`i.toml` & `i.lock`)

```bash
i add mathlib --path ../mathlib
i add https://github.com/example/http_i.git
i remove mathlib
```

Imports like `use "mathlib"` automatically resolve through `i.toml` and `.i-packages/`.

---

## Core Language Highlights (v1.0 – v2.0)

- **Pure-by-Default Typed Effects (`needs`):** `io`, `files`, `memory`, `ffi` propagate across callers.
- **Checked Errors (`can fail`, `fail`, `try`, `or`):** Explicit `{ i1, T, ptr }` return values with zero hidden exceptions.
- **Ownership (`move`) & Escape Guard:** Use-after-move and escaping local pointers are caught at compile time.
- **Data, Memory, Pointers, Imports & FFI:** Lists, `group` structs, scoped `memory` blocks, `address of` / `value at`, `use`, `link`, `external to`.
- **Built-in Testing & Fuzzing:** `test`, `fuzz`, `expect`, `.i-cache/` FNV-1a caching, `i check --json`, `i prompt`, and `--wasm`.

---

## Testing & Releases

```bash
cargo test --all-targets
```

- **CI (`.github/workflows/test.yml`):** Runs `cargo test --all-targets`, `cargo build --release`, `i --version`, `i check` on all examples (including `--json`), `i run` on all examples including `v4_blood_level.i`, `i test` on `v2_ai_era.i` and `v4_blood_level.i`, `i fuzz` on `v2_ai_era.i`, `i prompt`, and `i new demo_app && i run demo_app/main.i`.
- **CD (`.github/workflows/release.yml`):** Pushing a tag like `v4.0.0` (or triggering `workflow_dispatch`) builds and publishes release binaries for Linux, Windows, and macOS.

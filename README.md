# I Programming Language (`v5.0.0`)

**I** is a standalone systems programming language with clean, plain-English syntax, native LLVM `-O3` speed, and Blood-level systems features built in—zero semicolons, zero curly braces, zero GC, and a **100% pure Rust** compiler with **zero external crates**.

The `i` compiler emits modern **opaque-pointer LLVM IR (`.ll`)** and compiles directly to native machine code (or **WebAssembly**) using `clang`—on Linux, macOS, Windows, and **Android phones via Termux**.

---

## Requirements

Install **`clang`** (LLVM) once to compile `.i` programs to native executables:

- **Ubuntu / Debian:** `sudo apt install clang`
- **Termux (Android):** `pkg install rust clang`
- **macOS:** `xcode-select --install`
- **Windows:** `winget install LLVM.LLVM`

For WebAssembly builds (`--wasm`), also ensure `lld` (`wasm-ld`) is installed (`sudo apt install clang lld` or `brew install llvm lld`).

---

## Build from Source

```bash
cargo build --release
```

Binary location: `target/release/i` (`target\release\i.exe` on Windows).

### Termux / Android

Run **I** natively on your Android phone with [Termux](https://termux.dev/):

```bash
pkg update
pkg install rust clang
./install-termux.sh
```

`install-termux.sh` verifies `cargo` and `clang`, compiles the release binary, and installs it to `$PREFIX/bin/i`. The compiler automatically respects `TMPDIR` and omits `-lpthread` on Android/Termux because Bionic includes pthread support built in.

---

## Quick Start

```bash
i new hello_app
cd hello_app
i run main.i
```

Or launch the interactive REPL:

```bash
i repl
```

---

## CLI Commands

| Command | Description |
| --- | --- |
| `i new <name>` | Create a starter folder (`main.i`, `.gitattributes`, `README.md`) |
| `i run <file.i>` | Compile with `clang -O3` in your temp folder and execute |
| `i repl` | Start the interactive REPL (`clang -O0`, `:help`, `:clear`, `:ir`, `:quit`) |
| `i build <file.i> [-o <out>] [--debug\|--wasm\|--release-unchecked]` | Build a native binary, WebAssembly module (`.wasm`), or contract-stripped release binary |
| `i test <file.i> [--no-cache]` | Run built-in `test` blocks (cached in `.i-cache/`) |
| `i fuzz <file.i> [--runs N]` | Fuzz built-in `fuzz` blocks with edge-case seeds (default `N=200`) |
| `i check <file.i> [--json] [--no-cache]` | Verify syntax, types, effects, errors, moves & match exhaustiveness |
| `i add <name> --path <dir>` | Add a local path dependency to `i.toml` and `i.lock` |
| `i add <git_url>` | Clone a git package into `.i-packages/` and lock its commit hash |
| `i remove <name>` | Remove a dependency from `i.toml`, `i.lock`, and `.i-packages/` |
| `i ir <file.i>` | Print generated opaque-pointer LLVM IR to stdout |
| `i ast <file.i>` | Pretty-print the parsed AST to stdout |
| `i fmt <file.i>` | Format `.i` source with clean 4-space indentation |
| `i prompt` | Print a 1-page copy-pasteable I v5.0.0 specification for LLMs |
| `i --version` | Print `I Programming Language v5.0.0` |
| `i --help` | Show colored usage guide |

> Set `NO_COLOR=1` to disable ANSI colors in diagnostics and CLI output.

---

## What's New in v5.0.0

### 1. Tagged Enums & Exhaustive `match` (`choice`)

Define algebraic data types in plain English and let the compiler verify every case is handled:

```python
choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

s = Status.Loading(percent: 75)
match s:
    Idle -> say "Waiting..."
    Loading(p) ->
        say "Loading: {p}%"
    Failed(msg) ->
        say "Error: {msg}"
```

- Supports unit variants (`Status.Idle`), payload variants (`Status.Loading(percent: 75)` or `Status.Loading(75)`), single-line and indented arms, and `_ ->` wildcard fallback.
- Lowered directly to compact tagged structs (`{ i32, [MAX_PAYLOAD_BYTES x i8] }`, or `{ i32 }` if unit-only) and LLVM `switch i32 %tag`.

### 2. Verification Contracts (`require` & `ensure`)

Enforce pre- and post-conditions right inside your functions:

```python
to withdraw(balance: int64, amount: int64) -> int64:
    require amount > 0
    require balance >= amount
    ensure result >= 0
    give balance - amount
```

- `require` checks run at function entry; `ensure` checks run before every `give` with immutable `result`.
- Violations print `contract violation (require|ensure) in '<fn>' at line <N>` and exit cleanly with status `1`.
- Always enabled in `i run`, `i test`, and `i fuzz`; strip checks for maximum speed with `i build file.i --release-unchecked`.

### 3. Interactive REPL (`i repl`) & Native Termux Support

- **`i repl`**: Instant `clang -O0` snippet execution with multi-line block support (end a block with a blank line), persistent declarations (`to`, `group`, `choice`, `const`, `external`), and `:help`, `:clear`, `:ir`, `:quit` commands.
- **Termux / Android**: Respects `TMPDIR`, automatically omits `-lpthread` on Android/Termux, and ships with `./install-termux.sh`.

---

## Core Language Highlights (v1.0 – v4.0)

- **Effect Mocking (`with mock files` / `with mock io`):** Deterministic in-memory mocks for disk and terminal I/O.
- **Compile-Time `@derive(eq, show, json)`:** Auto-generated equality, display formatting, and JSON serialization.
- **Structured Concurrency (`parallel:` & `task`):** Pure-only native multithreading (`pthreads` on Unix, `CreateThread` on Windows).
- **Batteries-Included Stdlib:** `contains`, `starts_with`, `ends_with`, `trim`, `replace`, `split`, `match_pattern`, `json_get`.
- **Built-in Package Manager:** `i.toml`, `i.lock`, `.i-packages/`, `i add` / `i remove`.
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

- **CI (`.github/workflows/test.yml`):** Runs `cargo test --all-targets`, `cargo build --release`, `i --version`, `i check` on all examples (including `--json`), `i run` on all examples including `v5_road_to_blood.i`, `i test` and `i fuzz` on `v2_ai_era.i` and `v5_road_to_blood.i`, `i repl` smoke test, `i prompt`, and `i new demo_app && i run demo_app/main.i`.
- **CD (`.github/workflows/release.yml`):** Pushing a tag like `v5.0.0` (or triggering `workflow_dispatch`) builds and publishes release binaries for Linux, Windows, and macOS.

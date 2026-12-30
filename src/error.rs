use std::collections::HashMap;
use std::env;
use std::path::Path;
use crate::token::Span;

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED_BOLD: &str = "\x1b[1;31m";
const GREEN_BOLD: &str = "\x1b[1;32m";
const BLUE_BOLD: &str = "\x1b[1;34m";
const CYAN: &str = "\x1b[36m";
const CYAN_BOLD: &str = "\x1b[1;36m";

fn use_color() -> bool {
    match env::var_os("NO_COLOR") {
        Some(v) if !v.is_empty() => false,
        _ => true,
    }
}

fn paint(code: &str, text: &str) -> String {
    if use_color() {
        format!("{code}{text}{RESET}")
    } else {
        text.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(span: Span, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span,
            hint: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// Computes the Levenshtein edit distance between two ASCII/UTF-8 strings.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            let del = prev[j] + 1;
            let ins = curr[j - 1] + 1;
            let sub = prev[j - 1] + cost;
            curr[j] = del.min(ins).min(sub);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Returns the closest candidate name when it is a likely typo.
pub fn closest_match<'a, I>(target: &str, candidates: I) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    let max_dist = if target.len() <= 3 { 1 } else if target.len() <= 6 { 2 } else { 3 };
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        if cand == target {
            continue;
        }
        let d = edit_distance(target, cand);
        if d <= max_dist {
            match best {
                Some((_, best_d)) if d >= best_d => {}
                _ => best = Some((cand, d)),
            }
        }
    }
    best.map(|(s, _)| s)
}

pub fn suggest_hint(message: &str) -> String {
    let m = message.to_ascii_lowercase();
    if m.contains("expected ':'") {
        "Add ':' at the end of the header line before the indented block.".to_string()
    } else if m.contains("mixed tabs and spaces") {
        "Use spaces only (4 spaces per indent level) — do not mix tabs and spaces.".to_string()
    } else if m.contains("indented block") || m.contains("inconsistent indentation") {
        "Indent block lines consistently with 4 spaces.".to_string()
    } else if m.contains("unterminated string") {
        "Close the text literal with a matching double quote '\"'.".to_string()
    } else if m.contains("unclosed '{'") {
        "Close the interpolated expression with '}' inside the string.".to_string()
    } else if m.contains("outside a loop") {
        "Use 'break' and 'continue' only inside a 'repeat' or 'while' loop.".to_string()
    } else if m.contains("constant") {
        "Constants declared with 'const' cannot be changed. Remove 'const' if it needs to vary.".to_string()
    } else if m.contains("unknown variable") || m.contains("undefined variable") {
        "Check the spelling, or define the variable first (for example: score = 0).".to_string()
    } else if m.contains("unknown function") || m.contains("unknown group") {
        "Check the spelling, define it with 'to' / 'group', or import it with 'use \"file.i\"'.".to_string()
    } else if m.contains("missing return") || m.contains("must give a value") {
        "Add 'give <value>' to return a result, or remove '-> <type>' from the header.".to_string()
    } else if m.contains("expected type") {
        "Valid types: int8, int16, int32, int64, uint8, uint32, uint64, float32, float64, bool, str, ptr, ptr of T, or a group name.".to_string()
    } else if m.contains("address of") || m.contains("value at") || m.contains("pointer") {
        "Use 'address of <var>' to get a pointer and 'value at <ptr>' to read or write through it.".to_string()
    } else if m.contains("non-exhaustive") {
        "Add the missing variant arm(s) or a '_ ->' fallback arm to handle every case.".to_string()
    } else if m.contains("require") || m.contains("ensure") {
        "Use 'require <bool>' or 'ensure <bool>' inside a 'to' function ('result' holds the return value in 'ensure').".to_string()
    } else {
        "Check the highlighted line for typos, missing ':', or mismatched types.".to_string()
    }
}

fn caret_padding(line: &str, col: usize) -> String {
    let mut pad = String::new();
    let target = col.saturating_sub(1);
    let mut count = 0usize;
    for ch in line.chars() {
        if count >= target {
            break;
        }
        if ch == '\t' {
            pad.push('\t');
        } else {
            pad.push(' ');
        }
        count += 1;
    }
    if target > count {
        pad.push_str(&" ".repeat(target - count));
    }
    pad
}

pub fn render_diagnostic(diag: &Diagnostic, sources: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let line_no = diag.span.line.max(1);
    let col_no = diag.span.col.max(1);
    let caret_len = diag.span.len.max(1);

    out.push_str(&format!(
        "{} {}\n",
        paint(RED_BOLD, "error:"),
        paint(BOLD, &diag.message)
    ));
    out.push_str(&format!(
        "  {} {}:{}:{}\n",
        paint(BLUE_BOLD, "-->"),
        diag.span.file,
        line_no,
        col_no
    ));

    if let Some(src) = sources.get(&diag.span.file) {
        if let Some(text) = src.lines().nth(line_no - 1) {
            let gutter_w = line_no.to_string().len().max(2);
            let blank = " ".repeat(gutter_w);
            let pipe = paint(BLUE_BOLD, "|");
            let num = paint(BLUE_BOLD, &format!("{line_no:>gutter_w$}"));
            let pad = caret_padding(text, col_no);
            let carets = paint(RED_BOLD, &"^".repeat(caret_len));
            out.push_str(&format!("  {blank} {pipe}\n"));
            out.push_str(&format!("  {num} {pipe} {text}\n"));
            out.push_str(&format!("  {blank} {pipe} {pad}{carets}\n"));
            out.push_str(&format!("  {blank} {pipe}\n"));
        }
    }

    let hint = diag
        .hint
        .clone()
        .unwrap_or_else(|| suggest_hint(&diag.message));
    out.push_str(&format!(
        "  {} {}\n",
        paint(CYAN_BOLD, "hint:"),
        paint(CYAN, &hint)
    ));
    out
}

pub fn print_diagnostics(diags: &[Diagnostic], sources: &HashMap<String, String>) {
    for d in diags {
        eprint!("{}", render_diagnostic(d, sources));
        eprintln!();
    }
}

pub fn print_error(message: &str, hint: Option<&str>) {
    eprintln!("{} {}", paint(RED_BOLD, "error:"), paint(BOLD, message));
    if let Some(h) = hint {
        eprintln!("  {} {}", paint(CYAN_BOLD, "hint:"), paint(CYAN, h));
    }
}

pub fn print_file_error(path: &Path, message: &str, hint: &str) {
    eprintln!("{} {}", paint(RED_BOLD, "error:"), paint(BOLD, message));
    eprintln!("  {} {}:1:1", paint(BLUE_BOLD, "-->"), path.display());
    eprintln!("  {} {}", paint(CYAN_BOLD, "hint:"), paint(CYAN, hint));
}

pub fn print_clang_missing_error() {
    print_error(
        "Could not find 'clang' in your PATH (needed to compile I to native code).",
        None,
    );
    eprintln!(
        "  {} {}",
        paint(CYAN_BOLD, "hint:"),
        paint(CYAN, "Install LLVM/clang for your operating system:")
    );
    eprintln!("    {} sudo apt install clang", paint(DIM, "Ubuntu/Debian:"));
    eprintln!("    {} pkg install rust clang", paint(DIM, "Termux:       "));
    eprintln!("    {} xcode-select --install", paint(DIM, "macOS:        "));
    eprintln!("    {} winget install LLVM.LLVM", paint(DIM, "Windows:      "));
}

pub fn print_wasm_missing_hint(stderr: &str) {
    print_error(
        &format!("Could not link WebAssembly module:\n{}", stderr.trim()),
        None,
    );
    eprintln!(
        "  {} {}",
        paint(CYAN_BOLD, "hint:"),
        paint(CYAN, "WebAssembly builds require clang with the wasm32 target and lld (wasm-ld):")
    );
    eprintln!("    {} sudo apt install clang lld", paint(DIM, "Ubuntu/Debian:"));
    eprintln!("    {} brew install llvm lld", paint(DIM, "macOS:        "));
    eprintln!("    {} winget install LLVM.LLVM", paint(DIM, "Windows:      "));
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub fn render_diagnostics_json(ok: bool, cached: bool, diags: &[Diagnostic]) -> String {
    let mut items = Vec::with_capacity(diags.len());
    for d in diags {
        let hint = d
            .hint
            .clone()
            .unwrap_or_else(|| suggest_hint(&d.message));
        items.push(format!(
            "{{\"severity\":\"error\",\"file\":\"{}\",\"line\":{},\"column\":{},\"message\":\"{}\",\"hint\":\"{}\"}}",
            json_escape(&d.span.file),
            d.span.line.max(1),
            d.span.col.max(1),
            json_escape(&d.message),
            json_escape(&hint),
        ));
    }
    format!(
        "{{\"ok\": {}, \"cached\": {}, \"diagnostics\": [{}]}}\n",
        if ok { "true" } else { "false" },
        if cached { "true" } else { "false" },
        items.join(", ")
    )
}

pub fn print_success(message: &str) {
    println!("{} {}", paint(GREEN_BOLD, "ok:"), message);
}

pub fn print_version(version: &str) {
    println!("I Programming Language v{version}");
}

pub fn print_prompt() {
    print!(
        "{}",
        r#"# I Programming Language v5.0.0 — Compact AI/LLM Specification

## Core Syntax Rules
- File extension: `.i`. Indentation-based (4 spaces), `#` comments, no semicolons, no curly braces.
- Numbers: `42`, `1_000_000`, `0xFF`, `0b1010`, `3.14`.
- Strings: `"Hello, {name}!"` with escapes `\n`, `\r`, `\t`, `\\`, `\"`, `\{`, `\}`.
- Types: `int8`, `int16`, `int32`, `int64`, `uint8`, `uint32`, `uint64`, `float32`, `float64`, `bool`, `str`, `void`, `ptr`, `ptr of T`.
- Variables & constants: `x = 10`, `score: int32 = 0`, `const MAX_HP = 100`.
- Casts & size: `x as float64`, `sizeof(int64)`.
- Control flow: `if cond:`, `else if cond:`, `else:`, `while cond:`, `repeat 5 times:`, `repeat i from 1 to 10:`, `repeat item in list:`, `break`, `continue`.
- Operators: `+ - * / %`, `== != < <= > >=`, short-circuit `and` / `or`, `not`, `= += -= *= /=`.

## Tagged Enums & Exhaustive `match` (`choice`)
```
choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

s = Status.Loading(percent: 75)
match s:
    Idle ->
        say "Waiting..."
    Loading(p) ->
        say "Loading: {p}%"
    Failed(msg) ->
        say "Error: {msg}"
```
- Supports single-line (`Idle -> say "ok"`) and indented block arms, plus `_ ->` wildcard fallback.
- Compile-time exhaustiveness rejects missing variants with the exact missing name(s).

## Verification Contracts (`require` & `ensure`)
```
to withdraw(balance: int64, amount: int64) -> int64:
    require amount > 0
    require balance >= amount
    ensure result >= 0
    give balance - amount
```
- `require` runs at function entry; `ensure` runs before every `give` with immutable `result`.
- Fails cleanly with `contract violation (require|ensure) in '<fn>' at line <N>`.
- Strip checks for production with `i build file.i --release-unchecked` (always on in `run`/`test`/`fuzz`).

## Functions & Pure-by-Default Effects (`needs`)
- Functions use `to` and return with `give`:
  ```
  to add(a: int64, b: int64) -> int64:
      give a + b
  ```
- Functions are PURE by default. Declare side effects with `needs`:
  - `io`: `say`, `ask`
  - `files`: `write_file`, `append_file`, `read_file`, `file_exists`
  - `memory`: `memory N bytes as buf:`, `address of`, `value at`
  - `ffi`: calling `external to` C functions
- Effect propagation: calling a function with effect `E` requires the caller to also declare `needs E`.
- Top-level `main`, `test`, and `fuzz` blocks allow all effects implicitly.

## Effect Mocking (`with mock files` / `with mock io`)
```
test "save_score writes without touching disk":
    with mock files:
        save_score("score.txt", 42)
        expect file_exists("score.txt")
        expect read_file("score.txt") == "42"
    with mock io:
        say "hello"
        expect contains(mock_output(), "hello")
```
- Deterministic in-memory mocks, auto-cleared on normal exit, `break`, `continue`, `give`, `fail`, `try` error, or `expect` failure.

## Compile-Time `@derive(eq, show, json)`
```
@derive(eq, show, json)
group User:
    name: str
    age: int64
```
- `eq`: enables `==` and `!=` comparing every field (`strcmp` for `str`).
- `show`: enables `to_str(u)` and `{u}` formatted as `User(name: Ada, age: 20)`.
- `json`: enables `to_json(u) -> str` emitting valid escaped JSON.

## Structured Concurrency (`parallel:` & `task`)
```
parallel:
    task left = compute(10)
    task right = compute(20)
say left + right
```
- Tasks must call pure functions (no `needs` effects, no conflicting `move` or `address of`).
- Auto-joins all tasks at end of block and exposes task names in the enclosing scope.

## Checked Errors (`can fail`, `fail`, `try`, `or`)
```
to divide(a: int64, b: int64) -> int64 can fail:
    if b == 0:
        fail "cannot divide by zero"
    give a / b
safe = divide(10, 0) or 0
v = try divide(100, 5)
```

## Ownership (`move`), Data, Memory, Pointers, Imports & FFI
- `owned = move nums` transfers ownership; using a moved variable is a compile error.
- Lists: `nums = [10, 20]`, `nums.add(30)`, `last = nums.pop()`, `nums[0]`, `nums.len`.
- Scoped memory: `memory 1024 bytes as box:` (auto-freed on every exit).
- Pointers: `p: ptr of int64 = address of score`, `value at p`, `null`.
- Imports & packages: `use "math_utils.i"`, `use "dep_name"` (via `i.toml` / `.i-packages/`).
- FFI: `link "m"`, `external to sqrt(x: float64) -> float64`.

## Stdlib Helpers
- Strings: `contains(s, sub)`, `starts_with(s, prefix)`, `ends_with(s, suffix)`, `trim(s)`, `replace(s, old, new)`, `split(s, delim) -> list of str`.
- Matching & JSON: `match_pattern(text, pattern)` (`*`, `?`, `^`, `$`), `json_get(json, key) -> str can fail`, `to_json(x)`.
- I/O & conversion: `say`, `ask`, `write_file`, `append_file`, `read_file`, `file_exists`, `mock_output()`, `to_int`, `to_float`, `to_str`, `abs`, `min`, `max`, `time_ms`, `exit`.

## Built-in Verification
```
test "addition works":
    expect add(2, 3) == 5

fuzz "adding zero is identity" with x: int64:
    expect add(x, 0) == x
```

## CLI Commands
- `i new <name>` — create starter project
- `i run <file.i>` — compile (`clang -O3`) and execute
- `i repl` — interactive REPL (`:help`, `:clear`, `:ir`, `:quit`)
- `i build <file.i> [-o <out>] [--debug] [--wasm] [--release-unchecked]` — build native binary or WebAssembly
- `i test <file.i> [--no-cache]` — run all `test` blocks (cached in `.i-cache/`)
- `i fuzz <file.i> [--runs N]` — fuzz all `fuzz` blocks (default N=200)
- `i check <file.i> [--json] [--no-cache]` — check syntax/types/effects/errors/moves/exhaustiveness
- `i add <name> --path <dir>` | `i add <git_url>` | `i remove <name>` — manage packages (`i.toml` / `i.lock`)
- `i ir <file.i>` | `i ast <file.i>` | `i fmt <file.i>` | `i prompt` | `i --version`
"#
    );
}

pub fn print_help(version: &str) {
    println!(
        "{} {}",
        paint(BOLD, "I Programming Language"),
        paint(CYAN, &format!("v{version}"))
    );
    println!(
        "{}",
        paint(DIM, "Plain-English syntax. Native LLVM speed. Built for the AI era.")
    );
    println!();
    println!("{}", paint(BOLD, "Commands:"));
    println!("  {}  Create a new starter project folder", paint(CYAN_BOLD, "i new <name>                                "));
    println!("  {}  Compile with clang -O3 and execute", paint(CYAN_BOLD, "i run <file.i>                              "));
    println!("  {}  Start interactive I REPL (clang -O0)", paint(CYAN_BOLD, "i repl                                      "));
    println!("  {}  Build binary (--debug/--wasm/--release-unchecked)", paint(CYAN_BOLD, "i build <file.i> [-o <out>] [flags]         "));
    println!("  {}  Run built-in test blocks", paint(CYAN_BOLD, "i test <file.i> [--no-cache]                "));
    println!("  {}  Run built-in fuzz blocks (default 200)", paint(CYAN_BOLD, "i fuzz <file.i> [--runs N]                  "));
    println!("  {}  Check syntax, types, effects & ownership", paint(CYAN_BOLD, "i check <file.i> [--json] [--no-cache]      "));
    println!("  {}  Add local path dependency to i.toml", paint(CYAN_BOLD, "i add <name> --path <dir>                   "));
    println!("  {}  Clone git package into .i-packages/", paint(CYAN_BOLD, "i add <git_url>                             "));
    println!("  {}  Remove dependency from i.toml & lock", paint(CYAN_BOLD, "i remove <name>                             "));
    println!("  {}  Print generated LLVM IR to stdout", paint(CYAN_BOLD, "i ir <file.i>                               "));
    println!("  {}  Pretty-print parsed AST to stdout", paint(CYAN_BOLD, "i ast <file.i>                              "));
    println!("  {}  Format source with 4-space indent", paint(CYAN_BOLD, "i fmt <file.i>                              "));
    println!("  {}  Print 1-page AI/LLM language spec", paint(CYAN_BOLD, "i prompt                                    "));
    println!();
    println!("{}", paint(BOLD, "Options:"));
    println!("  {}  Print compiler version", paint(CYAN_BOLD, "i --version, -V                             "));
    println!("  {}  Show this help message", paint(CYAN_BOLD, "i --help, -h                                "));
    println!();
    println!(
        "{} Set NO_COLOR=1 to disable ANSI color output.",
        paint(DIM, "Tip:")
    );
}

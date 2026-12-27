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
    eprintln!("    {} xcode-select --install", paint(DIM, "macOS:        "));
    eprintln!("    {} winget install LLVM.LLVM", paint(DIM, "Windows:      "));
}

pub fn print_success(message: &str) {
    println!("{} {}", paint(GREEN_BOLD, "ok:"), message);
}

pub fn print_version(version: &str) {
    println!("I Programming Language v{version}");
}

pub fn print_help(version: &str) {
    println!(
        "{} {}",
        paint(BOLD, "I Programming Language"),
        paint(CYAN, &format!("v{version}"))
    );
    println!(
        "{}",
        paint(DIM, "Plain-English syntax compiled to native speed via LLVM.")
    );
    println!();
    println!("{}", paint(BOLD, "Commands:"));
    println!("  {}  Create a new starter project folder", paint(CYAN_BOLD, "i new <name>                       "));
    println!("  {}  Compile with clang -O3 and execute", paint(CYAN_BOLD, "i run <file.i>                     "));
    println!("  {}  Build a native executable", paint(CYAN_BOLD, "i build <file.i> [-o <out>] [--debug]"));
    println!("  {}  Print generated LLVM IR to stdout", paint(CYAN_BOLD, "i ir <file.i>                      "));
    println!("  {}  Pretty-print parsed AST to stdout", paint(CYAN_BOLD, "i ast <file.i>                     "));
    println!("  {}  Check syntax and types only", paint(CYAN_BOLD, "i check <file.i>                   "));
    println!("  {}  Format source with 4-space indent", paint(CYAN_BOLD, "i fmt <file.i>                     "));
    println!();
    println!("{}", paint(BOLD, "Options:"));
    println!("  {}  Print compiler version", paint(CYAN_BOLD, "i --version, -V                    "));
    println!("  {}  Show this help message", paint(CYAN_BOLD, "i --help, -h                       "));
    println!();
    println!(
        "{} Set NO_COLOR=1 to disable ANSI color output.",
        paint(DIM, "Tip:")
    );
}

mod ast;
mod codegen;
mod lexer;
mod parser;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use ast::Diagnostic;

fn print_usage() {
    eprintln!("I Language Compiler v0.2");
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  i build <file.i> [-o <output>]    Emit LLVM IR (.ll) and compile with clang -O3");
    eprintln!("  i emit-ir <file.i> [-o <file.ll>] Emit modern LLVM IR (.ll) only");
    eprintln!("  i check <file.i>                  Run lexer, parser, and type checker");
}

fn invoke_clang(ll_path: &Path, bin_path: &Path) -> Result<(), String> {
    let output = Command::new("clang")
        .arg("-O3")
        .arg(ll_path)
        .arg("-o")
        .arg(bin_path)
        .output()
        .map_err(|err| format!("failed to launch clang (is LLVM/clang installed?): {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("clang -O3 failed:\n{stderr}"));
    }
    Ok(())
}

fn report_diagnostics(path: &Path, source: &str, diags: &[Diagnostic]) {
    let lines: Vec<&str> = source.lines().collect();
    for d in diags {
        eprintln!("error: {} ({}:{}:{})", d.message, path.display(), d.line, d.col);
        if let Some(text) = lines.get(d.line.saturating_sub(1)) {
            eprintln!("  {:>4} | {}", d.line, text);
            eprintln!("       | {}^", " ".repeat(d.col.saturating_sub(1)));
        }
        if let Some(hint) = &d.hint {
            eprintln!("  hint: {hint}");
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let cmd = args[1].as_str();
    let input_path = PathBuf::from(&args[2]);
    let mut output_override: Option<PathBuf> = None;

    let mut i = 3;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() {
            output_override = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else {
            eprintln!("error: unrecognized option '{}'", args[i]);
            print_usage();
            process::exit(1);
        }
    }

    let source = match fs::read_to_string(&input_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("error: cannot read '{}': {}", input_path.display(), err);
            process::exit(1);
        }
    };

    let tokens = match lexer::tokenize(&source) {
        Ok(t) => t,
        Err(diags) => {
            report_diagnostics(&input_path, &source, &diags);
            process::exit(1);
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(diags) => {
            report_diagnostics(&input_path, &source, &diags);
            process::exit(1);
        }
    };

    if let Err(diags) = codegen::check(&program) {
        report_diagnostics(&input_path, &source, &diags);
        process::exit(1);
    }

    if cmd == "check" {
        println!("ok: {} passed syntax and type checks", input_path.display());
        return;
    }

    let llvm_ir = codegen::emit_llvm_ir(&program);
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");

    match cmd {
        "emit-ir" => {
            let ll_path = output_override.unwrap_or_else(|| PathBuf::from(format!("{stem}.ll")));
            if let Err(err) = fs::write(&ll_path, &llvm_ir) {
                eprintln!("error: failed to write '{}': {}", ll_path.display(), err);
                process::exit(1);
            }
            println!("wrote {}", ll_path.display());
        }
        "build" => {
            let ll_path = PathBuf::from(format!("{stem}.ll"));
            let bin_path = output_override.unwrap_or_else(|| PathBuf::from(stem));
            if let Err(err) = fs::write(&ll_path, &llvm_ir) {
                eprintln!("error: failed to write '{}': {}", ll_path.display(), err);
                process::exit(1);
            }
            if let Err(msg) = invoke_clang(&ll_path, &bin_path) {
                eprintln!("error: {msg}");
                process::exit(1);
            }
            println!("built {} (via clang -O3 from {})", bin_path.display(), ll_path.display());
        }
        _ => {
            eprintln!("error: unknown command '{cmd}'");
            print_usage();
            process::exit(1);
        }
    }
}

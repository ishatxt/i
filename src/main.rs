mod ast;
mod codegen;
mod lexer;
mod parser;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use ast::{Diagnostic, Program, Stmt, StmtKind};

fn print_usage() {
    eprintln!("I Language Compiler v0.4");
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  i run <file.i>                    Compile with clang -O3 and execute immediately");
    eprintln!("  i build <file.i> [-o <output>]    Emit LLVM IR (.ll) and compile with clang -O3");
    eprintln!("  i emit-ir <file.i> [-o <file.ll>] Emit modern LLVM IR (.ll) only");
    eprintln!("  i check <file.i>                  Run lexer, parser, and type checker");
}

fn collect_link_libs(program: &Program) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut libs = Vec::new();
    for stmt in &program.statements {
        if let StmtKind::Link(name) = &stmt.kind {
            let flag = if name.starts_with("-l") {
                name.clone()
            } else {
                format!("-l{name}")
            };
            if seen.insert(flag.clone()) {
                libs.push(flag);
            }
        }
    }
    libs
}

fn invoke_clang(ll_path: &Path, bin_path: &Path, link_libs: &[String]) -> Result<(), String> {
    let mut cmd = Command::new("clang");
    cmd.arg("-O3").arg(ll_path).arg("-o").arg(bin_path);
    for flag in link_libs {
        cmd.arg(flag);
    }

    let output = cmd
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

fn load_file_recursive(
    file_path: &Path,
    is_entry: bool,
    visited: &mut HashSet<PathBuf>,
    imported_defs: &mut Vec<Stmt>,
    entry_stmts: &mut Vec<Stmt>,
) -> Result<(), ()> {
    let canonical = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if !visited.insert(canonical) {
        return Ok(());
    }

    let source = match fs::read_to_string(file_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("error: cannot read '{}': {}", file_path.display(), err);
            return Err(());
        }
    };

    let tokens = match lexer::tokenize(&source) {
        Ok(t) => t,
        Err(diags) => {
            report_diagnostics(file_path, &source, &diags);
            return Err(());
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(diags) => {
            report_diagnostics(file_path, &source, &diags);
            return Err(());
        }
    };

    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));

    for stmt in program.statements {
        match &stmt.kind {
            StmtKind::Use(rel) => {
                let target = base_dir.join(rel);
                load_file_recursive(&target, false, visited, imported_defs, entry_stmts)?;
            }
            StmtKind::Fn { .. }
            | StmtKind::Group { .. }
            | StmtKind::External { .. }
            | StmtKind::Link(_) => {
                if is_entry {
                    entry_stmts.push(stmt);
                } else {
                    imported_defs.push(stmt);
                }
            }
            _ => {
                if is_entry {
                    entry_stmts.push(stmt);
                }
            }
        }
    }

    Ok(())
}

fn load_program_with_imports(entry_path: &Path) -> Result<Program, ()> {
    let mut visited = HashSet::new();
    let mut imported_defs = Vec::new();
    let mut entry_stmts = Vec::new();

    load_file_recursive(entry_path, true, &mut visited, &mut imported_defs, &mut entry_stmts)?;

    imported_defs.extend(entry_stmts);
    Ok(Program { statements: imported_defs })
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

    let program = match load_program_with_imports(&input_path) {
        Ok(p) => p,
        Err(()) => process::exit(1),
    };

    if let Err(diags) = codegen::check(&program) {
        let source = fs::read_to_string(&input_path).unwrap_or_default();
        report_diagnostics(&input_path, &source, &diags);
        process::exit(1);
    }

    if cmd == "check" {
        println!("ok: {} passed syntax and type checks", input_path.display());
        return;
    }

    let llvm_ir = codegen::emit_llvm_ir(&program);
    let link_libs = collect_link_libs(&program);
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
            if let Err(msg) = invoke_clang(&ll_path, &bin_path, &link_libs) {
                eprintln!("error: {msg}");
                process::exit(1);
            }
            println!("built {} (via clang -O3 from {})", bin_path.display(), ll_path.display());
        }
        "run" => {
            let pid = process::id();
            let tmp_dir = env::temp_dir();
            let ll_path = tmp_dir.join(format!("i_run_{stem}_{pid}.ll"));
            let bin_path = tmp_dir.join(format!("i_run_{stem}_{pid}"));
            if let Err(err) = fs::write(&ll_path, &llvm_ir) {
                eprintln!("error: failed to write '{}': {}", ll_path.display(), err);
                process::exit(1);
            }
            if let Err(msg) = invoke_clang(&ll_path, &bin_path, &link_libs) {
                let _ = fs::remove_file(&ll_path);
                let _ = fs::remove_file(&bin_path);
                eprintln!("error: {msg}");
                process::exit(1);
            }
            let status = Command::new(&bin_path).status();
            let _ = fs::remove_file(&ll_path);
            let _ = fs::remove_file(&bin_path);
            match status {
                Ok(s) => process::exit(s.code().unwrap_or(1)),
                Err(err) => {
                    eprintln!("error: failed to execute '{}': {err}", bin_path.display());
                    process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("error: unknown command '{cmd}'");
            print_usage();
            process::exit(1);
        }
    }
}

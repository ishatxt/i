use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, Write};
use std::process::{self, Command};
use crate::ast::{Stmt, StmtKind};
use crate::{cli, codegen, error, lexer, parser, typecheck};

fn stmts_have_parallel(stmts: &[Stmt]) -> bool {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Parallel { .. } => return true,
            StmtKind::If { then_body, else_ifs, else_body, .. } => {
                if stmts_have_parallel(then_body)
                    || else_ifs.iter().any(|(_, b)| stmts_have_parallel(b))
                    || stmts_have_parallel(else_body)
                {
                    return true;
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::Repeat { body, .. }
            | StmtKind::Memory { body, .. }
            | StmtKind::WithMock { body, .. }
            | StmtKind::Fn { body, .. }
            | StmtKind::Test { body, .. }
            | StmtKind::Fuzz { body, .. } => {
                if stmts_have_parallel(body) {
                    return true;
                }
            }
            StmtKind::Match { arms, .. } => {
                if arms.iter().any(|arm| stmts_have_parallel(&arm.body)) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn is_decl_only(stmts: &[Stmt]) -> bool {
    !stmts.is_empty()
        && stmts.iter().all(|s| {
            matches!(
                s.kind,
                StmtKind::Fn { .. }
                    | StmtKind::Group { .. }
                    | StmtKind::Choice { .. }
                    | StmtKind::External { .. }
                    | StmtKind::Use(_)
                    | StmtKind::Link(_)
                    | StmtKind::Let { is_const: true, .. }
            )
        })
}

fn collect_link_libs(stmts: &[Stmt]) -> Vec<String> {
    let mut libs = Vec::new();
    for s in stmts {
        if let StmtKind::Link(lib) = &s.kind {
            let flag = if lib.starts_with('-') {
                lib.clone()
            } else {
                format!("-l{lib}")
            };
            if !libs.iter().any(|existing| existing == &flag) {
                libs.push(flag);
            }
        }
    }
    if stmts_have_parallel(stmts)
        && !cfg!(windows)
        && !cli::is_android_or_termux()
        && !libs.iter().any(|l| l == "-lpthread")
    {
        libs.push("-lpthread".to_string());
    }
    libs
}

fn print_repl_help() {
    println!("REPL commands:");
    println!("  :help    Show this help message");
    println!("  :clear   Clear saved definitions and last IR");
    println!("  :ir      Print LLVM IR from the last compiled snippet");
    println!("  :quit    Exit the REPL (also :exit)");
    println!();
    println!("Tip: Lines ending with ':' start a multi-line block. Submit with a blank line.");
}

fn eval_snippet(
    decls: &mut Vec<String>,
    last_ir: &mut String,
    snippet: &str,
    eval_id: u64,
) {
    let trimmed_snippet = snippet.trim();
    if trimmed_snippet.is_empty() {
        return;
    }

    // Parse the new snippet alone first to check if it only adds definitions.
    let snippet_is_decl = match lexer::tokenize("<repl>", snippet) {
        Ok(tokens) => match parser::parse(&tokens) {
            Ok(prog) => is_decl_only(&prog.statements),
            Err(_) => false,
        },
        Err(_) => false,
    };

    let combined = if decls.is_empty() {
        snippet.to_string()
    } else {
        format!("{}\n\n{}", decls.join("\n\n"), snippet)
    };

    let mut sources = HashMap::new();
    sources.insert("<repl>".to_string(), combined.clone());

    let tokens = match lexer::tokenize("<repl>", &combined) {
        Ok(t) => t,
        Err(diags) => {
            error::print_diagnostics(&diags, &sources);
            return;
        }
    };
    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(diags) => {
            error::print_diagnostics(&diags, &sources);
            return;
        }
    };
    if let Err(diags) = typecheck::check(&program) {
        error::print_diagnostics(&diags, &sources);
        return;
    }

    let ir = codegen::emit_llvm_ir_with_options(
        &program,
        codegen::CompileMode::Normal,
        cfg!(windows),
        true,
    );
    *last_ir = ir.clone();

    if snippet_is_decl {
        decls.push(snippet.to_string());
        println!("defined");
        return;
    }

    let tmp_dir = cli::temp_dir();
    let pid = process::id();
    let ll_path = tmp_dir.join(format!("i_repl_{pid}_{eval_id}.ll"));
    let bin_path = cli::exe_path_for(tmp_dir.join(format!("i_repl_{pid}_{eval_id}")));

    if let Err(err) = fs::write(&ll_path, &ir) {
        error::print_error(
            &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
            Some("Check TMPDIR or system temp directory permissions."),
        );
        return;
    }

    let link_libs = collect_link_libs(&program.statements);
    if cli::invoke_clang_with_flags(&ll_path, &bin_path, &link_libs, &["-O0"]).is_err() {
        let _ = fs::remove_file(&ll_path);
        let _ = fs::remove_file(&bin_path);
        return;
    }

    let status = Command::new(&bin_path).status();
    let _ = fs::remove_file(&ll_path);
    let _ = fs::remove_file(&bin_path);
    if let Err(err) = status {
        error::print_error(
            &format!("Could not run REPL snippet: {err}"),
            Some("Check that your temp directory allows executing binaries."),
        );
    }
}

pub fn run_repl() -> i32 {
    println!("I Programming Language v{} — Interactive REPL", cli::VERSION);
    println!("Type :help for commands, :quit to exit.");

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut decls: Vec<String> = Vec::new();
    let mut last_ir = String::new();
    let mut block_buf: Vec<String> = Vec::new();
    let mut in_block = false;
    let mut eval_id: u64 = 0;

    loop {
        if in_block {
            print!("... ");
        } else {
            print!("i> ");
        }
        let _ = io::stdout().flush();

        let mut line = String::new();
        let bytes = match reader.read_line(&mut line) {
            Ok(n) => n,
            Err(err) => {
                error::print_error(&format!("Failed reading input: {err}"), None);
                return 1;
            }
        };

        if bytes == 0 {
            if !block_buf.is_empty() {
                eval_id += 1;
                let snippet = block_buf.join("\n");
                block_buf.clear();
                eval_snippet(&mut decls, &mut last_ir, &snippet, eval_id);
            }
            println!();
            return 0;
        }

        let line_no_nl = line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line_no_nl.trim();

        if !in_block {
            if trimmed.is_empty() {
                continue;
            }
            match trimmed {
                ":quit" | ":exit" => return 0,
                ":help" => {
                    print_repl_help();
                    continue;
                }
                ":clear" => {
                    decls.clear();
                    last_ir.clear();
                    println!("cleared");
                    continue;
                }
                ":ir" => {
                    if last_ir.is_empty() {
                        println!("(no IR generated yet)");
                    } else {
                        print!("{last_ir}");
                    }
                    continue;
                }
                _ => {}
            }

            if trimmed.ends_with(':') {
                in_block = true;
                block_buf.push(line_no_nl.to_string());
            } else {
                eval_id += 1;
                eval_snippet(&mut decls, &mut last_ir, line_no_nl, eval_id);
            }
        } else if trimmed.is_empty() {
            in_block = false;
            eval_id += 1;
            let snippet = block_buf.join("\n");
            block_buf.clear();
            eval_snippet(&mut decls, &mut last_ir, &snippet, eval_id);
        } else {
            block_buf.push(line_no_nl.to_string());
        }
    }
}

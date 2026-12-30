use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use crate::ast::{Program, Stmt, StmtKind};
use crate::error::Diagnostic;
use crate::token::Span;
use crate::{lexer, parser, pkg};

pub struct ResolvedUnit {
    pub program: Program,
    pub sources: HashMap<String, String>,
    pub link_libs: Vec<String>,
    pub has_parallel: bool,
}

fn stmts_have_parallel(stmts: &[Stmt]) -> bool {
    for s in stmts {
        match &s.kind {
            StmtKind::Parallel { .. } => return true,
            StmtKind::If { then_body, else_ifs, else_body, .. } => {
                if stmts_have_parallel(then_body)
                    || else_ifs.iter().any(|(_, b)| stmts_have_parallel(b))
                    || stmts_have_parallel(else_body)
                {
                    return true;
                }
            }
            StmtKind::Match { arms, .. } => {
                if arms.iter().any(|arm| stmts_have_parallel(&arm.body)) {
                    return true;
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::Repeat { body, .. }
            | StmtKind::Fn { body, .. }
            | StmtKind::Test { body, .. }
            | StmtKind::Fuzz { body, .. }
            | StmtKind::Memory { body, .. }
            | StmtKind::WithMock { body, .. } => {
                if stmts_have_parallel(body) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub fn load_with_imports(entry_path: &Path) -> Result<ResolvedUnit, (Vec<Diagnostic>, HashMap<String, String>)> {
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut sources: HashMap<String, String> = HashMap::new();
    let mut imported_defs: Vec<Stmt> = Vec::new();
    let mut entry_stmts: Vec<Stmt> = Vec::new();
    let mut link_seen: HashSet<String> = HashSet::new();
    let mut link_libs: Vec<String> = Vec::new();
    let mut diags: Vec<Diagnostic> = Vec::new();

    load_recursive(
        entry_path,
        true,
        None,
        &mut visited,
        &mut sources,
        &mut imported_defs,
        &mut entry_stmts,
        &mut link_seen,
        &mut link_libs,
        &mut diags,
    );

    if diags.is_empty() {
        imported_defs.extend(entry_stmts);
        let has_parallel = stmts_have_parallel(&imported_defs);
        Ok(ResolvedUnit {
            program: Program { statements: imported_defs },
            sources,
            link_libs,
            has_parallel,
        })
    } else {
        Err((diags, sources))
    }
}

#[allow(clippy::too_many_arguments)]
fn load_recursive(
    file_path: &Path,
    is_entry: bool,
    import_span: Option<Span>,
    visited: &mut HashSet<PathBuf>,
    sources: &mut HashMap<String, String>,
    imported_defs: &mut Vec<Stmt>,
    entry_stmts: &mut Vec<Stmt>,
    link_seen: &mut HashSet<String>,
    link_libs: &mut Vec<String>,
    diags: &mut Vec<Diagnostic>,
) {
    let canonical = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if !visited.insert(canonical) {
        return;
    }

    let file_label = file_path.display().to_string();
    let source = match fs::read_to_string(file_path) {
        Ok(s) => s,
        Err(err) => {
            let span = import_span.unwrap_or_else(|| Span::new(&file_label, 1, 1, 1));
            let hint = if err.kind() == ErrorKind::NotFound {
                "Check the file path and spelling, or create a starter project with: i new my_app"
            } else {
                "Check file permissions and make sure the file is readable UTF-8 text."
            };
            diags.push(
                Diagnostic::error(span, format!("could not read '{}': {err}", file_path.display()))
                    .with_hint(hint),
            );
            return;
        }
    };

    sources.insert(file_label.clone(), source.clone());

    let tokens = match lexer::tokenize(&file_label, &source) {
        Ok(t) => t,
        Err(errs) => {
            diags.extend(errs);
            return;
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(errs) => {
            diags.extend(errs);
            return;
        }
    };

    let base_dir = file_path.parent().unwrap_or_else(|| Path::new("."));

    for stmt in program.statements {
        match &stmt.kind {
            StmtKind::Use(rel) => {
                let direct = base_dir.join(rel);
                let target = if direct.is_file() {
                    direct
                } else if let Some(root) = pkg::find_project_root(base_dir) {
                    pkg::resolve_dep_entry(&root, rel).unwrap_or(direct)
                } else {
                    direct
                };
                load_recursive(
                    &target,
                    false,
                    Some(stmt.span.clone()),
                    visited,
                    sources,
                    imported_defs,
                    entry_stmts,
                    link_seen,
                    link_libs,
                    diags,
                );
            }
            StmtKind::Link(name) => {
                let flag = if name.starts_with("-l") {
                    name.clone()
                } else {
                    format!("-l{name}")
                };
                if link_seen.insert(flag.clone()) {
                    link_libs.push(flag);
                }
            }
            StmtKind::Fn { .. }
            | StmtKind::Group { .. }
            | StmtKind::Choice { .. }
            | StmtKind::External { .. }
            | StmtKind::Let { is_const: true, .. } => {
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
}

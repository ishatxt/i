use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::Instant;
use crate::{ast, cache, codegen, error, formatter, pkg, repl, resolver, typecheck};

pub const VERSION: &str = "5.0.0";

pub enum CliCommand {
    Version,
    Help,
    Prompt,
    Repl,
    New { name: String },
    AddPath { name: String, path: String },
    AddGit { url: String },
    Remove { name: String },
    Run { input: PathBuf },
    Build { input: PathBuf, output: Option<PathBuf>, debug: bool, wasm: bool, release_unchecked: bool },
    Ir { input: PathBuf },
    Ast { input: PathBuf },
    Check { input: PathBuf, json: bool, no_cache: bool },
    Test { input: PathBuf, no_cache: bool },
    Fuzz { input: PathBuf, runs: u64 },
    Fmt { input: PathBuf },
}

pub fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    if args.len() < 2 {
        return Ok(CliCommand::Help);
    }
    match args[1].as_str() {
        "--version" | "-V" | "version" => Ok(CliCommand::Version),
        "--help" | "-h" | "help" => Ok(CliCommand::Help),
        "prompt" => Ok(CliCommand::Prompt),
        "repl" => Ok(CliCommand::Repl),
        "new" => {
            let name = args
                .get(2)
                .ok_or_else(|| "Missing project name for 'i new'. Run: i new <project_name>".to_string())?;
            Ok(CliCommand::New { name: name.clone() })
        }
        "add" => {
            let first = args.get(2).ok_or_else(|| {
                "Missing dependency for 'i add'. Run: i add <name> --path <dir> or i add <git_url>"
                    .to_string()
            })?;
            if let Some(flag) = args.get(3) {
                if flag == "--path" {
                    let dir = args
                        .get(4)
                        .ok_or_else(|| "Missing directory after '--path'.".to_string())?;
                    Ok(CliCommand::AddPath {
                        name: first.clone(),
                        path: dir.clone(),
                    })
                } else {
                    Err(format!(
                        "Unrecognized option '{flag}' for 'i add'. Run: i add <name> --path <dir>"
                    ))
                }
            } else {
                Ok(CliCommand::AddGit { url: first.clone() })
            }
        }
        "remove" => {
            let name = args
                .get(2)
                .ok_or_else(|| "Missing dependency name for 'i remove'. Run: i remove <name>".to_string())?;
            Ok(CliCommand::Remove { name: name.clone() })
        }
        "run" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i run'. Run: i run <file.i>".to_string())?;
            Ok(CliCommand::Run { input: PathBuf::from(input) })
        }
        "ir" | "emit-ir" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i ir'. Run: i ir <file.i>".to_string())?;
            Ok(CliCommand::Ir { input: PathBuf::from(input) })
        }
        "ast" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i ast'. Run: i ast <file.i>".to_string())?;
            Ok(CliCommand::Ast { input: PathBuf::from(input) })
        }
        "check" => {
            let mut input: Option<PathBuf> = None;
            let mut json = false;
            let mut no_cache = false;
            for arg in &args[2..] {
                match arg.as_str() {
                    "--json" => json = true,
                    "--no-cache" => no_cache = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unrecognized option '{other}' for 'i check'."));
                    }
                    other => {
                        if input.is_none() {
                            input = Some(PathBuf::from(other));
                        } else {
                            return Err(format!("Unexpected extra argument '{other}' for 'i check'."));
                        }
                    }
                }
            }
            let input = input.ok_or_else(|| {
                "Missing input .i file for 'i check'. Run: i check <file.i> [--json] [--no-cache]".to_string()
            })?;
            Ok(CliCommand::Check { input, json, no_cache })
        }
        "test" => {
            let mut input: Option<PathBuf> = None;
            let mut no_cache = false;
            for arg in &args[2..] {
                match arg.as_str() {
                    "--no-cache" => no_cache = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unrecognized option '{other}' for 'i test'."));
                    }
                    other => {
                        if input.is_none() {
                            input = Some(PathBuf::from(other));
                        } else {
                            return Err(format!("Unexpected extra argument '{other}' for 'i test'."));
                        }
                    }
                }
            }
            let input = input.ok_or_else(|| {
                "Missing input .i file for 'i test'. Run: i test <file.i> [--no-cache]".to_string()
            })?;
            Ok(CliCommand::Test { input, no_cache })
        }
        "fuzz" => {
            let mut input: Option<PathBuf> = None;
            let mut runs: u64 = 200;
            let mut idx = 2usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "--runs" => {
                        let raw = args
                            .get(idx + 1)
                            .ok_or_else(|| "Missing count after '--runs'.".to_string())?;
                        let parsed = raw
                            .parse::<u64>()
                            .map_err(|_| format!("Invalid run count '{raw}' for '--runs'."))?;
                        if parsed == 0 {
                            return Err("Run count for '--runs' must be at least 1.".to_string());
                        }
                        runs = parsed;
                        idx += 2;
                    }
                    other if other.starts_with('-') => {
                        return Err(format!("Unrecognized option '{other}' for 'i fuzz'."));
                    }
                    other => {
                        if input.is_none() {
                            input = Some(PathBuf::from(other));
                        } else {
                            return Err(format!("Unexpected extra argument '{other}' for 'i fuzz'."));
                        }
                        idx += 1;
                    }
                }
            }
            let input = input.ok_or_else(|| {
                "Missing input .i file for 'i fuzz'. Run: i fuzz <file.i> [--runs N]".to_string()
            })?;
            Ok(CliCommand::Fuzz { input, runs })
        }
        "fmt" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i fmt'. Run: i fmt <file.i>".to_string())?;
            Ok(CliCommand::Fmt { input: PathBuf::from(input) })
        }
        "build" => {
            let mut input: Option<PathBuf> = None;
            let mut output: Option<PathBuf> = None;
            let mut debug = false;
            let mut wasm = false;
            let mut release_unchecked = false;
            let mut idx = 2usize;
            while idx < args.len() {
                match args[idx].as_str() {
                    "-o" => {
                        let out = args
                            .get(idx + 1)
                            .ok_or_else(|| "Missing output path after '-o'.".to_string())?;
                        output = Some(PathBuf::from(out));
                        idx += 2;
                    }
                    "--debug" | "-g" => {
                        debug = true;
                        idx += 1;
                    }
                    "--wasm" => {
                        wasm = true;
                        idx += 1;
                    }
                    "--release-unchecked" => {
                        release_unchecked = true;
                        idx += 1;
                    }
                    other if other.starts_with('-') => {
                        return Err(format!("Unrecognized option '{other}' for 'i build'."));
                    }
                    other => {
                        if input.is_none() {
                            input = Some(PathBuf::from(other));
                        } else {
                            return Err(format!("Unexpected extra argument '{other}' for 'i build'."));
                        }
                        idx += 1;
                    }
                }
            }
            let input = input.ok_or_else(|| {
                "Missing input .i file for 'i build'. Run: i build <file.i> [-o <out>] [--debug|--wasm|--release-unchecked]".to_string()
            })?;
            Ok(CliCommand::Build {
                input,
                output,
                debug,
                wasm,
                release_unchecked,
            })
        }
        other => Err(format!(
            "Unknown command '{other}'. Run 'i --help' to see available commands."
        )),
    }
}

pub fn temp_dir() -> PathBuf {
    if let Ok(val) = env::var("TMPDIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    env::temp_dir()
}

pub fn is_android_or_termux() -> bool {
    cfg!(target_os = "android") || env::var("TERMUX_VERSION").is_ok()
}

pub fn exe_path_for(path: PathBuf) -> PathBuf {
    if cfg!(windows) && path.extension().is_none() {
        let mut s = path.into_os_string();
        s.push(".exe");
        PathBuf::from(s)
    } else {
        path
    }
}

fn effective_link_libs(unit: &resolver::ResolvedUnit) -> Vec<String> {
    let mut libs = unit.link_libs.clone();
    if unit.has_parallel
        && !cfg!(windows)
        && !is_android_or_termux()
        && !libs.iter().any(|l| l == "-lpthread")
    {
        libs.push("-lpthread".to_string());
    }
    libs
}

pub fn invoke_clang_with_flags(
    ll_path: &Path,
    bin_path: &Path,
    link_libs: &[String],
    opt_flags: &[&str],
) -> Result<(), ()> {
    let mut cmd = Command::new("clang");
    for f in opt_flags {
        cmd.arg(f);
    }
    cmd.arg("-Wno-override-module")
        .arg(ll_path)
        .arg("-o")
        .arg(bin_path);
    for flag in link_libs {
        cmd.arg(flag);
    }

    let output = match cmd.output() {
        Ok(out) => out,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            error::print_clang_missing_error();
            return Err(());
        }
        Err(err) => {
            error::print_error(
                &format!("Could not start 'clang': {err}"),
                Some("Make sure LLVM/clang is installed correctly and available in your PATH."),
            );
            return Err(());
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        error::print_error(
            &format!("clang failed while compiling:\n{}", stderr.trim()),
            Some("Check any 'link \"lib\"' or 'external to' C declarations for typos."),
        );
        return Err(());
    }
    Ok(())
}

fn invoke_clang(ll_path: &Path, bin_path: &Path, link_libs: &[String], debug: bool) -> Result<(), ()> {
    if debug {
        invoke_clang_with_flags(ll_path, bin_path, link_libs, &["-O0", "-g"])
    } else {
        invoke_clang_with_flags(ll_path, bin_path, link_libs, &["-O3"])
    }
}

fn invoke_clang_wasm(ll_path: &Path, wasm_path: &Path) -> Result<(), ()> {
    let mut cmd = Command::new("clang");
    cmd.arg("--target=wasm32")
        .arg("-O3")
        .arg("-nostdlib")
        .arg("-Wl,--no-entry")
        .arg("-Wl,--export-all")
        .arg("-o")
        .arg(wasm_path)
        .arg(ll_path);

    let output = match cmd.output() {
        Ok(out) => out,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            error::print_clang_missing_error();
            return Err(());
        }
        Err(err) => {
            error::print_error(
                &format!("Could not start 'clang': {err}"),
                Some("Make sure LLVM/clang with wasm32 support is installed in your PATH."),
            );
            return Err(());
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        error::print_wasm_missing_hint(&stderr);
        return Err(());
    }
    Ok(())
}

fn create_new_project(name: &str) -> Result<(), ()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        error::print_error(
            &format!("Invalid project name '{name}'."),
            Some("Choose a simple folder name such as: i new my_app"),
        );
        return Err(());
    }
    let dir = PathBuf::from(trimmed);
    if dir.exists() {
        error::print_error(
            &format!("'{trimmed}' already exists."),
            Some("Pick a different name or remove the existing folder first."),
        );
        return Err(());
    }
    if let Err(err) = fs::create_dir_all(&dir) {
        error::print_error(
            &format!("Could not create directory '{}': {err}", dir.display()),
            Some("Check that you have write permission here."),
        );
        return Err(());
    }

    let main_i = "\
# Welcome to your new I project!
name = \"World\"
say \"Hello, {name}!\"

nums = [1, 2, 3]
repeat n in nums:
    say \"Step {n}\"
";
    let gitattributes = "*.i linguist-language=Python\n";
    let readme = format!(
        "# {trimmed}\n\n\
A project written in the **I** programming language.\n\n\
## Commands\n\n\
```bash\n\
i run main.i\n\
i build main.i\n\
i ir main.i\n\
i check main.i\n\
```\n"
    );

    for (file_name, contents) in [
        ("main.i", main_i.to_string()),
        (".gitattributes", gitattributes.to_string()),
        ("README.md", readme),
    ] {
        let target = dir.join(file_name);
        if let Err(err) = fs::write(&target, contents) {
            error::print_error(
                &format!("Could not write '{}': {err}", target.display()),
                Some("Check disk space and folder permissions."),
            );
            return Err(());
        }
    }

    error::print_success(&format!("created project '{trimmed}'"));
    println!("  next steps:");
    println!("    cd {trimmed}");
    println!("    i run main.i");
    Ok(())
}

fn compile_unit_with_options(
    input: &Path,
    mode: codegen::CompileMode,
    contracts_enabled: bool,
) -> Result<(resolver::ResolvedUnit, String), ()> {
    let unit = match resolver::load_with_imports(input) {
        Ok(u) => u,
        Err((diags, sources)) => {
            error::print_diagnostics(&diags, &sources);
            return Err(());
        }
    };
    if let Err(diags) = typecheck::check(&unit.program) {
        error::print_diagnostics(&diags, &unit.sources);
        return Err(());
    }
    let ir = codegen::emit_llvm_ir_with_options(
        &unit.program,
        mode,
        cfg!(windows),
        contracts_enabled,
    );
    Ok((unit, ir))
}

fn compile_unit(input: &Path) -> Result<(resolver::ResolvedUnit, String), ()> {
    compile_unit_with_options(input, codegen::CompileMode::Normal, true)
}

pub fn execute(cmd: CliCommand) -> i32 {
    match cmd {
        CliCommand::Version => {
            error::print_version(VERSION);
            0
        }
        CliCommand::Help => {
            error::print_help(VERSION);
            0
        }
        CliCommand::Prompt => {
            error::print_prompt();
            0
        }
        CliCommand::Repl => repl::run_repl(),
        CliCommand::New { name } => {
            if create_new_project(&name).is_ok() { 0 } else { 1 }
        }
        CliCommand::AddPath { name, path } => {
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let root = pkg::find_project_root(&cwd).unwrap_or(cwd);
            match pkg::add_path_dep(&root, &name, &path) {
                Ok(()) => {
                    error::print_success(&format!("added local dependency '{name}' ({path}) to i.toml"));
                    0
                }
                Err(msg) => {
                    error::print_error(&msg, Some("Check the path exists and retry: i add <name> --path <dir>"));
                    1
                }
            }
        }
        CliCommand::AddGit { url } => {
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let root = pkg::find_project_root(&cwd).unwrap_or(cwd);
            match pkg::add_git_dep(&root, &url) {
                Ok(name) => {
                    error::print_success(&format!("installed git dependency '{name}' into .i-packages/{name}"));
                    0
                }
                Err(msg) => {
                    error::print_error(&msg, Some("Ensure git is installed and the repository URL is accessible."));
                    1
                }
            }
        }
        CliCommand::Remove { name } => {
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let root = pkg::find_project_root(&cwd).unwrap_or(cwd);
            match pkg::remove_dep(&root, &name) {
                Ok(()) => {
                    error::print_success(&format!("removed dependency '{name}' from i.toml and i.lock"));
                    0
                }
                Err(msg) => {
                    error::print_error(&msg, Some("Check i.toml for the exact dependency name."));
                    1
                }
            }
        }
        CliCommand::Check { input, json, no_cache } => {
            let start = Instant::now();
            match resolver::load_with_imports(&input) {
                Ok(unit) => {
                    let hash = cache::compute_hash("check", VERSION, &unit.sources);
                    if !no_cache && cache::has_valid_stamp(&hash) {
                        if json {
                            print!("{}", error::render_diagnostics_json(true, true, &[]));
                        } else {
                            let ms = start.elapsed().as_millis();
                            error::print_success(&format!(
                                "{} passed checks (cached in {}ms)",
                                input.display(),
                                ms
                            ));
                        }
                        return 0;
                    }
                    if let Err(diags) = typecheck::check(&unit.program) {
                        if json {
                            print!("{}", error::render_diagnostics_json(false, false, &diags));
                        } else {
                            error::print_diagnostics(&diags, &unit.sources);
                        }
                        return 1;
                    }
                    cache::write_stamp(&hash);
                    if json {
                        print!("{}", error::render_diagnostics_json(true, false, &[]));
                    } else {
                        let ms = start.elapsed().as_millis();
                        error::print_success(&format!(
                            "{} passed syntax, type, effect, and ownership checks ({}ms)",
                            input.display(),
                            ms
                        ));
                    }
                    0
                }
                Err((diags, sources)) => {
                    if json {
                        print!("{}", error::render_diagnostics_json(false, false, &diags));
                    } else {
                        error::print_diagnostics(&diags, &sources);
                    }
                    1
                }
            }
        }
        CliCommand::Test { input, no_cache } => {
            let start = Instant::now();
            let unit = match resolver::load_with_imports(&input) {
                Ok(u) => u,
                Err((diags, sources)) => {
                    error::print_diagnostics(&diags, &sources);
                    return 1;
                }
            };
            let hash = cache::compute_hash("test", VERSION, &unit.sources);
            if !no_cache && cache::has_valid_stamp(&hash) {
                let ms = start.elapsed().as_millis();
                error::print_success(&format!(
                    "{} tests passed (cached in {}ms)",
                    input.display(),
                    ms
                ));
                return 0;
            }
            if let Err(diags) = typecheck::check(&unit.program) {
                error::print_diagnostics(&diags, &unit.sources);
                return 1;
            }
            let has_tests = unit
                .program
                .statements
                .iter()
                .any(|s| matches!(s.kind, ast::StmtKind::Test { .. }));
            if !has_tests {
                cache::write_stamp(&hash);
                let ms = start.elapsed().as_millis();
                error::print_success(&format!(
                    "no test blocks in {} ({}ms)",
                    input.display(),
                    ms
                ));
                return 0;
            }
            let ir = codegen::emit_llvm_ir_with_mode(&unit.program, codegen::CompileMode::Test);
            let stem = input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("out");
            let pid = process::id();
            let tmp_dir = temp_dir();
            let ll_path = tmp_dir.join(format!("i_test_{stem}_{pid}.ll"));
            let bin_path = exe_path_for(tmp_dir.join(format!("i_test_{stem}_{pid}")));

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            let link_libs = effective_link_libs(&unit);
            if invoke_clang(&ll_path, &bin_path, &link_libs, false).is_err() {
                let _ = fs::remove_file(&ll_path);
                let _ = fs::remove_file(&bin_path);
                return 1;
            }
            let status = Command::new(&bin_path).status();
            let _ = fs::remove_file(&ll_path);
            let _ = fs::remove_file(&bin_path);
            let code = match status {
                Ok(s) => s.code().unwrap_or(1),
                Err(err) => {
                    error::print_error(
                        &format!("Could not run compiled test binary '{}': {err}", bin_path.display()),
                        Some("Check OS permissions or antivirus settings for temp executables."),
                    );
                    1
                }
            };
            let ms = start.elapsed().as_millis();
            if code == 0 {
                cache::write_stamp(&hash);
                error::print_success(&format!("{} tests passed ({}ms)", input.display(), ms));
            }
            code
        }
        CliCommand::Fuzz { input, runs } => {
            let start = Instant::now();
            let unit = match resolver::load_with_imports(&input) {
                Ok(u) => u,
                Err((diags, sources)) => {
                    error::print_diagnostics(&diags, &sources);
                    return 1;
                }
            };
            if let Err(diags) = typecheck::check(&unit.program) {
                error::print_diagnostics(&diags, &unit.sources);
                return 1;
            }
            let has_fuzz = unit
                .program
                .statements
                .iter()
                .any(|s| matches!(s.kind, ast::StmtKind::Fuzz { .. }));
            if !has_fuzz {
                let ms = start.elapsed().as_millis();
                error::print_success(&format!(
                    "no fuzz blocks in {} ({}ms)",
                    input.display(),
                    ms
                ));
                return 0;
            }
            let ir = codegen::emit_llvm_ir_with_mode(
                &unit.program,
                codegen::CompileMode::Fuzz { runs },
            );
            let stem = input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("out");
            let pid = process::id();
            let tmp_dir = temp_dir();
            let ll_path = tmp_dir.join(format!("i_fuzz_{stem}_{pid}.ll"));
            let bin_path = exe_path_for(tmp_dir.join(format!("i_fuzz_{stem}_{pid}")));

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            let link_libs = effective_link_libs(&unit);
            if invoke_clang(&ll_path, &bin_path, &link_libs, false).is_err() {
                let _ = fs::remove_file(&ll_path);
                let _ = fs::remove_file(&bin_path);
                return 1;
            }
            let status = Command::new(&bin_path).status();
            let _ = fs::remove_file(&ll_path);
            let _ = fs::remove_file(&bin_path);
            let code = match status {
                Ok(s) => s.code().unwrap_or(1),
                Err(err) => {
                    error::print_error(
                        &format!("Could not run compiled fuzz binary '{}': {err}", bin_path.display()),
                        Some("Check OS permissions or antivirus settings for temp executables."),
                    );
                    1
                }
            };
            let ms = start.elapsed().as_millis();
            if code == 0 {
                error::print_success(&format!(
                    "{} fuzzing passed ({runs} runs each, {}ms)",
                    input.display(),
                    ms
                ));
            }
            code
        }
        CliCommand::Ast { input } => match resolver::load_with_imports(&input) {
            Ok(unit) => {
                println!("{:#?}", unit.program);
                0
            }
            Err((diags, sources)) => {
                error::print_diagnostics(&diags, &sources);
                1
            }
        },
        CliCommand::Ir { input } => match compile_unit(&input) {
            Ok((_, ir)) => {
                print!("{ir}");
                0
            }
            Err(()) => 1,
        },
        CliCommand::Fmt { input } => {
            let source = match fs::read_to_string(&input) {
                Ok(s) => s,
                Err(err) => {
                    error::print_file_error(
                        &input,
                        &format!("Could not read '{}': {err}", input.display()),
                        "Check that the .i file exists and is readable UTF-8 text.",
                    );
                    return 1;
                }
            };
            let formatted = formatter::format_source(&source);
            if let Err(err) = fs::write(&input, formatted) {
                error::print_error(
                    &format!("Could not write '{}': {err}", input.display()),
                    Some("Check write permissions for this file."),
                );
                return 1;
            }
            error::print_success(&format!("formatted {}", input.display()));
            0
        }
        CliCommand::Build { input, output, debug, wasm, release_unchecked } => {
            let mode = if wasm {
                codegen::CompileMode::Wasm
            } else {
                codegen::CompileMode::Normal
            };
            let contracts_enabled = !release_unchecked;
            let (unit, ir) = match compile_unit_with_options(&input, mode, contracts_enabled) {
                Ok(pair) => pair,
                Err(()) => return 1,
            };
            let stem = input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("out");
            let pid = process::id();
            let ll_path = temp_dir().join(format!("i_build_{stem}_{pid}.ll"));
            let bin_path = if wasm {
                output.unwrap_or_else(|| PathBuf::from(format!("{stem}.wasm")))
            } else {
                exe_path_for(output.unwrap_or_else(|| PathBuf::from(stem)))
            };

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            let link_libs = effective_link_libs(&unit);
            let res = if wasm {
                invoke_clang_wasm(&ll_path, &bin_path)
            } else {
                invoke_clang(&ll_path, &bin_path, &link_libs, debug)
            };
            let _ = fs::remove_file(&ll_path);
            if res.is_err() {
                return 1;
            }
            error::print_success(&format!("built {}", bin_path.display()));
            0
        }
        CliCommand::Run { input } => {
            let (unit, ir) = match compile_unit(&input) {
                Ok(pair) => pair,
                Err(()) => return 1,
            };
            let stem = input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("out");
            let pid = process::id();
            let tmp_dir = temp_dir();
            let ll_path = tmp_dir.join(format!("i_run_{stem}_{pid}.ll"));
            let bin_path = exe_path_for(tmp_dir.join(format!("i_run_{stem}_{pid}")));

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            let link_libs = effective_link_libs(&unit);
            if invoke_clang(&ll_path, &bin_path, &link_libs, false).is_err() {
                let _ = fs::remove_file(&ll_path);
                let _ = fs::remove_file(&bin_path);
                return 1;
            }
            let status = Command::new(&bin_path).status();
            let _ = fs::remove_file(&ll_path);
            let _ = fs::remove_file(&bin_path);
            match status {
                Ok(s) => s.code().unwrap_or(1),
                Err(err) => {
                    error::print_error(
                        &format!("Could not run compiled program '{}': {err}", bin_path.display()),
                        Some("Check OS permissions or antivirus settings for temp executables."),
                    );
                    1
                }
            }
        }
    }
}

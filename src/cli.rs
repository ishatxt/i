use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use crate::{codegen, error, formatter, resolver, typecheck};

pub const VERSION: &str = "1.0.0";

pub enum CliCommand {
    Version,
    Help,
    New { name: String },
    Run { input: PathBuf },
    Build { input: PathBuf, output: Option<PathBuf>, debug: bool },
    Ir { input: PathBuf },
    Ast { input: PathBuf },
    Check { input: PathBuf },
    Fmt { input: PathBuf },
}

pub fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    if args.len() < 2 {
        return Ok(CliCommand::Help);
    }
    match args[1].as_str() {
        "--version" | "-V" | "version" => Ok(CliCommand::Version),
        "--help" | "-h" | "help" => Ok(CliCommand::Help),
        "new" => {
            let name = args
                .get(2)
                .ok_or_else(|| "Missing project name for 'i new'. Run: i new <project_name>".to_string())?;
            Ok(CliCommand::New { name: name.clone() })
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
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i check'. Run: i check <file.i>".to_string())?;
            Ok(CliCommand::Check { input: PathBuf::from(input) })
        }
        "fmt" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i fmt'. Run: i fmt <file.i>".to_string())?;
            Ok(CliCommand::Fmt { input: PathBuf::from(input) })
        }
        "build" => {
            let input = args
                .get(2)
                .ok_or_else(|| "Missing input .i file for 'i build'. Run: i build <file.i>".to_string())?;
            let mut output: Option<PathBuf> = None;
            let mut debug = false;
            let mut idx = 3usize;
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
                    other => {
                        return Err(format!("Unrecognized option '{other}' for 'i build'."));
                    }
                }
            }
            Ok(CliCommand::Build {
                input: PathBuf::from(input),
                output,
                debug,
            })
        }
        other => Err(format!(
            "Unknown command '{other}'. Run 'i --help' to see available commands."
        )),
    }
}

fn exe_path_for(path: PathBuf) -> PathBuf {
    if cfg!(windows) && path.extension().is_none() {
        let mut s = path.into_os_string();
        s.push(".exe");
        PathBuf::from(s)
    } else {
        path
    }
}

fn invoke_clang(ll_path: &Path, bin_path: &Path, link_libs: &[String], debug: bool) -> Result<(), ()> {
    let mut cmd = Command::new("clang");
    if debug {
        cmd.arg("-O0").arg("-g");
    } else {
        cmd.arg("-O3");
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

fn compile_unit(input: &Path) -> Result<(resolver::ResolvedUnit, String), ()> {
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
    let ir = codegen::emit_llvm_ir(&unit.program);
    Ok((unit, ir))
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
        CliCommand::New { name } => {
            if create_new_project(&name).is_ok() { 0 } else { 1 }
        }
        CliCommand::Check { input } => match resolver::load_with_imports(&input) {
            Ok(unit) => {
                if let Err(diags) = typecheck::check(&unit.program) {
                    error::print_diagnostics(&diags, &unit.sources);
                    return 1;
                }
                error::print_success(&format!("{} passed syntax and type checks", input.display()));
                0
            }
            Err((diags, sources)) => {
                error::print_diagnostics(&diags, &sources);
                1
            }
        },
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
        CliCommand::Build { input, output, debug } => {
            let (unit, ir) = match compile_unit(&input) {
                Ok(pair) => pair,
                Err(()) => return 1,
            };
            let stem = input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("out");
            let pid = process::id();
            let ll_path = env::temp_dir().join(format!("i_build_{stem}_{pid}.ll"));
            let bin_path = exe_path_for(output.unwrap_or_else(|| PathBuf::from(stem)));

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            let res = invoke_clang(&ll_path, &bin_path, &unit.link_libs, debug);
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
            let tmp_dir = env::temp_dir();
            let ll_path = tmp_dir.join(format!("i_run_{stem}_{pid}.ll"));
            let bin_path = exe_path_for(tmp_dir.join(format!("i_run_{stem}_{pid}")));

            if let Err(err) = fs::write(&ll_path, &ir) {
                error::print_error(
                    &format!("Could not write temporary IR file '{}': {err}", ll_path.display()),
                    Some("Check that your system temp directory is writable."),
                );
                return 1;
            }
            if invoke_clang(&ll_path, &bin_path, &unit.link_libs, false).is_err() {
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

#[allow(dead_code, unused_imports)]
#[path = "../src/token.rs"]
mod token;
#[allow(dead_code, unused_imports)]
#[path = "../src/error.rs"]
mod error;
#[allow(dead_code, unused_imports)]
#[path = "../src/ast.rs"]
mod ast;
#[allow(dead_code, unused_imports)]
#[path = "../src/lexer.rs"]
mod lexer;
#[allow(dead_code, unused_imports)]
#[path = "../src/parser.rs"]
mod parser;
#[allow(dead_code, unused_imports)]
#[path = "../src/stdlib.rs"]
mod stdlib;
#[allow(dead_code, unused_imports)]
#[path = "../src/typecheck.rs"]
mod typecheck;
#[allow(dead_code, unused_imports)]
#[path = "../src/codegen.rs"]
mod codegen;
#[allow(dead_code, unused_imports)]
#[path = "../src/formatter.rs"]
mod formatter;
#[allow(dead_code, unused_imports)]
#[path = "../src/cache.rs"]
mod cache;

use std::io::Write;
use std::process::{Command, Stdio};
use token::TokenKind;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_i")
}

fn check_source(src: &str) -> Result<ast::Program, Vec<error::Diagnostic>> {
    let tokens = lexer::tokenize("test.i", src)?;
    let prog = parser::parse(&tokens)?;
    typecheck::check(&prog)?;
    Ok(prog)
}

fn run_example(rel_path: &str, stdin_data: Option<&str>) -> (i32, String, String) {
    let mut cmd = Command::new(bin_path());
    cmd.arg("run")
        .arg(rel_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => panic!("failed to spawn i compiler for {rel_path}: {e}"),
    };
    if let Some(input) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(input.as_bytes());
        }
    }
    let out = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => panic!("failed waiting for {rel_path}: {e}"),
    };
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
    (code, stdout, stderr)
}

#[test]
fn lexer_numbers_comments_and_indentation() {
    let src = "\
# header comment
big = 1_000_000
hex = 0xFF
bits = 0b1010
if true:
    say \"Line\\nNext\"
";
    let tokens = lexer::tokenize("lex.i", src).expect("lex should succeed");
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::Int(1_000_000))));
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::Int(255))));
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::Int(10))));
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::Indent)));
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::Dedent)));
    assert!(tokens.iter().any(|t| matches!(&t.kind, TokenKind::Str(s) if s == "Line\nNext")));
}

#[test]
fn lexer_interpolation_and_mixed_tabs_error() {
    let ok = "say \"Hi, {user.name}!\"";
    let tokens = lexer::tokenize("interp.i", ok).expect("interp should lex");
    assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::InterpStr(_))));

    let bad = "if true:\n\t    say \"mixed\"";
    let errs = lexer::tokenize("bad.i", bad).expect_err("mixed tabs/spaces must fail");
    assert!(errs[0].message.contains("mixed tabs and spaces"));
}

#[test]
fn parser_precedence_and_constructs() {
    let src = "\
const LIMIT = 5
group Point:
    x: int64
    y: int64
external to puts(msg: str) -> int32
result = 1 + 2 * 3
if result == 7 and not false:
    repeat i from 1 to LIMIT:
        say i
else if result > 0:
    say \"pos\"
else:
    say \"neg\"
memory 16 bytes as buf:
    buf[0] = 65
p: ptr of int64 = address of result
say value at p
";
    let prog = check_source(src).expect("valid program must parse and typecheck");
    assert!(prog.statements.len() >= 6);
}

#[test]
fn typecheck_catches_common_mistakes_without_panic() {
    // 1. Undefined variable
    let errs = check_source("say mystery").expect_err("undefined var must error");
    assert!(errs.iter().any(|d| d.message.contains("unknown variable")));

    // 2. Type mismatch
    let errs = check_source("score: int32 = \"nope\"").expect_err("type mismatch must error");
    assert!(errs.iter().any(|d| d.message.contains("cannot assign")));

    // 3. Unknown group field with typo hint
    let bad_field = "\
group Player:
    name: str
hero = Player(name: \"Alex\")
say hero.nam
";
    let errs = check_source(bad_field).expect_err("bad field must error");
    assert!(errs.iter().any(|d| d.hint.as_deref().unwrap_or("").contains("name")));

    // 4. Reassigning a constant
    let bad_const = "const MAX_HP = 100\nMAX_HP = 50";
    let errs = check_source(bad_const).expect_err("const reassign must error");
    assert!(errs.iter().any(|d| d.message.contains("constant")));

    // 5. break outside loop
    let errs = check_source("break").expect_err("break outside loop must error");
    assert!(errs.iter().any(|d| d.message.contains("outside a loop")));
}

#[test]
fn llvm_ir_uses_only_opaque_pointers() {
    let src = "\
nums = [1, 2, 3]
nums.add(4)
x: int64 = 42
p: ptr of int64 = address of x
say value at p
memory 16 bytes as buf:
    buf[0] = 255
    say buf[0]
";
    let prog = check_source(src).expect("check should pass");
    let ir = codegen::emit_llvm_ir(&prog);
    assert!(ir.contains("define i32 @main(i32 %argc, ptr %argv)"));
    assert!(!ir.contains("i8*"));
    assert!(!ir.contains("i32*"));
    assert!(!ir.contains("i64*"));
    assert!(!ir.contains("double*"));
    assert!(ir.contains("alloca"));
    assert!(ir.contains("call void @free(ptr"));
}

#[test]
fn formatter_normalizes_indentation() {
    let raw = "if true:\n  say \"hi\"\n    if false:\n      say \"nested\"\n";
    let out = formatter::format_source(raw);
    assert_eq!(out, "if true:\n    say \"hi\"\n        if false:\n            say \"nested\"\n");
}

#[test]
fn e2e_hello_example() {
    let (code, stdout, stderr) = run_example("examples/hello.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(stdout, "Hello, Alex! Score: 42\nGreat start!\nGo!\nGo!\nGo!\n");
}

#[test]
fn e2e_speed_example() {
    let (code, stdout, stderr) = run_example("examples/speed.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(stdout, "Sum 1..100000000 = 5000000050000000\n");
}

#[test]
fn e2e_milestone2_example() {
    let (code, stdout, stderr) = run_example("examples/milestone2.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "10\n4\n10\n20\n30\n40\n40\n3\nAlex has 90 HP\n255\n42\n"
    );
}

#[test]
fn e2e_milestone3_example() {
    let (code, stdout, stderr) = run_example("examples/milestone3.i", Some("Alex\n"));
    let _ = std::fs::remove_file("i_milestone3_tmp.txt");
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "What is your name? Welcome, Alex!\nDouble is: 42\nSquare is: 81\nSaved by I at native speed!\n"
    );
}

#[test]
fn e2e_milestone4_example() {
    let (code, stdout, stderr) = run_example("examples/milestone4.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "Square root from C math lib: 12\nPower from C math lib: 1024\nHello from C puts!\nLength from C strlen: 18\n42\n99\n99\n65\n65\n"
    );
}

#[test]
fn e2e_showcase_example() {
    let (code, stdout, stderr) = run_example("examples/showcase.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "Mask: 255, Flags: 10\nint64 bytes: 8\nI v1.0.0 (len 8)\nDouble 42 = 84\nabs(-9) = 9, min = 3, max = 7\nsqrt(81) = 9\nNova: 100 HP\nFiltered sum: 40\nShort-circuit OK\nPointer updated counter: 77\nByte[0]: 90\n"
    );
}

#[test]
fn v2_typed_effects_enforcement() {
    // Missing `needs io`
    let errs = check_source("to loud():\n    say \"hi\"\n").expect_err("missing io must fail");
    assert!(errs.iter().any(|d| d.message.contains("effect 'io'")
        && d.hint.as_deref().unwrap_or("").contains("needs io")));

    // Missing `needs files`
    let errs = check_source("to save():\n    write_file(\"a.txt\", \"hi\")\n")
        .expect_err("missing files must fail");
    assert!(errs.iter().any(|d| d.message.contains("effect 'files'")
        && d.hint.as_deref().unwrap_or("").contains("needs files")));

    // Missing `needs memory`
    let errs = check_source("to buf_use():\n    memory 8 bytes as b:\n        b[0] = 1\n")
        .expect_err("missing memory must fail");
    assert!(errs.iter().any(|d| d.message.contains("effect 'memory'")
        && d.hint.as_deref().unwrap_or("").contains("needs memory")));

    // Missing `needs ffi`
    let errs = check_source(
        "external to strlen(s: str) -> int64\nto len_of(s: str) -> int64:\n    give strlen(s)\n",
    )
    .expect_err("missing ffi must fail");
    assert!(errs.iter().any(|d| d.message.contains("effect 'ffi'")
        && d.hint.as_deref().unwrap_or("").contains("needs ffi")));

    // Effect propagation
    let errs = check_source(
        "to inner() needs io:\n    say \"hi\"\nto outer():\n    inner()\n",
    )
    .expect_err("propagation without needs io must fail");
    assert!(errs.iter().any(|d| d.message.contains("effect 'io'")
        && d.hint.as_deref().unwrap_or("").contains("needs io")));

    // Passing when declared
    check_source(
        "to inner() needs io:\n    say \"hi\"\nto outer() needs io:\n    inner()\n",
    )
    .expect("declared effect propagation must pass");
}

#[test]
fn v2_checked_errors_enforcement_and_ir() {
    // Unhandled fallible call must error
    let errs = check_source(
        "to div(a: int64, b: int64) -> int64 can fail:\n    if b == 0:\n        fail \"zero\"\n    give a / b\nx = div(10, 2)\n",
    )
    .expect_err("unhandled can fail call must error");
    assert!(errs.iter().any(|d| d.message.contains("can fail")));

    // `fail` outside `can fail` must error
    let errs = check_source("to bad() -> int64:\n    fail \"nope\"\n")
        .expect_err("fail outside can fail must error");
    assert!(errs.iter().any(|d| d.message.contains("can fail")));

    // Valid fallible IR uses `{ i1, i64, ptr }` and opaque pointers only
    let prog = check_source(
        "to div(a: int64, b: int64) -> int64 can fail:\n    if b == 0:\n        fail \"zero\"\n    give a / b\nr = div(10, 0) or 42\n",
    )
    .expect("fallible with or fallback must pass");
    let ir = codegen::emit_llvm_ir(&prog);
    assert!(ir.contains("define { i1, i64, ptr } @div("));
    assert!(!ir.contains("i8*"));
    assert!(!ir.contains("i64*"));
    assert!(!ir.contains("ptr*"));
}

#[test]
fn v2_move_ownership_and_escape_guard() {
    // Use after move
    let errs = check_source("nums = [1, 2]\nowned = move nums\nsay nums.len\n")
        .expect_err("use after move must error");
    assert!(errs.iter().any(|d| d.message.contains("moved")
        && d.hint.as_deref().unwrap_or("").contains("line 2")));

    // Reassignment restores ownership
    check_source("nums = [1, 2]\nowned = move nums\nnums = [3]\nsay nums.len\n")
        .expect("reassignment must restore ownership");

    // Returning pointer to local var must error
    let errs = check_source(
        "to bad() -> ptr of int64 needs memory:\n    x: int64 = 5\n    give address of x\n",
    )
    .expect_err("dangling address of local must error");
    assert!(errs.iter().any(|d| d.message.contains("local") || d.message.contains("escape") || d.message.contains("dangling")));

    // Returning pointer to local memory block must error
    let errs = check_source(
        "to bad() -> ptr needs memory:\n    memory 16 bytes as buf:\n        give buf\n",
    )
    .expect_err("dangling local memory block must error");
    assert!(errs.iter().any(|d| d.message.contains("local") || d.message.contains("memory") || d.message.contains("dangling")));
}

#[test]
fn v2_wasm_ir_and_prompt() {
    let src = std::fs::read_to_string("examples/wasm_math.i").expect("read wasm_math.i");
    let prog = check_source(&src).expect("wasm_math.i must check cleanly");
    let ir = codegen::emit_llvm_ir_with_mode(&prog, codegen::CompileMode::Wasm);
    assert!(ir.contains("target triple = \"wasm32-unknown-unknown\""));
    assert!(!ir.contains("define i32 @main("));
    assert!(ir.contains("define i64 @add("));

    let out = Command::new(bin_path()).arg("prompt").output().expect("run i prompt");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("v2.0.0"));
    assert!(text.contains("needs"));
    assert!(text.contains("can fail"));
    assert!(text.contains("move"));
    assert!(text.contains("fuzz"));
}

#[test]
fn v2_json_check_and_incremental_cache() {
    let pid = std::process::id();
    let ok_path = std::env::temp_dir().join(format!("i_v2_cache_ok_{pid}.i"));
    let bad_path = std::env::temp_dir().join(format!("i_v2_cache_bad_{pid}.i"));
    std::fs::write(&ok_path, "to dbl(x: int64) -> int64:\n    give x * 2\nsay dbl(21)\n")
        .expect("write ok temp");
    std::fs::write(&bad_path, "to loud():\n    say \"oops\"\n").expect("write bad temp");

    // 1st run: uncached ok JSON
    let out1 = Command::new(bin_path())
        .args(["check", ok_path.to_str().expect("utf8"), "--json"])
        .output()
        .expect("run i check --json #1");
    assert!(out1.status.success());
    let s1 = String::from_utf8_lossy(&out1.stdout);
    assert!(s1.contains("\"ok\": true"), "got: {s1}");
    assert!(s1.contains("\"cached\": false"), "got: {s1}");

    // 2nd run: cache hit
    let out2 = Command::new(bin_path())
        .args(["check", ok_path.to_str().expect("utf8"), "--json"])
        .output()
        .expect("run i check --json #2");
    assert!(out2.status.success());
    let s2 = String::from_utf8_lossy(&out2.stdout);
    assert!(s2.contains("\"ok\": true"), "got: {s2}");
    assert!(s2.contains("\"cached\": true"), "got: {s2}");

    // Failing check produces structured JSON error
    let out_err = Command::new(bin_path())
        .args(["check", bad_path.to_str().expect("utf8"), "--json"])
        .output()
        .expect("run i check --json failing");
    assert_eq!(out_err.status.code(), Some(1));
    let se = String::from_utf8_lossy(&out_err.stdout);
    assert!(se.contains("\"ok\": false"), "got: {se}");
    assert!(se.contains("\"severity\":\"error\""), "got: {se}");
    assert!(se.contains("\"line\":2"), "got: {se}");

    let _ = std::fs::remove_file(&ok_path);
    let _ = std::fs::remove_file(&bad_path);
}

#[test]
fn e2e_v2_ai_era_run_test_and_fuzz() {
    // 1. `i run` ignores test/fuzz blocks
    let (code, stdout, stderr) = run_example("examples/v2_ai_era.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "safe_divide(10, 0) or -1: -1\ntry ratio_plus_one(100, 4): 26\nowned_scores.len: 4\nscores[0]: 99\n"
    );

    // 2. `i test` runs all test blocks
    let tout = Command::new(bin_path())
        .args(["test", "examples/v2_ai_era.i", "--no-cache"])
        .output()
        .expect("run i test");
    let t_stdout = String::from_utf8_lossy(&tout.stdout);
    let t_stderr = String::from_utf8_lossy(&tout.stderr);
    assert!(tout.status.success(), "stdout: {t_stdout}\nstderr: {t_stderr}");
    assert!(t_stdout.contains("PASS"));
    assert!(t_stdout.contains("3 passed, 0 failed"), "got: {t_stdout}");

    // 3. `i fuzz --runs 100` runs all fuzz blocks
    let fout = Command::new(bin_path())
        .args(["fuzz", "examples/v2_ai_era.i", "--runs", "100"])
        .output()
        .expect("run i fuzz");
    let f_stdout = String::from_utf8_lossy(&fout.stdout);
    let f_stderr = String::from_utf8_lossy(&fout.stderr);
    assert!(fout.status.success(), "stdout: {f_stdout}\nstderr: {f_stderr}");
    assert!(f_stdout.contains("PASS"));
    assert!(f_stdout.contains("2 passed, 0 failed"), "got: {f_stdout}");

    // 4. Failing fuzz prints counterexample
    let pid = std::process::id();
    let bad_fuzz = std::env::temp_dir().join(format!("i_v2_bad_fuzz_{pid}.i"));
    std::fs::write(
        &bad_fuzz,
        "fuzz \"nonzero\" with x: int64:\n    expect x != 0\n",
    )
    .expect("write bad fuzz temp");
    let bfout = Command::new(bin_path())
        .args(["fuzz", bad_fuzz.to_str().expect("utf8"), "--runs", "20"])
        .output()
        .expect("run failing i fuzz");
    let _ = std::fs::remove_file(&bad_fuzz);
    let bf_stdout = String::from_utf8_lossy(&bfout.stdout);
    assert_eq!(bfout.status.code(), Some(1), "got: {bf_stdout}");
    assert!(bf_stdout.contains("FAIL"), "got: {bf_stdout}");
    assert!(bf_stdout.contains("counterexample"), "got: {bf_stdout}");
    assert!(bf_stdout.contains("x = 0"), "got: {bf_stdout}");
}

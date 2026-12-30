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
#[allow(dead_code, unused_imports)]
#[path = "../src/pkg.rs"]
mod pkg;
#[allow(dead_code, unused_imports)]
#[path = "../src/runtime_ir.rs"]
mod runtime_ir;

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
    assert!(text.contains("v5.0.0"));
    assert!(text.contains("needs"));
    assert!(text.contains("can fail"));
    assert!(text.contains("move"));
    assert!(text.contains("fuzz"));
    assert!(text.contains("with mock files"));
    assert!(text.contains("@derive"));
    assert!(text.contains("parallel:"));
    assert!(text.contains("choice"));
    assert!(text.contains("match"));
    assert!(text.contains("require"));
    assert!(text.contains("ensure"));
    assert!(text.contains("i repl"));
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

#[test]
fn v4_version_and_help() {
    let v = Command::new(bin_path()).arg("--version").output().expect("version");
    assert!(v.status.success());
    assert_eq!(String::from_utf8_lossy(&v.stdout).trim(), "I Programming Language v5.0.0");

    let h = Command::new(bin_path()).arg("--help").output().expect("help");
    assert!(h.status.success());
    let ht = String::from_utf8_lossy(&h.stdout);
    assert!(ht.contains("i add <name> --path <dir>"));
    assert!(ht.contains("i remove <name>"));
    assert!(ht.contains("i repl"));
    assert!(ht.contains("--release-unchecked"));
}

#[test]
fn v4_derive_pass_and_missing_derive_errors() {
    let ok = "\
@derive(eq, show, json)
group User:
    name: str
    age: int64

u1 = User(name: \"Ada\", age: 20)
u2 = User(name: \"Ada\", age: 20)
if u1 == u2:
    say \"ok {u1}\"
say to_json(u1)
";
    let prog = check_source(ok).expect("derived group should pass");
    let ir = codegen::emit_llvm_ir(&prog);
    assert!(ir.contains("@__i_eq_User("));
    assert!(ir.contains("@__i_show_User("));
    assert!(ir.contains("@__i_json_User("));
    assert!(ir.contains("@__i_json_escape("));
    assert!(!ir.contains("i8*"));

    let missing_json = "\
group User:
    name: str
u = User(name: \"Ada\")
say to_json(u)
";
    let err_j = check_source(missing_json).expect_err("missing json derive must fail");
    assert!(err_j.iter().any(|d| d.hint.as_deref().unwrap_or("").contains("@derive(json)")));

    let missing_eq = "\
group Point:
    x: int64
a = Point(x: 1)
b = Point(x: 2)
say a == b
";
    let err_e = check_source(missing_eq).expect_err("missing eq derive must fail");
    assert!(err_e.iter().any(|d| d.hint.as_deref().unwrap_or("").contains("@derive(eq)")));

    let missing_show = "\
group Item:
    id: int64
it = Item(id: 7)
say \"{it}\"
";
    let err_s = check_source(missing_show).expect_err("missing show derive must fail");
    assert!(err_s.iter().any(|d| d.hint.as_deref().unwrap_or("").contains("@derive(show)")));
}

#[test]
fn v4_parallel_errors_and_cross_platform_ir() {
    // Reject impure task calling a function with `needs io`
    let impure = "\
to noisy() -> int64 needs io:
    say \"hi\"
    give 1
parallel:
    task a = noisy()
";
    assert!(check_source(impure).is_err(), "impure parallel task must be rejected");

    // Reject duplicate task names
    let dup = "\
to id(x: int64) -> int64:
    give x
parallel:
    task a = id(1)
    task a = id(2)
";
    assert!(check_source(dup).is_err(), "duplicate task names must be rejected");

    // Reject conflicting `address of` across sibling tasks
    let race = "\
to read_ptr(p: ptr of int64) -> int64:
    give 0
x: int64 = 42
parallel:
    task a = read_ptr(address of x)
    task b = read_ptr(address of x)
";
    assert!(check_source(race).is_err(), "conflicting address of across tasks must be rejected");

    // Reject conflicting `move` across sibling tasks
    let move_race = "\
to take_list(xs: list of int64) -> int64:
    give xs.len
nums = [1, 2, 3]
parallel:
    task a = take_list(move nums)
    task b = take_list(move nums)
";
    assert!(check_source(move_race).is_err(), "conflicting move across tasks must be rejected");

    // Verify Unix pthread IR and Windows CreateThread IR
    let ok = "\
to dbl(x: int64) -> int64:
    give x * 2
parallel:
    task a = dbl(10)
    task b = dbl(20)
say a + b
";
    let prog = check_source(ok).expect("valid parallel program");
    let unix_ir = codegen::emit_llvm_ir_for_target(&prog, codegen::CompileMode::Normal, false);
    assert!(unix_ir.contains("@pthread_create"));
    assert!(unix_ir.contains("@pthread_join"));
    assert!(unix_ir.contains("@__i_thunk_0"));
    assert!(!unix_ir.contains("i8*"));

    let win_ir = codegen::emit_llvm_ir_for_target(&prog, codegen::CompileMode::Normal, true);
    assert!(win_ir.contains("@CreateThread"));
    assert!(win_ir.contains("@WaitForSingleObject"));
    assert!(win_ir.contains("@CloseHandle"));
    assert!(!win_ir.contains("i8*"));
}

#[test]
fn v4_effect_mocking_and_stdlib_ir() {
    let src = "\
to save_score(path: str, score: int64) needs files:
    write_file(path, to_str(score))
test \"mocks and stdlib\":
    with mock files:
        save_score(\"s.txt\", 42)
        expect file_exists(\"s.txt\")
        expect read_file(\"s.txt\") == \"42\"
    with mock io:
        say \"hello\"
        expect contains(mock_output(), \"hello\")
    expect starts_with(\"abc\", \"a\")
    expect ends_with(\"abc\", \"c\")
    expect trim(\"  hi  \") == \"hi\"
    expect replace(\"a-b\", \"b\", \"z\") == \"a-z\"
    parts = split(\"x,y,z\", \",\")
    expect parts.len == 3
    expect match_pattern(\"v4.0.0\", \"^v4.*0$\")
    v = json_get(\"\\{\\\"k\\\":\\\"val\\\"\\}\", \"k\") or \"\"
    expect v == \"val\"
";
    let prog = check_source(src).expect("mocks + stdlib should typecheck");
    let ir = codegen::emit_llvm_ir_for_target(&prog, codegen::CompileMode::Test, false);
    assert!(ir.contains("@__i_mock_files_enter"));
    assert!(ir.contains("@__i_mock_files_exit"));
    assert!(ir.contains("@__i_mock_io_enter"));
    assert!(ir.contains("@__i_mock_io_exit"));
    assert!(ir.contains("@__i_str_contains"));
    assert!(ir.contains("@__i_str_starts_with"));
    assert!(ir.contains("@__i_str_ends_with"));
    assert!(ir.contains("@__i_str_trim"));
    assert!(ir.contains("@__i_str_replace"));
    assert!(ir.contains("@__i_str_split"));
    assert!(ir.contains("@__i_match_pattern"));
    assert!(ir.contains("@__i_json_get"));
    assert!(ir.contains("%struct.IList = type { ptr, i64, i64 }"));
    assert!(!ir.contains("i8*"));
}

#[test]
fn v4_package_manager_add_use_remove() {
    let pid = std::process::id();
    let root = std::env::temp_dir().join(format!("i_v4_pkg_test_{pid}"));
    let _ = std::fs::remove_dir_all(&root);
    let lib_dir = root.join("mathlib");
    let app_dir = root.join("app");
    std::fs::create_dir_all(&lib_dir).expect("mkdir mathlib");
    std::fs::create_dir_all(&app_dir).expect("mkdir app");

    std::fs::write(
        lib_dir.join("lib.i"),
        "to triple(x: int64) -> int64:\n    give x * 3\n",
    )
    .expect("write lib.i");
    std::fs::write(
        app_dir.join("main.i"),
        "use \"mathlib\"\nsay \"triple={triple(7)}\"\n",
    )
    .expect("write main.i");

    // i add mathlib --path ../mathlib
    let add = Command::new(bin_path())
        .current_dir(&app_dir)
        .args(["add", "mathlib", "--path", "../mathlib"])
        .output()
        .expect("run i add --path");
    assert!(add.status.success(), "stderr: {}", String::from_utf8_lossy(&add.stderr));
    let manifest = std::fs::read_to_string(app_dir.join("i.toml")).expect("read i.toml");
    assert!(manifest.contains("mathlib"));
    assert!(app_dir.join("i.lock").is_file());

    // i run main.i resolves use "mathlib"
    let run = Command::new(bin_path())
        .current_dir(&app_dir)
        .args(["run", "main.i"])
        .output()
        .expect("run app main.i");
    assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), "triple=21\n");

    // i remove mathlib cleans i.toml and i.lock
    let rem = Command::new(bin_path())
        .current_dir(&app_dir)
        .args(["remove", "mathlib"])
        .output()
        .expect("run i remove");
    assert!(rem.status.success(), "stderr: {}", String::from_utf8_lossy(&rem.stderr));
    let manifest_after = std::fs::read_to_string(app_dir.join("i.toml")).expect("read i.toml after");
    assert!(!manifest_after.contains("mathlib"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn e2e_v4_blood_level_run_and_test() {
    let (code, stdout, stderr) = run_example("examples/v4_blood_level.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("Derived equality works!"), "got: {stdout}");
    assert!(stdout.contains("Show: User(name: Ada, age: 20)"), "got: {stdout}");
    assert!(stdout.contains("JSON: {\"name\":\"Ada\",\"age\":20}"), "got: {stdout}");
    assert!(stdout.contains("Parallel total:"), "got: {stdout}");
    assert!(stdout.contains("Split (3): alpha | BETA | gamma"), "got: {stdout}");
    assert!(stdout.contains("Starts alpha: true, Ends gamma: true"), "got: {stdout}");
    assert!(stdout.contains("Pattern match: true"), "got: {stdout}");
    assert!(stdout.contains("JSON name: Ada"), "got: {stdout}");

    let tout = Command::new(bin_path())
        .args(["test", "examples/v4_blood_level.i", "--no-cache"])
        .output()
        .expect("run i test v4_blood_level");
    let t_stdout = String::from_utf8_lossy(&tout.stdout);
    let t_stderr = String::from_utf8_lossy(&tout.stderr);
    assert!(tout.status.success(), "stdout: {t_stdout}\nstderr: {t_stderr}");
    assert!(t_stdout.contains("2 passed, 0 failed"), "got: {t_stdout}");
}

#[test]
fn v5_choice_match_exhaustiveness_and_ir() {
    let ok = "\
choice UnitOnly:
    A
    B

choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

u = UnitOnly.A
match u:
    A -> say \"a\"
    B -> say \"b\"

s = Status.Loading(percent: 75)
match s:
    Idle ->
        say \"Waiting...\"
    Loading(p) ->
        say \"Loading: {p}%\"
    Failed(msg) ->
        say \"Error: {msg}\"
";
    let prog = check_source(ok).expect("exhaustive choice/match must pass");
    let ir = codegen::emit_llvm_ir(&prog);
    assert!(ir.contains("%struct.UnitOnly = type { i32 }"), "ir:\n{ir}");
    assert!(ir.contains("%struct.Status = type { i32, [8 x i8] }"), "ir:\n{ir}");
    assert!(ir.contains("switch i32"), "ir:\n{ir}");
    assert!(!ir.contains("i8*"));
    assert!(!ir.contains("i64*"));
    assert!(!ir.contains("ptr*"));

    // Wildcard fallback makes match exhaustive
    let wild = "\
choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

s = Status.Idle
match s:
    Idle -> say \"idle\"
    _ -> say \"other\"
";
    check_source(wild).expect("wildcard match must pass");

    // Missing variant arm must error with exact missing variant name
    let missing = "\
choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

s = Status.Idle
match s:
    Idle -> say \"idle\"
    Loading(p) -> say \"{p}\"
";
    let errs = check_source(missing).expect_err("non-exhaustive match must fail");
    assert!(
        errs.iter().any(|d| d.message.contains("Failed") && d.message.contains("non-exhaustive")),
        "unexpected diagnostics: {:?}",
        errs
    );
    assert!(
        errs.iter().any(|d| d.hint.as_deref().unwrap_or("").contains("_ ->")),
        "expected wildcard fallback hint: {:?}",
        errs
    );
}

#[test]
fn v5_contracts_ir_and_runtime_violation() {
    let src = "\
to withdraw(balance: int64, amount: int64) -> int64:
    require amount > 0
    require balance >= amount
    ensure result >= 0
    give balance - amount

say withdraw(100, 40)
";
    let prog = check_source(src).expect("valid contracts must check");
    let checked_ir = codegen::emit_llvm_ir_with_options(&prog, codegen::CompileMode::Normal, false, true);
    assert!(checked_ir.contains("contract violation (require) in 'withdraw'"));
    assert!(checked_ir.contains("contract violation (ensure) in 'withdraw'"));
    assert!(!checked_ir.contains("i8*"));

    let unchecked_ir = codegen::emit_llvm_ir_with_options(&prog, codegen::CompileMode::Normal, false, false);
    assert!(!unchecked_ir.contains("contract violation"));

    // End-to-end runtime require violation exits 1 with clear message
    let pid = std::process::id();
    let bad_req = std::env::temp_dir().join(format!("i_v5_bad_req_{pid}.i"));
    std::fs::write(
        &bad_req,
        "to withdraw(balance: int64, amount: int64) -> int64:\n    require amount > 0\n    give balance - amount\nsay withdraw(100, -5)\n",
    )
    .expect("write bad req temp");
    let req_out = Command::new(bin_path())
        .args(["run", bad_req.to_str().expect("utf8")])
        .output()
        .expect("run bad require");
    let _ = std::fs::remove_file(&bad_req);
    assert_eq!(req_out.status.code(), Some(1));
    let req_stdout = String::from_utf8_lossy(&req_out.stdout);
    assert!(
        req_stdout.contains("contract violation (require) in 'withdraw' at line 2"),
        "got: {req_stdout}"
    );

    // End-to-end runtime ensure violation exits 1 with clear message
    let bad_ens = std::env::temp_dir().join(format!("i_v5_bad_ens_{pid}.i"));
    std::fs::write(
        &bad_ens,
        "to buggy(x: int64) -> int64:\n    ensure result >= 0\n    give x - 10\nsay buggy(3)\n",
    )
    .expect("write bad ens temp");
    let ens_out = Command::new(bin_path())
        .args(["run", bad_ens.to_str().expect("utf8")])
        .output()
        .expect("run bad ensure");
    let _ = std::fs::remove_file(&bad_ens);
    assert_eq!(ens_out.status.code(), Some(1));
    let ens_stdout = String::from_utf8_lossy(&ens_out.stdout);
    assert!(
        ens_stdout.contains("contract violation (ensure) in 'buggy' at line 2"),
        "got: {ens_stdout}"
    );
}

#[test]
fn v5_repl_smoke_test() {
    let mut child = Command::new(bin_path())
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn i repl");
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"say 2 + 2\n:quit\n");
    }
    let out = child.wait_with_output().expect("wait i repl");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.contains("4"), "expected 4 in REPL output, got: {stdout}");
}

#[test]
fn e2e_v5_road_to_blood_run_test_and_fuzz() {
    let (code, stdout, stderr) = run_example("examples/v5_road_to_blood.i", None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert_eq!(
        stdout,
        "Waiting...\nLoading: 75%\nError: timeout\nDirection: up\nBalance after withdraw: 65\n"
    );

    let tout = Command::new(bin_path())
        .args(["test", "examples/v5_road_to_blood.i", "--no-cache"])
        .output()
        .expect("run i test v5_road_to_blood");
    let t_stdout = String::from_utf8_lossy(&tout.stdout);
    let t_stderr = String::from_utf8_lossy(&tout.stderr);
    assert!(tout.status.success(), "stdout: {t_stdout}\nstderr: {t_stderr}");
    assert!(t_stdout.contains("1 passed, 0 failed"), "got: {t_stdout}");

    let fout = Command::new(bin_path())
        .args(["fuzz", "examples/v5_road_to_blood.i", "--runs", "200"])
        .output()
        .expect("run i fuzz v5_road_to_blood");
    let f_stdout = String::from_utf8_lossy(&fout.stdout);
    let f_stderr = String::from_utf8_lossy(&fout.stderr);
    assert!(fout.status.success(), "stdout: {f_stdout}\nstderr: {f_stderr}");
    assert!(f_stdout.contains("1 passed, 0 failed"), "got: {f_stdout}");
}

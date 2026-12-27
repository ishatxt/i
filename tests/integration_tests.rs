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

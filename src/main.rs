mod ast;
mod cache;
mod cli;
mod codegen;
mod error;
mod formatter;
mod lexer;
mod parser;
mod pkg;
mod repl;
mod resolver;
mod runtime_ir;
mod stdlib;
mod token;
mod typecheck;

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = match cli::parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            error::print_error(&msg, Some("Run 'i --help' to see the full usage guide."));
            process::exit(1);
        }
    };
    let code = cli::execute(cmd);
    if code != 0 {
        process::exit(code);
    }
}

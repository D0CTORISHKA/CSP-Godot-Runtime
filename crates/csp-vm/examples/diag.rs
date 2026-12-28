//! Временная диагностика: печатает parse/exec ошибки для падающих источников.
use csp_vm::parser::Parser;
use csp_vm::vm::Vm;

fn run(src: &str) {
    println!("=== SRC: {:?} ===", src);
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(stmts) => {
            let mut vm = Vm::new();
            match vm.exec(&stmts) {
                Ok(v) => println!("  EXEC OK: {:?}", v),
                Err(e) => println!("  EXEC ERR: {:?}", e),
            }
        }
        Err(e) => println!("  PARSE ERR: {}", e.message),
    }
}

fn run_file(path: &str) {
    let Ok(src) = std::fs::read_to_string(path) else {
        println!("cannot read {}", path);
        return;
    };
    let mut parser = Parser::new(&src);
    match parser.parse_program() {
        Ok(_) => println!("PARSE OK: {}", path),
        Err(e) => println!("PARSE ERR line {}: {}", e.line, e.message),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 {
        run_file(&args[1]);
        return;
    }
    run("if 0 then 1; else 2;");
    run("for x = 1 { x = 0 }");
    run("for i = 0; i < 3; i++ { x = 1; }");
    run("switch (1) { case 1: 1; break; default: 0; }");
}

#[allow(dead_code)]
fn unused_marker() {}

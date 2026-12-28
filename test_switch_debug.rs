use csp_vm::parser::Parser;

fn main() {
    let src = "switch (1) { case 1: 1; break; default: 0; }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(stmts) => println!("Parsed: {} statements", stmts.len()),
        Err(e) => println!("Parse error: {:?}", e.message),
    }
}

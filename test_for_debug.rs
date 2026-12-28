use csp_vm::parser::Parser;

fn main() {
    let src = "for x = 1 { x = 0 }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(stmts) => println!("Parsed: {} statements", stmts.len()),
        Err(e) => println!("Parse error: {:?}", e),
    }
}

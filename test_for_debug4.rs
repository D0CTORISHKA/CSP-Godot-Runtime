use csp_vm::parser::Parser;

fn main() {
    // For with assignment in body
    let src = "for x = 1 { x = 0 }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(stmts) => println!("OK: {} stmts", stmts.len()),
        Err(e) => println!("Error: {}", e.message),
    }
    
    // For with simple expression in body
    let src2 = "for x = 1 { 42 }";
    let mut parser2 = Parser::new(src2);
    match parser2.parse_program() {
        Ok(stmts) => println!("OK2: {} stmts", stmts.len()),
        Err(e) => println!("Error2: {}", e.message),
    }
}

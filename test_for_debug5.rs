use csp_vm::parser::Parser;

fn main() {
    // For with semicolon in body
    let src = "for x = 1 { x = 0; }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(_) => println!("OK with semicolon"),
        Err(e) => println!("Error: {}", e.message),
    }
}

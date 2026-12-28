use csp_vm::parser::Parser;

fn main() {
    // Minimal for-loop
    let src = "for x = 1 { }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(_) => println!("OK"),
        Err(e) => println!("Error: {}", e.message),
    }
}

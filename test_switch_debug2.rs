use csp_vm::parser::Parser;

fn main() {
    // Test switch with proper semicolons
    let src = "switch (1) { case 1: 1; break; default: 0; }";
    let mut parser = Parser::new(src);
    match parser.parse_program() {
        Ok(_) => println!("OK"),
        Err(e) => println!("Error: {}", e.message),
    }
    
    // Test simpler switch
    let src2 = "switch (1) { case 1: break; default: break; }";
    let mut parser2 = Parser::new(src2);
    match parser2.parse_program() {
        Ok(_) => println!("OK2"),
        Err(e) => println!("Error2: {}", e.message),
    }
}

use csp_vm::parser::Parser;

fn main() {
    // Test 1: for with init = 1
    let src1 = "for x = 1 { x = 0 }";
    let mut parser1 = Parser::new(src1);
    println!("Test 1: {}", parser1.parse_program().is_ok());
    
    // Test 2: for with init = (1)  
    let src2 = "for x = (1) { x = 0 }";
    let mut parser2 = Parser::new(src2);
    println!("Test 2: {}", parser2.parse_program().is_ok());
    
    // Test 3: for with init = 1; (with semicolon)
    let src3 = "for x = 1; { x = 0 }";
    let mut parser3 = Parser::new(src3);
    println!("Test 3: {}", parser3.parse_program().is_ok());
}

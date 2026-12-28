use csp_vm::parser::Parser;
use csp_vm::lexer::Lexer;

#[test]
fn test_bitwise_parsing() {
    let src = r#"
int test(int a, int b) {
    int x = a & b;
    int y = a | b;
    int z = (a & b) | 0xFF;
    return x + y;
}
"#;
    let tokens = Lexer::new(src).tokenize().unwrap();
    let mut parser = Parser::new(tokens);
    let _ast = parser.parse_program().unwrap();
}

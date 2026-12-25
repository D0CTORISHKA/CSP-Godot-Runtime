fn main() {
    let source = "fn main() { return 2 + 3; }";
    use csp_vm::parser::Parser;
    use csp_vm::lexer::Lexer;
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        eprintln!("Token: {:?}", tok);
        if tok.is_eof() { break; }
        tokens.push(tok);
    }
}

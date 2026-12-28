fn main() {
    let cases = [
        "void F() { if(a && b) return; }",
        "void F() { if((a) || (b)) return; }",
        "void F() { while((a) || (b)) { } }",
        "void F() { switch((a) || (b)) { } }",
        "void F() { for(int i = 0; i < 3; i = i + 1) { } }",
    ];
    for s in cases {
        match csp_vm::parser::Parser::new(s).parse_program() {
            Ok(_) => println!("OK   {}", s),
            Err(e) => println!("ERR  {} :: {}", s, e),
        }
    }
}

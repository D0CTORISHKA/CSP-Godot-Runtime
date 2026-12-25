#[test]
fn probe() {
    let toks = csp_vm::lexer::tokenize("void Func() {}");
    for t in &toks {
        println!("tok={:?} data={}", t.tok, t.data);
    }
    assert!(!toks.is_empty());
}

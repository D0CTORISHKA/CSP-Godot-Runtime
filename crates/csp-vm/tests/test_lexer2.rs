#[test]
fn probe2() {
    let src = "void Func() {}";
    let toks = csp_vm::lexer::tokenize(src);
    println!("tokens:");
    for t in &toks {
        println!("  {:?} data='{}'", t.tok, t.data);
    }
    assert!(toks.len() > 0);
}

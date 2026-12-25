fn main() {
    let src = "void Func() {}";
    println!("Source: {}", src);
    let toks = csp_vm::lexer::tokenize(src);
    for (i, t) in toks.iter().enumerate() {
        println!("{}: {:?} data={}", i, t.tok, t.data);
    }
}

#[test]
fn probe_parser() {
    let src = "void Func() {}";
    println!("source: '{}'", src);
    let mut p = csp_vm::parser::Parser::new(src);
    match p.parse_program() {
        Ok(stmts) => println!("parsed {} statements", stmts.len()),
        Err(e) => println!("error: {} at line {}", e.message, e.line),
    }
}

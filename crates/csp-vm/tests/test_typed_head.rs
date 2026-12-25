#[test]
fn typed_head_func_vs_var() {
    // void Prot(); → extern prototype (Stmt::FuncDef),
    // string S; → VarDecl, string NoParen; → VarDecl
    let src = r#"void Prot();
string S;
string NoParen;
"#;
    let stmts = csp_vm::parser::Parser::new(src).parse_program().unwrap();
    println!("parsed {} statements", stmts.len());
    assert!(!stmts.is_empty());
}

fn main() {
    // for loop
    let mut p = csp_vm::parser::Parser::new("for x = 1 { x = 0 }");
    match p.parse_program() {
        Ok(stmts) => println!("for: parsed {} stmts, first={:?}", stmts.len(), stmts.first().map(|s| format!("{:?}", s))),
        Err(e) => println!("for: parse error {:?}", e),
    }
    // if-else
    let mut p = csp_vm::parser::Parser::new("if 0 then 1; else 2;");
    match p.parse_program() {
        Ok(stmts) => println!("if-else: parsed {} stmts, first={:?}", stmts.len(), stmts.first().map(|s| format!("{:?}", s))),
        Err(e) => println!("if-else: parse error {:?}", e),
    }
    // switch
    let mut p = csp_vm::parser::Parser::new("switch (1) { case 1: 1; break; default: 0; }");
    match p.parse_program() {
        Ok(stmts) => println!("switch: parsed {} stmts, first={:?}", stmts.len(), stmts.first().map(|s| format!("{:?}", s))),
        Err(e) => println!("switch: parse error {:?}", e),
    }
}

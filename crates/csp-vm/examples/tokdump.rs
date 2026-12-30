//! Временный дамп токенов файла (диагностика).
fn main() {
    let path = std::env::args().nth(1).expect("usage: tokdump <file>");
    let src = std::fs::read_to_string(&path).unwrap();
    for (i, t) in csp_vm::lexer::tokenize(&src).iter().enumerate() {
        println!("{:3} line {:3} {:?} data={:?}", i, t.line, t.tok, t.data);
    }
}

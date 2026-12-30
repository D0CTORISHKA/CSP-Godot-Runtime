//! Тесты парсера инструкций (Ч5) — контракты из docs/parsing-grammar.md.
//!
//! Структуры:
//! * `if expr [then] { ... }` / `if expr then <stmt>` / `if expr then :label`
//! * `while expr [do] { ... }`
//! * `for ident = expr { ... }`
//! * `switch expr : label` / `switch expr { case ... }`
//! * `return` / `return expr ;`
//! * `#event_handler ident { ... }` / `#event_handler ident : label`
//! * `&var[expr] = expr ;`
//! * `: label ;`
//! * `#declaration func ident(args);` / `#declaration var ident = expr;`

use csp_vm::{ast, parser::Parser};

/// Итог разбора программы.
enum Res {
    Parsed(Vec<ast::Stmt>),
    Err(csp_vm::parser::ParseError),
}

fn parse_program(src: &str) -> Res {
    let mut p = Parser::new(src);
    match p.parse_program() {
        Ok(stmts) => Res::Parsed(stmts),
        Err(e) => Res::Err(e),
    }
}

#[test]
fn test_empty_program() {
    assert!(matches!(parse_program(""), Res::Parsed(ref s) if s.is_empty()));
}

#[test]
fn test_semicolon_only() {
    // Пустые инструкции (`;;;`) — движок их отбрасывает (compiler.cpp:5333);
    // парсер возвращает Stmt::Empty на каждую `;`.
    for src in [";", ";;;"] {
        match parse_program(src) {
            Res::Parsed(stmts) => {
                assert!(stmts.iter().all(|s| matches!(s, ast::Stmt::Empty)));
            }
            Res::Err(e) => panic!("unexpected error: {}", e),
        }
    }
}

#[test]
fn test_expression_statement() {
    match parse_program("a + b;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Expr(_) => {}
                _ => panic!("expected Expr"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_assign_addr() {
    match parse_program("&x = 1;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::AssignAddr { addr, value: _ } => {
                    assert_eq!(addr.var, "x");
                    assert!(addr.index.is_none());
                }
                _ => panic!("expected AssignAddr"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_assign_addr_indexed() {
    match parse_program("&x[0] = 1;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::AssignAddr { addr, value: _ } => {
                    assert_eq!(addr.var, "x");
                    assert!(addr.index.is_some());
                }
                _ => panic!("expected AssignAddr"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_label() {
    match parse_program(":my_label;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Label { name } => assert_eq!(name, "my_label"),
                _ => panic!("expected Label"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_if_brace() {
    let src = "if a > 0 { b; c; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::If {
                    cond: _,
                    then_branch,
                    has_else,
                    ..
                } => {
                    assert!(!has_else);
                    assert_eq!(then_branch.len(), 2);
                }
                _ => panic!("expected If"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_if_then_brace() {
    let src = "if a > 0 then { b; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::If { then_branch, .. } => {
                    assert_eq!(then_branch.len(), 1);
                }
                _ => panic!("expected If"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_if_then_label() {
    let src = "if a then :my_label;";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::If { then_branch, .. } => {
                    assert_eq!(then_branch.len(), 1);
                    match &then_branch[0] {
                        ast::Stmt::Label { name } => assert_eq!(name, "my_label"),
                        _ => panic!("expected Label"),
                    }
                }
                _ => panic!("expected If"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_if_then_func_call() {
    let src = "if a then foo();";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::If { then_branch, .. } => {
                    assert_eq!(then_branch.len(), 1);
                    match &then_branch[0] {
                        ast::Stmt::Expr(_) => {}
                        _ => panic!("expected Expr (function call)"),
                    }
                }
                _ => panic!("expected If"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_while_brace() {
    let src = "while a < 10 { b; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::While { cond: _, body } => {
                    assert_eq!(body.len(), 1);
                }
                _ => panic!("expected While"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_while_do_brace() {
    let src = "while a < 10 do { b; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::While { body, .. } => {
                    assert_eq!(body.len(), 1);
                }
                _ => panic!("expected While"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_while_single_statement() {
    let src = "while a { b; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::While { body, .. } => {
                    assert_eq!(body.len(), 1);
                }
                _ => panic!("expected While"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_for_loop() {
    let src = "for i = 0 { body; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::For {
                    var,
                    init: _,
                    condition,
                    post,
                    body,
                } => {
                    assert_eq!(var, "i");
                    // Storm Engine simple for: condition=None, post=None
                    // (C-style for(init; cond; post) would have Some)
                    assert!(condition.is_none());
                    assert!(post.is_none());
                    assert_eq!(body.len(), 1);
                }
                _ => panic!("expected For"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_return() {
    match parse_program("return;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Return { value } => assert!(value.is_none()),
                _ => panic!("expected Return"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_return_expr() {
    match parse_program("return a + b;") {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Return { value } => assert!(value.is_some()),
                _ => panic!("expected Return"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_switch_label() {
    let src = "switch a : my_case;";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Switch { body, .. } => {
                    assert_eq!(body.len(), 1);
                    match &body[0] {
                        ast::Stmt::Label { name } => assert_eq!(name, "my_case"),
                        _ => panic!("expected Label"),
                    }
                }
                _ => panic!("expected Switch"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_switch_brace() {
    let src = "switch a { b; c; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::Switch { body, .. } => {
                    assert_eq!(body.len(), 2);
                }
                _ => panic!("expected Switch"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_event_handler_brace() {
    let src = "#event_handler on_start { a; b; }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::EventHandler {
                    name,
                    body,
                    is_call_form,
                } => {
                    assert_eq!(name, "on_start");
                    assert_eq!(body.len(), 2);
                    assert!(!is_call_form);
                }
                _ => panic!("expected EventHandler"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_event_handler_label() {
    let src = "#event_handler on_start : handler;";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::EventHandler {
                    name,
                    body,
                    is_call_form,
                } => {
                    assert_eq!(name, "on_start");
                    assert_eq!(body.len(), 1);
                    assert!(is_call_form);
                    match &body[0] {
                        ast::Stmt::Label { name } => assert_eq!(name, "handler"),
                        _ => panic!("expected Label"),
                    }
                }
                _ => panic!("expected EventHandler"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_nested_blocks() {
    let src = "if a { while b { c; } }";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 1);
            match &stmts[0] {
                ast::Stmt::If { then_branch, .. } => {
                    assert_eq!(then_branch.len(), 1);
                    match &then_branch[0] {
                        ast::Stmt::While { body, .. } => {
                            assert_eq!(body.len(), 1);
                        }
                        _ => panic!("expected nested While"),
                    }
                }
                _ => panic!("expected If"),
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_multiple_statements() {
    let src = "a; b; c;";
    match parse_program(src) {
        Res::Parsed(stmts) => {
            assert_eq!(stmts.len(), 3);
            for stmt in &stmts {
                assert!(matches!(stmt, ast::Stmt::Expr(_)));
            }
        }
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

// ---------------------------------------------------------------
// Ошибки парсинга
// ---------------------------------------------------------------

#[test]
fn test_error_if_no_body() {
    // if без тела и без End-инструкции → ошибка (движок: Token.Get() == END_OF_PROGRAMM
    // в позиции тела → "Error parsing instruction").
    match parse_program("if a") {
        Res::Err(_) => {} // ожидаем ошибку
        Res::Parsed(_) => panic!("expected error for incomplete if"),
    }
}

#[test]
fn test_unclosed_brace_at_eof_is_lenient() {
    // Незакрытый блок на EOF — НЕ ошибка: движок CompileBlock останавливается
    // на EndOfProgramm. Корпус: DIALOGS/.../CitizMan.c кончается на глубине 2.
    // Контракт изменён 2026-12-30 (раньше здесь ожидалась ошибка).
    match parse_program("if a { b;") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unclosed brace at EOF should be lenient: {}", e),
    }
}

#[test]
fn test_lenient_assign_no_semi() {
    // Толерантный skip_semi (parser.rs:169-176): отсутствие `;` перед EOF
    // не фатально — как у движка, следующий токен начинает новую инструкцию.
    match parse_program("&x = 1") {
        Res::Parsed(_) => {} // принимаем (толерantly, как CompileBlock)
        Res::Err(_) => panic!("missing ';' should be non-fatal (engine-like leniency)"),
    }
}

#[test]
fn test_error_unexpected_token() {
    // ')' не может начать инструкцию
    match parse_program(")") {
        Res::Err(_) => {}
        Res::Parsed(_) => panic!("expected error"),
    }
}

#[test]
fn test_assign_inside_parens() {
    // Присваивание внутри скобок: `if!(x = 1)` / `if (sti(i).col = v)`
    // (Program/scripts/rumours.c:419, DIALOGS/.../CitizMan.c:6) — движок
    // OP_EQUAL обрабатывает как оператор. Раньше l6 падал с
    // «No matching ')' in expression».
    match parse_program("if!(x = 1) { y = 2; }") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
    match parse_program("if (sti(i).col = v) { y = 2; }") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
    // Составное присваивание в скобках.
    match parse_program("if (i += 1) { y = 2; }") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

#[test]
fn test_unclosed_block_at_eof() {
    // Незакрытые блоки на EOF: движок CompileBlock останавливается на
    // EndOfProgramm. Корпус: DIALOGS/english/Quest/LostShipsCity/CitizMan.c
    // кончается на глубине 2.
    match parse_program("void F() { if (x) { y = 1;") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
    // Закрытый блок по-прежнему разбирается, незакрытый одиночный тоже.
    match parse_program("if (x) { y = 1;") {
        Res::Parsed(_) => {}
        Res::Err(e) => panic!("unexpected error: {}", e),
    }
}

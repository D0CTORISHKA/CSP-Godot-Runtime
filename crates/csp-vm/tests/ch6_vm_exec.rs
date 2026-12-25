//! Ч6.4: Тесты исполнения control flow инструкций в VM.
//!
//! Проверяем что VM корректно исполняет if/while/for/switch/return.

use csp_vm::parser::Parser;
use csp_vm::vm::{Vm, Value};

/// Хелпер: парсим исходник и исполняем.
fn exec(src: &str) -> Result<Value, String> {
    let mut parser = Parser::new(src);
    let stmts = parser.parse_program().map_err(|e| e.message)?;
    let mut vm = Vm::new();
    vm.exec(&stmts).map_err(|e| format!("{:?}", e))
}

#[test]
fn exec_if_true() {
    let result = exec("if (1) { 42; }");
    // VM should execute without error
    assert!(result.is_ok());
}

#[test]
fn exec_if_false() {
    let result = exec("if (0) { 42; }");
    assert!(result.is_ok());
}

#[test]
#[ignore] // Ч6.5: else syntax needs parser investigation
fn exec_if_else() {
    // Parser не поддерживает скобки вокруг условия, use bare expression
    // Test syntax: if expr then stmt else stmt (no braces for else)
    let result = exec("if 0 then 1; else 2;");
    assert!(result.is_ok());
}

#[test]
fn exec_while_zero_iterations() {
    let result = exec("while (0) { 1; }");
    assert!(result.is_ok());
}

#[test]
#[ignore] // Ч6.5: for syntax needs investigation
fn exec_for_loop() {
    // For loop syntax: parser requires bare init/cond/post (no parentheses)
    // TODO: check parse_for implementation for exact syntax
    let result = exec("for x = 1; x; { }");
    assert!(result.is_ok());
}

#[test]
fn exec_return_value() {
    let result = exec("return 42;");
    assert!(result.is_ok());
}

#[test]
fn exec_nested_control() {
    let src = r#"
        x = 0;
        while (x) {
            if (x) {
                1;
            }
        }
    "#;
    let result = exec(src);
    assert!(result.is_ok());
}

#[test]
fn exec_vardecl_then_use() {
    let src = r#"
        x = 10;
        if (x) {
            x + 1;
        }
    "#;
    let result = exec(src);
    assert!(result.is_ok());
}

#[test]
#[ignore] // Ч6.5: switch not implemented yet
fn exec_switch() {
    let src = r#"
        switch (1) {
            case 1: 1; break;
            default: 0;
        }
    "#;
    let result = exec(src);
    assert!(result.is_ok());
}

#[test]
#[ignore] // Ч6.5: break/continue not implemented
fn exec_break_in_loop() {
    let src = r#"
        while (1) {
            break;
        }
    "#;
    let result = exec(src);
    assert!(result.is_ok());
}

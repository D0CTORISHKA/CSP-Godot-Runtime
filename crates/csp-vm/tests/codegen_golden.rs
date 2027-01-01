//! Ч7 golden-тесты кодогенерации: parse → `codegen::compile` → `VMInterp`.
//!
//! Проверяют, что сгенерированный байткод исполняется с ожидаемыми
//! значениями (if/else, while, for, switch, break/continue, return).

use csp_vm::codegen::{compile, CodegenError};
use csp_vm::parser::Parser;
use csp_vm::vm::Value;
use csp_vm::vm_interp::VMInterp;

/// parse → compile → исполняем `<global>` и возвращаем результат.
fn run_global(src: &str) -> Result<Value, String> {
    let mut parser = Parser::new(src);
    let stmts = parser.parse_program().map_err(|e| e.message)?;
    let functions = compile(&stmts).map_err(|e| format!("{e:?}"))?;
    let global = functions
        .into_iter()
        .find(|f| f.name == "<global>")
        .expect("compile() must emit <global>");
    let mut interp = VMInterp::new(global);
    interp.execute().map_err(|e| format!("{e:?}"))
}

fn run_int(src: &str) -> i32 {
    match run_global(src).expect("execution failed") {
        Value::Int(v) => v,
        other => panic!("expected Int, got {other:?}"),
    }
}

#[test]
fn arithmetic_precedence() {
    assert_eq!(run_int("x = 2 + 3 * 4; return x;"), 14);
    assert_eq!(run_int("return (2 + 3) * 4;"), 20);
}

#[test]
fn if_true_and_false_with_else() {
    assert_eq!(run_int("if (1) { return 7; } else { return 9; }"), 7);
    assert_eq!(run_int("if (0) { return 7; } else { return 9; }"), 9);
}

#[test]
fn while_loop_accumulates() {
    let src = "s = 0; i = 1; while (i <= 5) { s = s + i; i = i + 1; } return s;";
    assert_eq!(run_int(src), 15);
}

#[test]
fn for_c_style_loop() {
    let src = "s = 0; for (i = 0; i < 5; i++) { s = s + i; } return s;";
    assert_eq!(run_int(src), 10);
}

#[test]
fn break_exits_while() {
    let src = "i = 0; while (1) { i = i + 1; if (i >= 3) { break; } } return i;";
    assert_eq!(run_int(src), 3);
}

#[test]
fn continue_skips_iteration() {
    let src =
        "s = 0; for (i = 0; i < 5; i++) { if (i == 2) { continue; } s = s + i; } return s;";
    assert_eq!(run_int(src), 8);
}

#[test]
fn switch_selects_case() {
    let src = "x = 2; switch (x) { case 1: x = 10; break; case 2: x = 20; break; default: x = 99; } return x;";
    assert_eq!(run_int(src), 20);
    let src_default =
        "x = 5; switch (x) { case 1: x = 10; break; default: x = 99; } return x;";
    assert_eq!(run_int(src_default), 99);
}

#[test]
fn unary_not_in_condition() {
    assert_eq!(run_int("if (!0) { return 7; } return 0;"), 7);
    assert_eq!(run_int("if (!1) { return 7; } return 0;"), 0);
}

#[test]
fn early_return_inside_if() {
    assert_eq!(run_int("if (1) { return 42; } return 0;"), 42);
}

#[test]
fn break_outside_loop_is_codegen_error() {
    let mut parser = Parser::new("break;");
    let stmts = parser.parse_program().expect("parse failed");
    assert!(matches!(compile(&stmts), Err(CodegenError::BreakOutsideLoop)));
}

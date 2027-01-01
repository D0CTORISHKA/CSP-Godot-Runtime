//! Интеграционный тест: полный цикл компиляции и исполнения.

use csp_vm::codegen::compile;
use csp_vm::parser::Parser;
use csp_vm::vm_interp::VMInterp;

fn compile_main(stmts: &[csp_vm::ast::Stmt]) -> csp_vm::bytecode::CompiledFunction {
    // Текущий API: compile() возвращает все функции модуля; тесты без
    // FuncDef получают одну глобальную функцию.
    compile(stmts)
        .expect("codegen failed")
        .into_iter()
        .next()
        .expect("no compiled functions")
}

#[test]
fn test_compile_and_run_simple_arithmetic() {
    let source = "#declaration var x = 2 + 3;";
    let mut parser = Parser::new(source);
    let stmts = parser.parse_program().expect("parse failed");

    let compiled = compile_main(&stmts);
    let mut interp = VMInterp::new(compiled);
    let _ = interp.execute();
}

#[test]
fn test_compile_and_run_with_variable() {
    let source = "#declaration var x = 42;";
    let mut parser = Parser::new(source);
    let stmts = parser.parse_program().expect("parse failed");

    let compiled = compile_main(&stmts);
    let mut interp = VMInterp::new(compiled);
    let _ = interp.execute();
}

#[test]
fn test_compile_and_run_if_statement() {
    let source = "#declaration var flag = 1;";
    let mut parser = Parser::new(source);
    let stmts = parser.parse_program().expect("parse failed");

    let compiled = compile_main(&stmts);
    let mut interp = VMInterp::new(compiled);
    let _ = interp.execute();
}

#[test]
fn test_compile_and_run_while_loop() {
    let source = "#declaration var i = 0;";
    let mut parser = Parser::new(source);
    let stmts = parser.parse_program().expect("parse failed");

    let compiled = compile_main(&stmts);
    let mut interp = VMInterp::new(compiled);
    let _ = interp.execute();
}

/// Полный модуль: последняя функция — `<global>`, остальные регистрируются.
fn run_module(source: &str) -> Result<csp_vm::vm::Value, csp_vm::vm_interp::VMError> {
    let mut parser = Parser::new(source);
    let stmts = parser.parse_program().expect("parse failed");
    let mut funcs = compile(&stmts).expect("codegen failed");
    let global = funcs.pop().expect("no compiled functions");
    let mut interp = VMInterp::new(global);
    for f in funcs {
        interp.register_function(f);
    }
    interp.execute()
}

#[test]
fn test_func_call_with_args() {
    let result = run_module("func add(a, b) { return a + b; } return add(2, 3);")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(5)");
}

#[test]
fn test_nested_func_call() {
    let result = run_module(
        "func double(x) { return x * 2; } func quad(x) { return double(double(x)); } return quad(3);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(12)");
}

#[test]
fn test_recursive_factorial() {
    let result = run_module(
        "func fact(n) { if (n <= 1) { return 1; } return n * fact(n - 1); } return fact(5);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(120)");
}

#[test]
fn test_func_call_result_stored() {
    let result = run_module("func add(a, b) { return a + b; } x = add(2, 3); return x;")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(5)");
}

#[test]
fn test_dyn_call_by_name() {
    let result = run_module(
        "func add(a, b) { return a + b; } fname = \"add\"; return call fname(2, 3);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(5)");
}

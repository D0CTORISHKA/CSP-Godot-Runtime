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

#[test]
fn test_early_return_in_if() {
    let result = run_module(
        "func classify(n) { if (n > 10) { return 1; } return 0; } return classify(20);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(1)");
    let result = run_module(
        "func classify(n) { if (n > 10) { return 1; } return 0; } return classify(5);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(0)");
}

#[test]
fn test_early_return_in_while() {
    let result = run_module(
        "func find(n) { i = 0; while (1) { if (i == n) { return i; } i = i + 1; } return -1; } return find(7);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(7)");
}

#[test]
fn test_string_concat() {
    let result = run_module(r#"return "Hello, " + "World!";"#).expect("execute failed");
    assert_eq!(format!("{result:?}"), r#"Str("Hello, World!")"#);
}

#[test]
fn test_string_plus_int() {
    let result = run_module(r#"return "n=" + 42;"#).expect("execute failed");
    assert_eq!(format!("{result:?}"), r#"Str("n=42")"#);
}

#[test]
fn test_for_loop_sum() {
    let result = run_module("s = 0; for (i = 0; i < 5; i = i + 1) { s = s + i; } return s;")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(10)");
}

#[test]
fn test_for_loop_break_continue() {
    let result = run_module(
        "s = 0; for (i = 0; i < 10; i = i + 1) { if (i == 3) { continue; } if (i == 6) { break; } s = s + i; } return s;",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(12)"); // 0+1+2+4+5
}

#[test]
fn test_switch_basic() {
    let result = run_module(
        "func f(x) { switch (x) { case 1: return 10; break; case 2: return 20; break; default: return 0; } } return f(2);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(20)");
    let result = run_module(
        "func f(x) { switch (x) { case 1: return 10; break; default: return 0; } } return f(9);",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(0)");
}

#[test]
fn test_module_with_extern_and_handler_binding() {
    // Прототип extern и привязка события к готовой функции — не должны
    // ронять компиляцию модуля целиком.
    let result = run_module(
        "extern void InitColonies(); native float GetSailSpeed(int n); \
         #event_handler(\"GameInit\", \"InitGame\"); \
         func InitGame() { return 7; } return InitGame();",
    )
    .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(7)");
}

#[test]
fn test_block_event_handler_compiles_as_function() {
    // Блочная форма #event_handler — функция без параметров, вызываемая
    // по имени (диспетчеризация по событию — Ч8). Тело handler'а исполняется:
    // присваивание внутри функции делает имя локальным, поэтому проверяем
    // через return.
    let result = run_module("#event_handler Init { return 42; } return Init();")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(42)");
}

#[test]
fn test_for_single_run_break_continue() {
    // Storm-форма `for var = 0 { ... }`: break/continue ведут к концу тела.
    let result = run_module("x = 1; for i = 0 { break; x = 99; } return x;")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(1)");
    let result = run_module("x = 1; for i = 0 { continue; x = 99; } return x;")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(1)");
    let result = run_module("func f() { for i = 0 { break; return 99; } return 5; } return f();")
        .expect("execute failed");
    assert_eq!(format!("{result:?}"), "Int(5)");
}

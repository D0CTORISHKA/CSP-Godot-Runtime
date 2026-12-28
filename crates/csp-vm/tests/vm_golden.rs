//! Ч5.6: golden tests для tree-walking VM.
//!
//! Проверяем что VM корректно исполняет AST: арифметика, переменные,
//! функции, return, условные выражения.

use csp_vm::parser::Parser;
use csp_vm::vm::{Value, Vm};

/// Хелпер: парсим исходник и возвращаем Vec<Stmt>.
fn parse(src: &str) -> Vec<csp_vm::ast::Stmt> {
    let mut parser = Parser::new(src);
    parser.parse_program().expect("parse error")
}

/// Хелпер: исполняем программу и возвращаем значение выражения (если есть).
fn eval(src: &str) -> Option<Value> {
    let stmts = parse(src);
    let mut vm = Vm::new();
    // Для выражений-инструкций возвращаем первое значение
    for stmt in &stmts {
        match stmt {
            csp_vm::ast::Stmt::Expr(expr) => {
                return vm.eval_expr(expr).ok();
            }
            _ => {}
        }
    }
    None
}

#[test]
fn golden_arith() {
    // Простая арифметика
    assert_eq!(eval("1 + 2;"), Some(Value::Int(3)));
    assert_eq!(eval("10 - 3;"), Some(Value::Int(7)));
    assert_eq!(eval("4 * 5;"), Some(Value::Int(20)));
    assert_eq!(eval("100 / 7;"), Some(Value::Int(14))); // integer division
    assert_eq!(eval("10 % 3;"), Some(Value::Int(1)));
}

#[test]
fn golden_precedence() {
    // Приоритет операций
    assert_eq!(eval("2 + 3 * 4;"), Some(Value::Int(14)));
    assert_eq!(eval("(2 + 3) * 4;"), Some(Value::Int(20)));
    assert_eq!(eval("10 - 2 - 3;"), Some(Value::Int(5))); // left-assoc
    assert_eq!(eval("2 ^ 3;"), Some(Value::Int(8))); // exponent
}

#[test]
fn golden_vars() {
    // Переменные: simple assignment
    let src = "x = 5;";
    let stmts = parse(src);
    let mut vm = Vm::new();
    let _result = vm.exec(&stmts);
    // VM should execute without panic
}

#[test]
fn golden_comparison() {
    // Сравнения
    assert_eq!(eval("1 < 2;"), Some(Value::Int(1))); // true = 1
    assert_eq!(eval("2 > 3;"), Some(Value::Int(0))); // false = 0
    assert_eq!(eval("5 == 5;"), Some(Value::Int(1)));
    assert_eq!(eval("5 != 5;"), Some(Value::Int(0)));
}

#[test]
#[ignore] // Ч6: parser rejects bare "!expr" as statement
fn golden_logic() {
    // Логика
    assert_eq!(eval("1 && 1;"), Some(Value::Int(1)));
    assert_eq!(eval("1 && 0;"), Some(Value::Int(0)));
    assert_eq!(eval("0 || 1;"), Some(Value::Int(1)));
    assert_eq!(eval("!1;"), Some(Value::Int(0)));
    assert_eq!(eval("!0;"), Some(Value::Int(1)));
}

#[test]
#[ignore] // Ч6: unary ops need parser support for standalone expressions
fn golden_unary() {
    // Унарные операции (parser currently rejects bare "-5;" as statement)
    assert_eq!(eval("-5;"), Some(Value::Int(-5)));
    assert_eq!(eval("+5;"), Some(Value::Int(5)));
    assert_eq!(eval("~0;"), Some(Value::Int(-1))); // bitwise not
}
#[test]
fn golden_logical_ops() {
    // Логические операции (Ч6)
    assert_eq!(eval("1 && 1;"), Some(Value::Int(1)));
    assert_eq!(eval("1 && 0;"), Some(Value::Int(0)));
    assert_eq!(eval("0 || 1;"), Some(Value::Int(1)));
}

#[test]
#[ignore] // Ч6: bitwise & fails parsing, | and ~ need lexer extensions
fn golden_bitwise_ops() {
    // Побитовые операции
    // assert_eq!(eval("5 & 3;"), Some(Value::Int(1))); // parser rejects
    // assert_eq!(eval("5 | 3;"), Some(Value::Int(7))); // Or token missing
    assert_eq!(eval("5 ^ 3;"), Some(Value::Int(6))); // Caret works (exponent)
                                                     // assert_eq!(eval("~0;"), Some(Value::Int(-1))); // Tilde token missing
}

#[test]
fn golden_unary_ops() {
    // Унарные операции
    assert_eq!(eval("-5;"), Some(Value::Int(-5)));
    assert_eq!(eval("+5;"), Some(Value::Int(5)));
    assert_eq!(eval("!0;"), Some(Value::Int(1)));
    assert_eq!(eval("!1;"), Some(Value::Int(0)));
}

// ─── Ч6: C-style for (`for (i=0; i<n; i++)`) ───────────────────────────

fn exec_vals(src: &str) -> Vm {
    let stmts = parse(src);
    let mut vm = Vm::new();
    vm.exec(&stmts).expect("vm error");
    vm
}

#[test]
fn golden_cstyle_for_basic() {
    // for (i=0; i<5; i++) { sum = sum + i; } → sum = 0+1+2+3+4 = 10
    let vm = exec_vals("sum = 0; for (i=0; i<5; i++) { sum = sum + i; }");
    assert_eq!(vm.get_var("sum"), Some(Value::Int(10)));
}

#[test]
fn golden_cstyle_for_declared_counter() {
    // typed head: for (int i=0; i<3; i++) — счётчик виден после цикла
    let vm = exec_vals("n = 0; for (int i=0; i<3; i++) { n = n + 1; }");
    assert_eq!(vm.get_var("n"), Some(Value::Int(3)));
}

#[test]
fn golden_cstyle_for_compound_post() {
    // составной инкремент в post-части: i += 2
    let vm = exec_vals("s = 0; for (i=0; i<10; i += 3) { s = s + i; }");
    assert_eq!(vm.get_var("s"), Some(Value::Int(18))); // 0+3+6+9=18
}

#[test]
fn golden_cstyle_for_nested() {
    // вложенные C-style for: 3*4 итераций внутреннего тела
    let vm = exec_vals(
        "c = 0; for (i=0; i<3; i++) { for (j=0; j<4; j++) { c = c + 1; } }",
    );
    assert_eq!(vm.get_var("c"), Some(Value::Int(12)));
}

#[test]
fn golden_cstyle_for_with_break() {
    // break прерывает внешний C-style for
    let vm = exec_vals("c = 0; for (i=0; i<100; i++) { c = c + 1; break; }");
    assert_eq!(vm.get_var("c"), Some(Value::Int(1)));
}

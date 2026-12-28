//! Тесты tree-walking VM (vm.rs): eval_expr, exec_stmt.

use csp_vm::ast::{BinOp, Expr, Stmt};
use csp_vm::vm::{Value, Vm, VmError};
#[test]
fn eval_integer_literal() {
    let mut vm = Vm::new();
    assert_eq!(vm.eval_expr(&Expr::Int(42)).unwrap(), Value::Int(42));
}

#[test]
fn eval_variable_resolution() {
    let mut vm = Vm::new();
    vm.exec_stmt(&Stmt::VarDecl {
        ty: None,
        array: None,
        name: "x".into(),
        value: Some(Box::new(Expr::Int(42))),
    })
    .unwrap();
    assert_eq!(
        vm.eval_expr(&Expr::Ident("x".into())).unwrap(),
        Value::Int(42)
    );
}

#[test]
fn eval_assign() {
    let mut vm = Vm::new();
    vm.exec_stmt(&Stmt::VarDecl {
        ty: None,
        array: None,
        name: "x".into(),
        value: Some(Box::new(Expr::Int(1))),
    })
    .unwrap();
    vm.exec_stmt(&Stmt::Assign {
        target: Box::new(Expr::Ident("x".into())),
        value: Box::new(Expr::Int(99)),
    })
    .unwrap();
    assert_eq!(
        vm.eval_expr(&Expr::Ident("x".into())).unwrap(),
        Value::Int(99)
    );
}

#[test]
fn eval_binary_arith() {
    let mut vm = Vm::new();
    let e = Expr::Binary {
        op: BinOp::Add,
        lhs: Box::new(Expr::Int(10)),
        rhs: Box::new(Expr::Int(32)),
    };
    assert_eq!(vm.eval_expr(&e).unwrap(), Value::Int(42));
}

#[test]
fn eval_binary_div_zero() {
    let mut vm = Vm::new();
    let e = Expr::Binary {
        op: BinOp::Div,
        lhs: Box::new(Expr::Int(10)),
        rhs: Box::new(Expr::Int(0)),
    };
    assert_eq!(vm.eval_expr(&e).unwrap_err(), VmError::DivByZero);
}

#[test]
fn eval_short_circuit_and() {
    let mut vm = Vm::new();
    // 0 && unknown_var → 0 (не вычисляет rhs)
    let e = Expr::Binary {
        op: BinOp::And,
        lhs: Box::new(Expr::Int(0)),
        rhs: Box::new(Expr::Ident("undefined".into())),
    };
    assert_eq!(vm.eval_expr(&e).unwrap(), Value::Int(0));
}

#[test]
fn eval_unary_neg() {
    let mut vm = Vm::new();
    let e = Expr::Unary {
        op: csp_vm::ast::UnOp::Minus,
        operand: Box::new(Expr::Int(42)),
    };
    assert_eq!(vm.eval_expr(&e).unwrap(), Value::Int(-42));
}

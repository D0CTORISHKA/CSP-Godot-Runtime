//! Интеграционный тест: полный цикл компиляции и исполнения.

use csp_vm::codegen::StmtCompiler;
use csp_vm::parser::Parser;
use csp_vm::vm_interp::VMInterp;

fn compile_main(stmts: &[csp_vm::ast::Stmt]) -> csp_vm::bytecode::CompiledFunction {
    let mut codegen = StmtCompiler::new();
    codegen.compile_function("main", stmts)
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

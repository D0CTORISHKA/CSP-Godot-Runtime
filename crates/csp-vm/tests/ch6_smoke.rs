//! Ч6 smoke-тест: парсинг инструкций.
//!
//! Проверяет, что парсер принимает все формы инструкций и возвращает корректный AST.


use csp_vm::parser::Parser;
use csp_vm::ast::Stmt;

#[test]
fn test_if_statement() {
    let source = "if x > 0 { x = 1; }";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::If { .. } => (),
        other => panic!("Expected If, got {:?}", other),
    }
}

#[test]
fn test_while_statement() {
    let source = "while x < 10 { x = x + 1; }";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::While { .. } => (),
        other => panic!("Expected While, got {:?}", other),
    }
}

#[test]
fn test_for_statement() {
    let source = "for i = 0 { i = i + 1; }";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::For { .. } => (),
        other => panic!("Expected For, got {:?}", other),
    }
}

#[test]
fn test_switch_statement() {
    let source = "switch x { case 0: break; case 1: break; }";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::Switch { .. } => (),
        other => panic!("Expected Switch, got {:?}", other),
    }
}

#[test]
fn test_return_statement() {
    let source = "return 42;";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::Return { value: Some(_) } => (),
        other => panic!("Expected Return with value, got {:?}", other),
    }
}

#[test]
fn test_event_handler() {
    let source = "#event_handler on_click { x = 1; }";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::EventHandler { .. } => (),
        other => panic!("Expected EventHandler, got {:?}", other),
    }
}

#[test]
fn test_declaration_var() {
    let source = "#declaration var x = 5;";
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    assert_eq!(stmts.len(), 1);
    match &stmts[0] {
        Stmt::VarDecl { .. } => (),
        other => panic!("Expected VarDecl, got {:?}", other),
    }
}

#[test]
fn test_mixed_program() {
    let source = r#"
        #declaration var global = 10;
        if x > 0 {
            while x < global {
                x = x + 1;
            }
        }
        return x;
    "#;
    let mut parser = Parser::new(source);
    
    let stmts = parser.parse_program().unwrap();
    // Минимум 3 инструкции: VarDecl, If, Return
    assert!(stmts.len() >= 3);
}

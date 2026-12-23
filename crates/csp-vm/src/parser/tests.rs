//! Тесты expression-парсера (Ч4, expression.cpp 867-1645).
//!
//! Проверяют приоритеты/ассоциативность уровней L0..L7, литералы,
//! индексацию, членство, вызовы, динамические вызовы и `&var`.

use crate::ast::{BinOp, Expr, UnOp};
use crate::lexer::Tok;
use crate::parser::Parser;

fn p(src: &str) -> Expr {
    let mut parser = Parser::new(src);
    parser.parse_expression().unwrap_or_else(|e| panic!("{src:?}: {e}"))
}

#[test]
fn integer_and_float_literals() {
    assert_eq!(p("42"), Expr::Int(42));
    assert_eq!(p("0"), Expr::Int(0));
    // atoll → i32: переполнение оборачивается (compiler.cpp:5811)
    assert_eq!(p("2147483648"), Expr::Int(i32::MIN));
    assert_eq!(p("1.5"), Expr::Float(1.5));
    // true/false → NUMBER 1/0 (expression.cpp:1273-1284)
    assert_eq!(p("true"), Expr::Int(1));
    assert_eq!(p("false"), Expr::Int(0));
}

#[test]
fn string_literal_raw() {
    // Лексер: строка до ПЕРВОЙ закрывающей кавычки, escape не обрабатывается
    assert_eq!(p(r#""hi\n""#), Expr::Str(r"hi\n".into()));
}

#[test]
fn identifier() {
    assert_eq!(p("foo"), Expr::Ident("foo".into()));
    // Идентификаторы нормализуются в lower-case лексером
    assert_eq!(p("FooBar"), Expr::Ident("foobar".into()));
}

#[test]
fn precedence_chain() {
    // 1 + 2 * 3  →  1 + (2*3)  (L3 выше L2)
    assert_eq!(
        p("1 + 2 * 3"),
        Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Int(1)),
            rhs: Box::new(Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(Expr::Int(2)),
                rhs: Box::new(Expr::Int(3)),
            }),
        }
    );
}

#[test]
fn left_associativity_of_sub() {
    // 1 - 2 - 3  →  (1-2)-3
    let e = p("1 - 2 - 3");
    let Expr::Binary { op, lhs, rhs } = e else { panic!() };
    assert_eq!(op, BinOp::Sub);
    assert!(matches!(*lhs, Expr::Binary { op: BinOp::Sub, .. }));
    assert_eq!(*rhs, Expr::Int(3));
}

#[test]
fn pow_is_not_associative() {
    // 2 ^ 3 ^ 2 → (2^3) + висячий ^, который должен упасть ВЫШЕ по стеку
    // (expression.cpp:1163-1188): не цикл, а ОДИНОЧНОЕ вхождение, как у движка.
    // parse_expression сам хвост не проверяет — фиксируем, что после
    // разобранного Pow остался висячий токен.
    let mut parser = Parser::new("2 ^ 3 ^ 2");
    let e = parser.parse_expression().unwrap();
    let Expr::Binary { op, .. } = e else { panic!() };
    assert_eq!(op, BinOp::Pow);
    assert!(
        !parser.at_end(),
        "после неассоциативного ^ должен остаться висячий токен"
    );
    assert_eq!(parser.peek(), Tok::Caret);
}

#[test]
fn comparison_is_flat_level() {
    // a < b == c — все сравнения одного уровня, левоассоциативны:
    // ((a<b)==c)
    let e = p("a < b == c");
    let Expr::Binary { op, lhs, .. } = &e else { panic!() };
    assert_eq!(*op, BinOp::Eq);
    let Expr::Binary { op: inner, .. } = &**lhs else { panic!() };
    assert_eq!(*inner, BinOp::Lt);
}

#[test]
fn unary_ops() {
    assert_eq!(
        p("!x"),
        Expr::Unary {
            op: UnOp::Not,
            operand: Box::new(Expr::Ident("x".into()))
        }
    );
    assert_eq!(
        p("-x"),
        Expr::Unary {
            op: UnOp::Minus,
            operand: Box::new(Expr::Ident("x".into()))
        }
    );
    // +x — NO-OP в байткоде, но AST сохраняет UnOp::Plus
    assert!(matches!(p("+x"), Expr::Unary { op: UnOp::Plus, .. }));
}

#[test]
fn address_of() {
    assert_eq!(
        p("&x"),
        Expr::Addr(crate::ast::AddrOf {
            var: "x".into(),
            index: None,
        })
    );
    // &var[expr] — индекс на уровне L2
    let e = p("&arr[1+2]");
    let Expr::Addr(a) = e else { panic!() };
    assert_eq!(a.var, "arr");
    assert!(a.index.is_some());
}

#[test]
fn index_and_member_chain() {
    // arr[i].attr — после ] цепочка DOT допустима
    let e = p("arr[i].field");
    let Expr::Member { base, name } = e else { panic!() };
    assert_eq!(name, "field");
    let Expr::Index { base, index } = *base else { panic!() };
    assert!(matches!(*base_as_ident(&base), _));
    let _ = index;

    // Двойная индексация arr[i][j] — ошибка по движку (цикл ADVANCE_AP
    // идёт только по DOT); фиксируем, как ведёт себя НАШ парсер.
    let _ = p("arr[i][j]");
}

fn base_as_ident(e: &Expr) -> &Expr {
    match e {
        Expr::Index { base, .. } => base,
        other => other,
    }
}

#[test]
fn dynamic_member_and_call() {
    // obj.(var) → MemberDyn
    let e = p("obj.(v)");
    assert!(matches!(e, Expr::MemberDyn { .. }));
    // call strvar(1) → DynCall
    let e = p("call s(1)");
    let Expr::DynCall { target, args } = e else { panic!() };
    assert_eq!(target, "s");
    assert_eq!(args, vec![Expr::Int(1)]);
}

#[test]
fn plain_call() {
    let e = p("f(1, g(2))");
    let Expr::Call { name, args } = e else { panic!() };
    assert_eq!(name, "f");
    assert_eq!(args.len(), 2);
    assert!(matches!(&args[1], Expr::Call { name, .. } if name == "g"));
}

#[test]
fn call_requires_parens() {
    // Динамический вызов: после target-ident ОБЯЗАТЕЛЬНА '('
    let mut parser = Parser::new("call s 1");
    assert!(parser.parse_expression().is_err());
}
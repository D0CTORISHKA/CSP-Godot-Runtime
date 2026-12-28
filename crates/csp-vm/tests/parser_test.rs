//! Тесты парсера выражений (P2.4) — контракты из docs/parsing-grammar.md.
//!
//! Ключевые свойства парсера (выверены на реальном исходнике Storm Engine):
//! * парсер выражений НЕ выдаёт ошибку на остатке: разбор останавливается на
//!   первом токене, который не продолжает выражение, и хвост остаётся
//!   нераспознанным — это ловит вызывающий через `at_end()` (как делает
//!   CompileScript в движке);
//! * `(a && b)` — ОШИБКА: содержимое `( ... )` парсится на уровне L1 (L6),
//!   а `&&`/`||` существуют только в L0 (выражения вне скобок);
//! * `^` неассоциативен: `a^b^c` — остаток `^` (хвост), не ошибка;
//! * индекс массива `a[e]` вешается ТОЛЬКО на идентификатор-базу;
//!   после `]` допускается цепочка `.attr`;
//! * `&var` — ведущая адресация; `&var[e]` — с индексом; цепочка `.attr`
//!   после `&var` НЕ разбирается (остаток).

use csp_vm::{ast, parser::Parser};

/// Итог разбора одного выражения.
enum Res {
    /// Полностью разобрано, поток исчерпан.
    Parsed(ast::Expr),
    /// Разобралось выражение, но остался хвост (зависит от вызывающего).
    Leftover,
    /// Структурная ошибка парсера.
    Err(csp_vm::parser::ParseError),
}

fn parse(src: &str) -> Res {
    let mut p = Parser::new(src);
    match p.parse_expression() {
        Ok(e) if p.at_end() => Res::Parsed(e),
        Ok(_) => Res::Leftover,
        Err(e) => Res::Err(e),
    }
}

fn is_err(src: &str) -> bool {
    matches!(parse(src), Res::Err(_))
}

fn is_leftover(src: &str) -> bool {
    matches!(parse(src), Res::Leftover)
}

fn ok(src: &str) -> ast::Expr {
    match parse(src) {
        Res::Parsed(e) => e,
        other => panic!(
            "{:?} => не разобрано начисто: {:?}",
            src,
            std::mem::discriminant(&other)
        ),
    }
}

// ---------------------------------------------------------------------------
// Позитивные: дерево совпадает с ожидаемым
// ---------------------------------------------------------------------------

#[test]
fn expr_01_arith_precedence() {
    // 1 + 2 * 3^2 == 5 → ((1 + (2 * (3^2))) == 5): приоритеты L0..L4.
    let e = ok("1 + 2 * 3^2 == 5");
    let ast::Expr::Binary { op, .. } = &e else {
        panic!("ожидался Binary, получено {e:?}")
    };
    assert_eq!(*op, ast::BinOp::Eq);
}

#[test]
fn expr_02_logical_and_or_left_assoc() {
    // a && b || c → (a && b) || c: L0 — левоассоциативный цикл одного уровня.
    let e = ok("a && b || c");
    let ast::Expr::Binary { op, lhs, rhs } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(*op, ast::BinOp::Or);
    assert!(matches!(
        **lhs,
        ast::Expr::Binary {
            op: ast::BinOp::And,
            ..
        }
    ));
    assert!(matches!(**rhs, ast::Expr::Ident(_)));
}

#[test]
fn expr_03_call_with_args() {
    // Вызов: голое имя + скобки; аргументы — полные выражения.
    let e = ok("find(1, 2)");
    match &e {
        ast::Expr::Call { name, args } => {
            assert_eq!(name, "find");
            assert_eq!(args.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    // Дotted-имя с аргументами: цепочка MEMBER съедает `find.ship`,
    // а `(1, 2)` остаётся хвостом — вызовом это НЕ является (движок:
    // после ADVANCE_AP ParseExpression возвращает управление).
    assert!(is_leftover("find.ship(1, 2)"));
}

#[test]
fn expr_04_nested_call_arg_is_full_expr() {
    // Аргумент вызова — ПОЛНОЕ выражение (движок: CompileExpression на каждый
    // аргумент): вложенный вызов и арифметика внутри аргументов.
    let e = ok("outer(inner(1, 2), 3 + 4 * 5)");
    let ast::Expr::Call { name, args } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(name, "outer");
    assert_eq!(args.len(), 2);
    assert!(matches!(args[0], ast::Expr::Call { .. }));
    assert!(matches!(args[1], ast::Expr::Binary { .. }));
}

#[test]
fn expr_05_member_chain() {
    // obj.a.b — цепочка MEMBER по точкам (lower-case: лексер нормализовал).
    let e = ok("obj.a.b");
    let ast::Expr::Member { base, name } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(name, "b");
    let ast::Expr::Member { base: b2, name } = base.as_ref() else {
        panic!("{base:?}")
    };
    assert_eq!(name, "a");
    assert!(matches!(**b2, ast::Expr::Ident(_)));
}

#[test]
fn expr_06_member_dyn_alternates_with_word() {
    // obj.(v).word — чередование .(var) и .word (зеркало ADVANCE_AP).
    let e = ok("obj.(key).field");
    let ast::Expr::Member { base, name } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(name, "field");
    let ast::Expr::MemberDyn { base: b2, name: k } = base.as_ref() else {
        panic!("{base:?}")
    };
    assert_eq!(k, "key");
    assert!(matches!(**b2, ast::Expr::Ident(_)));
}

#[test]
fn expr_07_addr_of_and_index() {
    // &var — Addr без индекса; &var[e] — Addr с индексом.
    let e = ok("&count");
    let ast::Expr::Addr(a) = &e else {
        panic!("{e:?}")
    };
    assert_eq!(a.var, "count");
    assert!(a.index.is_none());

    let e = ok("&arr[3]");
    let ast::Expr::Addr(a) = &e else {
        panic!("{e:?}")
    };
    assert_eq!(a.var, "arr");
    assert!(a.index.is_some());
}

#[test]
fn expr_08_unary_minus_and_not() {
    // Унарные - и ! префиксны; движок эмитит только SMINUS и BOOL_NEG,
    // унарный + — NO-OP (узел сохраняется в AST, кодген Фаза-3 опустит).
    assert!(matches!(
        ok("-x"),
        ast::Expr::Unary {
            op: ast::UnOp::Minus,
            ..
        }
    ));
    assert!(matches!(
        ok("!x"),
        ast::Expr::Unary {
            op: ast::UnOp::Not,
            ..
        }
    ));
    // +x тоже парсится (узел Plus), это не ошибка.
    assert!(matches!(
        ok("+x"),
        ast::Expr::Unary {
            op: ast::UnOp::Plus,
            ..
        }
    ));
}

#[test]
fn expr_09_index_of_array_expression() {
    // Индекс массива — грамматика L2: a[b], a[b + 1], вложенный индекс.
    let e = ok("arr[b]");
    let ast::Expr::Index { base, index } = &e else {
        panic!("{e:?}")
    };
    assert!(matches!(**base, ast::Expr::Ident(_)));
    assert!(matches!(**index, ast::Expr::Ident(_)));

    let e = ok("arr[b + 1]");
    let ast::Expr::Index { index, .. } = &e else {
        panic!("{e:?}")
    };
    assert!(matches!(**index, ast::Expr::Binary { .. }));

    // Вложенный индекс: a[i[0]] → Index{base: a, index: Index{i, 0}}.
    let e = ok("a[i[0]]");
    let ast::Expr::Index { base, index } = &e else {
        panic!("{e:?}")
    };
    assert!(matches!(**base, ast::Expr::Ident(_)));
    assert!(matches!(**index, ast::Expr::Index { .. }));
}

#[test]
fn expr_10_index_then_member_chain() {
    // arr[i].field — после `]` движок продолжает в цепочку атрибутов
    // (MOVEAP_BXINDEX → ADVANCE_AP, expression.cpp:1530-1548).
    let e = ok("arr[i].field");
    let ast::Expr::Member { base, name } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(name, "field");
    assert!(matches!(**base, ast::Expr::Index { .. }));
}

#[test]
fn expr_11_dynamic_call() {
    // call strvar(args) — DynCall с target-именем и списком аргументов.
    let e = ok("call fn(1, 2)");
    let ast::Expr::DynCall { target, args } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(target, "fn");
    assert_eq!(args.len(), 2);
    // Вызов без скобок — ошибка «missing '('» (expression.cpp:1380):
    // скобки ОБЯЗАТЕЛЬНЫ.
    let err = match parse("call fn") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert!(
        err.message.contains("missing '('"),
        "получено: {}",
        err.message
    );
}

#[test]
#[allow(clippy::approx_constant)] // 3.14 здесь — литерал исходника, не PI
fn expr_12_float_and_str_literals() {
    let e = ok("3.14");
    assert!(matches!(&e, ast::Expr::Float(f) if (*f - 3.14f32).abs() < 1e-6));
    let e = ok("\"hello\"");
    assert!(matches!(&e, ast::Expr::Str(s) if s == "hello"));
}

#[test]
fn expr_13_bool_literals_as_int() {
    // true/false → NUMBER 1/0 (expression.cpp:1273-1284).
    assert!(matches!(ok("true"), ast::Expr::Int(v) if v == 1));
    assert!(matches!(ok("false"), ast::Expr::Int(v) if v == 0));
}

#[test]
fn expr_14_comparisons_left_assoc() {
    // a < b == c → ((a < b) == c): все сравнения одного уровня L1, слева.
    let e = ok("a < b == c");
    let ast::Expr::Binary { op, lhs, .. } = &e else {
        panic!("{e:?}")
    };
    assert_eq!(*op, ast::BinOp::Eq);
    let ast::Expr::Binary { op, .. } = lhs.as_ref() else {
        panic!("{lhs:?}")
    };
    assert_eq!(*op, ast::BinOp::Lt);
}

#[test]
fn expr_15_call_with_addr_arg() {
    // Аргумент вызова — полное выражение: &var допустим (движок зовёт
    // CompileExpression, а не L0).
    let e = ok("set(&count, 1)");
    let ast::Expr::Call { args, .. } = &e else {
        panic!("{e:?}")
    };
    assert!(matches!(args[0], ast::Expr::Addr(_)));
}

// ---------------------------------------------------------------------------
// Негативные: структурные ошибки и «хвосты» (не ошибки разбора)
// ---------------------------------------------------------------------------

#[test]
fn ok_01_paren_with_and_or_is_accepted() {
    // КВИЛТ «A && (B||C||D) не парсится» (islandships.c:58) авторы обходят
    // вложенными if, но в корпусе есть и рабочие формы `if ((A && B) || (C && D))`
    // (throwing_competition.c:124) — значит движок булевы операции внутри
    // скобок принимает. Наш парсер намеренно берёт надмножество (l6 ведёт в
    // l0 — см. parser.rs): принять больше, чем движок, для корпуса безопасно.
    assert!(matches!(parse("(a && b)"), Res::Parsed(_)));
    assert!(matches!(parse("(a || b)"), Res::Parsed(_)));
    assert!(matches!(parse("((a && b) || (c && d))"), Res::Parsed(_)));
}

#[test]
fn err_02_caret_not_associative_leftover() {
    // ^ неассоциативен: `a^b^c` — парсер останавливается после a^b,
    // висячий `^` остаётся хвостом (ловит вызывающий через at_end,
    // как CompileScript в движке). Одиночный ^ — ок.
    assert!(is_leftover("a^b^c"));
    assert!(matches!(parse("a^b"), Res::Parsed(_)));
}

#[test]
fn err_03_semi_is_invalid_expression() {
    // ';' в позиции выражения → "invalid expression" (зеркало движка,
    // expression.cpp:874-879 default-ветка).
    assert!(is_err(";"));
    // ';'-внутри-выражения (a; b): после `a` — хвост, не ошибка.
    assert!(is_leftover("a; b"));
}

#[test]
fn err_04_index_requires_rbrack() {
    // Незакрытый индекс → "missing ']'" (зеркало движка).
    let err = match parse("a[1") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert!(
        err.message.contains("missing ']'"),
        "получено: {}",
        err.message
    );
    assert!(match parse("a[1)]") {
        Res::Err(e) => e.message.contains("missing ']'"),
        _ => false,
    });
}

#[test]
fn err_05_member_requires_ident_or_dyn_paren() {
    // После точки — либо .word, либо .(var); прочее → "Invalid access string"
    // или "Invalid access var syntax".
    let err = match parse("a.+b") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert!(
        err.message.contains("Invalid access string"),
        "получено: {}",
        err.message
    );
    let err = match parse("a.(1)") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert!(
        err.message.contains("Invalid access var syntax"),
        "получено: {}",
        err.message
    );
}

#[test]
fn err_06_addr_requires_ident() {
    // После '&' — идентификатор, иначе "invalid '&' usage".
    assert!(match parse("&1") {
        Res::Err(e) => e.message.contains("invalid '&' usage"),
        _ => false,
    });
    assert!(match parse("&(a+b)") {
        Res::Err(e) => e.message.contains("invalid '&' usage"),
        _ => false,
    });
}

#[test]
fn err_07_addr_of_var_with_member_chain_is_leftover() {
    // Контракт движка: путь `&var.attr` НЕ поддерживается — движок делает
    // CompileAuxiliaryTokens и возвращает после атома, остаточный `.attr`
    // отваливается выше. У нас то же: разбор останавливается на Addr,
    // `.y` — хвост ( НЕ ошибка парсера, но and at_end() вызывающего падёт).
    assert!(is_leftover("&x.y"));
    match parse("&x.y") {
        Res::Leftover => {}
        other => panic!("{:?}", std::mem::discriminant(&other)),
    }
    // Хвост начинается ровно с точки: сам Addr разобран верно.
    let mut p = Parser::new("&x.y");
    let e = p.parse_expression().unwrap();
    assert!(matches!(e, ast::Expr::Addr(_)), "получено: {e:?}");
    assert_eq!(format!("{:?}", p.peek()), "Dot");
}

#[test]
fn err_08_index_base_must_be_ident_leftover() {
    // Индекс вешается ТОЛЬКО на идентификатор-базу (движок: case VARIABLE,
    // SquareOpenBracket из имени). Для литерала/вызова `[` не съедается —
    // хвост, не ошибка.
    assert!(is_leftover("1[0]"));
    assert!(is_leftover("f(0)[1]"));
    // Идентификатор-база — ок (в т.ч. чейн после ]: a[i].field).
    assert!(matches!(parse("a[0]"), Res::Parsed(_)));
    assert!(matches!(parse("a[i].field"), Res::Parsed(_)));
}

#[test]
fn err_09_unmatched_close_paren() {
    // Лишняя `)` на позиции выражения → ошибка; после разбора `a` — хвост.
    assert!(is_err(")"));
    assert!(is_leftover("a)"));
    // Поток жив: хвост не ломает последующие разборы (позиция сохраняется).
    let mut p = Parser::new("a) b");
    assert!(p.parse_expression().is_ok()); // a, хвост `)`
    assert!(p.parse_expression().is_err()); // на ')': invalid expression
}

#[test]
fn err_10_call_requires_parens() {
    // Идентификатор, за которым НЕ `(`: это голое имя переменной (ок).
    // А вот `call` требует скобок ОБЯЗАТЕЛЬНО (missing '(').
    assert!(matches!(parse("plain_ident"), Res::Parsed(_)));
    assert!(match parse("call fn") {
        Res::Err(e) => e.message.contains("missing '('"),
        _ => false,
    });
}

#[test]
fn err_11_trailing_junk_after_expr() {
    // after-инвариант: остаток после выражения НЕ ошибка разбора —
    // вызывающий обязан сам проверить at_end() (CompileScript в движке
    // эмитит ошибку компиляции на остатке; наш compile.rs сделает то же).
    let mut p = Parser::new("1 2");
    assert!(p.parse_expression().is_ok());
    assert!(!p.at_end());
}

// ---------------------------------------------------------------------------
// Границы потока
// ---------------------------------------------------------------------------

#[test]
fn boundary_eof() {
    // Пустой вход и ';' на входе → "invalid expression" (End/RParen/; не
    // начинают выражение).
    let err = match parse("") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert!(
        err.message.contains("invalid expression"),
        "получено: {}",
        err.message
    );
    assert!(is_err(";"));
}

#[test]
fn boundary_aux_tokens_filtered() {
    // Комментарий между атомами — aux-токен, парсер его не видит.
    assert!(matches!(parse("a /* inline */ + b"), Res::Parsed(_)));
}

#[test]
fn boundary_multiline_lines_tracked() {
    // Ошибка на 3-й строке сохраняет номер строки (линия для диагностики).
    // Незакрытый индекс на 2-й строке: ошибка «missing ']'» получает
    // линию End-токена — 4-ю (вход из 4 строк).
    let err = match parse("a\n[\n1\nb") {
        Res::Err(e) => e,
        other => panic!("{:?}", std::mem::discriminant(&other)),
    };
    assert_eq!(err.line, 4, "получено: {err:?}");
    assert!(err.message.contains("missing ']'"));
}

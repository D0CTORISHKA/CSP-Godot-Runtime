//! AST выражений языка скриптов Storm Engine (P2.4 / Ч4).
//!
//! Дерево выражений — синтетический слой между потоком токенов (lexer.rs)
//! и байткодом (codegen, Фаза 3). Формулировка «что значит каждый узел»
//! дана через поведение движка (refs/storm-engine/src/libs/core/src/expression.cpp,
//! CompileExpression_L0..L7) — парсер (parser.rs) строит эти узлы один-к-оду
//! сLevels грамматики движка.
//!
//! # Приоритеты (зеркало CompileExpression_L*, expression.cpp:867-1645)
//!
//! | Уровень | Операторы          | Ассоциативность | Заметки движка |
//! |---------|--------------------|-----------------|----------------|
//! | L0      | `&&` `\|\|`       | лево            | короткое замыкание через JUMP_Z/JUMP_NZ |
//! | L1      | `==` `!=` `>` `>=` `<` `<=` | лево | все сравнения одного уровня |
//! | L2      | `+` `-`            | лево            | индекс массива `a[expr]` парсится на этом уровне |
//! | L3      | `*` `/` `%`        | лево            | |
//! | L4      | `^` (степень)     | НЕассоциативна | ОДИНОЧНОЕ вхождение: `a^b^c` → `(a^b)` + висячий `^` |
//! | L5      | унарные `+` `-` `!` | префикс       | унарный `+` — NO-OP (движок не эмитит ни одного токена) |
//! | L6      | `( ... )`          | —               | **внутри скобок → L1, НЕ L0!** `(a && b)` — ошибка компиляции |
//! | L7      | атомы              | —               | литералы, переменные, вызовы, `&var`, цепочки атрибутов |
//!
//! # Квилты движка (воспроизведены парсером осознанно)
//!
//! 1. **`(a && b)` не компилируется**: L6-скобки ведут в L1 (expression.cpp:1223),
//!    а `&&`/`||` обрабатывает только L0. Подтверждено комментариями самих
//!    авторов модов в игровых скриптах («Storm не парсит A && (B||C||D) в одном
//!    выражении» — scripts/islandships.c:58 и др.). Обход в скриптах — вложенные
//!    if / отдельные выражения.
//! 2. **Унарный `+` исчезает**: L5 (expression.cpp:1191) для OP_PLUS не эмитит
//!    ни одного токена байткода. В AST узел保留им (верность исходнику), codegen
//!    опустит.
//! 3. **`^` неассоциативен**: L4 (expression.cpp:1163) — не цикл, а одиночная
//!    проверка; второй `^` остаётся в потоке и падает на уровне инструкций.
//! 4. **Индекс массива — грамматика L2**: `a[1+2]` ок (внутри индекса только
//!    `+`/`-` на уровне L2; `a[1*2]` — умножение внутри индекса отработает,
//!    потому что L2 → L3 → ... спускается ниже, но сам индекс парсится вызовом
//!    CompileExpression_L2 (expression.cpp:944, 1521)).
//! 5. **Цепочки атрибутов**: `obj.attr`, `obj.(var)`, `arr[i].attr`,
//!    `arr[i].(v)`, цепочки через `.`; `obj.attr[expr]` и `arr[i][j]` —
//!    ОШИБКА (цикл ADVANCE_AP продолжится только по DOT, expression.cpp:1586-1629).
//! 6. **Имена атрибутов нормализуются в lower-case** (Token.LowCase() перед
//!    SCodec.Convert, expression.cpp:1621). Наш лексер уже lower-case'ит
//!    идентификаторы — согласовано автоматически.
//!
//! # Резолв идентификаторов — осознанно отложен
//!
//! Движок резолвит каждый UNKNOWN-идентификатор в порядке
//! **FuncTab → локальные переменные функции → VarTab (глобальные) → DefTab
//! (#define) → LabelTable** (DetectUnknown, compiler.cpp:5907; CompileUnknown,
//! compiler.cpp:5838). Это СЕМАНТИКА: таблицы строятся в Фазе 2-Ч5 (инструкции:
//! объявления функций/переменных), пока у парсера выражений нет контекста,
//! чтобы отличить `f(x)` (вызов функции) от `x` (переменная) от `D` (#define).
//! Поэтому AST хранит имена (Expr::Ident / Expr::Call::name / Expr::DynCall),
//! а резолв будет в Ч5/Ч6 тем же порядком. #define — таблица символов, НЕ
//! текстовая подстановка (решение из сессии 2026-12-22-2).

/// Бинарная операция. Уровень приоритета — в комментарии к variants'у
/// (см. таблицу в уровне модуля).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    // L0 — логические (короткое замыкание)
    And,
    Or,
    // L1 — сравнения (все одного уровня, левоассоциативны)
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    // L2 — сложение/вычитание
    Add,
    Sub,
    // L3 — умножение/деление/остаток
    Mul,
    Div,
    Mod,
    // L4 — степень (НЕассоциативна: одно вхождение на уровень)
    Pow,
}

impl BinOp {
    /// Человекочитаемое имя для сообщений об ошибках.
    pub fn name(&self) -> &'static str {
        match self {
            BinOp::And => "&&",
            BinOp::Or => "||",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "^",
        }
    }
}

/// Унарная операция (L5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// Унарный плюс — NO-OP в байткоде движка (L5 не эмитит токен для OP_PLUS).
    Plus,
    /// Унарный минус → OP_SMINUS.
    Minus,
    /// Логическое отрицание → OP_BOOL_NEG.
    Not,
}

/// Целевое выражение для `&var` / `&var[expr]` (адрес-оф, expression.cpp:880-978).
///
/// Движок допускает ТОЛЬКО identifier после `&` («invalid '&' usage», если
/// другое), и только если DetectUnknown резолвит его в VARIABLE/LOCAL_VARIABLE
/// (семантический check — Ч5/Ч6). Индекс (если есть) парсится на уровне L2.
#[derive(Debug, Clone, PartialEq)]
pub struct AddrOf {
    /// Имя переменной (lower-case, как в токене).
    pub var: String,
    /// Индекс `&var[expr]` — грамматика L2 (`+`/`-` внутри). None для `&var`.
    pub index: Option<Box<Expr>>,
}

/// Выражение. Узлы — зеркало уровней CompileExpression_L0..L7.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Целочисленный литерал → CompileToken(NUMBER, i32).
    /// Движок: `atoll` → static_cast<int32_t> (compiler.cpp:5811) — переполнение
    /// оборачивается; true/false эмитятся как NUMBER 1/0 (expression.cpp:1273-1284).
    Int(i32),
    /// Float-литерал → CompileToken(FLOAT_NUMBER, f32). Движок: atof → float.
    Float(f32),
    /// Строковый литерал → CompileToken(STRING). Без escape-последовательностей
    /// (лексер: строка до ПЕРВОЙ закрывающей кавычки).
    Str(String),
    /// Неверифицированный идентификатор (движок: UNKNOWN → DetectUnknown).
    /// Резолв (FuncTab → локальные → VarTab → DefTab → метки) — Ч5/Ч6.
    Ident(String),
    /// `&var` / `&var[expr]` → SETREF / SETREF_BXINDEX.
    Addr(AddrOf),
    /// `var[expr]` — индексация массива. Индекс — грамматика L2.
    /// Движок: STACK_WRITE_BXINDEX (expression.cpp:1542).
    /// ВАЖНО: после `]` может идти цепочка атрибутов (`arr[i].attr`) —
    /// тогда base индекса «сдвигает» AP (MOVEAP_BXINDEX), но ДВОЙНАЯ
    /// индексация `arr[i][j]` ошибочна (цикл ADVANCE_AP идёт только по DOT).
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    /// `obj.attr` — доступ к атрибуту по имени (_ADVANCE_AP + ACCESS_WORD_CODE).
    /// Имя уже lower-case (движок делает Token.LowCase()).
    Member {
        base: Box<Expr>,
        name: String,
    },
    /// `obj.(var)` — динамический доступ к атрибуту: имя атрибута = ЗНАЧЕНИЕ
    /// переменной `var` (строка). Движок: ADVANCE_AP + VARIABLE (expression.cpp:1599-1606).
    /// Отличается от Member тем, что резолвится в рантайме (значение var),
    /// а не на этапе компиляции (хэш слова).
    MemberDyn {
        base: Box<Expr>,
        /// Имя переменной-ключа (lower-case).
        name: String,
    },
    /// Вызов функции `f(args...)`. Имя функции резолвится в Ч5/Ч6
    /// (FuncTab.FindFunc; порядок — см. уровень модуля).
    Call {
        name: String,
        args: Vec<Expr>,
    },
    /// Динамический вызов `call strvar(args...)` (expression.cpp:1328-1371):
    /// движок требует, чтобы `strvar` резолвилcя в VAR_STRING-переменную
    /// (семантическая проверка — Ч5/Ч6). args парсятся той же грамматикой.
    DynCall {
        /// Имя строковой переменной-«функции» (lower-case).
        target: String,
        args: Vec<Expr>,
    },
    /// Бинарная операция. Приоритет/ассоциативность — см. таблицу модуля.
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Унарная операция (L5). UnOp::Plus — NO-OP в байткоде движка.
    Unary {
        op: UnOp,
        operand: Box<Expr>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binop_names() {
        assert_eq!(BinOp::And.name(), "&&");
        assert_eq!(BinOp::Pow.name(), "^");
        assert_eq!(BinOp::Ne.name(), "!=");
    }

    #[test]
    fn expr_equality() {
        //derive(PartialEq) позволяет сравнивать AST в тестах парсера
        let a = Expr::Int(1);
        let b = Expr::Int(1);
        let c = Expr::Int(2);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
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
    // L1 continued
    Ge,
    Lt,
    // L2 — сложение/вычитание
    // L3 — умножение/деление/остаток
    Le,
    Sub,
    Mul,
    Div,
    Mod,
    Add,
    // L4 — степень (НЕассоциативна: одно вхождение на уровень)
    // L4.5 — побитовые операции
    BitAnd,
    BitOr,
    Pow,
}

impl BinOp {
    /// Человекочитаемое имя для сообщений об ошибках.
    pub fn name(&self) -> &'static str {
        match self {
            BinOp::BitAnd | BinOp::BitOr => "bitwise", // L4.5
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
    Index { base: Box<Expr>, index: Box<Expr> },
    /// `obj.attr` — доступ к атрибуту по имени (_ADVANCE_AP + ACCESS_WORD_CODE).
    /// Имя уже lower-case (движок делает Token.LowCase()).
    Member { base: Box<Expr>, name: String },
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
    Call { name: String, args: Vec<Expr> },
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
    Unary { op: UnOp, operand: Box<Expr> },
    /// Присваивание-выражение `target = value` — десугар C-style for
    /// (`i++`/`i += n` в post-части, `i=0` в init). Возвращает значение.
    Assign { target: Box<Expr>, value: Box<Expr> },
    /// Фигурный список `{e1, e2, ...}` — инициализатор массива
    /// `int a[3] = {1, 2, 3};`. Грамматика парсится здесь; lowering в
    /// буферы V7 — Ч7.3.
    Array(Vec<Expr>),
    /// Последовательность выражений через запятую в init C-style `for`:
    /// `for (i = 0, n = 1; ...)`. Вычисляются по порядку, значение —
    /// значение последнего.
    Seq(Vec<Expr>),
}

/// AST инструкции языка скриптов Storm Engine (P2.4 / Ч5).
///
/// Формулировка поведения — через движение движка
/// (refs/storm-engine/src/libs/core/src/compiler.cpp, CompileFunction):
///
/// - **Литералы инструкций** (compiler.cpp:5298-5331): NUMBER/FLOAT_NUMBER/
///   STRING/UNKNOWN → CompileExpression_L7; остальные токены → "Error
///   parsing instruction" (включая операторы сравнения — на уровне выражений
///   они обрабатываются, на уровне инструкции нет).
/// - **`;`** (compiler.cpp:5333): терминирует инструкцию; пустые инструкции
///   пропускаются (while Token.Get() == SEMI_COLON).
/// - **if** (compiler.cpp:5413-5570): `if expr` / `if expr then` / `if expr
///   then { ...block }` / `if expr then expr ;` / `if expr then :label` /
///   `if expr then func(...)`. Блок: `{` ... `}`, внутри — вложенные
///   if/switch/while/for/`&`/объявления/label/`#event_handler`.
/// - **while** (compiler.cpp:5576-5784): `while expr` / `while expr do` /
///   `while expr do { ...block }`.
/// - **for** (compiler.cpp:5788-5870+): `for ident = expr { ...block }`;
///   переменная объявления-присваивания (compiler.cpp:5838-5853) — на Ч6
///   пойдёт в VarTab функции.
/// - **switch** (compiler.cpp:5923-6002): `switch expr : label` /
///   `switch expr { case N: label }` — семантика резолва меток — Ч6.
/// - **return** (compiler.cpp:5953-5967): `return` / `return expr ;`.
/// - **`&var = expr`** (compiler.cpp:5383-5411): присваивание по адресу
///   (адрес-оф Ч4).
/// - **#event_handler** (compiler.cpp:6035-6068): `#event_handler ident
///   { ... }` / `#event_handler ident : label` — объявление обработчика.
/// - **label/метка** (compiler.cpp:5348-5359): `:label ;` — метка.
/// - **declaration** (compiler.cpp:6103-6157, 6158-6222): `#declaration
///   func ident(args);` / `#declaration var ident = expr;`.
///
/// # Отложенная семантика (Ч5/Ч6)
///
/// Формы с метками (`:label`), вызовами функций в теле, вложенные объявления —
/// на уровне ФОРМЫ парсятся здесь, а резолв (какая метка/функция/переменная) —
/// Ч6, когда будут таблицы.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Пустая инструкция `;` или последовательность `;;;` (пропускается).
    Empty,
    /// Простая инструкция: выражение-литерал (compiler.cpp:5298).
    /// Инструкции-выражения: движок вычисляет и отбрасывает результат.
    Expr(Expr),
    /// Присваивание по адресу `&var = expr` / `&var[expr] = expr`
    /// (compiler.cpp:5383).
    AssignAddr { addr: AddrOf, value: Box<Expr> },
    /// Присваивание в lvalue-путь: `x = e`, `pchar.x = e`, `a[0] = e`,
    /// `str = e` (compiler.cpp:5354-5381: движок после выражения-инструкции
    /// видит OP_EQUAL и компилирует SET/SET_STRING по форме target).
    /// Движок разрешает lvalue только VAR/LOCAL_VARIABLE/STRING_VAR/VARIABLE —
    /// валидация формы target на этапе кодогенерации (Ч6).
    Assign { target: Box<Expr>, value: Box<Expr> },
    /// `if expr` / `if expr then` / `if expr then { ... }` /
    /// `if expr then <instr>` (compiler.cpp:5413).
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        has_else: bool,
    },
    /// `while expr` / `while expr do` / `while expr do { ... }`
    /// (compiler.cpp:5576).
    While { cond: Expr, body: Vec<Stmt> },
    /// `for ident = expr { ... }` (compiler.cpp:5788) или
    /// C-style `for (init; cond; incr) { ... }`
    For {
        var: String,
        init: Box<Expr>,
        condition: Option<Box<Expr>>,
        post: Option<Box<Expr>>,
        body: Vec<Stmt>,
    },
    /// `switch expr : label` / `switch expr { case N: label }`
    /// (compiler.cpp:5923).
    Switch {
        subject: Expr,
        /// Тело — список case-меток; резолв — Ч6.
        body: Vec<Stmt>,
    },
    /// `return` / `return expr ;` (compiler.cpp:5953).
    Return { value: Option<Expr> },
    /// `:label ;` — метка (compiler.cpp:5348).
    Label { name: String },
    /// `#event_handler ident { ... }` / `#event_handler ident : label`
    /// (compiler.cpp:6035).
    EventHandler {
        name: String,
        body: Vec<Stmt>,
        /// true если форма `:label` (один вызов), false если блок.
        is_call_form: bool,
    },
    /// `#declaration func ident(args);` (compiler.cpp:6103).
    /// Прототип функции: тело идёт ОТДЕЛЬНО (FuncDef ниже).
    ///
    /// Формы из корпуса: `extern void InitColonies();` и `native float
    /// GetSailSpeed(int n);` — сигнатура целиком, точка с запятой.
    /// `is_native` различает extern/native (семантика линковки — Ч6+).
    ExternDecl {
        /// Имя типа возврата (`void`, `int`, ...); None для формы `func`/без типа.
        ret: Option<String>,
        name: String,
        /// Формальные параметры: (имя типа или None, имя параметра).
        params: Vec<(Option<String>, String)>,
        /// true = `native` (реализация в движке), false = `extern`.
        is_native: bool,
    },
    /// Определение функции.
    ///
    /// Основная форма корпуса — ТИПИЗИРОВАННАЯ сигнатура: `void
    /// LAi_type_actor_Init(aref chr) { ... }` (11926 определений в 1378 файлах
    /// Program/, return-type-ы: void 8951, int 969, bool 930, string 669,
    /// float 322, ref 76, aref 8). `func ident(...)` (compiler.cpp:6158) в
    /// корпусе НЕ встречается, но парсится — движок его поддерживает.
    FuncDef {
        /// Имя типа возврата; None для формы `func`.
        ret: Option<String>,
        name: String,
        /// Формальные параметры: (имя типа или None, имя параметра).
        params: Vec<(Option<String>, String)>,
        body: Vec<Stmt>,
        /// true если форма `: label` (один вызов), false если блок `{...}`.
        is_call_form: bool,
    },
    /// `#declaration var ident = expr;` (compiler.cpp:6158) или типизированное
    /// локальное объявление `int deposits = 0;` (21946 шт. в корпусе).
    ///
    /// `ty` — имя типа (Some для типизированной формы, None для `#declaration var`).
    VarDecl {
        ty: Option<String>,
        name: String,
        /// Инициализатор; None для `int points;` (без инициализации).
        value: Option<Box<Expr>>,
        /// Размер массива в объявлении `int a[8];` / `int a[8] = {...};`
        /// / `int a[MAX_COLONIES];` (Корпус: 100 файлов; размер — произвольное
        /// выражение, часто `#define`-идентификатор, который парсер не
        /// подставляет). None — скаляр.
        array: Option<Box<Expr>>,
    },
    /// Ветка switch: `case <expr>:` … до `break;` (или следующего case/}/End).
    ///
    /// Форма корпуса: `case 0: cirnum = "cirass1"; break;` — одна строка;
    /// многострочные тела без фигурных скобок тоже встречаются. Границы
    /// группы задаёт НАШ выбор AST (движок делает labels + jump table),
    /// поэтому body собирает все инструкции до `break;`.
    Case {
        value: Box<Expr>,
        body: Vec<Stmt>,
        /// true если `break;` был поглощён как конец группы (иначе группа
        /// закрылась на `case`/`}`/End — например, последний case без break).
        has_break: bool,
    },
    /// Default-ветка switch в Storm-расширении: `else ...` вместо `default:`.
    ///
    /// Форма корпуса (16 файлов): `switch (rand(1)) { case 0: ...; break;
    /// else ...; break; }` — `else` исполняется, когда ни один `case` не
    /// совпал. Тело собирается так же, как у `Case`.
    Default {
        body: Vec<Stmt>,
        /// true если `break;` был поглощён как конец группы.
        has_break: bool,
    },
    /// `break;` — выход из switch/цикла (Tok::Break в лексере).
    Break,
    /// `continue;` — следующий виток цикла (Tok::Continue в лексере).
    Continue,
    /// Последовательность инструкций (для многосимвольных деклараторов
    /// `int a, b = 1, c;` — одна инструкция даёт несколько VarDecl).
    Block(Vec<Stmt>),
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
impl BinOp {
    /// Побитовые операции для codegen
    pub fn is_bitwise(&self) -> bool {
        matches!(self, BinOp::BitAnd | BinOp::BitOr)
    }
}

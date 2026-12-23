//! Парсер выражений языка скриптов Storm Engine (P2.4 / Ч4).
//!
//! Точное зеркало `COMPILER::CompileExpression_L0..L7`
//! (refs/storm-engine/src/libs/core/src/expression.cpp:867-1645) и
//! `COMPILER::CompileExpression` (вход с `&`-адресом, expression.cpp:867-980).
//!
//! # Модель потока (как в движке)
//!
//! Движок оперирует парой `Token.Get()` (просканировать следующий токен,
//! продвинуть буфер) / `Token.GetType()` (тип только что просканного).
//! У нас токенный поток
//! пред-фильтруется от auxiliary-токенов (Comment, LineFeed, File, Include —
//! их движок пропускает в `CompileAuxiliaryTokens`, compiler.cpp:2034-2077),
//! поэтому `peek()`/`bump()` сразу видят только значимые токены. Инвариант:
//! после разбора выражения позиция = «текущий токен — следующий за выражением»
//! (ровно как у движка: каждый атом-кейс заканчивается `CompileAuxiliaryTokens`).
//!
//! # Что осознанно НЕ делает этот парсер (отложено на Ч5/Ч6)
//!
//! * **Резолв идентификаторов** (FuncTab → локальные → VarTab → DefTab →
//!   LabelTable, порядок DetectUnknown compiler.cpp:5907): таблицы строятся
//!   вместе с объявлениями (Ч5-инструкции). Парсер сохраняет имена; семантический
//!   проход (Ч5/Ч6 или codegen) резолвит. Отсюда же отложены: проверка
//!   «`&var` — переменная, не функция/define», «`call strvar` — строковая
//!   переменная», «`arr` — массив для `[expr]`», число аргументов вызова.
//! * **Инструкции** (if/while/for/switch/объявления) — Ч5.
//!
//! # Квилты, воспроизведённые здесь (см. также таблицу в ast.rs)
//!
//! * `(a && b)` — ОШИБКА: скобки L6 ведут в L1, а `&&`/`||` есть только в L0
//!   (подтверждено комментариями авторов модов в игровых скриптах);
//! * `^` неассоциативен (L4 — одиночная проверка, не цикл);
//! * унарный `+` — NO-OP (движок не эмитит токен; узел保留 в AST для верности);
//! * индекс массива `a[expr]` парсится на уровне L2 (expression.cpp:944, 1521);
//! * цепочка атрибутов `obj.a.(v).b` — только через `.`; `obj.a[expr]` — ошибка.

use crate::ast::{AddrOf, BinOp, Expr, UnOp};
use crate::lexer::{tokenize, Tok, Token};

/// Ошибка парсера: сообщение + номер строки исходника (1-based).
/// Аналог SetError движка (compiler.cpp), но без восстановления — парсер
/// падает на первой ошибке (семантика движка: SetError → компиляция сегмента
/// фейлится; Ч6-врата соберут все ошибки по всем файлам).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub line: u32,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

impl From<ParseError> for crate::Error {
    fn from(e: ParseError) -> Self {
        crate::Error::Msg(e.to_string())
    }
}

pub type PResult<T> = Result<T, ParseError>;

/// Auxiliary-токены: синтаксически незначимы, парсер их не видит.
/// Зеркало skip-списка `CompileAuxiliaryTokens` (compiler.cpp:2042-2074):
/// COMMENT, DEBUG_LINEFEED, DEBUG_FILE_NAME, INCLIDE_FILE, WHITESPACE.
/// (У нашего лексера WHITESPACE не эмитится вовсе; File = "#file"-директива —
/// аналог DEBUG_FILE_NAME; Include уже развёрнут препроцессором, но фильтруем
/// на всякий случай для standalone-режима.)
fn is_aux(tok: Tok) -> bool {
    matches!(tok, Tok::Comment | Tok::LineFeed | Tok::File | Tok::Include)
}

/// Парсер выражений: рекурсивный спуск L0→L7 (зеркало expression.cpp).
#[derive(Debug, Clone)]
pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

impl Parser {
    /// Лексировать исходник и построить парсер (aux-токены отфильтрованы).
    pub fn new(src: &str) -> Self {
        Self::from_tokens(tokenize(src))
    }

    /// Парсер из готового потока токенов (например, после preproc::expand_includes).
    /// Копия `Vec<Token>` с отфильтрованными aux — парсер не мутирует вход.
    pub fn from_tokens(toks: Vec<Token>) -> Self {
        let toks: Vec<Token> = toks.into_iter().filter(|t| !is_aux(t.tok)).collect();
        Self { toks, pos: 0 }
    }

    /// Текущий значимый токен (GetType() движка). На End — Tok::End.
    pub fn peek(&self) -> Tok {
        self.toks.get(self.pos).map(|t| t.tok).unwrap_or(Tok::End)
    }

    /// Текущий токен целиком (данные/строка). Паника не допускается: на End —
    /// токен End с пустыми данными.
    pub fn current(&self) -> &Token {
        self.toks.get(self.pos).unwrap_or_else(|| {
            // Безопасный fallback: toks всегда кончается на End (лексер гарантирует),
            // но на случай пустого входа — синтетический End.
            static EMPTY_END: std::sync::OnceLock<Token> = std::sync::OnceLock::new();
            EMPTY_END.get_or_init(|| Token { tok: Tok::End, data: String::new(), line: 1 })
        })
    }

    /// Потребить текущий токен и вернуть его (Get() движка: скан+advance).
    pub fn bump(&mut self) -> Token {
        let t = self.toks.get(self.pos).cloned().unwrap_or(Token {
            tok: Tok::End,
            data: String::new(),
            line: 1,
        });
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    /// Ожидать конкретный токен; ошибка с номером строки и именем ожидаемого.
    pub fn expect(&mut self, want: Tok) -> PResult<Token> {
        let t = self.current().clone();
        if t.tok == want {
            Ok(self.bump())
        } else {
            Err(self.err(format!("ожидался {:?}, получен {:?}", want, t.tok)))
        }
    }

    /// Ожидаемый идентификатор (UNKNOWN у движка): токен Ident с данными.
    pub fn expect_ident(&mut self) -> PResult<String> {
        let t = self.current().clone();
        if t.tok == Tok::Ident {
            Ok(self.bump().data)
        } else {
            Err(self.err(format!("ожидался идентификатор, получен {:?}", t.tok)))
        }
    }

    /// Ошибка на текущей строке.
    fn err(&self, message: String) -> ParseError {
        ParseError { message, line: self.current().line }
    }

    /// Поток разобран до конца (Tok::End)?
    pub fn at_end(&self) -> bool {
        self.peek() == Tok::End
    }

    // =====================================================================
    // Входной API — зеркала COMPILER::CompileExpression (expression.cpp:867-980)
    // =====================================================================

    /// Разобрать ОДНО выражение (вход CompileExpression).
    ///
    /// Семантика движка (expression.cpp:873-879): после aux-пропуска
    /// `;` (SEPARATOR) → ошибка "invalid expression"; ведущий `&` →
    /// адресация (`&var` / `&var[expr]`); иначе → L0.
    ///
    /// После возврата позиция = токен, следующий за выражением (инвариант
    /// движка: атом-кейсы заканчиваются CompileAuxiliaryTokens).
    pub fn parse_expression(&mut self) -> PResult<Expr> {
        match self.peek() {
            // CompileExpression:874 — SEPARATOR на входе → ERR_INVALID_EXPRESSION.
            // (Кваш L7 "case SEPARATOR: return true" — недостижимый defense-код:
            // вход отсекает `;` раньше. Зеркалим поведение входа.)
            Tok::Semi => Err(self.err("invalid expression".into())),
            // CompileExpression:880 — ведущий '&' → make reference.
            Tok::Amp => self.address_of(),
            _ => self.l0(),
        }
    }

    /// Путь `&var` / `&var[expr]` (CompileExpression:880-978, SETREF/SETREF_BXINDEX).
    ///
    /// Движок: после `&` обязан идти UNKNOWN-идентификатор ("invalid '&' usage"),
    /// затем DetectUnknown ДОЛЖЕН резолвиться в VARIABLE/LOCAL_VARIABLE ("variable
    /// not found") — семантическая проверка отложена (Ч5/Ч6: таблицы ещё нет).
    /// Затем опционально `[` → индекс (грамматика L2, expression.cpp:944) → `]`.
    ///
    /// ВАЖНО (зеркало движка): после `&var[expr]` движок делает CompileAuxiliaryTokens
    /// и возвращает — цепочка атрибутов `&var.attr` НЕ поддерживается (остаточный `.`
    /// упадёт на уровне инструкций). Точно так же и здесь.
    fn address_of(&mut self) -> PResult<Expr> {
        self.bump(); // потребляем '&'
        // expression.cpp:884-888: Token.Get() != UNKNOWN → "invalid '&' usage".
        let var = self.expect_ident().map_err(|e| self.reword(e, "invalid '&' usage"))?;
        let index = if self.peek() == Tok::LBrack {
            self.bump(); // '['
            // expression.cpp:943-948: индекс индексируемого выражения парсится
            // на уровне L2 (CompileExpression_L2), затем требуется ']'.
            let idx = self.l2()?;
            self.expect(Tok::RBrack).map_err(|e| self.reword(e, "missing ']'"))?;
            Some(Box::new(idx))
        } else {
            None
        };
        Ok(Expr::Addr(AddrOf { var, index }))
    }

    /// Заменить сообщение ошибки, сохранив строку исходника (для зеркальных
    /// формулировок движка: "invalid '&' usage", "missing ']'", ...).
    fn reword(&self, e: ParseError, message: &str) -> ParseError {
        ParseError { message: message.to_string(), line: e.line }
    }

    // =====================================================================
    // Уровни приоритета — зеркала CompileExpression_L0..L7 (expression.cpp)
    // =====================================================================

    /// L0 (expression.cpp:983-1057): `&&` / `||` — левоассоциативный цикл.
    ///
    /// Движок: while (OP_BOOL_AND || OP_BOOL_OR) { CompileAuxiliaryTokens;
    /// CompileExpression_L1; ... }. Оба оператора одного уровня → `a && b || c`
    /// = `(a && b) || c` (левая свёртка). Короткое замыкание — забота
    /// рантайма (JUMP_Z/JUMP_NZ), парсеру всё равно.
    fn l0(&mut self) -> PResult<Expr> {
        let mut lhs = self.l1()?;
        loop {
            let op = match self.peek() {
                Tok::AndAnd => BinOp::And,
                Tok::OrOr => BinOp::Or,
                _ => break,
            };
            self.bump(); // Потребление оператора: как CompileAuxiliaryTokens — на головной токен RHS
            let rhs = self.l1()?;
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) };
        }
        Ok(lhs)
    }

    /// L1 (expression.cpp:1060-1093): сравнения `== != > >= < <=` — все одного
    /// уровня, левоассоциативны: `a < b == c` = `(a < b) == c`.
    fn l1(&mut self) -> PResult<Expr> {
        let mut lhs = self.l2()?;
        loop {
            let op = match self.peek() {
                Tok::EqEq => BinOp::Eq,
                Tok::Ne => BinOp::Ne,
                Tok::Gt => BinOp::Gt,
                Tok::Ge => BinOp::Ge,
                Tok::Lt => BinOp::Lt,
                Tok::Le => BinOp::Le,
                _ => break,
            };
            self.bump();
            let rhs = self.l2()?;
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) };
        }
        Ok(lhs)
    }

    /// L2 (expression.cpp:1096-1127): `+` / `-` — левоассоциативны.
    /// ЭТОТ ЖЕ уровень парсит индекс массива: `a[expr]` → expr = CompileExpression_L2
    /// (expression.cpp:944, 1521) — см. ident_path()/index ниже.
    fn l2(&mut self) -> PResult<Expr> {
        let mut lhs = self.l3()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let rhs = self.l3()?;
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) };
        }
        Ok(lhs)
    }

    /// L3 (expression.cpp:1130-1160): `*` / `/` / `%` — левоассоциативны.
    fn l3(&mut self) -> PResult<Expr> {
        let mut lhs = self.l4()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            self.bump();
            let rhs = self.l4()?;
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) };
        }
        Ok(lhs)
    }

    /// L4 (expression.cpp:1163-1188): `^` — степень. **НЕассоциативна**:
    /// не цикл, а ОДИНОЧНОЕ вхождение (`a^b^c` → `(a^b)` + висячий `^`, который
    /// упадёт выше по стеку — так же и у движка).
    fn l4(&mut self) -> PResult<Expr> {
        let lhs = self.l5()?;
        if self.peek() == Tok::Caret {
            self.bump(); // CompileAuxiliaryTokens: на головной токен RHS
            let rhs = self.l5()?;
            return Ok(Expr::Binary { op: BinOp::Pow, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    /// L5 (expression.cpp:1191-1215): унарные `+` `-` `!` (префикс).
    ///
    /// Движок: читает тип оператора, при OP_PLUS/OP_MINUS/OP_BOOL_NEG делает
    /// CompileAuxiliaryTokens (проедает оператор), зовёт L6, и ЭМИТИТ только
    /// OP_SMINUS (для `-`) и OP_BOOL_NEG (для `!`). **Унарный `+` не эмитит
    /// ничего** — NO-OP. В AST узел Plus сохраняем (верность исходнику),
    /// codegen (Фаза 3) опустит его.
    fn l5(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            Tok::Plus => Some(UnOp::Plus),
            Tok::Minus => Some(UnOp::Minus),
            Tok::Not => Some(UnOp::Not),
            _ => None,
        };
        match op {
            Some(op) => {
                self.bump(); // потребляем оператор (у движка — CompileAuxiliaryTokens)
                let operand = self.l6()?;
                Ok(Expr::Unary { op, operand: Box::new(operand) })
            }
            None => self.l6(),
        }
    }

    /// L6 (expression.cpp:1218-1237): `( expr )`.
    ///
    /// **КВИЛТ движка**: содержимое скобок парсится как L1, а НЕ L0!
    /// Поэтому `(a && b)` — ошибка "No matching ')' in expression" (после `a`
    /// текущий токен `&&`, а L1 его не ждёт). Подтверждено комментариями
    /// авторов модов в игровых скриптах (scripts/islandships.c:58: «Storm не
    /// парсит A && (B||C||D) в одном выражении»). Зеркалим точно: внутри — l1().
    fn l6(&mut self) -> PResult<Expr> {
        if self.peek() == Tok::LParen {
            self.bump(); // '('
            let inner = self.l1()?;
            // expression.cpp:1228: "No matching ')' in expression"
            self.expect(Tok::RParen).map_err(|e| self.reword(e, "No matching ')' in expression"))?;
            // expression.cpp:1233: CompileAuxiliaryTokens — позиция после ')'.
            Ok(inner)
        } else {
            self.l7()
        }
    }

    /// L7 (expression.cpp:1240-1645): атомы — литералы, идентификаторы,
    /// вызовы, динамические вызовы.
    ///
    /// Синтаксический диспетчер Ident-ветки (движок диспетчеризует по РЕЗУЛЬТАТУ
    /// резолва DetectUnknown — FuncTab→local→VarTab→DefTab; семантика Ч5/Ч6):
    /// * следующий `(`        → вызов функции  (движок: case CALL_FUNCTION);
    /// * следующий `[`        → индекс массива  (движок: case VARIABLE,
    ///                          expression.cpp:1479-1563);
    /// * следующий `.`        → цепочка атрибутов (MOVEAP/ADVANCE_AP,
    ///                          expression.cpp:1576-1629);
    /// * иначе                → голое имя переменной.
    fn l7(&mut self) -> PResult<Expr> {
        match self.peek() {
            // Целое: движок atoll → static_cast<int32_t> (compiler.cpp:5811).
            Tok::Number => {
                let t = self.bump();
                // atoll-семантика: переполнение оборачивается в i32; не-числа → 0.
                let v = t.data.trim().parse::<i64>().unwrap_or(0);
                Ok(Expr::Int(v as i32))
            }
            // Float: atof → float (compiler.cpp:5818).
            Tok::FloatNumber => {
                let t = self.bump();
                Ok(Expr::Float(t.data.trim().parse::<f32>().unwrap_or(0.0)))
            }
            // Строка: до ПЕРВОЙ закрывающей кавычки, без escape (лексер).
            Tok::StrLit => Ok(Expr::Str(self.bump().data)),
            // true/false → NUMBER 1/0 (expression.cpp:1273-1284: dwRCode=1/0).
            Tok::True => {
                self.bump();
                Ok(Expr::Int(1))
            }
            Tok::False => {
                self.bump();
                Ok(Expr::Int(0))
            }
            // Динамический вызов `call strvar(...)` (expression.cpp:1286-1371).
            Tok::Call => {
                self.bump(); // 'call'
                // expression.cpp:1334: Token.Get() != UNKNOWN → "invalid dynamic call syntax".
                let target = self.expect_ident().map_err(|e| {
                    self.reword(e, "invalid dynamic call syntax")
                })?;
                // Семантика (Ч5/Ч6): target ДОЛЖЕН резолвиться в VAR_STRING.
                self.dyn_call_args(target)
            }
            // Идентификатор (UNKNOWN) — диспетчер по следующему токену.
            Tok::Ident => self.ident_path(),
            // Всё прочее (End, ';', ')', ']', keywords, directives, Invalid...)
            // → default-ветка движка: SetError(ERR_INVALID_EXPRESSION)
            // (expression.cpp:1636-1644).
            other => Err(self.err(format!("invalid expression (unexpected {:?})", other))),
        }
    }

    /// Ident-атом: диспетчер по следующему токену (см. документ к l7()).
    fn ident_path(&mut self) -> PResult<Expr> {
        let name = self.bump().data; // идентификатор потреблён
        match self.peek() {
            // Вызов функции: expression.cpp:1375-1465 (case CALL_FUNCTION).
            Tok::LParen => {
                let args = self.call_args()?;
                Ok(Expr::Call { name, args })
            }
            // Индекс массива: expression.cpp:1479-1548 (case VARIABLE/LOCAL_VARIABLE,
            // ветка SQUARE_OPEN_BRACKET). Индекс — грамматика L2 (CompileExpression_L2,
            // expression.cpp:1521). Семантика (Ч5/Ч6): база ДОЛЖНА быть массивом
            // или VAR_REFERENCE, иначе "Invalid '[' operator".
            Tok::LBrack => {
                self.bump(); // '['
                let index = self.l2()?;
                self.expect(Tok::RBrack).map_err(|e| self.reword(e, "missing ']'"))?;
                let indexed = Expr::Index { base: Box::new(Expr::Ident(name)), index: Box::new(index) };
                // expression.cpp:1530-1548: после ']' — если DOT, continuing
                // в цепочку атрибутов (MOVEAP_BXINDEX + ADVANCE_AP); иначе — value.
                if self.peek() == Tok::Dot {
                    self.member_chain(indexed)
                } else {
                    Ok(indexed)
                }
            }
            // Цепочка атрибутов: expression.cpp:1576-1582 (MOVEAP) + 1586-1629
            // (цикл ADVANCE_AP). Имена lower-case (лексер уже нормализовал;
            // движок делает Token.LowCase() перед SCodec.Convert).
            Tok::Dot => self.member_chain(Expr::Ident(name)),
            // Голое имя переменной: expression.cpp:1568-1574 (STACK_WRITE).
            // Позиция: идентификатор потреблён, текущий — следующий токен.
            _ => Ok(Expr::Ident(name)),
        }
    }

    /// Цепочка элементов атрибута — зеркало цикла ADVANCE_AP
    /// (expression.cpp:1586-1629): компоненты `.word` и `.(var)`, чередуются
    /// произвольно, цикл продолжается ТОЛЬКО по DOT.
    ///
    /// КОНТРАКТ: на входе текущий токен — `.` (непотреблённая точка после базы;
    /// у движка её «съедает» `Token.Get()` на строке 1586 перед циклом).
    /// Движок: word-компонент требует Token.GetData() != nullptr ("Invalid
    /// access string"); `(var)`-компонент требует UNKNOWN-идентификатор,
    /// резолв которого — VARIABLE/LOCAL_VARIABLE ("not variable"), затем ')'.
    /// Семантика резолва — Ч5/Ч6; здесь только форма.
    fn member_chain(&mut self, base: Expr) -> PResult<Expr> {
        let mut base = base;
        loop {
            // Точка-компонента: на итерации её ещё нет — потребляем.
            if self.peek() != Tok::Dot {
                // Защита инварианта: вызывающий обязан прийти с DOT.
                return Err(self.err("invalid attribute access".into()));
            }
            self.bump(); // '.'
            match self.peek() {
                // `.(var)` — динамический доступ: ADVANCE_AP + VARIABLE
                // (expression.cpp:1590-1612).
                Tok::LParen => {
                    self.bump(); // '('
                    // expression.cpp:1594: Token.Get() != UNKNOWN → "Invalid access var syntax".
                    // Семантика (Ч5/Ч6): key резолвится в VARIABLE/LOCAL_VARIABLE.
                    let key = self.expect_ident()
                        .map_err(|e| self.reword(e, "Invalid access var syntax"))?;
                    self.expect(Tok::RParen).map_err(|e| self.reword(e, "missing ')'"))?;
                    base = Expr::MemberDyn { base: Box::new(base), name: key };
                }
                // `.word` — доступ по хэшу слова: ADVANCE_AP + ACCESS_WORD_CODE
                // (expression.cpp:1613-1625). Имя уже lower-case (лексер).
                Tok::Ident => {
                    let t = self.bump();
                    base = Expr::Member { base: Box::new(base), name: t.data };
                }
                // Прочее после точки — у движка "Invalid access string"
                // (Token.GetData() == nullptr; expression.cpp:1616-1619).
                other => {
                    return Err(self.err(format!(
                        "Invalid access string (unexpected {:?} после '.')", other)))
                }
            }
            // Движок (1626-1628): sttResult = Token.Get(); if (DOT) Token.Get().
            // Цикл продолжается, только если следующий значимый токен — точка.
            if self.peek() != Tok::Dot {
                break;
            }
        }
        Ok(base)
    }

    /// Список аргументов вызова функции: `f(a, b, ...)`.
    ///
    /// Движок (expression.cpp:1406-1424): do-while — каждый аргумент через
    /// ПОЛНЫЙ вход CompileExpression (т.е. аргумент может быть `&var`);
    /// аргументы разделяются запятыми. Проверка числа аргументов
    /// (fi.arguments) в движке закомментирована и отложена до Ч5/Ч6.
    fn call_args(&mut self) -> PResult<Vec<Expr>> {
        self.expect(Tok::LParen)?; // '(' (expression.cpp:1380: "missing '('")
        let mut args = Vec::new();
        if self.peek() == Tok::RParen {
            self.bump();
            return Ok(args);
        }
        loop {
            // Аргумент — полное выражение (вход CompileExpression: `&var` допустим).
            args.push(self.parse_expression()?);
            if self.peek() == Tok::Comma {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(Tok::RParen)?;
        Ok(args)
    }

    /// Аргументы динамического вызова `call strvar(...)`: после target-ident
    /// ОБЯЗАТЕЛЬНА открывающая скобка (expression.cpp:1380 — общий код
    /// CALL_FUNCTION: Token.Get() != OPEN_BRACKET → "missing '('").
    fn dyn_call_args(&mut self, target: String) -> PResult<Expr> {
        if self.peek() != Tok::LParen {
            return Err(self.err("missing '('".into()));
        }
        let args = self.call_args()?;
        Ok(Expr::DynCall { target, args })
    }

}

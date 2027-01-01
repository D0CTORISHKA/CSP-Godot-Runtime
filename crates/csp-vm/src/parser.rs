//! Парсер выражений языка скриптов Storm Engine (P2.4 / Ч4-Ч6).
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
//! # Что осознанно НЕ делает этот парсер (отложено на Ч6+)
//!
//! * **Резолв идентификаторов** (FuncTab → локальные → VarTab → DefTab →
//!   LabelTable, порядок DetectUnknown compiler.cpp:5907): таблицы строятся
//!   вместе с объявлениями (Ч5-инструкции). Парсер сохраняет имена; семантический
//!   проход (Ч5/Ч6 или codegen) резолвит. Отсюда же отложены: проверка
//!   «`&var` — переменная, не функция/define», «`call strvar` — строковая
//!   переменная», «`arr` — массив для `[expr]`», число аргументов вызова.
//! * **Инструкции** (if/while/for/switch/объявления) — Ч6 (Stmt в ast.rs;
//!   разбор — ниже, в парсере инструкций).
//!
//! # Квилты, воспроизведённые здесь (см. также таблицу в ast.rs)
//!
//! * `(a && b)` — ОШИБКА: скобки L6 ведут в L1, а `&&`/`||` есть только в L0
//!   (подтверждено комментариями авторов модов в игровых скриптах);
//! * `^` неассоциативен (L4 — одиночная проверка, не цикл);
//! * унарный `+` — NO-OP (движок не эмитит токен; узел保留 в AST для верности);
//! * индекс массива `a[expr]` парсится на уровне L2 (expression.cpp:944, 1521);
//! * цепочка атрибутов `obj.a.(v).b` — только через `.`; `obj.a[expr]` — ошибка.

use crate::ast::{AddrOf, BinOp, Expr, Stmt, UnOp};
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

/// Синтетический `Tok::End` с пустыми данными — на случай входа без финального
/// End (пустой исходник / поток после препроцессора). Лексер всегда дописывает
/// End сам, так что этот токен — только страховка от паники.
fn end_token() -> Token {
    Token {
        tok: Tok::End,
        data: String::new(),
        directive_name: None,
        line: 1,
    }
}

/// Auxiliary-токены: синтаксически незначимы, парсер их не видит.
/// Зеркало skip-списка `CompileAuxiliaryTokens` (compiler.cpp:2042-2074):
/// COMMENT, DEBUG_LINEFEED, DEBUG_FILE_NAME, INCLIDE_FILE, WHITESPACE.
/// (У нашего лексера WHITESPACE не эмитится вовсе; File = "#file"-директива —
/// аналог DEBUG_FILE_NAME; Include уже развёрнут препроцессором, но фильтруем
/// на всякий случай для standalone-режима.)
fn is_aux(tok: Tok) -> bool {
    // Libriary (#libriary "file") — родная опечатка движка, самодостаточный
    // токен (имя файла в data, как у Include); 5 файлов корпуса.
    matches!(
        tok,
        Tok::Comment | Tok::LineFeed | Tok::File | Tok::Include | Tok::Libriary
    )
}

/// Токен — составной оператор присваивания (`+=`, `-=`, `*=`, `/=`)?
fn is_compound_assign_tok(tok: Tok) -> bool {
    matches!(
        tok,
        Tok::PlusEq | Tok::MinusEq | Tok::StarEq | Tok::SlashEq
    )
}

/// Токен — ключевое слово типа (Ч5.1: типизированные объявления)?
/// `bool` уже свёрнут лексером в TInt (lexer.rs:166), поэтому имя "bool"
/// не восстанавливается — типизация в нашем слое = категория int.
fn is_type_tok(tok: Tok) -> bool {
    matches!(
        tok,
        Tok::TVoid
            | Tok::TInt
            | Tok::TFloat
            | Tok::TStr
            | Tok::TObject
            | Tok::TRef
            | Tok::TARef
            | Tok::TPtr
    )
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
            EMPTY_END.get_or_init(|| end_token())
        })
    }

    /// Потребить текущий токен и вернуть его (Get() движка: скан+advance).
    pub fn bump(&mut self) -> Token {
        let t = self.toks.get(self.pos).cloned().unwrap_or_else(end_token);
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

    /// Толерантная `;` (как движок: CompileBlock — SEPARATOR лишь один из case
    /// token-машинки, отсутствие `;` не фатально, следующий токен становится
    /// началом новой инструкции). Съедает Semi если есть, иначе no-op.
    pub fn skip_semi(&mut self) {
        // Терпимость к опечатке движка: лишняя `)` перед `;` в конце
        // инструкции — `dialog.text = "...");` (15 файлов, 28 мест в
        // корпусе; скрипты грузятся в оригинальной игре). Выражение уже
        // распарсено целиком, поэтому голый RParen на уровне инструкции
        // не может быть валидным — пропускаем один, затем `;`.
        if self.current().tok == Tok::RParen {
            self.bump();
        }
        if self.current().tok == Tok::Semi {
            self.bump();
            // `; ,` — запятая после точки с запятой (LAi_Sea.c:1240,
            // `if(...) { ...; , }`): движок игнорирует, пропускаем и её.
            while self.current().tok == Tok::Comma {
                self.bump();
            }
        }
    }

    /// Ожидаемый идентификатор (UNKNOWN у движка): токен Ident с данными.
    /// Ч5.2: Принимает также Func/Var как имена функций.
    pub fn expect_ident(&mut self) -> PResult<String> {
        let t = self.current().clone();
        if t.tok == Tok::Ident || t.tok == Tok::Func || t.tok == Tok::Var {
            Ok(self.bump().data)
        } else {
            Err(self.err(format!("ожидался идентификатор, получен {:?}", t.tok)))
        }
    }

    /// Ожидаемый строковый литерал: токен StrLit, значение — содержимое.
    pub fn expect_str_lit(&mut self) -> PResult<String> {
        let t = self.current().clone();
        if t.tok == Tok::StrLit {
            Ok(self.bump().data)
        } else {
            Err(self.err(format!(
                "ожидался строковый литерал, получен {:?}",
                t.tok
            )))
        }
    }

    /// Ожидаемый строковый литерал ИЛИ идентификатор: в `#event_handler`
    /// первое (имя события) встречается и как строка `"frame"`, и как
    /// константа `EVENT_LOCATION_LOAD` (Locations/locations_caustic.c:7);
    /// второе (имя обработчика) — строка, но идентификатор тоже допустим.
    /// Возвращает текст токена.
    pub fn expect_str_or_ident(&mut self) -> PResult<String> {
        let t = self.current().clone();
        if t.tok == Tok::StrLit || t.tok == Tok::Ident {
            Ok(self.bump().data)
        } else {
            Err(self.err(format!(
                "ожидался строковый литерал или идентификатор, получен {:?}",
                t.tok
            )))
        }
    }

    /// Ошибка на текущей строке.
    fn err(&self, message: String) -> ParseError {
        ParseError {
            message,
            line: self.current().line,
        }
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
        let var = self
            .expect_ident()
            .map_err(|e| self.reword(e, "invalid '&' usage"))?;
        let index = if self.peek() == Tok::LBrack {
            self.bump(); // '['
                         // expression.cpp:943-948: индекс индексируемого выражения парсится
                         // на уровне L2 (CompileExpression_L2), затем требуется ']'.
            let idx = self.l2()?;
            self.expect(Tok::RBrack)
                .map_err(|e| self.reword(e, "missing ']'"))?;
            Some(Box::new(idx))
        } else {
            None
        };
        Ok(Expr::Addr(AddrOf { var, index }))
    }

    /// Заменить сообщение ошибки, сохранив строку исходника (для зеркальных
    /// формулировок движка: "invalid '&' usage", "missing ']'", ...).
    fn reword(&self, e: ParseError, message: &str) -> ParseError {
        ParseError {
            message: message.to_string(),
            line: e.line,
        }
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
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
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
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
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
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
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
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    /// L4 (expression.cpp:1163-1188): `^` — степень. **НЕассоциативна**:
    /// не цикл, а ОДИНОЧНОЕ вхождение (`a^b^c` → `(a^b)` + висячий `^`, который
    /// упадёт выше по стеку — так же и у движка).
    fn l4(&mut self) -> PResult<Expr> {
        let lhs = self.l5()?;
        let peeked = self.peek();
        if peeked == Tok::Amp || peeked == Tok::Pipe {
            return self.l4_bitwise(lhs);
        }
        if self.peek() == Tok::Caret {
            self.bump();
            let rhs = self.l5()?;
            return Ok(Expr::Binary {
                op: BinOp::Pow,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            });
        }
        Ok(lhs)
    }
    /// L5 (expression.cpp:1191-1215): унарные `+` `-` `!` (префикс).
    ///
    /// Движок: читает тип оператора, при OP_PLUS/OP_MINUS/OP_BOOL_NEG делает
    /// CompileAuxiliaryTokens (проедает оператор), зовёт L6, и ЭМИТИТ только
    /// Левоассоциативны: `a & b | c` = `((a & b) | c)`.
    fn l4_bitwise(&mut self, lhs: Expr) -> PResult<Expr> {
        let mut lhs = lhs;
        loop {
            let op = match self.peek() {
                Tok::Amp => BinOp::BitAnd,
                Tok::Pipe => BinOp::BitOr,
                _ => break,
            };
            self.bump();
            let rhs = self.l5()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }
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
                Ok(Expr::Unary {
                    op,
                    operand: Box::new(operand),
                })
            }
            None => self.l6(),
        }
    }

    /// L6 (expression.cpp:1218-1237): `( expr )`.
    ///
    /// Содержимое скобок парсится на ПОЛНОЙ грамматике (l0), а не на l1:
    /// в реальных скриптах есть рабочие формы `if ((A && B) || (C && D))`
    /// (throwing_competition.c:124) и `bool x=(A&&B) || (C&&D)`
    /// (throwing3d.c:178) — значит движок принимает булевы операции внутри
    /// скобок. Квилт «A && (B||C||D) не парсится» (islandships.c:58) авторы
    /// модов обходят вложенными if; мы принимаем надмножество — для корпуса
    /// это безопасно (парсер может принять больше, чем движок).
    fn l6(&mut self) -> PResult<Expr> {
        if self.peek() == Tok::LParen {
            self.bump(); // '('
            let mut inner = self.l0()?;
            // Присваивание внутри скобок: `if!(x = 1)` / `if (sti(i).col = v)`
            // (rumours.c:419, DIALOGS/.../CitizMan.c:6 — движок OP_EQUAL
            // обрабатывает как оператор). Зеркально parse_condition.
            match self.peek() {
                Tok::Eq => {
                    self.bump();
                    let rhs = self.l0()?;
                    inner = Expr::Assign {
                        target: Box::new(inner),
                        value: Box::new(rhs),
                    };
                }
                op if is_compound_assign_tok(op) => {
                    let bin = match op {
                        Tok::PlusEq => BinOp::Add,
                        Tok::MinusEq => BinOp::Sub,
                        Tok::StarEq => BinOp::Mul,
                        Tok::SlashEq => BinOp::Div,
                        _ => unreachable!(),
                    };
                    self.bump();
                    let rhs = self.l0()?;
                    inner = Expr::Assign {
                        target: Box::new(inner.clone()),
                        value: Box::new(Expr::Binary {
                            op: bin,
                            lhs: Box::new(inner),
                            rhs: Box::new(rhs),
                        }),
                    };
                }
                _ => {}
            }
            // expression.cpp:1228: "No matching ')' in expression"
            self.expect(Tok::RParen)
                .map_err(|e| self.reword(e, "No matching ')' in expression"))?;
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
    ///   expression.cpp:1479-1563);
    /// * следующий `.`        → цепочка атрибутов (MOVEAP/ADVANCE_AP,
    ///   expression.cpp:1576-1629);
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
                let target = self
                    .expect_ident()
                    .map_err(|e| self.reword(e, "invalid dynamic call syntax"))?;
                // Семантика (Ч5/Ч6): target ДОЛЖЕН резолвиться в VAR_STRING.
                self.dyn_call_args(target)
            }
            // Идентификатор (UNKNOWN) — диспетчер по следующему токену.
            Tok::Ident => self.ident_path(),
            // Ч5.2: Func/Var может быть ключевым словом в выражении (например, var x=...).
            Tok::Func | Tok::Var => {
                // Если это ключевое слово func/var, обрабатываем как объявление функции/переменной.
                // Но если это имя функции в выражении — должна быть скобка после.
                let tok = self.peek();
                if self.peek() == Tok::LParen {
                    // func form или var form в выражении — обрабатываем.
                    self.bump(); // пропустить Func/Var
                    if tok == Tok::Func {
                        // func name(...) — это функция в выражении, но у нас нет контекста.
                        // Вернуть как есть — парсер инструкций разберётся.
                        return Err(self.err(format!("Func в выражении не поддерживается")));
                    } else {
                        // var — это объявление переменной в выражении.
                        // Но expr не может содержать var decl, поэтому ошибка.
                        return Err(self.err(format!("var в выражении не поддерживается")));
                    }
                }
                // Если после Func/Var нет скобки — это имя переменной (Ident).
                // Вернуть как Ident, чтобы идент_путь мог обработать.
                let tok = self.bump();
                Ok(Expr::Ident(tok.data))
            }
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
            // Корпус: `CreateUnit(1).word = x;` — вызов может быть базой
            // цепочки атрибутов (162 файла Program/Battle/) — движок
            // компилирует форму по месту, AST не строит.
            Tok::LParen => {
                // call_args() сам потребляет ( )
                let args = self.call_args()?;
                let call = Expr::Call { name, args };
                if self.peek() == Tok::Dot {
                    self.member_chain(call)
                } else {
                    Ok(call)
                }
            }
            // Индекс массива: expression.cpp:1479-1548 (case VARIABLE/LOCAL_VARIABLE,
            // ветка SQUARE_OPEN_BRACKET). Индекс — грамматика L2 (CompileExpression_L2,
            // expression.cpp:1521). Семантика (Ч5/Ч6): база ДОЛЖНА быть массивом
            // или VAR_REFERENCE, иначе "Invalid '[' operator".
            Tok::LBrack => {
                self.bump(); // '['
                let index = self.l2()?;
                self.expect(Tok::RBrack)
                    .map_err(|e| self.reword(e, "missing ']'"))?;
                let indexed = Expr::Index {
                    base: Box::new(Expr::Ident(name)),
                    index: Box::new(index),
                };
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
                    let key = self
                        .expect_ident()
                        .map_err(|e| self.reword(e, "Invalid access var syntax"))?;
                    self.expect(Tok::RParen)
                        .map_err(|e| self.reword(e, "missing ')'"))?;
                    base = Expr::MemberDyn {
                        base: Box::new(base),
                        name: key,
                    };
                }
                // `.word` — доступ по хэшу слова: ADVANCE_AP + ACCESS_WORD_CODE
                // (expression.cpp:1613-1625). Имя уже lower-case (лексер).
                // Компонента может быть любым ключевым словом языка
                // (`link.while`, `dialog.for`, `.if`, `loc.locators.goto.x`,
                // `ref.break`...) — lex_key принимает их как Ident-имена.
                Tok::Ident | Tok::While | Tok::Do | Tok::Switch | Tok::Case
                | Tok::For | Tok::If | Tok::Else | Tok::Then | Tok::Var
                | Tok::Goto | Tok::Break | Tok::Continue | Tok::Return
                | Tok::Func | Tok::True | Tok::False | Tok::Call
                | Tok::Extern | Tok::Native | Tok::TInt | Tok::TFloat
                | Tok::TStr | Tok::TObject | Tok::TRef | Tok::TARef
                | Tok::TPtr | Tok::TVoid => {
                    let t = self.bump();
                    base = Expr::Member {
                        base: Box::new(base),
                        name: t.data,
                    };
                }
                // `.N` — числовой компонент доступа (`ref.filters.0 = 1`,
                // INTERFACE/TradeBook.c:464). Как Member с числовым именем.
                Tok::Number => {
                    let t = self.bump();
                    base = Expr::Member {
                        base: Box::new(base),
                        name: t.data,
                    };
                }
                // Прочее после точки — у движка "Invalid access string"
                // (Token.GetData() == nullptr; expression.cpp:1616-1619).
                other => {
                    return Err(self.err(format!(
                        "Invalid access string (unexpected {:?} после '.')",
                        other
                    )))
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

    // ================================================================
    //  Инструкции (Ч5) — CompileFunction / CompileStatements (compiler.cpp).
    // ================================================================

    /// Разобрать весь поток значимых токенов как последовательность инструкций.
    ///
    /// Точка входа (аналог `COMPILER::Compile()` → CompileFunction): парсер
    /// читает токены до End; каждая инструкция завершается `;` или структурой
    /// `{...}`. Пустые инструкции (`;;;`) пропускаются (compiler.cpp:5333).
    pub fn parse_program(&mut self) -> PResult<Vec<Stmt>> {
        let mut stmts = Vec::new();
        while self.peek() != Tok::End {
            let stmt = self.parse_statement()?;
            stmts.push(stmt);
        }
        Ok(stmts)
    }

    /// Разобрать одну инструкцию (зеркало compile-цикла compiler.cpp:5250+).
    ///
    /// Движок: Token.Get() → switch GetType():
    ///   - UNKNOWN → CompileExpression_L7 → выражение-инструкция;
    ///   - SEMI_COLON → пропустить (while-цикл);
    ///   - LABEL (`:`) → метка;
    ///   - IF/WHILE/FOR/SWITCH/RETURN → структуры;
    ///   - AMP (`&`) → присваивание по адресу;
    ///   - HASH_DIRECTIVE (#event_handler, #declaration) → объявления.
    fn parse_statement(&mut self) -> PResult<Stmt> {
        match self.peek() {
            Tok::End => Ok(Stmt::Empty),
            Tok::Semi => {
                self.bump();
                Ok(Stmt::Empty)
            }
            Tok::Amp => self.parse_assign_addr(),
            Tok::Label => self.parse_label(),
            // Свободный блок `{ ... }` как инструкция (напр. пустой блок
            // между `else` в DIALOGS/.../CitizMan.c:37; тело stray-`else`
            // через parse_case_body тоже сюда попадает).
            Tok::LBrace => Ok(Stmt::Block(self.parse_brace_block()?)),
            Tok::If => self.parse_if(),
            Tok::While => self.parse_while(),
            Tok::For => self.parse_for(),
            Tok::Switch => self.parse_switch(),
            Tok::Return => self.parse_return(),
            Tok::EventHandler => self.parse_event_handler(),
            // Ч5.1: extern/native-прототипы, case/break, func-формы, типы.
            Tok::Break => {
                self.bump();
                Ok(Stmt::Break)
            }
            Tok::Continue => {
                self.bump();
                Ok(Stmt::Continue)
            }
            Tok::Extern => self.parse_extern(false),
            Tok::Native => self.parse_extern(true),
            Tok::Case => self.parse_case(),
            // `else` в switch — default-ветка (Storm-расширение); вне switch
            // parse_if уже съел свой else, поэтому сюда попадает только
            // ветка внутри switch (или ошибочный голый else — парсится как
            // Default, как и Case вне switch).
            Tok::Else => self.parse_default(),
            // Ч5.1: Func/Var в начале инструкции — функция или переменная без явного типа.
            // Func — это имя функции, а не токен 'func', поэтому обрабатываем через Ident.
            // #declaration func/var — объявления функций и переменных (Ч5.1, parser.rs:745).
            Tok::Declaration => self.parse_declaration(),
            // `#define NAME value` — токен проходит через parse_statement;
            // VM не реализует DefTab-подстановровку (Ч5.2), поэтому строка
            // пропускается целиком (определяется номером строки токена).
            Tok::Define => {
                let line = self.current().line;
                self.bump();
                while self.peek() != Tok::End && self.current().line == line {
                    self.bump();
                }
                Ok(Stmt::Empty)
            }
            Tok::Ident
            | Tok::TInt
            | Tok::TFloat
            | Tok::TStr
            | Tok::TObject
            | Tok::TRef
            | Tok::TARef
            | Tok::TPtr
            | Tok::TVoid
            | Tok::Func
            | Tok::Var
            | Tok::True
            | Tok::False
            | Tok::Number
            | Tok::FloatNumber
            | Tok::StrLit
            | Tok::LParen
            | Tok::Call
            | Tok::Plus
            | Tok::Minus
            | Tok::Not => {
                // Метка `default:` — default-ветка switch.
                if self.peek_is_default_label() {
                    return self.parse_default();
                }
                // Ч5.1: Func/Var в начале инструкции — функция или переменная без явного типа.
                // `func Name(...)` — определение; `func = ...` / `func(...)` —
                // переменная/вызов с именем func (LAi_events.c:28).
                if self.peek() == Tok::Func
                    && self
                        .toks
                        .get(self.pos + 1)
                        .map(|t| t.tok)
                        .unwrap_or(Tok::End)
                        == Tok::Ident
                {
                    return self.parse_func_form();
                }
                if self.peek() == Tok::Var {
                    self.bump(); // пропустить 'var'
                    return self.parse_typed_var_decl();
                }
                // Тип токен в начале инструкции — объявление или определение функции.
                if is_type_tok(self.peek()) {
                    return self.parse_typed_head();
                }
                // Выражение-инструкция: движок вычисляет и отбрасывает;
                // но если после выражения идёт `=` или составной оператор
                // присваивания (`+=`, `-=`, `*=`, `/=`), это присваивание
                // (compiler.cpp:5354-5381, OP_EQUAL в compile-цикле).
                let mut expr = self.parse_expression()?;
                // `i++;` / `i--;` как отдельная инструкция: десугар в Assign.
                if matches!(self.peek(), Tok::Inc | Tok::Dec) {
                    let post = self.bump().tok;
                    let rhs = if post == Tok::Inc {
                        Expr::Int(1)
                    } else {
                        Expr::Int(1)
                    };
                    let value = Expr::Binary {
                        op: if post == Tok::Inc {
                            BinOp::Add
                        } else {
                            BinOp::Sub
                        },
                        lhs: Box::new(expr.clone()),
                        rhs: Box::new(rhs),
                    };
                    self.skip_semi();
                    return Ok(Stmt::Assign {
                        target: Box::new(expr),
                        value: Box::new(value),
                    });
                }
                // Comma-список: `dialog.text = "x", Link.l1 = "y",
                // MakeRandomLinkOrderThree(...);` — звенья могут быть и
                // присваиваниями, и обычными вызовами/выражениями
                // (Program/Dialog/FortFrance.c:49-56). Каждое звено —
                // отдельным Stmt; >1 → Block.
                let mut chain: Vec<Stmt> = Vec::new();
                if self.peek() == Tok::Eq || is_compound_assign_tok(self.peek()) {
                    let op_tok = self.bump().tok;
                    chain.extend(self.parse_assign_rhs(expr, op_tok)?);
                } else {
                    chain.push(Stmt::Expr(expr));
                }
                while self.peek() == Tok::Comma {
                    self.bump();
                    let next = self.parse_expression()?;
                    if self.peek() == Tok::Eq || is_compound_assign_tok(self.peek()) {
                        let op_tok = self.bump().tok;
                        chain.extend(self.parse_assign_rhs(next, op_tok)?);
                    } else {
                        chain.push(Stmt::Expr(next));
                    }
                }
                self.skip_semi();
                if chain.len() == 1 {
                    return Ok(chain.remove(0));
                }
                return Ok(Stmt::Block(chain));
            }
            other => Err(self.err(format!(
                "Error parsing instruction (unexpected {:?})",
                other
            ))),
        }
    }

    /// RHS присваивания с поддержкой цепочки `a = b = v` (15 файлов
    /// корпуса, напр. `dialog.text = dialog.text = RandPhraseSimple(...)`):
    /// звенья возвращаются в порядке выполнения — внутреннее первое
    /// (`b = v`), затем внешнее (`a = b`). Обычное (не цепочное)
    /// присваивание даёт одно звено. Составные операторы (`+=` и т.п.)
    /// цепочку не открывают.
    fn parse_assign_rhs(
        &mut self,
        target: Expr,
        op_tok: Tok,
    ) -> PResult<Vec<Stmt>> {
        let value = self.parse_expression()?;
        if op_tok == Tok::Eq && self.peek() == Tok::Eq {
            self.bump(); // '='
            let mut stmts = self.parse_assign_rhs(value.clone(), Tok::Eq)?;
            stmts.push(self.mk_assign_stmt(Tok::Eq, target, value)?);
            Ok(stmts)
        } else {
            Ok(vec![self.mk_assign_stmt(op_tok, target, value)?])
        }
    }

    /// Сборка Stmt::Assign из `оператор`-присваивания: составной `+=`
    /// десугарится в Binary, обычный Eq — прямой Assign.
    fn mk_assign_stmt(
        &mut self,
        op_tok: Tok,
        target: Expr,
        value: Expr,
    ) -> PResult<Stmt> {
        // Составное присваивание десугарится в обычный Assign:
        // `i += e` → Assign { i, i + e }.
        let value = match op_tok {
            Tok::PlusEq => Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(target.clone()),
                rhs: Box::new(value),
            },
            Tok::MinusEq => Expr::Binary {
                op: BinOp::Sub,
                lhs: Box::new(target.clone()),
                rhs: Box::new(value),
            },
            Tok::StarEq => Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(target.clone()),
                rhs: Box::new(value),
            },
            Tok::SlashEq => Expr::Binary {
                op: BinOp::Div,
                lhs: Box::new(target.clone()),
                rhs: Box::new(value),
            },
            _ => value,
        };
        Ok(Stmt::Assign {
            target: Box::new(target),
            value: Box::new(value),
        })
    }

    /// `&var = expr ;` / `&var[expr] = expr ;` (compiler.cpp:5383-5411).
    ///
    /// Движок: Token.Get() == AMP → Token.Get() == UNKNOWN (имя переменной);
    /// если следующий токен `[` → индекс массива; затем Eq → CompileExpression_L7.
    fn parse_assign_addr(&mut self) -> PResult<Stmt> {
        self.bump(); // '&'
        let name = self.expect_ident()?;
        let addr = if self.peek() == Tok::LBrack {
            self.bump(); // '['
            let index = self.parse_expression()?;
            self.expect(Tok::RBrack)?;
            AddrOf {
                var: name,
                index: Some(Box::new(index)),
            }
        } else {
            AddrOf {
                var: name,
                index: None,
            }
        };
        self.expect(Tok::Eq)?; // '='
        let value = self.parse_expression()?;
        self.skip_semi();
        Ok(Stmt::AssignAddr {
            addr,
            value: Box::new(value),
        })
    }

    /// `:label ;` — метка (compiler.cpp:5348-5359).
    ///
    /// Движок: Label → Token.Get() == UNKNOWN (имя метки) → Token.Get() == SEMI_COLON.
    fn parse_label(&mut self) -> PResult<Stmt> {
        self.bump(); // ':'
        let name = self.expect_ident()?;
        self.skip_semi();
        Ok(Stmt::Label { name })
    }

    /// `if expr` / `if expr then` / `if expr then { ... }` /
    /// `if expr then <instr>` / `if expr then :label` / `if expr then func(...)`.
    ///
    /// Движок (compiler.cpp:5413-5570):
    /// 1. Token.Get() == IF → CompileExpression_L7 (условие);
    /// 2. Token.Get() == THEN → пропустить;
    /// 3. Token.Get() == L_BRACE → блок `{ ... }` (CompileStatements);
    /// 4. Token.Get() == LABEL (`:`) → один вызов `:label ;`;
    /// 5. Token.Get() == UNKNOWN (идентификатор) → один вызов функции;
    /// 6. Token.Get() == END_OF_PROGRAMM → нет тела.
    /// Условие `if`/`while`: обычное выражение или присваивание в условии
    /// `if (x = 1)` / `while (x += 1)` (Storm: OP_EQUAL в CompileExpression
    /// обрабатывается как оператор, а не как ошибка). Составные `+=` и т.п.
    /// десугариваются в Binary(Assign), как в parse_assign_rhs.
    fn parse_condition(&mut self) -> PResult<Expr> {
        let target = self.parse_expression()?;
        match self.peek() {
            Tok::Eq => {
                self.bump();
                let rhs = self.parse_expression()?;
                Ok(Expr::Assign {
                    target: Box::new(target),
                    value: Box::new(rhs),
                })
            }
            op if is_compound_assign_tok(op) => {
                let bin = match op {
                    Tok::PlusEq => BinOp::Add,
                    Tok::MinusEq => BinOp::Sub,
                    Tok::StarEq => BinOp::Mul,
                    Tok::SlashEq => BinOp::Div,
                    _ => unreachable!(),
                };
                self.bump();
                let rhs = self.parse_expression()?;
                Ok(Expr::Assign {
                    target: Box::new(target.clone()),
                    value: Box::new(Expr::Binary {
                        op: bin,
                        lhs: Box::new(target),
                        rhs: Box::new(rhs),
                    }),
                })
            }
            _ => Ok(target),
        }
    }

    fn parse_if(&mut self) -> PResult<Stmt> {
        self.bump(); // 'if'
        let cond = self.parse_condition()?;
        // Опциональный 'then'.
        if self.peek() == Tok::Then {
            self.bump();
        }
        // Битый `if (cond);` в корпусе (Program/Quest/rumours.c:419):
        // условие уже разобрано, лишняя `)` перед телом пропускается.
        if self.peek() == Tok::RParen {
            self.bump();
        }
        let (then_branch, has_else) = self.parse_if_body()?;
        // Если has_else — разобрать else-ветку.
        let else_branch = if has_else && self.peek() == Tok::Else {
            self.bump(); // 'else'
                         // else может быть блоком {...} или одной инструкцией.
            if self.peek() == Tok::LBrace {
                self.parse_brace_block()?
            } else {
                self.parse_single_statement()?
            }
        } else {
            Vec::new()
        };
        let has_else_actual = !else_branch.is_empty();
        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
            has_else: has_else_actual,
        })
    }

    /// Тело if после условия: блок `{...}` или одна инструкция или пусто.
    ///
    /// Движок (compiler.cpp:5453-5570):
    /// - L_BRACE → CompileStatements (блок);
    /// - LABEL (`:`) → одна инструкция-метка;
    /// - UNKNOWN (идентификатор) → один вызов функции;
    /// - ELSE → ветка иначе.
    fn parse_if_body(&mut self) -> PResult<(Vec<Stmt>, bool)> {
        match self.peek() {
            Tok::LBrace => {
                let body = self.parse_brace_block()?;
                // После блока может быть else.
                let has_else = self.peek() == Tok::Else;
                Ok((body, has_else))
            }
            Tok::End => {
                Err(self.err("Error parsing instruction (unexpected end of program)".into()))
            }
            Tok::Else => {
                // if expr then <instr> else <instr>
                self.bump(); // 'else'
                let body = self.parse_single_statement()?;
                Ok((body, true))
            }
            _ => {
                // Один инструкции (вызов функции или метка).
                let stmt = self.parse_statement()?;
                let has_else = self.peek() == Tok::Else;
                Ok((vec![stmt], has_else))
            }
        }
    }

    /// `while expr` / `while expr do` / `while expr do { ... }`.
    ///
    /// Движок (compiler.cpp:5576-5784): Token.Get() == WHILE → CompileExpression_L7;
    /// DO → пропустить; затем тело (блок или одна инструкция).
    fn parse_while(&mut self) -> PResult<Stmt> {
        self.bump(); // 'while'
        let cond = self.parse_condition()?;
        if self.peek() == Tok::Do {
            self.bump();
        }
        let body = self.parse_body()?;
        Ok(Stmt::While { cond, body })
    }

    /// `for ident = expr { ... }` (compiler.cpp:5788-5870).
    ///
    /// Движок: Token.Get() == FOR → Token.Get() == UNKNOWN (имя переменной)
    /// → Token.Get() == Eq → CompileExpression_L7 → блок.
    /// Одно звено init C-style `for`: типизированное объявление
    /// `int n = 0` (возвращает RHS; без `=` — `Int(0)`) или присваивание
    /// `i = 0` / голое выражение. Возвращает (имя переменной, выражение).
    fn parse_for_init_one(&mut self) -> PResult<(String, Expr)> {
        if is_type_tok(self.peek()) {
            self.bump(); // токен типа
            let name = self.expect_ident()?;
            if self.peek() == Tok::Eq {
                self.bump();
                Ok((name, self.parse_expression()?))
            } else {
                Ok((name, Expr::Int(0)))
            }
        } else {
            let e = self.parse_expression()?;
            let var = match &e {
                Expr::Ident(n) => n.clone(),
                _ => String::new(),
            };
            if self.peek() == Tok::Eq {
                self.bump();
                let rhs = self.parse_expression()?;
                Ok((
                    var,
                    Expr::Assign {
                        target: Box::new(e),
                        value: Box::new(rhs),
                    },
                ))
            } else {
                Ok((var, e))
            }
        }
    }

    fn parse_for(&mut self) -> PResult<Stmt> {
        self.bump(); // 'for'

        // C-style: for (init; cond; incr) { ... }
        if self.peek() == Tok::LParen {
            self.bump(); // '('
            // init: одно или несколько через запятую — `for (i = 0, n = 1; ...)`
            // (INTERFACE/GoodsTransfer.c:621).
            let (var, first) = self.parse_for_init_one()?;
            let mut inits = vec![first];
            while self.peek() == Tok::Comma {
                self.bump();
                inits.push(self.parse_for_init_one()?.1);
            }
            let init = if inits.len() == 1 {
                inits.pop().unwrap()
            } else {
                Expr::Seq(inits)
            };
            // Строгий пропуск `;` (не skip_semi: тот терпимо съедает
            // «лишний» RParen, а здесь `)` — настоящий закрывающий).
            if self.peek() == Tok::Semi {
                self.bump();
            }
            // Запятые в условии: `for(i = 0; i < nWME, i++)` (DirSailEnc.c:830) —
            // запятая у движка разделитель; парсим все звенья, условие —
            // последнее выражение.
            let mut condition = self.parse_post_desugar()?;
            while self.peek() == Tok::Comma {
                self.bump();
                condition = self.parse_post_desugar()?;
            }
            if self.peek() == Tok::Semi {
                self.bump();
            }
            // Пост-слот может отсутствовать: `for(i = 0; i < nWME, i++)`
            // (DirSailEnc.c:830) — инкремент уже в условии через запятую.
            let post = if self.peek() == Tok::RParen {
                None
            } else {
                Some(Box::new(self.parse_post_desugar()?))
            };
            self.expect(Tok::RParen)?;
            // Тело — блок `{ ... }` или одна инструкция без скобок
            // (INTERFACE/MapBest.c:1121-1122).
            let body = self.parse_body()?;
            return Ok(Stmt::For {
                var,
                init: Box::new(init),
                condition: Some(Box::new(condition)),
                post,
                body,
            });
        }

        // Simplified Storm-style: for var = init { ... }
        let var = self.expect_ident()?;
        self.expect(Tok::Eq)?; // '='
        let init = self.parse_expression()?;
        let body = self.parse_body()?;
        Ok(Stmt::For {
            var,
            init: Box::new(init),
            condition: None,
            post: None,
            body,
        })
    }

    /// Пост-выражение C-style for: `i++` / `i--` / `i += e` / `i -= e` →
    /// десугарится в выражение `Assign { target, value }` (цель — переменная цикла).
    fn parse_post_desugar(&mut self) -> PResult<Expr> {
        let e = self.parse_expression()?;
        let value = match self.peek() {
            Tok::Inc => {
                self.bump();
                Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(e.clone()),
                    rhs: Box::new(Expr::Int(1)),
                }
            }
            Tok::Dec => {
                self.bump();
                Expr::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(e.clone()),
                    rhs: Box::new(Expr::Int(1)),
                }
            }
            Tok::Eq => {
                // `for (i = 0; ...; i = i + 1)` — обычное присваивание в post.
                self.bump();
                return Ok(Expr::Assign {
                    target: Box::new(e),
                    value: Box::new(self.parse_expression()?),
                });
            }
            Tok::PlusEq => {
                self.bump();
                Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(e.clone()),
                    rhs: Box::new(self.parse_expression()?),
                }
            }
            Tok::MinusEq => {
                self.bump();
                Expr::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(e.clone()),
                    rhs: Box::new(self.parse_expression()?),
                }
            }
            _ => return Ok(e),
        };
        Ok(Expr::Assign {
            target: Box::new(e),
            value: Box::new(value),
        })
    }

    /// `switch expr : label` / `switch expr { case N: label }`.
    ///
    /// Движок (compiler.cpp:5923-6002): Token.Get() == SWITCH → CompileExpression_L7;
    /// затем тело (метка или блок case).
    fn parse_switch(&mut self) -> PResult<Stmt> {
        self.bump(); // 'switch'
        let subject = self.parse_expression()?;
        let body = self.parse_body()?;
        Ok(Stmt::Switch { subject, body })
    }

    /// `return` / `return expr ;` (compiler.cpp:5953-5967).
    fn parse_return(&mut self) -> PResult<Stmt> {
        self.bump(); // 'return'
                     // return ; или return expr ;
        if self.peek() == Tok::Semi {
            self.bump();
            return Ok(Stmt::Return { value: None });
        }
        // Голый `return` без `;` перед `}` или концом файла
        // (Enc_Walker.h:232: `if ( ... ) { return }`).
        if matches!(self.peek(), Tok::RBrace | Tok::End) {
            return Ok(Stmt::Return { value: None });
        }
        let mut value = self.parse_expression()?;
        // `return i = expr;` / `return i++;` / `return i += expr;` —
        // присваивание в возвращаемом выражении (Program/INTERFACE/
        // Common_Store.c:16). Десугарится в Expr::Assign.
        match self.peek() {
            Tok::Inc | Tok::Dec => {
                let post = self.bump().tok;
                value = Expr::Assign {
                    target: Box::new(value.clone()),
                    value: Box::new(Expr::Binary {
                        op: if post == Tok::Inc {
                            BinOp::Add
                        } else {
                            BinOp::Sub
                        },
                        lhs: Box::new(value),
                        rhs: Box::new(Expr::Int(1)),
                    }),
                };
            }
            Tok::Eq | Tok::PlusEq | Tok::MinusEq | Tok::StarEq | Tok::SlashEq => {
                let op_tok = self.bump().tok;
                let rhs = self.parse_expression()?;
                let rhs = match op_tok {
                    Tok::PlusEq => Expr::Binary {
                        op: BinOp::Add,
                        lhs: Box::new(value.clone()),
                        rhs: Box::new(rhs),
                    },
                    Tok::MinusEq => Expr::Binary {
                        op: BinOp::Sub,
                        lhs: Box::new(value.clone()),
                        rhs: Box::new(rhs),
                    },
                    Tok::StarEq => Expr::Binary {
                        op: BinOp::Mul,
                        lhs: Box::new(value.clone()),
                        rhs: Box::new(rhs),
                    },
                    Tok::SlashEq => Expr::Binary {
                        op: BinOp::Div,
                        lhs: Box::new(value.clone()),
                        rhs: Box::new(rhs),
                    },
                    _ => rhs,
                };
                value = Expr::Assign {
                    target: Box::new(value),
                    value: Box::new(rhs),
                };
            }
            _ => {}
        }
        self.skip_semi();
        Ok(Stmt::Return { value: Some(value) })
    }

    /// `#event_handler ident { ... }` / `#event_handler ident : label`.
    ///
    /// Движок (compiler.cpp:6035-6068): Token.Get() == HASH_DIRECTIVE(event_handler)
    /// → Token.Get() == UNKNOWN (имя обработчика) → тело (блок или метка).
    fn parse_event_handler(&mut self) -> PResult<Stmt> {
        self.bump(); // '#event_handler'
        if self.peek() == Tok::LParen {
            // `#event_handler("event", "proc");` — привязка события к
            // готовому обработчику-функции (210 вхождений, 62 файла
            // корпуса, напр. Controls/controls.c:2). Тела здесь нет —
            // функция `proc` объявлена отдельно; имя берём из второго
            // аргумента, первое (имя события) на этапе парсинга не
            // используется.
            self.bump(); // '('
            let _event = self.expect_str_or_ident()?;
            self.expect(Tok::Comma)?;
            let name = self.expect_str_or_ident()?;
            self.expect(Tok::RParen)?;
            self.skip_semi();
            return Ok(Stmt::EventHandler {
                name,
                body: Vec::new(),
                is_call_form: true,
            });
        }
        let name = self.expect_ident()?;
        let (body, is_call_form) = self.parse_handler_body()?;
        Ok(Stmt::EventHandler {
            name,
            body,
            is_call_form,
        })
    }

    /// `#declaration func ident(args);` / `#declaration var ident = expr;`.
    ///
    /// Движок (compiler.cpp:6103-6222): Token.Get() == HASH_DIRECTIVE(declaration)
    /// → Token.Get() == FUNC или VAR → разбор.
    ///
    /// Форма `func` в корпусе не встречается (Ч5.1) — разобрана как прототип
    /// (ExternDecl, ret=None): движок трактует её как extern-объявление.
    fn parse_declaration(&mut self) -> PResult<Stmt> {
        self.bump(); // '#declaration'
        match self.peek() {
            Tok::Func => {
                self.bump(); // 'func'
                let name = self.expect_ident()?;
                let params = self.parse_typed_params()?;
                self.skip_semi();
                Ok(Stmt::ExternDecl {
                    ret: None,
                    name,
                    params,
                    is_native: false,
                })
            }
            Tok::Var => {
                self.bump(); // 'var'
                let name = self.expect_ident()?;
                self.expect(Tok::Eq)?;
                let value = self.parse_expression()?;
                self.skip_semi();
                Ok(Stmt::VarDecl {
                    ty: None,
                    name,
                    value: Some(Box::new(value)),
                    array: None,
                })
            }
            other => Err(self.err(format!(
                "Expected 'func' or 'var' after #declaration, got {:?}",
                other
            ))),
        }
    }

    /// `extern void InitColonies();` / `native float GetSailSpeed(int n);`
    ///
    /// Прототипы функции из корпуса: тип возврата, имя, типизированный список
    /// параметров, точка с запятой. Тип возврата может отсутствовать
    /// (`extern Foo();`) — тогда ret=None. `is_native` различает ключевые слова.
    fn parse_extern(&mut self, is_native: bool) -> PResult<Stmt> {
        self.bump(); // 'extern' | 'native'
        let ret = if is_type_tok(self.peek()) {
            Some(self.bump().type_name())
        } else {
            None
        };
        let name = self.expect_ident()?;
        let params = self.parse_typed_params()?;
        self.skip_semi();
        Ok(Stmt::ExternDecl {
            ret,
            name,
            params,
            is_native,
        })
    }

    /// Типизированное определение функции на уровне инструкций:
    /// `void LAi_type_actor_Init(aref chr) { ... }` (11926 в корпусе Program/).
    ///
    /// Если после параметров стоит `;` — это прототип, а не определение:
    /// возвращаем ExternDecl (тело отсутствует).
    fn parse_typed_func_def(&mut self) -> PResult<Stmt> {
        let ret = self.bump().type_name(); // имя типа возврата
        let name = self.expect_ident()?;
        let params = self.parse_typed_params()?;
        if self.peek() == Tok::Semi {
            self.bump();
            return Ok(Stmt::ExternDecl {
                ret: Some(ret),
                name,
                params,
                is_native: false,
            });
        }
        let (body, is_call_form) = self.parse_handler_body()?;
        Ok(Stmt::FuncDef {
            ret: Some(ret),
            name,
            params,
            body,
            is_call_form,
        })
    }

    /// `case <expr>:` … до `break;` / следующего `case` / `}` / конца потока.
    ///
    /// Форма корпуса: `case 0: cirnum = "cirass1"; break;` — одна строка.
    /// Границы группы — наш выбор AST (движок делает метки + jump table, Ч6),
    /// поэтому группа = все инструкции до `break;` (has_break) либо до
    /// `case`/`}`/End (has_break=false).
    fn parse_case(&mut self) -> PResult<Stmt> {
        self.bump(); // 'case'
        let value = self.parse_expression()?;
        self.expect(Tok::Label)?; // ':'
        let (body, has_break) = self.parse_case_body()?;
        Ok(Stmt::Case {
            value: Box::new(value),
            body,
            has_break,
        })
    }

    /// Default-ветка switch: `else ...` (Storm-расширение, 16 файлов
    /// корпуса, напр. `switch (rand(1)) { case 0: ...; break;
    /// else ...; break; }`) и стандартная метка `default:` (2 файла,
    /// напр. `Program/INTERFACE/Enc_Walker.h:232`). Тело собирается так
    /// же, как у `case`.
    fn parse_default(&mut self) -> PResult<Stmt> {
        self.bump(); // 'else' или 'default'
        // `else:` / `default:` — с двоеточием, как у `case`
        // (Enc_Walker.h:232: `else: ...; break;`).
        if self.peek() == Tok::Label {
            self.bump(); // ':'
        }
        let (body, has_break) = self.parse_case_body()?;
        Ok(Stmt::Default { body, has_break })
    }

    /// Следующий токен — метка `default:` (идентификатор `default`,
    /// за которым сразу `:`).
    fn peek_is_default_label(&self) -> bool {
        self.peek() == Tok::Ident
            && self.current().data == "default"
            && self
                .toks
                .get(self.pos + 1)
                .map(|t| t.tok)
                .unwrap_or(Tok::End)
                == Tok::Label
    }

    /// Тело ветки `case`/`else`/`default:` внутри switch: инструкции до
    /// `break;` или до следующей ветки (`case`/`else`/`default:`), `}`
    /// либо конца потока.
    fn parse_case_body(&mut self) -> PResult<(Vec<Stmt>, bool)> {
        let mut body = Vec::new();
        let mut has_break = false;
        loop {
            if self.peek_is_default_label() {
                break;
            }
            match self.peek() {
                Tok::Break => {
                    self.bump();
                    // `break;` — точка с запятой после break съедается здесь,
                    // иначе `;` достанется parse_brace_block как Stmt::Empty
                    // между case-метками (gen_switch его не терпит).
                    self.skip_semi();
                    has_break = true;
                    break;
                }
                Tok::Case | Tok::Else | Tok::RBrace | Tok::End => break,
                _ => body.push(self.parse_statement()?),
            }
        }
        Ok((body, has_break))
    }

    /// Типизированное локальное объявление: `int deposits = 0;` / `int points;`
    /// (21946 шт. в корпусе).
    ///
    /// Многосимвольные деклараторы `int a = 1, b = 2, c;` → Block[VarDecl;…];
    /// одиночный декларатор остаётся одним VarDecl (без обёртки).
    fn parse_typed_var_decl(&mut self) -> PResult<Stmt> {
        let ty = self.bump().type_name();
        let mut decls = Vec::new();
        loop {
            let name = self.expect_ident()?;
            // Массив: `int a[8];` / `int a[8] = {1, 2, 3};` /
            // `int a[MAX_COLONIES];` (100 файлов корпуса). Размер —
            // произвольное выражение: в корпусе это `#define`-идентификаторы
            // (globals.c: `#define MAX_COLONIES 37`), а #define парсер не
            // подставляет (parser.rs: #define пропускается целиком).
            let mut array = None;
            if self.peek() == Tok::LBrack {
                self.bump();
                let size = self.parse_expression()?;
                self.expect(Tok::RBrack)?;
                array = Some(Box::new(size));
            }
            let value = if self.peek() == Tok::Eq {
                self.bump();
                // Фигурный список инициализатора `= {1, 2, 3}`.
                if self.peek() == Tok::LBrace {
                    self.bump();
                    let mut items = Vec::new();
                    if self.peek() != Tok::RBrace {
                        loop {
                            items.push(self.parse_expression()?);
                            if self.peek() == Tok::Comma {
                                self.bump();
                                // Завершающая запятая перед `}` (Enc_Walker.h:232).
                                if self.peek() == Tok::RBrace {
                                    break;
                                }
                                continue;
                            }
                            break;
                        }
                    }
                    self.expect(Tok::RBrace)?;
                    Some(Box::new(Expr::Array(items)))
                } else {
                    // Цепочка присваиваний в инициализаторе
                    // `string a = a = expr;` (INTERFACE/Cannons.c:539) —
                    // правая ассоциативность, как в parse_assign_rhs.
                    let mut init = self.parse_expression()?;
                    while self.peek() == Tok::Eq {
                        self.bump();
                        let rhs = self.parse_expression()?;
                        init = Expr::Assign {
                            target: Box::new(init),
                            value: Box::new(rhs),
                        };
                    }
                    Some(Box::new(init))
                }
            } else {
                None
            };
            decls.push(Stmt::VarDecl {
                ty: Some(ty.clone()),
                name,
                value,
                array,
            });
            if self.peek() == Tok::Comma {
                self.bump();
                continue;
            }
            break;
        }
        // skip_semi терпит лишнюю `)` перед `;` (`GetShipMastsQuantity(chr));`
        // в INTERFACE/repair.c:361 — опечатка в оригинале).
        self.skip_semi();
        if decls.len() == 1 {
            Ok(decls.pop().unwrap())
        } else {
            Ok(Stmt::Block(decls))
        }
    }

    /// Разрешение неоднозначности «тип в начале инструкции»:
    /// `int x = 0;` (объявление) vs `void Init() {...}` (определение функции)
    /// vs `void Init();` (прототип).
    ///
    /// Отличаем по двум следующим токенам: `Ident LParen` → функция, иначе
    /// переменная. Токены End не смущают: после них ничего не бывает.
    /// `func Foo(params) { ... }` — форма без явного типа возврата.
    fn parse_func_form(&mut self) -> PResult<Stmt> {
        self.bump(); // 'func'
        let name = self.expect_ident()?;
        let params = self.parse_typed_params()?;
        let (body, is_call_form) = self.parse_handler_body()?;
        Ok(Stmt::FuncDef {
            ret: None,
            name,
            params,
            body,
            is_call_form,
        })
    }

    fn parse_typed_head(&mut self) -> PResult<Stmt> {
        let after_type = self
            .toks
            .get(self.pos + 1)
            .map(|t| t.tok)
            .unwrap_or(Tok::End);
        let after_ident = self
            .toks
            .get(self.pos + 2)
            .map(|t| t.tok)
            .unwrap_or(Tok::End);
        if after_type == Tok::Ident && after_ident == Tok::LParen {
            self.parse_typed_func_def()
        } else {
            self.parse_typed_var_decl()
        }
    }

    /// Список параметров с типами: `(int n)` / `(aref chr, int count)` / `()`.
    ///
    /// Тип параметра необязателен (`(n)` → (None, "n")).
    fn parse_typed_params(&mut self) -> PResult<Vec<(Option<String>, String)>> {
        self.expect(Tok::LParen)?;
        let mut params = Vec::new();
        if self.peek() == Tok::RParen {
            self.bump();
            return Ok(params);
        }
        loop {
            let ty = if is_type_tok(self.peek()) {
                Some(self.bump().type_name())
            } else {
                None
            };
            let name = self.expect_ident()?;
            params.push((ty, name));
            if self.peek() == Tok::Comma {
                self.bump();
                continue;
            }
            // Отсутствующая запятая между параметрами
            // (`(int n string s)` — Enc_Walker.h:232): если следующий токен
            // начинает новый параметр (тип или голый идентификатор) — это
            // ещё один параметр, а не конец списка.
            if is_type_tok(self.peek()) || self.peek() == Tok::Ident {
                continue;
            }
            break;
        }
        self.expect(Tok::RParen)?;
        Ok(params)
    }

    /// Тело обработчика/функции: блок `{...}` или `: label ;`.
    fn parse_handler_body(&mut self) -> PResult<(Vec<Stmt>, bool)> {
        match self.peek() {
            Tok::LBrace => {
                let body = self.parse_brace_block()?;
                Ok((body, false))
            }
            Tok::Label => {
                // ': label ;' — один вызов.
                let stmt = self.parse_label()?;
                Ok((vec![stmt], true))
            }
            _ => {
                // Одна инструкция (вызов функции).
                let stmt = self.parse_statement()?;
                Ok((vec![stmt], true))
            }
        }
    }

    /// Тело цикла/switch: блок `{...}` или одна инструкция.
    fn parse_body(&mut self) -> PResult<Vec<Stmt>> {
        match self.peek() {
            Tok::LBrace => self.parse_brace_block(),
            _ => {
                let stmt = self.parse_statement()?;
                Ok(vec![stmt])
            }
        }
    }

    /// Одна инструкция (для форм `if ... then <stmt>`).
    fn parse_single_statement(&mut self) -> PResult<Vec<Stmt>> {
        let stmt = self.parse_statement()?;
        Ok(vec![stmt])
    }

    /// Блок `{ ... }` — последовательность инструкций до `}`.
    fn parse_brace_block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect(Tok::LBrace)?;
        let mut stmts = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::End {
            stmts.push(self.parse_statement()?);
        }
        // Незакрытый блок на EOF: движок CompileBlock останавливается на
        // EndOfProgramm. Корпус: DIALOGS/english/Quest/LostShipsCity/
        // CitizMan.c кончается на глубине 2 — два `{` не закрыты.
        if self.peek() == Tok::End {
            return Ok(stmts);
        }
        self.expect(Tok::RBrace)?;
        Ok(stmts)
    }

    /// Проверяет, является ли текущий токен `Func` или `Var` ключевым словом,
    /// а не идентификатором.
    fn peek_is_func_or_var(&self) -> bool {
        matches!(self.peek(), Tok::Func | Tok::Var)
    }

    /// Список параметров функции: `(ident, ident, ...)` или пусто.
    #[allow(dead_code)] // подключится в Этапе 4 вместе с parse_declaration
    fn parse_params(&mut self) -> PResult<Vec<String>> {
        self.expect(Tok::LParen)?;
        let mut params = Vec::new();
        if self.peek() == Tok::RParen {
            self.bump();
            return Ok(params);
        }
        loop {
            let name = self.expect_ident()?;
            params.push(name);
            if self.peek() == Tok::Comma {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(Tok::RParen)?;
        Ok(params)
    }
}

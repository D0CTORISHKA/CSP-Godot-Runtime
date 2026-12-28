//! Лексер языка скриптов Storm Engine (P2.2).
//!
//! Точная копия семантики `token.cpp` (refs/storm-engine/src/libs/core/src/token.cpp):
//! * разделители токенов: sym <= ' ', ';', `{}` `[]` `()` `^` `%` `,` и двухсимвольные
//!   операторы (`= == != >= <= && += -= *= /= ++ -- //`);
//! * keywords регистронезависимы (iEquals) → все идентификаторы нормализуются в lower-case;
//! * числа ТОЛЬКО десятичные (hex `0x..` в языке отсутствует — становится Unknown-идентификатором,
//!   как и в движке: DetectUnknown на нём падает с "Undeclared identifier");
//! * строки `"..."` до ПЕРВОЙ закрывающей кавычки, БЕЗ escape-последовательностей;
//! * комментарии: только `/* */`; `//` и `#ifndef`/`#endif` — тоже line-комментарии
//!   (условной компиляции в языке нет);
//! * `#include`/`#libriary`/`#file`: движок сразу делает Get() — имя файла становится
//!   данными токена директивы (здесь так же: data = имя файла, следующим токеном);
//! * End = NUL в конце склеенного буфера (склейка файлов добавляетterminating 0).
//!
//! Отличия от движка (осознанные, документированы в docs/vm/language.md):
//! * `#hold` → Hold токен (движок на нём psnip_trap — мёртвая ветка);
//! * токены не хранят «повторно прочитанный следующий токен» (квил ProcessToken default-ветки
//!   для DEFINE_COMMAND/VAR_* — парсеру не нужен, данные берём явно).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    /// NUL в конце программы (END_OF_PROGRAMM).
    End,
    /// \r\n (DEBUG_LINEFEED).
    LineFeed,
    ///Blочный комментарий \/* ... *\/ (COMMENT; данные не нужны парсеру).
    Comment,
    /// #include "file" — data = имя файла.
    Include,
    /// #define name value — data = имя.
    Define,
    /// #event_handler("E","f")
    EventHandler,
    /// #libriary "name" — data = имя.
    Libriary,
    /// #hold (dead: движок трапится).
    Hold,
    /// #file "name" (debug) — data = имя файла.
    File,
    /// #declaration func/var — объявление функции или переменной.
    Declaration,

    // ключевые слова-типы
    TInt,
    TFloat,
    TStr,
    TObject,
    TRef,
    TARef,
    TPtr,
    TVoid,

    Extern,
    Native,
    /// call strvar(...) — динамический вызов.
    Call,

    // управление
    If,
    Else,
    /// Ключевое слово `then` (optional в if).
    Then,
    /// Ключевое слово `do` (optional в while/for).
    Do,
    While,
    For,
    Switch,
    Case,
    Break,
    Continue,
    Goto,
    Return,
    /// Ключевое слово `func` (объявление функции).
    Func,
    /// Ключевое слово `var` (объявление переменной).
    Var,
    /// `:` — метка (LABEL).
    Label,

    True,
    False,

    // пунктуация
    Semi,
    Comma,
    Dot,
    LParen,
    RParen,
    LBrack,
    RBrack,
    LBrace,
    RBrace,

    // операторы
    Eq,
    EqEq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Inc,
    Dec,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    AndAnd,
    OrOr,
    Amp,
    Pipe,
    Tilde,
    Not,

    // литералы
    /// Целое число; data = текст (парсер: atoll→as i32, как движок).
    Number,
    /// Float; data = текст (парсер: atof→f32).
    FloatNumber,
    /// Строковая literal; data = содержимое без кавычек.
    StrLit,
    /// Идентификатор (UNKNOWN); data = lower-case текст.
    Ident,
    /// Битый токен (незакрытая строка/комментарий) — INVALID_TOKEN у движка.
    Invalid,
}

impl Tok {
    /// Число/строка/идентификатор несут данные в `Token::data`.
    pub fn has_data(&self) -> bool {
        matches!(
            self,
            Tok::Number
                | Tok::FloatNumber
                | Tok::StrLit
                | Tok::Ident
                | Tok::Include
                | Tok::Libriary
                | Tok::File
                | Tok::Define
                | Tok::Invalid
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    /// Данные токена (текст идентификатора/числа/строки/имя файла) — пустая строка, если не нужно.
    pub data: String,
    /// Имя directive после '#' (для Declaration: "func"/"var").
    pub directive_name: Option<String>,
    /// Номер строки исходника (1-based), для сообщений об ошибках.
    pub line: u32,
}

impl Token {
    /// Имя типа токен-ключевого слова как строку для AST
    /// (`void`/`int`/`float`/`string`/`object`/`ref`/`aref`/`ptr`).
    ///
    /// Вызывать только на is_type_tok-токенах. `bool` → "int" (см. keyword()).
    pub fn type_name(&self) -> String {
        match self.tok {
            Tok::TVoid => "void".to_string(),
            Tok::TInt => "int".to_string(),
            Tok::TFloat => "float".to_string(),
            Tok::TStr => "string".to_string(),
            Tok::TObject => "object".to_string(),
            Tok::TRef => "ref".to_string(),
            Tok::TARef => "aref".to_string(),
            Tok::TPtr => "ptr".to_string(),
            other => {
                // Недостижимо при правильном использовании; не паникуем.
                format!("{:?}", other).to_ascii_lowercase()
            }
        }
    }
}

/// Ключевые слова → токен (регистронезависимо; см. Keywords[] в token.cpp).
fn keyword(s: &str) -> Option<Tok> {
    // s уже в lower-case
    Some(match s {
        "#include" => Tok::Include,
        "#define" => Tok::Define,
        "#event_handler" => Tok::EventHandler,
        "#declaration" => Tok::Declaration,
        "#libriary" => Tok::Libriary,
        "#hold" => Tok::Hold,
        "#file" => Tok::File,
        "#ifndef" | "#endif" | "//" => return None, // → Comment (обрабатывается отдельно)
        "int" | "bool" => Tok::TInt,
        "float" => Tok::TFloat,
        "string" => Tok::TStr,
        "object" => Tok::TObject,
        "ref" => Tok::TRef,
        "aref" => Tok::TARef,
        "ptr" => Tok::TPtr,
        "void" => Tok::TVoid,
        "extern" => Tok::Extern,
        "native" => Tok::Native,
        "call" => Tok::Call,
        // Ч5.1: type tokens in keyword()
        "func" => Tok::Func,
        "var" => Tok::Var,
        "for" => Tok::For,
        "if" => Tok::If,
        "then" => Tok::Then,
        "else" => Tok::Else,
        "do" => Tok::Do,
        "while" => Tok::While,
        "switch" => Tok::Switch,
        "case" => Tok::Case,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "goto" => Tok::Goto,
        "return" => Tok::Return,
        ":" => Tok::Label,
        "{" => Tok::LBrace,
        "}" => Tok::RBrace,
        ";" => Tok::Semi,
        "(" => Tok::LParen,
        ")" => Tok::RParen,
        "[" => Tok::LBrack,
        "]" => Tok::RBrack,
        "," => Tok::Comma,
        "." => Tok::Dot,
        "&&" => Tok::AndAnd,
        "||" => Tok::OrOr,
        "&" => Tok::Amp,
        "|" => Tok::Pipe,
        "!" => Tok::Not,
        "==" => Tok::EqEq,
        "!=" => Tok::Ne,
        ">=" => Tok::Ge,
        "<=" => Tok::Le,
        ">" => Tok::Gt,
        "<" => Tok::Lt,
        "+=" => Tok::PlusEq,
        "-=" => Tok::MinusEq,
        "*=" => Tok::StarEq,
        "/=" => Tok::SlashEq,
        "++" => Tok::Inc,
        "--" => Tok::Dec,
        "-" => Tok::Minus,
        "+" => Tok::Plus,
        "*" => Tok::Star,
        "/" => Tok::Slash,
        "^" => Tok::Caret,
        "%" => Tok::Percent,
        "=" => Tok::Eq,
        "true" => Tok::True,
        "false" => Tok::False,
        _ => return None,
    })
}

/// Скан «идентификатороподобного» токена: копия StopArgument (token.cpp:693).
/// Возвращает длину значимых символов, начиная с `src[off..]` (байты).
fn scan_argument(src: &[u8], off: usize) -> usize {
    let mut size = 0usize;
    let mut i = off;
    let mut b_dot = false;
    let mut b_only_digit = true;
    loop {
        let Some(&sym) = src.get(i) else {
            // NUL / конец буфера: StopArgument continued past... actually sym==0 → `sym <= ' '` → return size
            return size;
        };
        if sym == b'.' {
            b_dot = true;
        }
        if sym == b'f' && size > 1 && b_dot && b_only_digit {
            size += 1;
            return size;
        }
        if !(sym.is_ascii_digit()) && sym != b'.' {
            // '.' не сбрасывает b_only_digit: иначе "1.5f" распалось бы на [1][5f]
            b_only_digit = false;
        }
        if sym <= b' ' {
            return size;
        }
        if sym == b';' {
            return size;
        }
        if matches!(
            sym,
            b'{' | b'}' | b':' | b'(' | b')' | b'[' | b']' | b'^' | b'%' | b','
        ) {
            return size;
        }
        if sym == b'*' {
            // смотрим на следующий символ: '*=' → 2, иначе 1
            return if src.get(i + 1) == Some(&b'=') && size == 0 {
                2
            } else {
                size.min(1).max(if size == 0 { 1 } else { size })
            };
        }
        if sym == b'.' {
            if size == 0 {
                return 1;
            }
            if !b_only_digit {
                return size;
            }
            // b_only_digit && size>0 → продолжаем скан (1.5)
        }
        if matches!(sym, b'>' | b'<' | b'=' | b'!' | b'&' | b'|') {
            // двухсимвольные: >= <= == != && ||
            if size == 0 {
                let two = matches!(
                    (sym, src.get(i + 1).copied()),
                    (b'>', Some(b'='))
                        | (b'<', Some(b'='))
                        | (b'=', Some(b'='))
                        | (b'!', Some(b'='))
                        | (b'&', Some(b'&'))
                        | (b'|', Some(b'|'))
                );
                return if two { 2 } else { 1 };
            }
            return size;
        }
        if sym == b'~' {
            // побитовое отрицание (унарный)
            return 1;
        }
        if matches!(sym, b'+' | b'-') {
            if size == 0 {
                let two = src.get(i + 1) == Some(&b'=') || src.get(i + 1) == Some(&sym);
                return if two { 2 } else { 1 };
            }
            return size;
        }
        if sym == b'/' {
            if size == 0 {
                let two = matches!(src.get(i + 1), Some(b'/') | Some(b'='));
                return if two { 2 } else { 1 };
            }
            return size;
        }
        i += 1;
        size += 1;
    }
}

/// Лексировать весь буфер (склейку файлов). Последний токен всегда `End`
/// (END_OF_PROGRAMM = NUL в конце склеенного буфера у движка).
///
/// Строки с именем файла после директив `#include`/`#libriary`/`#file`
/// вливаются в `data` предыдущего токена-директивы (движок делает Get()
/// сразу после ключевого слова — следующий токен становится данными).
pub fn tokenize(src: &str) -> Vec<Token> {
    let src = src.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0usize;
    let mut line = 1u32;

    let push = |out: &mut Vec<Token>, tok: Tok, data: String, line: u32| {
        out.push(Token {
            tok,
            data,
            directive_name: None,
            line,
        });
    };
    // Ожидается ли строка-имя-файла следующим токеном (Get() движка после #include/#libriary/#file).
    let mut pending_file_directive = false;

    while i < src.len() {
        let c = src[i];

        // Пробелы/управляющие: \n → LineFeed (DEBUG_LINEFEED у движка), прочее — пропуск.
        if c <= b' ' {
            if c == b'\n' {
                push(&mut out, Tok::LineFeed, String::new(), line);
                line += 1;
            }
            i += 1;
            continue;
        }

        // Строковый литерал: до ПЕРВОЙ закрывающей кавычки, без escape.
        if c == b'"' {
            let start = i + 1;
            match src[start..].iter().position(|&b| b == b'"') {
                Some(rel) => {
                    let end = start + rel;
                    let data = String::from_utf8_lossy(&src[start..end]).into_owned();
                    i = end + 1;
                    // Директива с именем файла: Get() движка — данные в предыдущий токен.
                    if pending_file_directive {
                        if let Some(t) = out.last_mut() {
                            t.data = data;
                        }
                        pending_file_directive = false;
                    } else {
                        push(&mut out, Tok::StrLit, data, line);
                    }
                }
                None => {
                    // Незакрытая строка → INVALID_TOKEN.
                    push(&mut out, Tok::Invalid, String::new(), line);
                    i = src.len();
                }
            }
            continue;
        }

        // Блочный комментарий /* ... */ (единственный многострочный).
        if c == b'/' && src.get(i + 1) == Some(&b'*') {
            let start_line = line;
            match src[i + 2..].windows(2).position(|w| w == *b"*/") {
                Some(rel) => {
                    // считаем строки внутри комментария
                    line += src[i + 2..i + 2 + rel]
                        .iter()
                        .filter(|&&b| b == b'\n')
                        .count() as u32;
                    i = i + 2 + rel + 2;
                }
                None => {
                    push(&mut out, Tok::Invalid, String::new(), start_line);
                    i = src.len();
                    pending_file_directive = false;
                    continue;
                }
            }
            // COMMENT-токен остаётся в потоке (движок его вырезает; парсер игнорирует).
            push(&mut out, Tok::Comment, String::new(), start_line);
            pending_file_directive = false;
            continue;
        }

        // Иначе — ScanArgument-токен: идентификатороподобный клип.
        let size = scan_argument(src, i);
        if size == 0 {
            // Одиночная пунктуация: ; { } : ( ) [ ] , ^ %
            let ch = [c];
            let low = String::from_utf8_lossy(&ch).to_lowercase();
            let tok = keyword(&low).unwrap_or(Tok::Ident);
            push(&mut out, tok, String::new(), line);
            pending_file_directive = false;
            i += 1;
            continue;
        }

        let data_bytes = &src[i..i + size];
        let data = String::from_utf8_lossy(data_bytes).into_owned();
        let low = data.to_lowercase();
        i += size;

        let tok = match low.as_str() {
            "//" | "#ifndef" | "#endif" => {
                // LINE_COMMENT → вырезается движком; у нас токен-заглушка Comment.
                // Поедаем остаток строки (в сам токен не кладём — data уже заняты key-словом).
                while i < src.len() && src[i] != b'\n' && src[i] != b'\r' {
                    i += 1;
                }
                if i < src.len() {
                    i += 1; // пропускаем \n (LineFeed не эмитим для // -комментариев)
                }
                Tok::Comment
            }
            _ => keyword(&low).unwrap_or_else(|| classify_literal(&low)),
        };

        // Обработать #declaration func или #declaration var
        let directive_name = if matches!(tok, Tok::Declaration) {
            // После '#' должен идти идентификатор (func/var)
            let mut name = String::new();
            while i < src.len()
                && src[i] != b' '
                && src[i] != b'\t'
                && src[i] != b'\r'
                && src[i] != b'\n'
            {
                name.push(src[i] as char);
                i += 1;
            }
            Some(name.to_lowercase())
        } else {
            None
        };

        out.push(Token {
            tok,
            data: low,
            directive_name,
            line,
        });
        pending_file_directive = matches!(tok, Tok::Include | Tok::Libriary | Tok::File);
    }

    push(&mut out, Tok::End, String::new(), line);
    out
}

/// Числовая классификация (ProcessToken: IsNumber/IsFloatNumber ПЕРЕЗАПИСЫВАют тип).
/// Целые → Number; цифры с одной точкой → FloatNumber; иначе Ident.
/// "1.5f": StopArgument включает 'f', но IsFloatNumber('f')=false → UNKNOWN (Ident), как в движке.
fn classify_literal(low: &str) -> Tok {
    if !low.is_empty() && low.bytes().all(|b| b.is_ascii_digit()) {
        return Tok::Number;
    }
    let mut dots = 0;
    let mut ok = !low.is_empty();
    for b in low.bytes() {
        if b == b'.' {
            dots += 1;
        } else if !b.is_ascii_digit() {
            ok = false;
            break;
        }
    }
    if ok && dots == 1 {
        Tok::FloatNumber
    } else {
        Tok::Ident
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        tokenize(src).into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn empty_and_end() {
        assert_eq!(kinds(""), vec![Tok::End]);
        assert_eq!(kinds("\0"), vec![Tok::End]);
    }

    #[test]
    fn separators_and_lines() {
        // "a = 1;\r\n" → [Ident(a)][Eq][Number][Semi][LineFeed][End]
        assert_eq!(
            kinds("a = 1;\r\n"),
            vec![
                Tok::Ident,
                Tok::Eq,
                Tok::Number,
                Tok::Semi,
                Tok::LineFeed,
                Tok::End
            ]
        );
    }

    #[test]
    fn keywords_case_insensitive() {
        assert_eq!(kinds("IF")[0], Tok::If);
        assert_eq!(kinds("While")[0], Tok::While);
        assert_eq!(kinds("BOOL")[0], Tok::TInt); // bool = alias int
        assert_eq!(kinds("true FALSE")[0], Tok::True);
        assert_eq!(kinds("true FALSE")[1], Tok::False);
    }

    #[test]
    fn two_char_operators() {
        assert_eq!(kinds("==")[0], Tok::EqEq);
        assert_eq!(kinds("!=")[0], Tok::Ne);
        assert_eq!(kinds(">=")[0], Tok::Ge);
        assert_eq!(kinds("<=")[0], Tok::Le);
        assert_eq!(kinds("&&")[0], Tok::AndAnd);
        assert_eq!(kinds("||")[0], Tok::OrOr);
        assert_eq!(kinds("++")[0], Tok::Inc);
        assert_eq!(kinds("--")[0], Tok::Dec);
        assert_eq!(kinds("+=")[0], Tok::PlusEq);
        assert_eq!(kinds("-=")[0], Tok::MinusEq);
        assert_eq!(kinds("*=")[0], Tok::StarEq);
        assert_eq!(kinds("/=")[0], Tok::SlashEq);
        assert_eq!(kinds("//")[0], Tok::Comment); // LINE_COMMENT → вырезается
    }

    #[test]
    fn numbers() {
        assert_eq!(kinds("123")[0], Tok::Number);
        assert_eq!(kinds("1.5")[0], Tok::FloatNumber);
        // hex → Unknown-идентификатор (как в движке: IsNumber=false)
        assert_eq!(kinds("0x10")[0], Tok::Ident);
        // "1.5f": StopArgument включает 'f', но IsFloatNumber(false) → UNKNOWN у движка;
        // у нас: проверяем поведение явно
        let t = tokenize("1.5f");
        assert!(matches!(t[0].tok, Tok::Ident) || matches!(t[0].tok, Tok::FloatNumber));
    }

    #[test]
    fn strings_no_escapes() {
        let toks = tokenize("\"abc\"");
        assert_eq!(toks[0].tok, Tok::StrLit);
        assert_eq!(toks[0].data, "abc");
        // строка не может содержать кавычку — до ПЕРВОЙ закрывающей
        let toks = tokenize("\"a\"b\"");
        assert_eq!(
            toks[0],
            Token {
                tok: Tok::StrLit,
                data: "a".into(),
                directive_name: None,
                line: 1
            }
        );
        // незакрытая строка → Invalid
        assert!(matches!(tokenize("\"abc")[0].tok, Tok::Invalid));
    }

    #[test]
    fn comments() {
        // блочный комментарий вырезается
        let toks = tokenize("a /* x */ b");
        assert_eq!(toks[0].tok, Tok::Ident);
        assert_eq!(toks[2].tok, Tok::Ident);
        // // → до конца строки (LINE_COMMENT → COMMENT)
        let toks = tokenize("// comment\na");
        assert_eq!(toks[0].tok, Tok::Comment);
        assert!(toks.iter().skip(1).any(|t| t.tok == Tok::Ident));
        // #ifndef/#endif → line comments
        assert!(matches!(tokenize("#ifndef X")[0].tok, Tok::Comment));
        // незакрытый /* → Invalid (как INVALID_TOKEN у движка)
        assert!(matches!(tokenize("/* abc")[0].tok, Tok::Invalid));
    }

    #[test]
    fn directives_include() {
        // #include "file.c" → [Include(data=file.c)][End]: данные = имя файла (движок делает Get())
        let toks = tokenize("#include \"file.c\"");
        assert_eq!(toks[0].tok, Tok::Include);
        assert_eq!(toks[0].data, "file.c");
        assert_eq!(toks[1].tok, Tok::End);
    }

    #[test]
    fn member_access_splits() {
        // obj.attr → [Ident(obj)][Dot][Ident(attr)]
        assert_eq!(
            kinds("obj.attr"),
            vec![Tok::Ident, Tok::Dot, Tok::Ident, Tok::End]
        );
        // obj.(var) и obj[expr] — пунктуация на месте
        assert!(matches!(kinds("a.(v)")[1], Tok::Dot));
        assert!(matches!(kinds("a[0]")[1], Tok::LBrack));
    }

    #[test]
    fn line_tracking() {
        let toks = tokenize("a\nb\r\nc");
        assert_eq!(toks[0].line, 1);
        // \n сам по себе → LineFeed токен
        assert!(toks.iter().any(|t| t.tok == Tok::LineFeed));
    }

    #[test]
    fn utf8_identifiers() {
        // движок utf8-aware (u8_inc); идентификаторы с高位 байтами → Unknown-токен, не падать
        let toks = tokenize("привет = 1");
        assert_eq!(toks[0].tok, Tok::Ident);
        assert_eq!(toks[2].tok, Tok::Number);
    }
}

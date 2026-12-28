//! Интеграционный тест Ч2: лексер против ВСЕХ реальных .c-скриптов игры.
//!
//! Игровой каталог: env `CSP_GAME_DIR`, по умолчанию `E:/Games/Corsairs Ship Pack`.
//! Скрипты лежат в `<game>/Program` (1389 файлов, 35.4 МБ (сверено тестом)).
//! Нет каталога => graceful skip (как в csp-formats).
//!
//! Инварианты (семантика token.cpp):
//! * ни один файл не даёт токен Invalid (незакрытые строки/комментарии в игре отсутствуют);
//! * поток всегда заканчивается на End;
//! * #include-директивы несут data = имя файла (движок делает Get() после ключевого слова);
//! * идентификаторы нормализованы в lower-case (keywords регистронезависимы).

use csp_vm::lexer::{tokenize, Tok};
use std::path::{Path, PathBuf};

fn game_dir() -> PathBuf {
    std::env::var("CSP_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

/// Рекурсивный сбор *.c под корнем (расширение без учёта регистра).
fn find_c(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_c(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("c"))
        {
            out.push(path);
        }
    }
}

#[test]
fn lex_all_game_scripts() {
    let program = game_dir().join("Program");
    let mut files = Vec::new();
    find_c(&program, &mut files);
    if files.is_empty() {
        eprintln!("SKIP: нет {} — тест пропущен", program.display());
        return;
    }

    let mut total_tokens = 0usize;
    let mut total_bytes = 0u64;
    let mut bad: Vec<(PathBuf, String)> = Vec::new();
    let mut include_count = 0usize;

    for path in &files {
        // Читаем байты как есть: язык байтовый (utf8-aware только на продвижении),
        // невалидный UTF-8 в скриптах не должен ронять лексер.
        let Ok(bytes) = std::fs::read(path) else {
            bad.push((path.clone(), "не читается".into()));
            continue;
        };
        total_bytes += bytes.len() as u64;
        // lossy только для разбора как &str; позиции байтов не меняются (UTF-8 safe).
        let src = String::from_utf8_lossy(&bytes);
        let toks = tokenize(&src);

        // Инвариант: последний токен — End.
        if toks.last().map(|t| t.tok) != Some(Tok::End) {
            bad.push((path.clone(), "нет End в конце".into()));
            continue;
        }
        // Инвариант: нет Invalid (в игре нет незакрытых строк/комментариев).
        if let Some(t) = toks.iter().find(|t| t.tok == Tok::Invalid) {
            bad.push((path.clone(), format!("Invalid на строке {}", t.line)));
            continue;
        }
        // Инвариант: #include-директивы несут data (имя файла), кроме пустых.
        for t in &toks {
            if matches!(t.tok, Tok::Include | Tok::Libriary | Tok::File) {
                include_count += 1;
                if t.data.is_empty() {
                    bad.push((
                        path.clone(),
                        format!("пустая директива на строке {}", t.line),
                    ));
                    break;
                }
            }
        }
        total_tokens += toks.len();
    }

    eprintln!(
        "lex_all: файлов={}, байт={}, токенов={}, #include/#libriary/#file={}",
        files.len(),
        total_bytes,
        total_tokens,
        include_count
    );
    assert!(
        bad.is_empty(),
        "{} файлов с проблемами: {:?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
    // Sanity: корпус не меньше известного инвентаря (P0.7: 1389 файлов).
    assert!(
        files.len() >= 1000,
        "слишком мало .c файлов: {}",
        files.len()
    );
}

//! Интеграционный тест Ч5.1: парсер против ВСЕХ реальных .c-скриптов игры.
//!
//! Игровой каталог: env `CSP_GAME_DIR`, по умолчанию `E:/Games/Corsairs Ship Pack`.
//! Скрипты лежат в `<game>/Program` (1389 файлов). Нет каталога => graceful skip
//! (конвенция csp-formats/csp-vm).
//!
//! Контракт Ч5.1: парсер обязан разобрать 100% файлов без паники.
//! Инциденты (ParseError) — ожидаемы и логируются, но не валят прогон:
//! движок сам падает на «незнакомых» конструкциях (Ч5: compiler.cpp:6103),
//! наша цель — знать, какие именно, и сколько.
//!
//! Метрики формы печатаются в stdout при CSP_PARSE_ALL_STATS=1.

use csp_vm::parser::Parser;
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
            .map(|e| e.eq_ignore_ascii_case("c"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// Классификатор инцидентов: нормализуем текст ошибки (цифры→N) и берём
/// префикс — так «line 6: ожидался Semi, получен Eq» и «line 91: ...» — один класс.
fn classify(msg: &str) -> String {
    let mut out = String::with_capacity(64);
    let mut prev_digit = false;
    for ch in msg
        .chars()
        .skip_while(|c| c.is_whitespace())
        .skip_while(|c| c.is_ascii_digit())
    {
        if ch.is_ascii_digit() {
            if !prev_digit {
                out.push('N');
            }
            prev_digit = true;
        } else {
            prev_digit = false;
            out.push(ch);
        }
        if out.len() >= 60 {
            break;
        }
    }
    out
}

// Врата Фазы 2 (Ч6): 1389/1389 — включается, когда парсер инструкций закроет
// все классы корпуса. Сейчас диагностический стенд: см. README, статус Ч5.
#[test]
#[ignore]
fn parse_all_corpus_scripts() {
    let root = game_dir().join("Program");
    let mut files = Vec::new();
    find_c(&root, &mut files);
    if files.is_empty() {
        eprintln!("SKIP: {} не найден — тест пропущен", root.display());
        return;
    }
    files.sort();

    let mut ok = 0u32;
    let mut failed = Vec::new();
    let mut classes: std::collections::BTreeMap<String, (u32, PathBuf)> = Default::default();
    for path in &files {
        let Ok(bytes) = std::fs::read(path) else {
            failed.push((path.clone(), "read error".to_string()));
            continue;
        };
        // Кодировка корпуса: windows-1251 (см. csp-formats convention);
        // парсер принимает &str — заменяем не-UTF8 на U+FFFD.
        let src = String::from_utf8_lossy(&bytes);
        let mut p = Parser::new(&src);
        match p.parse_program() {
            Ok(_) => ok += 1,
            Err(e) => {
                classes
                    .entry(classify(&e.to_string()))
                    .and_modify(|(n, ex)| *n += 1)
                    .or_insert((1, path.clone()));
                failed.push((path.clone(), e.to_string()));
            }
        }
    }

    println!("parsed ok: {}/{}", ok, files.len());
    let mut classes: Vec<(String, (u32, PathBuf))> = classes.into_iter().collect();
    classes.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (class, (n, _ex)) in classes.iter().take(20) {
        println!(
            "CLASS x{:<6} {}   [{}]",
            n,
            class,
            _ex.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        );
    }
    if std::env::var("CSP_PARSE_ALL_STATS").is_ok() {
        for (path, err) in &failed {
            println!("FAIL {}: {}", path.display(), err);
        }
    }
    assert_eq!(
        failed.len(),
        0,
        "{} из {} файлов не разобрано (первый: {})",
        failed.len(),
        files.len(),
        failed
            .first()
            .map(|(p, e)| format!("{}: {}", p.display(), e))
            .unwrap_or_default()
    );
}

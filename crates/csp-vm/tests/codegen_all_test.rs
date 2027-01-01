//! Корпусный прогон Ч7: codegen против ВСЕХ реальных .c-скриптов игры.
//!
//! Игровой каталог: env `CSP_GAME_DIR`, по умолчанию `E:/Games/Corsairs Ship Pack`.
//! Скрипты лежат в `<game>/Program` (1389 файлов). Нет каталога => graceful skip.
//!
//! Цель — измерить охват codegen по корпусу: парсинг закрыт 100% (parse_all),
//! здесь считаем, сколько файлов компилируется в байткод и какие конструкции
//! ещё падают. Отчёт печатается всегда (top-классы ошибок), полный список —
//! при CSP_CODEGEN_ALL_STATS=1. Строгая проверка (0 падений) — только при
//! CSP_CODEGEN_ALL_STRICT=1, пока охват < 100%.

use csp_vm::codegen::compile;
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

/// Классификатор ошибок: нормализуем цифры и берём префикс, чтобы
/// «unsupported construct: ...» группировался по сути конструкции.
fn classify(msg: &str) -> String {
    let mut out = String::with_capacity(64);
    let mut prev_digit = false;
    for ch in msg.chars().skip_while(|c| c.is_whitespace()) {
        if ch.is_ascii_digit() {
            if !prev_digit {
                out.push('N');
            }
            prev_digit = true;
        } else {
            prev_digit = false;
            out.push(ch);
        }
        if out.len() >= 80 {
            break;
        }
    }
    out
}

#[test]
fn codegen_all_corpus_scripts() {
    let root = game_dir().join("Program");
    let mut files = Vec::new();
    find_c(&root, &mut files);
    if files.is_empty() {
        eprintln!("SKIP: {} не найден — тест пропущен", root.display());
        return;
    }
    files.sort();

    let mut ok = 0u32;
    let mut parse_failed = 0u32;
    let mut failed: Vec<(PathBuf, String)> = Vec::new();
    let mut classes: std::collections::BTreeMap<String, (u32, PathBuf)> = Default::default();
    for path in &files {
        let Ok(bytes) = std::fs::read(path) else {
            parse_failed += 1;
            continue;
        };
        let src = String::from_utf8_lossy(&bytes);
        let mut p = Parser::new(&src);
        let Ok(stmts) = p.parse_program() else {
            parse_failed += 1;
            continue;
        };
        match compile(&stmts) {
            Ok(_) => ok += 1,
            Err(e) => {
                classes
                    .entry(classify(&e.to_string()))
                    .and_modify(|(n, _)| *n += 1)
                    .or_insert((1, path.clone()));
                failed.push((path.clone(), e.to_string()));
            }
        }
    }

    println!(
        "codegen ok: {}/{} (parse failures: {})",
        ok,
        files.len(),
        parse_failed
    );
    let mut classes: Vec<(String, (u32, PathBuf))> = classes.into_iter().collect();
    classes.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (class, (n, ex)) in classes.iter().take(25) {
        println!(
            "CLASS x{:<6} {}   [{}]",
            n,
            class,
            ex.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        );
    }
    if std::env::var("CSP_CODEGEN_ALL_STATS").is_ok() {
        for (path, err) in &failed {
            println!("FAIL {}: {}", path.display(), err);
        }
    }
    if std::env::var("CSP_CODEGEN_ALL_STRICT").is_ok() {
        assert!(
            failed.is_empty() && parse_failed == 0,
            "{} codegen + {} parse падений из {}",
            failed.len(),
            parse_failed,
            files.len()
        );
    }
}

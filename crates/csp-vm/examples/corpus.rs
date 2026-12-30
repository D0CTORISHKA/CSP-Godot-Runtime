//! Корпусный прогон парсера по всем `.c` в каталоге игры.
//!
//! Использование: `cargo run --example corpus -- [root] [limit]`
//! По умолчанию root = `E:/Games/Corsairs Ship Pack`, limit = без ограничений.
//! Печатает сводку OK/FAIL и первые 30 ошибок с файлом и строкой.
use csp_vm::parser::Parser;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "c") {
            out.push(path);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("E:/Games/Corsairs Ship Pack"));
    let limit = args.get(2).and_then(|s| s.parse::<usize>().ok());

    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    if let Some(n) = limit {
        files.truncate(n);
    }

    let mut ok = 0usize;
    let mut fails: Vec<String> = Vec::new();
    for path in &files {
        let Ok(src) = std::fs::read_to_string(path) else {
            fails.push(format!("READ ERR: {}", path.display()));
            continue;
        };
        match Parser::new(&src).parse_program() {
            Ok(_) => ok += 1,
            Err(e) => fails.push(format!("{}:{}: {}", path.display(), e.line, e.message)),
        }
    }

    println!("total: {}  OK: {}  FAIL: {}", files.len(), ok, fails.len());
    for f in fails.iter().take(30) {
        println!("  FAIL {}", f);
    }
    if fails.len() > 30 {
        println!("  ... and {} more", fails.len() - 30);
    }
}

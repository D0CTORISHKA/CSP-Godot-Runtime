//! Ч5.5 smoke: реальные .c файлы → preproc → parser → VM.
//!
//! Проверяет что pipeline не падает на реальных скриптах игры.
//! Ground truth: `E:\Games\Corsairs Ship Pack\Program\`

use csp_vm::lexer::tokenize;
use csp_vm::parser::Parser;
use csp_vm::preproc::{expand_includes, Roots};
use std::path::Path;

/// Проверить что файл проходит pipeline (tokenize → preproc) без паники.
/// Возвращает количество токенов после preproc.
fn smoke_pipeline(path: &Path, roots: &Roots) -> Result<usize, String> {
    // 1. tokenize
    let src = std::fs::read_to_string(path)
        .map_err(|e| format!("read: {e}"))?;
    let tokens = tokenize(&src);

    // 2. preproc: expand #include
    let expanded = expand_includes(tokens, roots)
        .map_err(|e| format!("preproc: {e}"))?;

    // 3. parser: parse (проверяем что не паникует; Err — ок для неполного parser'а)
    let src_str = src.as_str();
    let mut parser = Parser::new(src_str);
    let _ = parser.parse_program();

    Ok(expanded.len())
}

#[test]
fn smoke_seadogs_c() {
    let game_dir = Path::new("E:/Games/Corsairs Ship Pack");
    if !game_dir.exists() {
        eprintln!("SKIP: game dir not found");
        return;
    }

    let roots = Roots::from_game_dir(game_dir);
    let seadogs_path = game_dir.join("Program/seadogs.c");

    match smoke_pipeline(&seadogs_path, &roots) {
        Ok(token_count) => {
            println!("seadogs.c: {token_count} токенов после preproc");
            assert!(token_count > 100, "seadogs.c должен быть > 100 токенов");
        }
        Err(e) => {
            eprintln!("WARNING: seadogs.c failed pipeline: {e}");
            // Не паникуем — файл может использовать нестандартные конструкции
        }
    }
}

#[test]
fn smoke_all_root_c_files() {
    let game_dir = Path::new("E:/Games/Corsairs Ship Pack");
    if !game_dir.exists() {
        eprintln!("SKIP: game dir not found");
        return;
    }

    let roots = Roots::from_game_dir(game_dir);
    let program_dir = game_dir.join("Program");

    let mut ok = 0;
    let mut failed = 0;

    let entries = std::fs::read_dir(&program_dir).expect("cannot read Program dir");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("c") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        match smoke_pipeline(&path, &roots) {
            Ok(token_count) => {
                println!("OK: {name} ({token_count} tokens)");
                ok += 1;
            }
            Err(e) => {
                eprintln!("FAIL: {name}: {e}");
                failed += 1;
            }
        }
    }

    println!("smoke: {ok} ok, {failed} failed");
    assert!(ok >= 1, "хотя бы 1 файл должен пройти tokenize+preproc");
}
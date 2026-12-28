//! Препроцессор: разворот `#include` (P2.3 / Ч3).
//!
//! Точная копия семантики движка (refs/storm-engine/src/libs/core/src/compiler.cpp):
//! * `COMPILER::LoadFile` (212-235): имя `storm-engine\...` → `<exe>/resource/shared/<остаток>`;
//!   иначе → `<ProgramDirectory>/<имя>` — ВСЕ относительные include разрешаются от корня
//!   Program, а НЕ от каталога Including_file (важное отличие от C-препроцессора!);
//! * `COMPILER::AppendProgram` (334-370, bAddLinefeed=true для include): файлы склеиваются
//!   с разделителем `\r\n` (у нас — токен LineFeed между фрагментами);
//! * кейс INCLIDE_FILE (1444-1475): `Files_list->AddUnicalString` — каждое имя файла
//!   включается в сегмент ТОЛЬКО ОДИН РАЗ (дедупликация по имени); отсутствующий файл →
//!   SetError, компиляция сегмента фейлится (у нас → Err);
//! * `#define` НЕ разворачивается текстуально: это таблица символов DefTab, резолв имён —
//!   в парсере (CompileUnknown: FuncTab → локальные → VarTab → DefTab → метки).
//!
//! `#libriary` (9 использований в игре) — загрузка VM-библиотек (C++ классы движка),
//! не файлов: токен проходит как есть, обработка будет в Фазе 4 (нативный мост).

use crate::lexer::{tokenize, Tok, Token};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Ошибка препроцессора (отсутствующий include, глубина и т.п.).
#[derive(Debug)]
pub struct PreprocError {
    pub message: String,
    pub file: Option<PathBuf>,
}

impl std::fmt::Display for PreprocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.file {
            Some(p) => write!(f, "{}: {}", p.display(), self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for PreprocError {}

/// Корни разрешения путей (аналог ProgramDirectory + exe-ресурсов движка).
#[derive(Debug, Clone)]
pub struct Roots {
    /// engine.ini `[script] program_directory` — корень всех относительных include.
    pub program_dir: PathBuf,
    /// `<game>/RESOURCE/shared` — цель префикса `storm-engine\...`.
    pub resource_shared: PathBuf,
}

impl Roots {
    /// Из корня игры (`E:/Games/Corsairs Ship Pack`).
    pub fn from_game_dir(game_dir: &Path) -> Self {
        Self {
            program_dir: game_dir.join("Program"),
            resource_shared: game_dir.join("RESOURCE/shared"),
        }
    }

    /// Копия разрешения COMPILER::LoadFile (compiler.cpp:217-235):
    /// префикс `storm-engine\` отрезается, остаток — от resource_shared;
    /// иначе всё joins'ится от program_dir. Backslash = разделитель (Windows).
    pub fn resolve(&self, name: &str) -> PathBuf {
        let normalized = name.replace('\\', "/");
        if let Some(rest) = normalized.strip_prefix("storm-engine/") {
            self.resource_shared.join(rest)
        } else {
            self.program_dir.join(normalized)
        }
    }
}

/// Защита от циклических include (движок protection'а не имеет — AddUnicalString
/// по имени уже прекращает бесконечный цикл, но имя может приходить в разных
/// регистрах на других ОС; глубина 64 — с запасом от реальной вложенности).
const MAX_INCLUDE_DEPTH: usize = 64;

/// Развернуть `#include` в потоке токенов одного входного файла (сегмента).
///
/// Семантика движка: дедупликация имён (AddUnicalString), разделитель `\r\n`
/// между склеенными файлами (→ LineFeed токен), отсутствующий файл → Err.
/// Поток на входе — как вернул `tokenize` для входного файла (кончается на End);
/// на выходе End остаётся РОВНО ОДИН, в самом конце.
pub fn expand_includes(tokens: Vec<Token>, roots: &Roots) -> Result<Vec<Token>, PreprocError> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut seen: HashSet<String> = HashSet::new();
    // У входного файла End в конце — снимаем, он станет финальным после разворота.
    let mut toks = tokens;
    if toks.last().map(|t| t.tok) == Some(Tok::End) {
        toks.pop();
    }
    expand_tokens(toks, roots, &mut out, &mut seen, 0)?;
    out.push(Token {
        tok: Tok::End,
        data: String::new(),
        directive_name: None,
        line: out.last().map(|t| t.line).unwrap_or(1),
    });
    Ok(out)
}

/// Рекурсивный проход: Include → загрузить файл, токенизировать, развернуть, вставить
/// с LineFeed-разделителем; прочее — пропустить.
fn expand_tokens(
    tokens: Vec<Token>,
    roots: &Roots,
    out: &mut Vec<Token>,
    seen: &mut HashSet<String>,
    depth: usize,
) -> Result<(), PreprocError> {
    if depth > MAX_INCLUDE_DEPTH {
        return Err(PreprocError {
            message: format!("глубина include > {}", MAX_INCLUDE_DEPTH),
            file: None,
        });
    }
    for t in tokens {
        if t.tok != Tok::Include {
            out.push(t);
            continue;
        }
        let name = t.data; // уже lower-case (лексер нормализует)
        if !seen.insert(name.clone()) {
            continue; // AddUnicalString: имя уже включено — пропускаем
        }
        let path = roots.resolve(&name);
        // AppendProgram(bAddLinefeed=true): между файлами \r\n → LineFeed.
        out.push(Token {
            tok: Tok::LineFeed,
            data: String::new(),
            directive_name: None,
            line: t.line,
        });
        expand_file(&path, roots, out, seen, depth + 1)?;
    }
    Ok(())
}

/// Загрузить один файл и развернуть его include'ы (LoadFile + AppendProgram + INCLIDE_FILE).
fn expand_file(
    path: &Path,
    roots: &Roots,
    out: &mut Vec<Token>,
    seen: &mut HashSet<String>,
    depth: usize,
) -> Result<(), PreprocError> {
    let bytes = std::fs::read(path).map_err(|e| PreprocError {
        message: format!("can't load file: {e}"),
        file: Some(path.to_path_buf()),
    })?;
    // Язык байтовый; from_utf8_lossy не меняет длину/позиции ASCII-структуры.
    let mut toks = tokenize(&String::from_utf8_lossy(&bytes));
    // У каждого файла tokenize вешает End — снимаем (разделитель вместо EOF).
    if toks.last().map(|t| t.tok) == Some(Tok::End) {
        toks.pop();
    }
    expand_tokens(toks, roots, out, seen, depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Временный каталог для синтетических тестов (уникальное имя, чистка после).
    struct TmpDir(PathBuf);

    impl TmpDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("csp-vm-preproc-{}-{}", tag, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn write(&self, rel: &str, content: &str) {
            let path = self.0.join(rel.replace('\\', "/"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
    }

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn roots_for(dir: &Path) -> Roots {
        Roots {
            program_dir: dir.join("Program"),
            resource_shared: dir.join("resource/shared"),
        }
    }

    #[test]
    fn resolve_storm_engine_prefix() {
        let tmp = TmpDir::new("resolve");
        let roots = roots_for(&tmp.0);
        // storm-engine\ → resource_shared (как LoadFile: префикс отрезается)
        let p = roots.resolve("storm-engine\\sea_ai\\script_defines.h");
        assert!(p.ends_with(Path::new("resource/shared/sea_ai/script_defines.h")));
        // обычный путь → от Program-корня, НЕ от каталога Including-файла
        let p = roots.resolve("DIALOGS\\russian\\Prop_house.h");
        assert!(p.ends_with(Path::new("Program/DIALOGS/russian/Prop_house.h")));
        // слэши тоже работают
        let p = roots.resolve("storm-engine/layers.h");
        assert!(p.ends_with(Path::new("resource/shared/layers.h")));
    }

    #[test]
    fn expand_single_include() {
        let tmp = TmpDir::new("single");
        tmp.write("Program/main.c", "#include \"inc.c\"\nint x = 1;");
        tmp.write("Program/inc.c", "int y = 2;");
        let roots = roots_for(&tmp.0);
        let bytes = std::fs::read(tmp.0.join("Program/main.c")).unwrap();
        let toks = tokenize(&String::from_utf8_lossy(&bytes));
        let out = expand_includes(toks, &roots).unwrap();
        // End ровно один, в конце
        assert_eq!(out.last().unwrap().tok, Tok::End);
        assert_eq!(out.iter().filter(|t| t.tok == Tok::End).count(), 1);
        // содержимое inc.c на месте: [Include*][LineFeed][ident y][Eq][Number]...[End]
        assert!(out.iter().any(|t| t.tok == Tok::Ident && t.data == "y"));
        assert!(out.iter().any(|t| t.tok == Tok::LineFeed));
    }

    #[test]
    fn expand_dedup_by_name() {
        // AddUnicalString: одно имя — одно inclusion, даже если #include дважды.
        let tmp = TmpDir::new("dedup");
        tmp.write("Program/main.c", "#include \"inc.c\"\n#include \"inc.c\"");
        tmp.write("Program/inc.c", "int v = 7;");
        let roots = roots_for(&tmp.0);
        let bytes = std::fs::read(tmp.0.join("Program/main.c")).unwrap();
        let toks = tokenize(&String::from_utf8_lossy(&bytes));
        let out = expand_includes(toks, &roots).unwrap();
        // Идентификатор v встречается РОВНО ОДИН раз (дедупликация).
        assert_eq!(
            out.iter()
                .filter(|t| t.tok == Tok::Ident && t.data == "v")
                .count(),
            1
        );
    }

    #[test]
    fn expand_nested_and_missing() {
        let tmp = TmpDir::new("nested");
        tmp.write("Program/a.c", "#include \"b.c\"");
        tmp.write("Program/b.c", "#include \"storm-engine\\c.h\"");
        tmp.write("resource/shared/c.h", "int deep = 3;");
        let roots = roots_for(&tmp.0);
        let bytes = std::fs::read(tmp.0.join("Program/a.c")).unwrap();
        let toks = tokenize(&String::from_utf8_lossy(&bytes));
        let out = expand_includes(toks, &roots).unwrap();
        assert!(out.iter().any(|t| t.tok == Tok::Ident && t.data == "deep"));
        // отсутствующий include → Err (движок: SetError "can't load file")
        let err = expand_includes(tokenize("#include \"nope.c\""), &roots).unwrap_err();
        assert!(err.message.contains("can't load file"));
    }

    #[test]
    fn expand_self_include_terminates() {
        // Цикл a→a: AddUnicalString по имени обрывает разворот (как у движка),
        // но содержимое a.c появляется дважды: один раз через include, один раз как
        // тело входного файла — это и есть семантика движка (дедупликация только
        // для include, не для источника сегмента). Главное — завершается.
        let tmp = TmpDir::new("self");
        tmp.write("Program/a.c", "#include \"a.c\"\nint z = 1;");
        let roots = roots_for(&tmp.0);
        let bytes = std::fs::read(tmp.0.join("Program/a.c")).unwrap();
        let toks = tokenize(&String::from_utf8_lossy(&bytes));
        let out = expand_includes(toks, &roots).unwrap();
        assert_eq!(
            out.iter()
                .filter(|t| t.tok == Tok::Ident && t.data == "z")
                .count(),
            2
        );
    }
}

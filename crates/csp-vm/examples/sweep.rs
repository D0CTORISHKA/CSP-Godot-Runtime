//! Прогон парсера по корпусу скриптов: счётчик OK / FAIL по каталогам.
use csp_vm::parser::Parser;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().map_or(false, |x| x == "c" || x == "h") {
                out.push(p);
            }
        }
    }
}

fn main() {
    let root = Path::new(r"E:\Games\Corsairs Ship Pack\Program");
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    let mut ok = 0usize;
    let mut by_dir: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut errs: BTreeMap<String, usize> = BTreeMap::new();
    let mut errs_file: BTreeMap<String, String> = BTreeMap::new();
    for f in &files {
        let Ok(src) = fs::read_to_string(f) else { continue };
        let dir = f
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let res = Parser::new(&src).parse_program();
        let e = by_dir.entry(dir).or_insert((0, 0));
        match res {
            Ok(_) => {
                ok += 1;
                e.0 += 1;
            }
            Err(err) => {
                e.1 += 1;
                *errs.entry(err.message.clone()).or_default() += 1;
                errs_file
                    .entry(err.message)
                    .or_insert_with(|| f.display().to_string());
            }
        }
    }
    println!("TOTAL: {} files, OK {}", files.len(), ok);
    let mut top: Vec<_> = errs.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("\nTop error classes:");
    for (m, n) in top.iter().take(15) {
        println!("  {:5} × {}  [{}]", n, if m.len() > 90 { &m[..90] } else { m }, errs_file.get(m).map(String::as_str).unwrap_or("?"));
    }
    println!("\nPer-dir (OK/FAIL):");
    let mut dirs: Vec<_> = by_dir.into_iter().collect();
    dirs.sort_by_key(|(_, (o, b))| std::cmp::Reverse(*b));
    for (d, (o, b)) in dirs.iter().take(20) {
        println!("  {:<30} OK {:4}  FAIL {:4}", d, o, b);
    }
}
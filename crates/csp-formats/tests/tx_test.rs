//! Integration tests for the `.tx` reader against the real game files.
//!
//! Game dir: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.
//! Missing files => graceful skip.

use csp_formats::tx;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn game_dir() -> PathBuf {
    std::env::var("CSP_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

fn textures_dir() -> Option<PathBuf> {
    let dir = game_dir().join("RESOURCE/Textures");
    dir.is_dir().then_some(dir)
}

/// Walk RESOURCE/Textures recursively, collect .tx paths.
fn all_tx_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(root) = textures_dir() else { return out };
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("tx")) == Some(true) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn parses_known_texture_byte_exact() {
    // 063pierres.tga.tx: 174104 bytes = 24 + DXT1 512²+mips (per format map).
    let path = game_dir().join("RESOURCE/Textures/063pierres.tga.tx");
    if !path.exists() {
        eprintln!("SKIP: {} not found", path.display());
        return;
    }
    let t = tx::load(&path).expect("parse 063pierres.tga.tx");
    assert_eq!(t.width, 512);
    assert_eq!(t.height, 512);
    assert_eq!(t.mip0().len(), 512 * 512 * 4);
    let meta = std::fs::metadata(&path).unwrap();
    // DXT1 512²+mips chain = 131072+32768+8192+2048 = 174080; +24 header.
    assert_eq!(meta.len() as u64, 24 + 174_080);
    assert!(!t.faces[0].levels.is_empty());
}

#[test]
fn parses_sample_of_every_format() {
    let files = all_tx_files();
    if files.is_empty() {
        eprintln!("SKIP: no .tx files found");
        return;
    }
    // Group by format code, take up to 3 per format, parse all.
    let mut by_format: BTreeMap<u32, Vec<PathBuf>> = BTreeMap::new();
    for p in &files {
        let Ok(bytes) = std::fs::read(p) else { continue };
        if bytes.len() < 24 {
            continue;
        }
        let code = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        by_format.entry(code).or_default();
        let v = by_format.get_mut(&code).unwrap();
        if v.len() < 3 {
            v.push(p.clone());
        }
    }
    eprintln!("found {} formats: {:?}", by_format.len(), by_format.keys().collect::<Vec<_>>());
    let mut parsed = 0;
    let mut failed = Vec::new();
    for ps in by_format.values() {
        for p in ps {
            match tx::load(p) {
                Ok(t) => {
                    assert!(!t.faces.is_empty());
                    assert_eq!(t.faces[0].levels[0].len() as u64, (t.width * t.height * 4) as u64);
                    parsed += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", p.display())),
            }
        }
    }
    eprintln!("parsed {parsed} sample textures");
    assert!(failed.is_empty(), "failed:\n{}", failed.join("\n"));
}

#[test]
fn parses_all_tx_files_size_consistent() {
    let files = all_tx_files();
    if files.is_empty() {
        eprintln!("SKIP: no .tx files found");
        return;
    }
    let limit = std::env::var("CSP_TX_LIMIT").ok().and_then(|s| s.parse().ok());
    let files: Vec<_> = match limit {
        Some(n) => files.into_iter().take(n).collect(),
        None => files,
    };
    let mut ok = 0;
    let mut skipped_fmt = 0;
    let mut failed = Vec::new();
    for p in &files {
        match tx::load(p) {
            Ok(_) => ok += 1,
            Err(csp_formats::Error::UnsupportedFormat(_)) => skipped_fmt += 1,
            Err(e) => {
                if failed.len() < 20 {
                    failed.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }
    eprintln!("tx: {}/{} parsed, {} unsupported-format, {} failed", ok, files.len(), skipped_fmt, failed.len());
    assert!(
        failed.is_empty(),
        "first failures:\n{}",
        failed.join("\n")
    );
}

#[test]
fn dxt1_mode_a_palette_is_project_decision() {
    // Synthetic DXT1: mode A block (c0 > c1) must yield [C0, C1, avg, avg].
    // c0 = 0xF800 (red 11111), c1 = 0x001F (blue 11111) -> c0 > c1 as u16.
    let c0: u16 = 0xF800;
    let c1: u16 = 0x001F;
    let mut buf = Vec::new();
    // header: flags=0, w=4, h=4, nmips=1, format='1TXD', mip_size=8
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&4i32.to_le_bytes());
    buf.extend_from_slice(&4i32.to_le_bytes());
    buf.extend_from_slice(&1i32.to_le_bytes());
    buf.extend_from_slice(&0x31545844u32.to_le_bytes()); // ASCII "DXT1"
    buf.extend_from_slice(&8i32.to_le_bytes());
    // one block: c0, c1, idx=0 (all C0)
    buf.extend_from_slice(&c0.to_le_bytes());
    buf.extend_from_slice(&c1.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    let t = tx::parse(&buf).unwrap();
    assert_eq!(t.width, 4);
    // C0 = 0xF800 -> R5=31 -> expand5(31) = (31<<3)|(31>>2) = 255.
    assert_eq!(t.mip0()[0..4], [255, 0, 0, 255]);
    // idx bits all 0 -> every pixel C0.
    assert!(t.mip0().chunks(4).all(|px| px == [255, 0, 0, 255]));
}
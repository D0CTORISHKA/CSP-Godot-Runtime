//! Integration tests for the `.an` reader against the real game files.
//!
//! Game dir: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.
//! Missing files => graceful skip (the tests must pass on a dev machine
//! without the game installed).

use csp_formats::an;
use std::path::PathBuf;

fn game_dir() -> PathBuf {
    std::env::var("CSP_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

fn animation_dir() -> Option<PathBuf> {
    let dir = game_dir().join("RESOURCE/animation");
    dir.is_dir().then_some(dir)
}

#[test]
fn parses_amazon_an_byte_exact() {
    let path = game_dir().join("RESOURCE/animation/amazon.an");
    if !path.exists() {
        eprintln!("SKIP: {} not found", path.display());
        return;
    }
    let meta = std::fs::metadata(&path).unwrap();
    let a = an::load(&path).expect("parse amazon.an");
    // amazon.an: 181 944 bytes, 721 frames, 15 bones (confirmed layout).
    assert_eq!(meta.len() as u64, 181_944, "file size drifted");
    assert_eq!(a.frame_count, 721);
    assert_eq!(a.bone_count, 15);
    assert_eq!(a.parents.len(), 15);
    assert_eq!(a.bone_pos.len(), 15);
    assert_eq!(a.frame_pos.len(), 721);
    assert_eq!(a.rotations.len(), 15);
    assert!(a.rotations.iter().all(|r| r.len() == 721));
    // Exactly one root bone (parent == -1) is typical; assert none is out of range.
    assert!(a.parents.iter().all(|&p| p == -1 || (p as usize) < 15));
}

#[test]
fn parses_all_an_files_in_game() {
    let dir = match animation_dir() {
        Some(d) => d,
        None => {
            eprintln!("SKIP: RESOURCE/animation not found");
            return;
        }
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("an"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .an files found in {}", dir.display());

    let mut ok = 0;
    let mut failed = Vec::new();
    for path in &files {
        match an::load(path) {
            Ok(a) => {
                assert!(a.frame_count >= 1);
                assert!(a.bone_count >= 1);
                assert_eq!(a.rotations.len(), a.bone_count as usize);
                ok += 1;
            }
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    eprintln!("parsed {}/{} .an files", ok, files.len());
    assert!(
        failed.is_empty(),
        "failed files:\n{}",
        failed.join("\n")
    );
}
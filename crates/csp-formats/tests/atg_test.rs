//! Integration tests for the lenient `.atg` parser against the real exporter
//! dumps found under the game tree. Skipped gracefully when the game
//! directory (or any .atg) is not available.
//!
//! Game directory: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.
//! Real .atg files live next to scene models, e.g.:
//!   RESOURCE/MODELS/Islands/Reefs/Reefs.atg
//!   RESOURCE/MODELS/Locations/Outside/Mine/mine_locators_*.atg
//!   RESOURCE/MODELS/Locations/Outside/Rockshore/rockshore_locators.atg
//!   RESOURCE/MODELS/Locations/Town_StMartin/Town/StMartin_flora.atg

use csp_formats::atg::Atg;

fn game_dir() -> std::path::PathBuf {
    std::env::var_os("CSP_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

fn read_lossy(path: &std::path::Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Recursively collect *.atg paths under `root`.
fn find_atg(root: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_atg(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("atg"))
        {
            out.push(path);
        }
    }
}

#[test]
fn parse_all_real_atg_files() {
    let mut found = Vec::new();
    find_atg(&game_dir(), &mut found);
    found.sort();

    if found.is_empty() {
        eprintln!("SKIP: no .atg files under {}", game_dir().display());
        return;
    }
    eprintln!("found {} .atg file(s)", found.len());

    for path in &found {
        let Some(text) = read_lossy(path) else { continue };
        // Best-effort contract: parsing must never panic and never fail.
        let atg = Atg::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

        eprintln!(
            "{}: {} locators, {} materials",
            path.file_name().unwrap_or_default().to_string_lossy(),
            atg.locators().len(),
            atg.materials().len()
        );

        // Every locator must carry a full 4x4 matrix; the written rows are
        // row-major with the translation in the last row.
        for loc in atg.locators() {
            assert_eq!(loc.matrix.len(), 4);
            for row in loc.matrix {
                assert_eq!(row.len(), 4);
                assert!(row[3].is_finite(), "non-finite matrix entry in {}", path.display());
            }
        }

        // Every material's texture path (when present) is non-empty.
        for mat in atg.materials() {
            if let Some(tex) = &mat.texture {
                assert!(!tex.is_empty(), "empty texture path in {}", path.display());
            }
        }
    }
}

#[test]
fn mine_locators_content() {
    // mine_locators_addon.atg has 144 LOCATOR records; several are named
    // ("LOCATOR ADDED TO HIERARCHY: reload1_back") with group_name/name
    // annotation lines and real (non-identity) matrices.
    let path = game_dir()
        .join("RESOURCE/MODELS/Locations/Outside/Mine/mine_locators_addon.atg");
    let Some(text) = read_lossy(&path) else {
        eprintln!("SKIP: {} not found", path.display());
        return;
    };

    let atg = Atg::parse(&text).expect("parse mine_locators_addon.atg");
    assert!(
        atg.locators().len() >= 100,
        "expected ~144 locators, got {}",
        atg.locators().len()
    );

    // The first record is the bare unnamed LOCATOR with an identity matrix.
    let first = &atg.locators()[0];
    assert!(first.name.is_none());
    assert_eq!(first.matrix, [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);

    // Named locators with groups exist; translations are real numbers.
    let named: Vec<_> = atg.locators().iter().filter(|l| l.name.is_some()).collect();
    assert!(!named.is_empty(), "expected named locators");
    let reload1_back = named
        .iter()
        .find(|l| l.name.as_deref() == Some("reload1_back"))
        .expect("reload1_back locator");
    assert_eq!(reload1_back.group.as_deref(), Some("reload"));
    let t = reload1_back.translation();
    assert!((t[0] - 69.929_58).abs() < 1e-3, "translation x = {}", t[0]);
    assert!((t[1] - 23.420622).abs() < 1e-3, "translation y = {}", t[1]);
    assert!((t[2] - -65.812_83).abs() < 1e-3, "translation z = {}", t[2]);

    // The material block(s) at the top of the file parse with their texture.
    assert!(!atg.materials().is_empty(), "expected materials");
    let balk = atg
        .materials()
        .iter()
        .find(|m| m.name == "balkU1SG")
        .expect("balkU1SG material");
    assert_eq!(
        balk.texture.as_deref(),
        Some("K:/Textures/woodPlanksU1.tga"),
        "texture path: {:?}",
        balk.texture
    );
    assert!(!balk.values.is_empty());
}

#[test]
fn junk_and_malformed_input_does_not_panic() {
    // Exporter junk runs, truncated matrices, garbage lines: best-effort
    // parsing must survive all of it.
    let text = "LOCATOR\n\
        1.0, 0.0, 0.0, 0.0,\n\
        0.0, 1.0, 0.0, 0.0,\n"; // truncated matrix (only 2 rows)
    let atg = Atg::parse(text).expect("truncated matrix must not fail");
    assert!(atg.locators().is_empty()); // dropped, not fatal

    let text = "can't get UV[1] for uvSet: 1\n\
        \u{0}\x01 binary-ish garbage\n\
        ,,,\n\
        1.0, 2.0, 3.0, 4.0\n\
        LOCATOR\n\
        nan, inf, 1.0, 2.0\n\
        0.0, 1.0, 0.0, 0.0\n\
        0.0, 0.0, 1.0, 0.0\n\
        0.0, 0.0, 0.0, 1.0\n";
    let atg = Atg::parse(text).expect("junk must not fail");
    // The trailing complete 4-row matrix after the bare LOCATOR is recovered.
    assert_eq!(atg.locators().len(), 1);
    assert!(atg.locators()[0].name.is_none());

    // Empty input is valid (zero records).
    let atg = Atg::parse("").expect("empty input");
    assert!(atg.locators().is_empty());
    assert!(atg.materials().is_empty());
}
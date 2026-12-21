//! Integration tests for the `.col` reader against the real game files.
//!
//! Hypothesis under test (from `getColData()` in
//! refs/storm-engine/src/libs/geometry/src/geom_static.cpp): a `.col` file
//! is a raw array of little-endian u32 (one packed D3DCOLOR per vertex),
//! applied as vertex colors only when its entry count equals the total vertex
//! count of the accompanying `.gm`.
//!
//! Game directory: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.
//! Missing files => graceful skip.

use csp_formats::col;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn game_dir() -> PathBuf {
    std::env::var("CSP_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

/// Recursively collect *.col paths under `root` (case-insensitive extension).
fn find_col(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_col(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("col"))
        {
            out.push(path);
        }
    }
}

/// Parse the 72-byte RDF_HEAD of a .gm and compute its total vertex count
/// (sum over vertex-buffer descriptors of size / stride).
///
/// Layout (refs/storm-engine/src/libs/geometry/src/rdf.h):
///   i32 version, flags, name_size, names, ntextures, nmaterials, nlights,
///       nlabels, nobjects, ntriangles, nvrtbuffs,   (11 × i32 = 44 B)
///   CVECTOR bbox_size, CVECTOR bbox_center, f32 radius (28 B)
/// then: globname[name_size], names[i32]×names, tname[i32]×ntextures,
///   materials×56, lights×80, labels×116, objects×104, triangles×6,
///   vbuff descriptors (type i32, size i32) ×nvrtbuffs, vertex data.
/// stride = 36 + (type & 3) * 8 + (type >> 2) * 8  (geom_static.cpp:164)
fn gm_total_vertices(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 72 {
        return None;
    }
    let rd = |off: usize| i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as u64;
    let name_size = rd(8);
    let names = rd(12);
    let ntextures = rd(16);
    let nmaterials = rd(20);
    let nlights = rd(24);
    let nlabels = rd(28);
    let nobjects = rd(32);
    let ntriangles = rd(36);
    let nvrtbuffs = rd(40);

    // Skip to the vertex-buffer descriptor array.
    let mut off = 44usize;
    for n in [
        name_size,
        names * 4,
        ntextures * 4,
        nmaterials * 56,
        nlights * 80,
        nlabels * 108,
        nobjects * 104,
        ntriangles * 6,
    ] {
        off = off.checked_add(n as usize)?;
        if off > bytes.len() {
            return None;
        }
    }
    if off + nvrtbuffs.checked_mul(8)? as usize > bytes.len() {
        return None;
    }

    let mut total_verts = 0u64;
    for v in 0..nvrtbuffs {
        let base = off + (v as usize) * 8;
        let vtype = i32::from_le_bytes(bytes[base..base + 4].try_into().unwrap());
        let size = i32::from_le_bytes(bytes[base + 4..base + 8].try_into().unwrap());
        if size < 0 {
            return None;
        }
        let stride = 36i64 + (vtype as i64 & 3) * 8 + ((vtype as i64 >> 2) * 8);
        if stride <= 0 {
            return None;
        }
        total_verts += (size as u64) / (stride as u64);
    }
    Some(total_verts)
}

#[test]
fn all_col_files_parse_and_counts_are_sane() {
    let mut found = Vec::new();
    find_col(&game_dir(), &mut found);
    found.sort();

    if found.is_empty() {
        eprintln!("SKIP: no .col files under {}", game_dir().display());
        return;
    }
    eprintln!("found {} .col file(s)", found.len());

    let mut histogram: BTreeMap<u64, u64> = BTreeMap::new();
    let mut bad_size = 0;
    let mut alpha_ff = 0u64;
    let mut total_entries = 0u64;

    for path in &found {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if bytes.len() % 4 != 0 {
            bad_size += 1;
            continue;
        }
        let c = col::parse(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(c.len() * 4, bytes.len());
        histogram.entry(c.len() as u64).or_default();
        *histogram.get_mut(&(c.len() as u64)).unwrap() += 1;
        total_entries += c.len() as u64;
        for &v in c.as_slice() {
            if (v >> 24) == 0xFF {
                alpha_ff += 1;
            }
        }
    }

    eprintln!(
        "parse: {} ok, {} bad size; total entries: {}",
        histogram.values().sum::<u64>(),
        bad_size,
        total_entries
    );
    // Histogram summary: min / max / most common counts.
    let counts: Vec<u64> = histogram.keys().copied().collect();
    eprintln!(
        "u32 count min={}, max={}, distinct={}",
        counts.first().copied().unwrap_or(0),
        counts.last().copied().unwrap_or(0),
        counts.len()
    );
    let mut top: Vec<_> = histogram.iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (count, n) in top.iter().take(5) {
        eprintln!("  count {count}: {n} file(s)");
    }
    if total_entries > 0 {
        let frac = alpha_ff as f64 / total_entries as f64;
        eprintln!("alpha==0xFF fraction: {frac:.4}");
    }

    assert_eq!(bad_size, 0, "some .col files have size not divisible by 4");
    assert!(!histogram.is_empty());
}

#[test]
fn col_count_matches_sibling_gm_vertex_count() {
    // Hypothesis: for .col files whose directory also contains .gm files,
    // the u32 count equals the total vertex count of the sibling .gm.
    let mut found = Vec::new();
    find_col(&game_dir(), &mut found);
    found.sort();

    if found.is_empty() {
        eprintln!("SKIP: no .col files under {}", game_dir().display());
        return;
    }

    // Group .col files by directory; cache sibling .gm vertex counts.
    let mut dirs: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for path in &found {
        dirs.entry(path.parent().unwrap().to_path_buf()).or_default().push(path.clone());
    }

    let mut with_sibling_gm = 0u64;
    let mut matched = 0u64;
    let mut mismatch_examples: Vec<String> = Vec::new();

    for (dir, cols) in &dirs {
        // Collect sibling .gm vertex counts for this directory.
        let mut gm_counts: Vec<u64> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("gm")) {
                    if let Ok(bytes) = std::fs::read(&p) {
                        if let Some(tv) = gm_total_vertices(&bytes) {
                            gm_counts.push(tv);
                        }
                    }
                }
            }
        }
        if gm_counts.is_empty() {
            continue;
        }
        with_sibling_gm += cols.len() as u64;

        for path in cols {
            let bytes = std::fs::read(path).unwrap();
            let c = col::parse(&bytes).unwrap();
            if gm_counts.contains(&(c.len() as u64)) {
                matched += 1;
            } else if mismatch_examples.len() < 10 {
                mismatch_examples.push(format!(
                    "{}: {} entries vs gm counts {:?}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    c.len(),
                    gm_counts
                ));
            }
        }
    }

    eprintln!(
        ".col files with sibling .gm: {with_sibling_gm}; count matches some sibling .gm: {matched}"
    );
    for ex in &mismatch_examples {
        eprintln!("  MISMATCH {ex}");
    }

    if with_sibling_gm == 0 {
        eprintln!("SKIP: no .col/.gm sibling directories found");
        return;
    }
    // The hypothesis should hold for the large majority where a sibling .gm
    // exists; investigate anything below 90%.
    let frac = matched as f64 / with_sibling_gm as f64;
    assert!(
        frac > 0.9,
        "only {matched}/{with_sibling_gm} ({:.1}) .col files match a sibling .gm vertex count",
        frac * 100.0
    );
}
//! Integration tests for the `.gm` (RDF) reader against the real game files.
//!
//! Game directory: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.
//! Missing files => graceful skip.
//!
//! The key layout proof: for every file, the byte count implied by the header
//! (see gm.rs module docs) must equal the actual file size exactly.

use csp_formats::gm::{self, Head, FLAG_BSP_PRESENT, RDF_VERSION};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn game_dir() -> PathBuf {
    std::env::var("CSP_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

/// Recursively collect *.gm paths under `root` (case-insensitive extension).
fn find_gm(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_gm(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gm"))
        {
            out.push(path);
        }
    }
}

/// Byte count implied by a parsed header, per the rdf.h layout.
fn expected_size(h: &Head, g: &gm::Gm) -> u64 {
    let mut total = 72u64; // RDF_HEAD
    total += h.name_size as u64;
    total += h.names as u64 * 4;
    total += h.ntextures as u64 * 4;
    total += h.nmaterials as u64 * 56;
    total += h.nlights as u64 * 80;
    total += h.nlabels as u64 * 108;
    total += h.nobjects as u64 * 104;
    total += h.ntriangles as u64 * 6;
    total += h.nvrtbuffs as u64 * 8;
    for vb in &g.vertex_buffers {
        total += vb.size as u64;
    }
    if let Some(bsp) = &g.bsp {
        total += 12; // RDF_BSPHEAD
        total += bsp.nodes.len() as u64 * 24;
        total += bsp.vertices.len() as u64 * 12;
        total += bsp.triangles.len() as u64 * 9;
    }
    total
}

struct Stats {
    files: u64,
    size_exact: u64,
    size_mismatch: u64,
    versions: BTreeMap<u32, u64>,
    flags: BTreeMap<u32, u64>,
    vtype: BTreeMap<i32, u64>,
    bsp_present: u64,
    name_offsets_bad: u64,
    tri_index_overflow: u64,
    obj_ranges_bad: u64,
    total_triangles: u64,
    total_vertices: u64,
    max_tri_index: u64,
}

impl Stats {
    fn new() -> Self {
        Stats {
            files: 0,
            size_exact: 0,
            size_mismatch: 0,
            versions: BTreeMap::new(),
            flags: BTreeMap::new(),
            vtype: BTreeMap::new(),
            bsp_present: 0,
            name_offsets_bad: 0,
            tri_index_overflow: 0,
            obj_ranges_bad: 0,
            total_triangles: 0,
            total_vertices: 0,
            max_tri_index: 0,
        }
    }
}

/// Versions this reader fully supports (byte-exact accounting). The engine
/// source (refs/storm-engine) defines RDF_VERSION '1.05'; the game also ships
/// '1.06' files with an identical layout. Legacy versions '1.01'/'1.02' (5
/// dev-leftover files: sphere.gm, light.gm, sky*.gm — not referenced by any
/// game script/config, dated 2023-05-06, sitting in the MODELS root) use a
/// different layout and are tracked separately as documented exceptions.
fn is_current_version(v: u32) -> bool {
    matches!(v, 0x312E3035 | 0x312E3036)
}

#[test]
fn parses_all_real_gm_files() {
    let mut found = Vec::new();
    find_gm(&game_dir(), &mut found);
    found.sort();

    if found.is_empty() {
        eprintln!("SKIP: no .gm files under {}", game_dir().display());
        return;
    }
    eprintln!("found {} .gm file(s)", found.len());

    let mut st = Stats::new();
    let mut mismatch_examples: Vec<String> = Vec::new();
    let mut legacy: BTreeMap<u32, u64> = BTreeMap::new();

    for path in &found {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let ver = if bytes.len() >= 4 {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            0
        };
        if !is_current_version(ver) {
            *legacy.entry(ver).or_default() += 1;
            // Legacy layout: must not panic, parse outcome not asserted.
            let _ = gm::parse(&bytes);
            continue;
        }
        let g = gm::parse(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        st.files += 1;
        *st.versions.entry(g.head.version).or_default() += 1;
        *st.flags.entry(g.head.flags).or_default() += 1;
        if g.head.flags & FLAG_BSP_PRESENT != 0 {
            st.bsp_present += 1;
        }
        for vb in &g.vertex_buffers {
            *st.vtype.entry(vb.vtype).or_default() += 1;
        }

        // 1. Exact size accounting — the layout proof.
        let exp = expected_size(&g.head, &g);
        if exp == bytes.len() as u64 {
            st.size_exact += 1;
        } else {
            st.size_mismatch += 1;
            if mismatch_examples.len() < 10 {
                mismatch_examples.push(format!(
                    "{}: expected {exp}, actual {}",
                    path.display(),
                    bytes.len()
                ));
            }
        }

        // 2. Internal consistency.
        st.total_triangles += g.triangles.len() as u64;
        st.total_vertices += g.total_vertices() as u64;
        for tri in &g.triangles {
            for &idx in &tri.v {
                st.max_tri_index = st.max_tri_index.max(idx as u64);
                if idx as u64 >= g.total_vertices() as u64 && g.total_vertices() > 0 {
                    st.tri_index_overflow += 1;
                }
            }
        }
        for obj in &g.objects {
            if obj.material >= g.head.nmaterials as i32 && g.head.nmaterials > 0 {
                st.obj_ranges_bad += 1;
            }
            if obj.vertex_buff >= g.head.nvrtbuffs as i32 && g.head.nvrtbuffs > 0 {
                st.obj_ranges_bad += 1;
            }
            let (lo, hi) = if obj.striangle >= 0 {
                (obj.striangle, obj.striangle + obj.ntriangles)
            } else {
                (0, 0)
            };
            if hi > g.head.ntriangles as i32 {
                st.obj_ranges_bad += 1;
            }
            let _ = lo;
        }
        // Name offsets must resolve (or be legitimately absent).
        for off in g.names.iter().chain(g.tname.iter()) {
            if g.string_at(*off).is_none() {
                st.name_offsets_bad += 1;
            }
        }
    }

    eprintln!(
        "files: {} | size-exact: {} | size-mismatch: {}",
        st.files, st.size_exact, st.size_mismatch
    );
    eprintln!("versions: {:?}", st.versions);
    eprintln!("flags: {:?}", st.flags);
    eprintln!("vertex-buffer types: {:?}", st.vtype);
    eprintln!("bsp present: {}", st.bsp_present);
    eprintln!(
        "triangles total: {} | vertices total: {} | max tri index: {}",
        st.total_triangles, st.total_vertices, st.max_tri_index
    );
    eprintln!(
        "name offsets unresolvable: {} | obj ranges bad: {} | tri index overflow: {}",
        st.name_offsets_bad, st.obj_ranges_bad, st.tri_index_overflow
    );
    eprintln!("legacy-version files (documented exceptions, layout differs): {legacy:?}");
    for ex in &mismatch_examples {
        eprintln!("  MISMATCH {ex}");
    }

    assert_eq!(st.size_mismatch, 0, "layout size accounting failed for some files");
    assert_eq!(st.tri_index_overflow, 0, "triangle index out of vertex range");
    assert_eq!(st.name_offsets_bad, 0, "unresolvable name offsets");
    assert_eq!(st.obj_ranges_bad, 0, "object range violations");
}

#[test]
fn arm1_gm_header_byte_exact() {
    // RESOURCE/MODELS/Ammo/arm1.gm — surveyed 2026-12-21:
    // version 0x312E3035, flags 2 (BSP present), name_size 61, names 5,
    // ntextures 1, nmaterials 1, nlights 0, nlabels 0, nobjects 1,
    // ntriangles 111, nvrtbuffs 1.
    let path = game_dir().join("RESOURCE/MODELS/Ammo/arm1.gm");
    if !path.exists() {
        eprintln!("SKIP: {} not found", path.display());
        return;
    }
    let bytes = std::fs::read(&path).unwrap();
    let g = gm::parse(&bytes).unwrap();
    let h = &g.head;
    assert_eq!(h.version, RDF_VERSION);
    assert_eq!(h.flags, FLAG_BSP_PRESENT);
    assert_eq!(h.name_size, 61);
    assert_eq!(h.names, 5);
    assert_eq!(h.ntextures, 1);
    assert_eq!(h.nmaterials, 1);
    assert_eq!(h.nlights, 0);
    assert_eq!(h.nlabels, 0);
    assert_eq!(h.nobjects, 1);
    assert_eq!(h.ntriangles, 111);
    assert_eq!(h.nvrtbuffs, 1);
    assert_eq!(g.triangles.len(), 111);
    assert_eq!(expected_size(h, &g) as u64, bytes.len() as u64);
    assert!(g.bsp.is_some());
    // Texture name resolves through the string blob.
    assert!(g.texture_name(0).is_some());
}

#[test]
fn truncated_input_does_not_panic() {
    // Best-effort contract: every truncation of a real file must yield Err or
    // a valid parse — never a panic.
    let path = game_dir().join("RESOURCE/MODELS/Ammo/arm1.gm");
    let Some(bytes) = std::fs::read(&path).ok() else {
        eprintln!("SKIP: {} not found", path.display());
        return;
    };
    for cut in [0, 1, 35, 36, 71, 72, 73, 100, bytes.len() / 2, bytes.len() - 1] {
        let _ = gm::parse(&bytes[..cut]); // must not panic
    }
    let _ = gm::parse(&[]);
    let _ = gm::parse(&[0xFF; 8]);
}
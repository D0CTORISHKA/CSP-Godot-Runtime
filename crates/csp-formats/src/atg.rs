//! Lenient parser for `.atg` files — text dumps produced by the Max exporter
//! that accompany Storm Engine scene models (`.gm`).
//!
//! The format is *not* standardised: real files in
//! `E:\Games\Corsairs Ship Pack\RESOURCE` are line-oriented dumps mixing
//! several kinds of records, plus exporter junk. Observed record shapes:
//!
//! ```text
//! LOCATOR                              <- bare locator header (identity matrix)
//! 1.000000, 0.000000, 0.000000, 0.000000,   <- 4 rows x 4 floats (row-major)
//! 0.000000, 1.000000, 0.000000, 0.000000,
//! 0.000000, 0.000000, 1.000000, 0.000000,
//! 0.000000, 0.000000, 0.000000, 1.000000,
//!
//! LOCATOR ADDED TO HIERARCHY: reload1_back   <- named locator header
//! 0.724018, 0.000000, 0.689781, 0.000000,
//! ...
//! 69.929581, 23.420622, -65.812828, 1.000000,  <- D3D row-vector: translation in last row
//! group_name: reload
//! name: reload1_back
//!
//! lambert73SG                           <- material block: name line,
//! 0.000000                                one float per line, then
//! 0.800000                                  Texture : '<path>'
//! 2.000000
//! 0.000000
//! 0
//! 0.000000
//! 1.000000
//! 0.000000
//! Texture : 'C:/Users/.../ivy1.tga'
//!
//! can't get UV[1] for uvSet: 1           <- exporter junk, skipped
//! ```
//!
//! # Parsing strategy (best effort, never panics, never fails)
//!
//! * A line starting with `LOCATOR` (case-insensitive) opens a locator. The
//!   text after the last `:` in the header is the locator name (absent for a
//!   bare `LOCATOR`). The parser then consumes up to 4 following non-empty
//!   lines that each parse as exactly 4 comma-separated floats; if fewer than
//!   4 parse, the record is dropped and parsing resumes at the first bad line.
//! * `group_name:` / `name:` lines following a locator matrix annotate the
//!   most recent locator (they duplicate the header name).
//! * A material block is detected heuristically: a non-float line whose next
//!   non-empty line parses as floats is treated as a material name; the float
//!   lines after it become [`Material::values`], and an optional following
//!   `Texture : '...'` line becomes [`Material::texture`]. Junk lines (e.g.
//!   the `can't get UV...` runs) are skipped because they are not followed by
//!   float lines. The heuristic can mislabel junk as a material name in
//!   pathological exports; that is accepted for a best-effort reader.
//! * Orphan float rows (not preceded by a material name) are skipped.
//!
//! Matrix layout: row-major, exactly as written — rows of 4 floats, last row
//! is the translation row in the D3D row-vector convention used by the engine.

use crate::Result;

/// A locator record: optional name/group plus a 4x4 row-major matrix.
#[derive(Debug, Clone)]
pub struct Locator {
    /// Locator name, from the header (`LOCATOR ADDED TO HIERARCHY: <name>`)
    /// or a following `name:` line. `None` for bare `LOCATOR` records.
    pub name: Option<String>,
    /// Group name, from a `group_name:` line. `None` when absent.
    pub group: Option<String>,
    /// Row-major matrix as written: `matrix[row][col]`. In the engine's D3D
    /// row-vector convention the translation lives in the last row.
    pub matrix: [[f32; 4]; 4],
}

impl Locator {
    /// Translation component (last row, first three columns), as written.
    pub fn translation(&self) -> [f32; 3] {
        let r = &self.matrix[3];
        [r[0], r[1], r[2]]
    }
}

/// A material record from an exporter dump.
#[derive(Debug, Clone)]
pub struct Material {
    /// Material/shader name line (e.g. `lambert73SG`, `file60SG`). May be
    /// mislabelled exporter junk in pathological files (see module docs).
    pub name: String,
    /// Scalar values listed under the name, in file order (one float per line
    /// in observed files; each line may hold several comma-separated floats).
    pub values: Vec<f32>,
    /// Texture path from a `Texture : '...'` line, quotes stripped. `None`
    /// when the block has no texture line.
    pub texture: Option<String>,
}

/// Parsed `.atg` dump.
#[derive(Debug, Clone, Default)]
pub struct Atg {
    locators: Vec<Locator>,
    materials: Vec<Material>,
}

impl Atg {
    /// Best-effort parse of `.atg` text. Never returns `Err` — unparseable
    /// content is skipped, not fatal. [`Error`] is kept in the signature for
    /// API symmetry with the binary readers.
    pub fn parse(text: &str) -> Result<Atg> {
        let lines: Vec<&str> = text.lines().collect();
        let mut atg = Atg::default();
        let mut i = 0usize;

        while i < lines.len() {
            let line = lines[i].trim();
            i += 1;

            if line.is_empty() {
                continue;
            }

            // --- LOCATOR header -------------------------------------------------
            if line.len() >= 7 && line[..7].eq_ignore_ascii_case("LOCATOR") {
                let name = line
                    .rsplit_once(':')
                    .map(|(_, n)| n.trim().to_string())
                    .filter(|n| !n.is_empty());

                // Consume up to 4 following non-empty float rows.
                let mut rows: Vec<[f32; 4]> = Vec::new();
                let mut j = i;
                while j < lines.len() && rows.len() < 4 {
                    let l = lines[j].trim();
                    j += 1;
                    if l.is_empty() {
                        continue;
                    }
                    match parse_float_row(l) {
                        Some(v) if v.len() == 4 => {
                            rows.push([v[0], v[1], v[2], v[3]]);
                        }
                        _ => break, // not a matrix row: stop here
                    }
                }

                if rows.len() == 4 {
                    atg.locators.push(Locator {
                        name,
                        group: None,
                        matrix: [rows[0], rows[1], rows[2], rows[3]],
                    });
                    i = j; // matrix consumed
                }
                // else: malformed record — header skipped, bad line re-examined
                // by the main loop.
                continue;
            }

            // --- locator annotations ----------------------------------------------
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                if key.eq_ignore_ascii_case("group_name") {
                    if let Some(last) = atg.locators.last_mut() {
                        last.group = Some(v.trim().to_string());
                    }
                    continue;
                }
                if key.eq_ignore_ascii_case("name") {
                    if let Some(last) = atg.locators.last_mut() {
                        last.name = Some(v.trim().to_string());
                    }
                    continue;
                }
            }

            // --- orphan float rows (no material name in front) -----------------------
            if parse_float_row(line).is_some() {
                continue;
            }

            // --- material block (heuristic) ----------------------------------------
            // A non-float line starts a material block only if the next non-empty
            // line parses as floats.
            let mut j = i;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            let starts_material = j < lines.len() && parse_float_row(lines[j].trim()).is_some();
            if !starts_material {
                continue; // junk (e.g. "can't get UV[1] for uvSet: 1") — skip
            }

            let mut values: Vec<f32> = Vec::new();
            let mut k = i;
            while k < lines.len() {
                let l = lines[k].trim();
                if l.is_empty() {
                    k += 1;
                    continue;
                }
                match parse_float_row(l) {
                    Some(v) => {
                        values.extend(v);
                        k += 1;
                    }
                    None => break,
                }
            }

            // Optional `Texture : '...'` line right after the values.
            let mut texture = None;
            if k < lines.len() {
                let l = lines[k].trim();
                if l.len() >= 7 && l[..7].eq_ignore_ascii_case("Texture") {
                    texture = l
                        .split_once(':')
                        .map(|(_, v)| unquote(v.trim()))
                        .filter(|s| !s.is_empty());
                    k += 1;
                }
            }

            atg.materials.push(Material {
                name: line.to_string(),
                values,
                texture,
            });
            i = k;
        }

        Ok(atg)
    }

    /// Locator records in file order.
    pub fn locators(&self) -> &[Locator] {
        &self.locators
    }

    /// Material records in file order.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }
}

/// Parse a line of comma-separated floats. Empty parts (trailing commas, as
/// seen in real matrix rows) are ignored; the line is rejected only if it has
/// no parseable part or any non-empty part fails to parse.
fn parse_float_row(line: &str) -> Option<Vec<f32>> {
    let mut out = Vec::new();
    for part in line.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        out.push(p.parse::<f64>().ok()? as f32);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Strip one pair of matching quotes ('...' or "...") from a string.
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 2
        && ((b[0] == b'\'' && b[b.len() - 1] == b'\'') || (b[0] == b'"' && b[b.len() - 1] == b'"'))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}
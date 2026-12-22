//! `csp-formats` — readers for Corsairs Ship Pack / Storm Engine asset formats.
//!
//! All formats are little-endian (Windows x86). Ground truth sources, in order of
//! authority:
//!   1. The actual game files in `E:\Games\Corsairs Ship Pack` (validated by tests)
//!   2. Engine source: `refs/storm-engine/src/libs/**`
//!   3. Binary templates: `refs/seadogs-file-formats/templates/010Editor/*.bt`
//!
//! Implemented so far:
//!   * [`tx`] — `.tx` texture container (DXT1/3/5 + raw D3D formats) — layout
//!     confirmed against real files and `renderer/src/texture.h`
//!   * [`an`] — skeletal animation — layout confirmed byte-exact against
//!     `amazon.an` (181 944 bytes)
//!   * [`ani`] — `.ani` text INI referencing `.an` sets
//!   * [`atg`] — `.atg` text locator/material dump (lenient parser)
//!   * [`ini`] — generic INI (engine.ini, options, Fonts.ini, interfaces.ini...)
//!   * [`gm`] — `.gm` static geometry (RDF format) — **validated 2026-12-22**:
//!     all 8659 current-version files (v1.05 ×8178, v1.06 ×481) parse with
//!     byte-exact size accounting; 5 legacy dev-leftover files (v1.01/v1.02)
//!     use a different layout and are documented exceptions
//!   * [`col`] — `.col` vertex-color sidecar (raw u32 array) — **validated
//!     2026-12-22**: all 14944 files parse; 14920 (99.84%) match a sibling
//!     `.gm` vertex count exactly (the engine ignores a `.col` when counts
//!     differ — the runtime must replicate that)
//!
//! Not implemented yet: `.ptc`, `.grs`, `.xps`, `.zap`, `.dat`, `.tf`,
//! `.ani` mips for cubemaps, script `.c` VM.

pub mod an;
pub mod ani;
pub mod atg;
pub mod col;
pub mod error;
pub mod gm;
pub mod ini;
pub mod tx;

pub use error::{Error, Result};
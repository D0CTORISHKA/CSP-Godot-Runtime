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
//!   * [`gm`] — `.gm` static geometry (RDF format) — **code complete, tests
//!     not yet run** (2026-12-21); known issues pending empirical validation
//!   * [`col`] — `.col` vertex-color sidecar (raw u32 array) — **code
//!     complete, tests not yet run** (2026-12-21)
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
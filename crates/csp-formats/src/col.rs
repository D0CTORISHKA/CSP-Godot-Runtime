//! `.col` vertex-color sidecar reader.
//!
//! Ground truth: `getColData()` in
//! `refs/storm-engine/src/libs/geometry/src/geom_static.cpp` — the engine
//! reads the whole file as a raw array of little-endian u32 (one entry per
//! `sizeof(uint32_t)` bytes) and, in `GEOM::GEOM`, applies entry *i* as
//! vertex *i*'s packed color **only when** `colData.size() == nvertices`,
//! i.e. the count equals the total vertex count of the accompanying `.gm`
//! (sum over its vertex-buffer descriptors of `size / stride`, where
//! `stride = 36 + (type & 3) * 8 + (type >> 2) * 8`). If the counts differ,
//! the engine silently ignores the file (colors stay whatever the .gm stored).
//!
//! Path convention (geometry.cpp ~line 126): `resource\models\<model>_<variant>.col`
//! lives next to `<model>.gm`.
//!
//! The u32 values are D3DCOLOR (in-memory order: byte0=B, byte1=G, byte2=R,
//! byte3=A). This reader does not interpret them — consumers unpack as needed.

use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// Parsed `.col` file: one packed D3DCOLOR (u32) per geometry vertex.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Col {
    /// Packed vertex colors in file order (little-endian u32).
    /// D3DCOLOR memory layout: byte0=B, byte1=G, byte2=R, byte3=A.
    pub colors: Vec<u32>,
}

impl Col {
    /// Number of color entries (== file size / 4).
    #[inline]
    pub fn len(&self) -> usize {
        self.colors.len()
    }

    /// True if the file contained zero entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }

    /// Borrow the colors as a slice.
    #[inline]
    pub fn as_slice(&self) -> &[u32] {
        &self.colors
    }
}

/// Parse a `.col` from bytes: a raw array of little-endian u32.
///
/// Errors (panic-free) if the length is not a multiple of 4.
pub fn parse(bytes: &[u8]) -> Result<Col> {
    if bytes.len() % 4 != 0 {
        return Err(Error::Msg(format!(
            "col size {} is not a multiple of 4",
            bytes.len()
        )));
    }
    let mut colors = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        colors.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(Col { colors })
}

/// Read a `.col` file from disk and parse it.
pub fn load(path: &Path) -> Result<Col> {
    let bytes = fs::read(path)?;
    parse(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_roundtrip_little_endian() {
        let bytes = [0x78u8, 0x56, 0x34, 0x12, 0x00, 0x00, 0x00, 0xFF];
        let c = parse(&bytes).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c.colors[0], 0x12345678);
        assert_eq!(c.colors[1], 0xFF000000);
    }

    #[test]
    fn parse_rejects_unaligned_size() {
        assert!(parse(&[0u8; 6]).is_err());
        assert!(parse(&[]).unwrap().is_empty());
    }

    #[test]
    fn load_missing_file_is_io_error() {
        assert!(load(Path::new("Z:/definitely/missing/xyz.col")).is_err());
    }
}
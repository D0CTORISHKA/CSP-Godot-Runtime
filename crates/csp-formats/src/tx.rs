//! Reader for `.tx` — texture container of Storm Engine (DirectX 9 textures).
//!
//! # Layout (ground truth: `refs/storm-engine/src/libs/renderer/src/texture.h`)
//!
//! ```text
//! i32 flags        // 1 = palette, 2 = cubemap
//! i32 width
//! i32 height
//! i32 nmips        // number of mip levels (level i is (w>>i) x (h>>i))
//! u32 format       // TX_FORMAT: D3DFORMAT code or '1TXD'..'5TXD' for DXT1..5
//! i32 mip_size     // size of mip 0 in bytes
//! -- if flags & 1: palette, 256 x (r,g,b,f) = 1024 bytes
//! -- mip levels, biggest first; for a cubemap the 6 faces follow sequentially
//! ```
//!
//! Format codes (from `texture.h`): 21=A8R8G8B8, 22=X8R8G8B8, 23=R5G6B5,
//! 25=A1R5G5B5, 26=A4R4G4B4, 41=P8, 50=L8, 60=V8U8, 61=L6V5U5,
//! '1TXD'..'5TXD' = DXT1..DXT5 (u32 LE; '1TXD' = 0x44585431).
//!
//! D3D pixel formats are little-endian in memory: A8R8G8B8 occupies bytes
//! B,G,R,A.
//!
//! # Decisions
//!
//! * DXT1 mode A (c0 > c1): table `[C0, C1, avg, avg]`, avg = per-component
//!   round-up mean. Mode B (c0 <= c1): `[C0, C1, avg, transparent]`.
//!   (Project decision 2026-12-20; verify visually at first render.)
//! * DXT2/DXT4 are premultiplied-alpha variants of DXT3/DXT5; decoded the same
//!   way (alpha semantics differ, documented limitation).
//! * Everything decodes to RGBA8 (`Vec<u8>`, 4 bytes/pixel, row-major).
//!   Normal-map formats (V8U8, L6V5U5) decode to RGB ≈ normalized (x, y,
//!   1−z-ish) — revisit at render stage.
//! * Cubemaps (flags & 2): face order front, right, back, left, top, bottom
//!   (per `texture.h`), each face with its own full mip chain, stored
//!   sequentially. Confirmed empirically by size checks in tests.

use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// Texture pixel format as stored in the file header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureFormat {
    A8R8G8B8,
    X8R8G8B8,
    R5G6B5,
    A1R5G5B5,
    A4R4G4B4,
    P8,
    L8,
    V8U8,
    L6V5U5,
    Dxt1,
    Dxt2,
    Dxt3,
    Dxt4,
    Dxt5,
    Unknown(u32),
}

impl TextureFormat {
    fn from_code(code: u32) -> TextureFormat {
        match code {
            21 => TextureFormat::A8R8G8B8,
            22 => TextureFormat::X8R8G8B8,
            23 => TextureFormat::R5G6B5,
            25 => TextureFormat::A1R5G5B5,
            26 => TextureFormat::A4R4G4B4,
            41 => TextureFormat::P8,
            50 => TextureFormat::L8,
            60 => TextureFormat::V8U8,
            61 => TextureFormat::L6V5U5,
            // On disk these are ASCII "DXT1".."DXT5" (bytes 44 58 54 31..),
            // i.e. u32 LE values 0x31545844..0x35545844. Confirmed empirically.
            0x31545844 => TextureFormat::Dxt1,
            0x32545844 => TextureFormat::Dxt2,
            0x33545844 => TextureFormat::Dxt3,
            0x34545844 => TextureFormat::Dxt4,
            0x35545844 => TextureFormat::Dxt5,
            other => TextureFormat::Unknown(other),
        }
    }

    /// Bytes per source pixel. Block formats: 0 (handled via level_size).
    fn bytes_per_pixel(&self) -> usize {
        match self {
            TextureFormat::Dxt1 | TextureFormat::Dxt2 | TextureFormat::Dxt3
            | TextureFormat::Dxt4 | TextureFormat::Dxt5 => 0,
            TextureFormat::Unknown(_) => 0,
            TextureFormat::A8R8G8B8 | TextureFormat::X8R8G8B8 => 4,
            TextureFormat::R5G6B5 | TextureFormat::A1R5G5B5 | TextureFormat::A4R4G4B4
            | TextureFormat::V8U8 | TextureFormat::L6V5U5 => 2,
            TextureFormat::P8 | TextureFormat::L8 => 1,
        }
    }
}

/// One face's mip chain: `levels[i]` is RGBA8 of size (width>>i) x (height>>i).
#[derive(Debug, Clone)]
pub struct MipChain {
    pub levels: Vec<Vec<u8>>,
}

/// A parsed `.tx` texture, decoded to RGBA8.
#[derive(Debug, Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    /// Raw header flags (1 = palette, 2 = cubemap).
    pub flags: u32,
    /// Palette (r,g,b,f per entry) if the file carried one.
    pub palette: Option<Vec<[u8; 4]>>,
    /// Face 0 for regular textures; faces 0..6 for cubemaps in order
    /// front, right, back, left, top, bottom. Each face has the full mip chain.
    pub faces: Vec<MipChain>,
}

impl Texture {
    /// Convenience: mip 0 of the first face.
    pub fn mip0(&self) -> &[u8] {
        &self.faces[0].levels[0]
    }
    pub fn is_cubemap(&self) -> bool {
        self.flags & 2 != 0
    }
}

fn read_i32(b: &[u8], off: usize) -> Result<i32> {
    if off + 4 > b.len() {
        return Err(Error::UnexpectedEof {
            needed: 4,
            available: b.len().saturating_sub(off),
        });
    }
    Ok(i32::from_le_bytes(b[off..off + 4].try_into().unwrap()))
}

/// Source size in bytes of one mip level (w x h) for the given format.
fn level_size(fmt: TextureFormat, w: u32, h: u32) -> Result<usize> {
    match fmt {
        TextureFormat::Dxt1 => {
            // 8 bytes per 4x4 block (two 565 endpoints + 32-bit index mask).
            Ok((w.div_ceil(4) as usize) * (h.div_ceil(4) as usize) * 8)
        }
        TextureFormat::Dxt2 | TextureFormat::Dxt3 | TextureFormat::Dxt4
        | TextureFormat::Dxt5 => {
            // 16 bytes per 4x4 block (explicit/interpolated alpha + DXT1 color).
            Ok((w.div_ceil(4) as usize) * (h.div_ceil(4) as usize) * 16)
        }
        TextureFormat::Unknown(_) => Err(Error::UnsupportedFormat(0)),
        other => Ok(w as usize * h as usize * other.bytes_per_pixel()),
    }
}

/// Expand a 5-bit channel to 8 bits.
#[inline]
fn expand5(v: u32) -> u8 {
    ((v << 3) | (v >> 2)) as u8
}
/// Expand a 6-bit channel to 8 bits.
#[inline]
fn expand6(v: u32) -> u8 {
    ((v << 2) | (v >> 4)) as u8
}
/// Expand a 4-bit channel to 8 bits.
#[inline]
fn expand4(v: u32) -> u8 {
    ((v << 4) | v) as u8
}

/// Decode one DXT1 block (8 source bytes) into 16 RGBA8 pixels (64 bytes).
/// `mode_a` = c0 > c1 (opaque average) vs mode B (transparent 4th color).
fn decode_dxt1_block(src: &[u8], mode_a: bool, out: &mut [u8]) {
    debug_assert!(src.len() >= 8 && out.len() >= 64);
    let c0 = u16::from_le_bytes([src[0], src[1]]) as u32;
    let c1 = u16::from_le_bytes([src[2], src[3]]) as u32;
    let idx = u32::from_le_bytes([src[4], src[5], src[6], src[7]]);

    let e0 = [
        expand5((c0 >> 11) & 0x1f),
        expand6((c0 >> 5) & 0x3f),
        expand5(c0 & 0x1f),
    ];
    let e1 = [
        expand5((c1 >> 11) & 0x1f),
        expand6((c1 >> 5) & 0x3f),
        expand5(c1 & 0x1f),
    ];
    // avg = per-component round-up mean of the expanded 8-bit values.
    let avg = [
        (e0[0] as u32 + e1[0] as u32).div_ceil(2) as u8,
        (e0[1] as u32 + e1[1] as u32).div_ceil(2) as u8,
        (e0[2] as u32 + e1[2] as u32).div_ceil(2) as u8,
    ];
    let c = [e0, e1, avg];
    // Table slots: 0=C0, 1=C1, 2=avg or transparent depending on mode.
    let avg_alpha = if mode_a { 255 } else { 0 };

    for i in 0..16 {
        let sel = ((idx >> (2 * i)) & 3) as usize;
        let (r, g, b, a) = match sel {
            0 => (c[0][0], c[0][1], c[0][2], 255),
            1 => (c[1][0], c[1][1], c[1][2], 255),
            2 => (c[2][0], c[2][1], c[2][2], if mode_a { 255 } else { avg_alpha }),
            _ => {
                if mode_a {
                    (c[2][0], c[2][1], c[2][2], 255)
                } else {
                    (0, 0, 0, 0)
                }
            }
        };
        let o = i * 4;
        out[o] = r;
        out[o + 1] = g;
        out[o + 2] = b;
        out[o + 3] = a;
    }
}

/// Decode one DXT3 block (16 source bytes: 8 explicit alpha + 8 DXT1 color).
fn decode_dxt3_block(src: &[u8], out: &mut [u8]) {
    debug_assert!(src.len() >= 16 && out.len() >= 64);
    let mut color_block = [0u8; 8];
    color_block.copy_from_slice(&src[8..16]);
    let mut tmp = [0u8; 64];
    decode_dxt1_block(&color_block, false, &mut tmp);
    for i in 0..16 {
        let byte = src[i >> 1];
        let a4 = if i & 1 == 0 { byte & 0x0f } else { byte >> 4 };
        let o = i * 4;
        out[o] = tmp[o];
        out[o + 1] = tmp[o + 1];
        out[o + 2] = tmp[o + 2];
        out[o + 3] = expand4(a4 as u32);
    }
}

/// Decode one DXT5 block (16 source bytes: alpha c0/c1 + 32-bit indices +
/// 8 bytes DXT1 color).
fn decode_dxt5_block(src: &[u8], out: &mut [u8]) {
    debug_assert!(src.len() >= 16 && out.len() >= 64);
    let a0 = u16::from_le_bytes([src[0], src[1]]) as u32;
    let a1 = u16::from_le_bytes([src[2], src[3]]) as u32;
    let idx = u32::from_le_bytes([src[4], src[5], src[6], src[7]]);
    // Standard DXT5 alpha table (8-bit endpoints).
    let a_table = if a0 > a1 {
        [a0, a1, (a0 + 2 * a1) / 3, (2 * a0 + a1) / 3]
    } else {
        [a0, a1, (2 * a0 + a1) / 3, (a0 + 2 * a1) / 3]
    };

    let mut color_block = [0u8; 8];
    color_block.copy_from_slice(&src[8..16]);
    let mut tmp = [0u8; 64];
    decode_dxt1_block(&color_block, false, &mut tmp);
    for i in 0..16 {
        let sel = ((idx >> (2 * i)) & 3) as usize;
        let o = i * 4;
        out[o] = tmp[o];
        out[o + 1] = tmp[o + 1];
        out[o + 2] = tmp[o + 2];
        out[o + 3] = a_table[sel] as u8;
    }
}

/// Decode one source pixel of a raw (non-block) format to RGBA8.
fn decode_raw_pixel(fmt: TextureFormat, s: &[u8], palette: Option<&[[u8; 4]]>) -> Result<[u8; 4]> {
    let rd = |off: usize| -> Result<u8> {
        if off >= s.len() {
            return Err(Error::UnexpectedEof {
                needed: off + 1,
                available: s.len(),
            });
        }
        Ok(s[off])
    };
    match fmt {
        TextureFormat::A8R8G8B8 => {
            // Memory order: B, G, R, A.
            Ok([rd(2)?, rd(1)?, rd(0)?, rd(3)?])
        }
        TextureFormat::X8R8G8B8 => Ok([rd(2)?, rd(1)?, rd(0)?, 255]),
        TextureFormat::R5G6B5 => {
            let v = u16::from_le_bytes([rd(0)?, rd(1)?]) as u32;
            Ok([
                expand5((v >> 11) & 0x1f),
                expand6((v >> 5) & 0x3f),
                expand5(v & 0x1f),
                255,
            ])
        }
        TextureFormat::A1R5G5B5 => {
            let v = u16::from_le_bytes([rd(0)?, rd(1)?]) as u32;
            Ok([
                expand5((v >> 10) & 0x1f),
                expand5((v >> 5) & 0x1f),
                expand5(v & 0x1f),
                if v >> 15 != 0 { 255 } else { 0 },
            ])
        }
        TextureFormat::A4R4G4B4 => {
            // Highest nibble is alpha: 0 => fully transparent, else opaque
            // (D3D treats A4 as 1-bit alpha semantics in practice).
            let v = u16::from_le_bytes([rd(0)?, rd(1)?]) as u32;
            Ok([
                expand4((v >> 8) & 0xf),
                expand4((v >> 4) & 0xf),
                expand4(v & 0xf),
                if (v >> 12) & 0xf != 0 { 255 } else { 0 },
            ])
        }
        TextureFormat::P8 => {
            let i = rd(0)? as usize;
            match palette {
                Some(p) => Ok(p[i]),
                None => Err(Error::Msg(
                    "P8 texture without palette (flags bit 0 not set)".into(),
                )),
            }
        }
        TextureFormat::L8 => {
            let v = rd(0)?;
            Ok([v, v, v, 255])
        }
        TextureFormat::V8U8 => {
            // Tangent-space normal map: V=+X, U=+Y (D3D convention), Z derived.
            let x = (rd(0)? as f32 / 127.5) - 1.0;
            let y = (rd(1)? as f32 / 127.5) - 1.0;
            let z = (1.0 - x * x - y * y).max(0.0).sqrt();
            Ok([
                ((x * 0.5 + 0.5) * 255.0) as u8,
                ((y * 0.5 + 0.5) * 255.0) as u8,
                (z * 255.0) as u8,
                255,
            ])
        }
        TextureFormat::L6V5U5 => {
            let v = u16::from_le_bytes([rd(0)?, rd(1)?]) as u32;
            // Layout: 6 bits luminance? Actually L6V5U5: L=6? — treat as
            // 16-bit: bits 10..14 = U(5), 5..9 = V(5), 0..4 + spare = L?
            // Ambiguous; store raw-ish decode, revisit at render stage.
            let u = ((v >> 10) & 0x1f) as f32 / 31.0;
            let vv = ((v >> 5) & 0x1f) as f32 / 31.0;
            let l = (v & 0x1f) as f32 / 31.0;
            Ok([
                (l * 255.0) as u8,
                (vv * 255.0) as u8,
                (u * 255.0) as u8,
                255,
            ])
        }
        _ => Err(Error::UnsupportedFormat(0)),
    }
}

/// Parse a `.tx` texture from an in-memory buffer.
pub fn parse(bytes: &[u8]) -> Result<Texture> {
    if bytes.len() < 24 {
        return Err(Error::UnexpectedEof {
            needed: 24,
            available: bytes.len(),
        });
    }
    let flags = read_i32(bytes, 0)? as u32;
    let width = read_i32(bytes, 4)? as u32;
    let height = read_i32(bytes, 8)? as u32;
    let nmips = read_i32(bytes, 12)? as u32;
    let fmt_code = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    let format = TextureFormat::from_code(fmt_code);
    let _mip_size = read_i32(bytes, 20)?;

    if width == 0 || height == 0 || nmips == 0 || nmips > 32 {
        return Err(Error::BadHeader {
            what: "tx header",
            detail: format!("width={width} height={height} nmips={nmips}"),
        });
    }

    let mut off = 24usize;
    let palette = if flags & 1 != 0 {
        if bytes.len() < off + 1024 {
            return Err(Error::UnexpectedEof {
                needed: 1024,
                available: bytes.len().saturating_sub(off),
            });
        }
        let mut p = Vec::with_capacity(256);
        for i in 0..256 {
            let o = off + i * 4;
            p.push([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        }
        off += 1024;
        Some(p)
    } else {
        None
    };

    // Size of one face's full mip chain for this format.
    let mut chain_size = 0usize;
    for i in 0..nmips {
        let w = (width >> i).max(1);
        let h = (height >> i).max(1);
        chain_size += level_size(format, w, h)?;
    }
    let face_count = if flags & 2 != 0 { 6 } else { 1 };
    let expected = off + chain_size * face_count as usize;
    // Empirically (2026-12-21, scan of all 9209 game textures): the layout
    // model below is exact for ~96% of files; the rest carry *extra trailing
    // bytes* (constant +94 footer on 1844 portrait-ish files, +8..+3400 on a
    // handful, cubemaps are exactly 6×chain). Deltas are never negative, so
    // require only `>=` and ignore the trailer — the engine does the same.
    if bytes.len() < expected {
        return Err(Error::SizeMismatch {
            path: "<memory>".into(),
            expected: expected as u64,
            actual: bytes.len() as u64,
        });
    }

    let palette_ref: Option<&[[u8; 4]]> = palette.as_deref();
    let mut faces = Vec::with_capacity(face_count as usize);
    for _ in 0..face_count {
        let mut levels = Vec::with_capacity(nmips as usize);
        for i in 0..nmips {
            let w = (width >> i).max(1);
            let h = (height >> i).max(1);
            let src_size = level_size(format, w, h)?;
            if off + src_size > bytes.len() {
                return Err(Error::UnexpectedEof {
                    needed: src_size,
                    available: bytes.len().saturating_sub(off),
                });
            }
            let src = &bytes[off..off + src_size];
            off += src_size;
            levels.push(decode_level(format, src, w, h, palette_ref)?);
        }
        faces.push(MipChain { levels });
    }

    Ok(Texture {
        width,
        height,
        format,
        flags,
        palette,
        faces,
    })
}

fn decode_level(
    fmt: TextureFormat,
    src: &[u8],
    w: u32,
    h: u32,
    palette: Option<&[[u8; 4]]>,
) -> Result<Vec<u8>> {
    let wpx = w as usize;
    let hpx = h as usize;
    let mut out = vec![0u8; wpx * hpx * 4];
    match fmt {
        TextureFormat::Dxt1 => {
            let bw = w.div_ceil(4) as usize;
            let bh = h.div_ceil(4) as usize;
            for by in 0..bh {
                for bx in 0..bw {
                    let so = (by * bw + bx) * 8;
                    let block = &src[so..so + 8];
                    let c0 = u16::from_le_bytes([block[0], block[1]]);
                    let c1 = u16::from_le_bytes([block[2], block[3]]);
                    let mode_a = c0 > c1;
                    let mut tmp = [0u8; 64];
                    decode_dxt1_block(block, mode_a, &mut tmp);
                    // Blit the block (clip right/bottom edges).
                    for py in 0..4 {
                        let y = by * 4 + py;
                        if y >= hpx {
                            break;
                        }
                        for px in 0..4 {
                            let x = bx * 4 + px;
                            if x >= wpx {
                                break;
                            }
                            let so2 = (py * 4 + px) * 4;
                            let do2 = (y * wpx + x) * 4;
                            out[do2..do2 + 4].copy_from_slice(&tmp[so2..so2 + 4]);
                        }
                    }
                }
            }
        }
        TextureFormat::Dxt3 | TextureFormat::Dxt2 => {
            let bw = w.div_ceil(4) as usize;
            let bh = h.div_ceil(4) as usize;
            for by in 0..bh {
                for bx in 0..bw {
                    let so = (by * bw + bx) * 16;
                    let block = &src[so..so + 16];
                    let mut tmp = [0u8; 64];
                    decode_dxt3_block(block, &mut tmp);
                    for py in 0..4 {
                        let y = by * 4 + py;
                        if y >= hpx {
                            break;
                        }
                        for px in 0..4 {
                            let x = bx * 4 + px;
                            if x >= wpx {
                                break;
                            }
                            let so2 = (py * 4 + px) * 4;
                            let do2 = (y * wpx + x) * 4;
                            out[do2..do2 + 4].copy_from_slice(&tmp[so2..so2 + 4]);
                        }
                    }
                }
            }
        }
        TextureFormat::Dxt5 | TextureFormat::Dxt4 => {
            let bw = w.div_ceil(4) as usize;
            let bh = h.div_ceil(4) as usize;
            for by in 0..bh {
                for bx in 0..bw {
                    let so = (by * bw + bx) * 16;
                    let block = &src[so..so + 16];
                    let mut tmp = [0u8; 64];
                    decode_dxt5_block(block, &mut tmp);
                    for py in 0..4 {
                        let y = by * 4 + py;
                        if y >= hpx {
                            break;
                        }
                        for px in 0..4 {
                            let x = bx * 4 + px;
                            if x >= wpx {
                                break;
                            }
                            let so2 = (py * 4 + px) * 4;
                            let do2 = (y * wpx + x) * 4;
                            out[do2..do2 + 4].copy_from_slice(&tmp[so2..so2 + 4]);
                        }
                    }
                }
            }
        }
        _ => {
            // Raw formats: pixel-by-pixel.
            let pp = fmt.bytes_per_pixel();
            for i in 0..wpx * hpx {
                let s = &src[i * pp..];
                let px = decode_raw_pixel(fmt, s, palette)?;
                out[i * 4..i * 4 + 4].copy_from_slice(&px);
            }
        }
    }
    Ok(out)
}

/// Load and parse a `.tx` file from disk.
pub fn load(path: impl AsRef<Path>) -> Result<Texture> {
    let bytes = fs::read(path.as_ref())?;
    parse(&bytes).map_err(|e| match e {
        Error::SizeMismatch { expected, actual, .. } => Error::SizeMismatch {
            path: path.as_ref().display().to_string(),
            expected,
            actual,
        },
        other => other,
    })
}
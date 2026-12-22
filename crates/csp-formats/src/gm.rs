//! `.gm` static geometry (RDF format) reader — Storm Engine scene models.
//!
//! Ground truth: `refs/storm-engine/src/libs/geometry/src/rdf.h` (packed
//! structs, `#pragma pack(1)`, little-endian) and the read order of
//! `GEOM::GEOM` in `geom_static.cpp`. The 010 Editor template `GM.bt` in
//! seadogs-file-formats describes a *different* game's format — ignore it.
//!
//! # File layout
//!
//! ```text
//! RDF_HEAD (72 B):
//!   i32 version      // 0x312E3035 = MSVC multi-char '1.05'
//!   i32 flags        // bit0 VISIBLE_PRESENT, bit1 BSP_PRESENT
//!   i32 name_size    // size of the globname blob
//!   i32 names        // count of i32 name offsets
//!   i32 ntextures    // count of i32 texture-name offsets
//!   i32 nmaterials
//!   i32 nlights
//!   i32 nlabels
//!   i32 nobjects
//!   i32 ntriangles
//!   i32 nvrtbuffs
//!   f32 bbox_size[3], f32 bbox_center[3], f32 radius
//! -- body, in this exact order (geom_static.cpp GEOM::GEOM):
//!   char globname[name_size]           // packed NUL-terminated strings
//!   i32 names[names]                  // offsets into globname
//!   i32 tname[ntextures]              // texture-name offsets into globname
//!   RDF_MATERIAL[nmaterials]           // 56 B each
//!   RDF_LIGHT[nlights]                 // 80 B each
//!   RDF_LABEL[nlabels]                 // 108 B each
//!   RDF_OBJECT[nobjects]               // 104 B each
//!   RDF_TRIANGLE[ntriangles]           // 3 x u16 = 6 B each
//!   RDF_VERTEXBUFF[nvrtbuffs]          // (i32 type, i32 size) = 8 B each —
//!                                      // ALL descriptors contiguous (the engine
//!                                      // reads them in one ReadFile call,
//!                                      // geom_static.cpp:158), NOT interleaved
//!                                      // with the data blocks
//!   vertex data: nvrtbuffs blocks      // block size bytes; stride =
//!                                      //   36 + (type&3)*8 + (type>>2)*8
//!   if flags & 2 (BSP present):
//!     RDF_BSPHEAD (3 x i32: nnodes, nvertices, ntriangles)
//!     BSP nodes[nnodes]        // 24 B each (norm 12, pd 4, bits 4, face 4)
//!     bsp vertices[nvertices]  // CVECTOR 12 B each
//!     bsp triangles[ntriangles]// 9 B each (u8 vindex[3][3])
//! ```
//!
//! # Notes
//!
//! * **Version variants in the game data** (validated 2026-12-22): the header
//!   `version` field distinguishes them. `0x312E3035` ('1.05', 8178 files) and
//!   `0x312E3036` ('1.06', 481 files) share the layout implemented here —
//!   byte-exact accounting passes for all 8659. Legacy `0x312E3031` ('1.01',
//!   sphere.gm/light.gm) and `0x312E3032` ('1.02', sky*.gm) are dev leftovers
//!   (unreferenced by any game script/config) with a different layout; they are
//!   documented exceptions in the tests, not supported here.
//! * `geom_static.cpp` lines 133-135 contain copy-paste bugs (self-assignment
//!   of `object[o].center`); do not trust them — rdf.h sizes are authoritative,
//!   and tests verify exact file-size accounting over all 8664 real files.
//! * Vertex `color` is a packed D3DCOLOR (memory order B,G,R,A → u32
//!   0xAABBGGRR).
//! * Triangle indices are u16; whether they are object-local or global vertex
//!   indices is verified empirically by tests (render stage decides).
//! * Parsing is panic-free on malformed input: every read is bounds-checked.

use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// RDF_VERSION as an MSVC multi-char constant: '1' '.' '0' '5' → 0x312E3035.
/// On disk (LE) the first four bytes are `35 30 2e 31` ("50.1").
pub const RDF_VERSION: u32 = 0x312E3035;

/// Header flags (rdf.h RDF_FLAGS).
pub const FLAG_VISIBLE_PRESENT: u32 = 1;
pub const FLAG_BSP_PRESENT: u32 = 2;

/// Object flags (rdf.h RDF_OBJECT_FLAGS).
pub const OBJ_VISIBLE: i32 = 1 << 0;
pub const OBJ_STATIC_LIGHT_ENABLE: i32 = 1 << 1;
pub const OBJ_DYNAMIC_LIGHT_ENABLE: i32 = 1 << 2;
pub const OBJ_CAST_SHADOWS_ENABLE: i32 = 1 << 3;
pub const OBJ_COLLISION_ENABLE: i32 = 1 << 4;
pub const OBJ_VERTEX_WEIGHT: i32 = 1 << 5;
pub const OBJ_MERGE: i32 = 1 << 6;
pub const OBJ_CULLENABLE: i32 = 1 << 7;

/// Texture slot types (rdf.h RDF_TEXTURE_TYPE).
pub const TEXTURE_NONE: i32 = 0;
pub const TEXTURE_BASE: i32 = 1;
pub const TEXTURE_NORMAL: i32 = 2;

/// Light types (rdf.h RDF_LIGHT_TYPE).
pub const LIGHT_POINT: i32 = 0;
pub const LIGHT_SPOT: i32 = 1;
pub const LIGHT_DIRECTIONAL: i32 = 2;

/// A 3-component float vector (CVECTOR in the engine).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CVector {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// RDF_HEAD — 72 bytes, packed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Head {
    /// Always 0x312E3035 ('1.05') in game files; kept raw for lenience.
    pub version: u32,
    /// Bit 0 = VISIBLE_PRESENT, bit 1 = BSP_PRESENT.
    pub flags: u32,
    /// Size of the globname string blob in bytes.
    pub name_size: u32,
    /// Count of i32 offsets into globname (object/label/material/light names).
    pub names: u32,
    /// Count of i32 texture-name offsets into globname.
    pub ntextures: u32,
    pub nmaterials: u32,
    pub nlights: u32,
    pub nlabels: u32,
    pub nobjects: u32,
    pub ntriangles: u32,
    pub nvrtbuffs: u32,
    pub bbox_size: CVector,
    pub bbox_center: CVector,
    pub radius: f32,
}

/// Bounds-checked little-endian cursor over the file bytes.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| {
            Error::Msg("geometry file offset overflow".into())
        })?;
        if end > self.data.len() {
            return Err(Error::UnexpectedEof {
                needed: n,
                available: self.data.len().saturating_sub(self.pos),
            });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn i32(&mut self) -> Result<i32> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn cvector(&mut self) -> Result<CVector> {
        Ok(CVector {
            x: self.f32()?,
            y: self.f32()?,
            z: self.f32()?,
        })
    }
}

/// RDF_MATERIAL — 56 bytes, packed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Material {
    /// Offset into globname (material group name).
    pub group_name: i32,
    /// Offset into globname (material name).
    pub name: i32,
    /// 0 = no diffuse material.
    pub diffuse: f32,
    /// 0 = no specular.
    pub specular: f32,
    /// Cosine power.
    pub gloss: f32,
    /// For area light sources.
    pub self_illum: f32,
    /// Per texture slot: TEXTURE_NONE / TEXTURE_BASE / TEXTURE_NORMAL.
    pub texture_type: [i32; 4],
    /// Per texture slot: index into the tname table (-1 or TEXTURE_NONE when
    /// unused — the engine maps TEXTURE_NONE slots to -1 at load time).
    pub texture: [i32; 4],
}

/// RDF_LIGHT — 80 bytes, packed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Light {
    /// RDF_LIGHT_FLAGS (bit0 = LIGHT_SHADOW).
    pub flags: i32,
    /// LIGHT_POINT / LIGHT_SPOT / LIGHT_DIRECTIONAL.
    pub light_type: i32,
    /// Offset into globname (light group name).
    pub group_name: i32,
    /// Offset into globname (light name).
    pub name: i32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub range: f32,
    pub pos: CVector,
    pub atten: [f32; 3],
    pub inner: f32,
    pub outer: f32,
    pub falloff: f32,
    pub dir: CVector,
}

/// RDF_LABEL — 108 bytes, packed. Skinned-mesh bone attachment record.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Label {
    /// Offset into globname (group name).
    pub group_name: i32,
    /// Offset into globname (label name).
    pub name: i32,
    /// RDF_LABEL_FLAGS (no bits defined in the engine source).
    pub flags: i32,
    /// 4x4 transform matrix, row-major as stored.
    pub m: [[f32; 4]; 4],
    /// Bone indices (-1 = unused).
    pub bones: [i32; 4],
    /// Bone weights.
    pub weight: [f32; 4],
}

/// RDF_OBJECT — 104 bytes, packed. A renderable sub-mesh of the scene.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Object {
    /// Offset into globname (group name).
    pub group_name: i32,
    /// Offset into globname (object name).
    pub name: i32,
    /// RDF_OBJECT_FLAGS (OBJ_VISIBLE etc.).
    pub flags: i32,
    /// Bounding-sphere center.
    pub center: CVector,
    /// Bounding-sphere radius.
    pub radius: f32,
    /// Index into the vertex_buffers table.
    pub vertex_buff: i32,
    /// Triangle count of this object.
    pub ntriangles: i32,
    /// Start index into the global triangles table.
    pub striangle: i32,
    /// Vertex count of this object.
    pub nvertices: i32,
    /// Start vertex index (into the concatenated vertex space).
    pub svertex: i32,
    /// Index into the materials table.
    pub material: i32,
    /// Per-object light references (engine-internal indices).
    pub lights: [i32; 8],
    /// Bone indices for skinned objects.
    pub bones: [i32; 4],
    /// Accumulated triangle count (engine bookkeeping).
    pub atriangles: i32,
}

/// RDF_TRIANGLE — 6 bytes: three u16 vertex indices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Triangle {
    pub v: [u16; 3],
}

/// One vertex buffer: descriptor (type, size) + raw data block.
///
/// `stride = 36 + (type & 3) * 8 + (type >> 2) * 8` (geom_static.cpp:164).
/// The base 36-byte layout is RDF_VERTEX0: pos(3 f32), norm(3 f32),
/// color(u32 D3DCOLOR), tu0, tv0. Extra 8-byte chunks are appended per type
/// bits (additional UV pairs and/or skinning data — semantics pinned down at
/// render stage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VertexBuffer {
    /// Vertex format descriptor (see geom_static.cpp stride formula).
    pub vtype: i32,
    /// Total bytes of the data block.
    pub size: u32,
    /// Raw vertex data, `size` bytes.
    pub data: Vec<u8>,
}

impl VertexBuffer {
    /// Bytes per vertex for this buffer's type.
    pub fn stride(&self) -> usize {
        let t = self.vtype as i64;
        (36 + (t & 3) * 8 + (t >> 2) * 8) as usize
    }

    /// Number of vertices in the buffer.
    pub fn nverts(&self) -> usize {
        self.size as usize / self.stride()
    }

    /// Raw bytes of vertex `i`.
    pub fn vertex_bytes(&self, i: usize) -> Option<&[u8]> {
        let stride = self.stride();
        if i >= self.nverts() {
            return None;
        }
        let start = i * stride;
        self.data.get(start..start + stride)
    }

    /// f32 at `float_index` (0-based) within vertex `i`'s stride.
    pub fn f32_at(&self, i: usize, float_index: usize) -> Option<f32> {
        let bytes = self.vertex_bytes(i)?;
        let start = float_index * 4;
        let b = bytes.get(start..start + 4)?;
        Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Position (first 3 floats) of vertex `i`.
    pub fn pos(&self, i: usize) -> Option<CVector> {
        Some(CVector {
            x: self.f32_at(i, 0)?,
            y: self.f32_at(i, 1)?,
            z: self.f32_at(i, 2)?,
        })
    }

    /// Normal (floats 3..6) of vertex `i`.
    pub fn norm(&self, i: usize) -> Option<CVector> {
        Some(CVector {
            x: self.f32_at(i, 3)?,
            y: self.f32_at(i, 4)?,
            z: self.f32_at(i, 5)?,
        })
    }

    /// Packed D3DCOLOR (float index 6) of vertex `i`.
    pub fn color(&self, i: usize) -> Option<u32> {
        self.f32_at(i, 6).map(f32::to_bits)
    }
}

/// BSP node (24 bytes packed): plane normal + distance + bitfield + face.
///
/// Bitfield (MSVC x86 LE packing): `node:22, sign:1, left:1, nfaces:4,
/// right:2, type:2` → node bits 0-21, sign bit 22, left bit 23, nfaces bits
/// 24-27, right bits 28-29, type bits 30-31.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BspNode {
    pub norm: CVector,
    pub pd: f32,
    /// Raw packed bitfield.
    pub bits: u32,
    /// Face index (engine bookkeeping).
    pub face: i32,
}

impl BspNode {
    pub fn node(&self) -> u32 {
        self.bits & 0x3F_FFFF
    }
    pub fn sign(&self) -> bool {
        (self.bits >> 22) & 1 == 1
    }
    pub fn left(&self) -> bool {
        (self.bits >> 23) & 1 == 1
    }
    pub fn nfaces(&self) -> u32 {
        (self.bits >> 24) & 0xF
    }
    pub fn right(&self) -> u32 {
        (self.bits >> 28) & 0x3
    }
    pub fn node_type(&self) -> u32 {
        (self.bits >> 30) & 0x3
    }
}

/// BSP triangle — 9 bytes: `u8 vindex[3][3]`; full vertex index =
/// `v[0] | (v[1] << 8) | (v[2] << 16)` (rdf.h RDF_BSPTRIANGLE::getIndex).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BspTriangle {
    pub v: [[u8; 3]; 3],
}

impl BspTriangle {
    /// Expanded 24-bit vertex index of corner `i`.
    pub fn index(&self, i: usize) -> u32 {
        let v = self.v[i];
        (v[0] as u32) | ((v[1] as u32) << 8) | ((v[2] as u32) << 16)
    }
}

/// BSP collision subtree (present when head flags & FLAG_BSP_PRESENT).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bsp {
    pub nodes: Vec<BspNode>,
    /// BSP vertices (CVECTOR, 12 B each).
    pub vertices: Vec<CVector>,
    pub triangles: Vec<BspTriangle>,
}

/// A parsed `.gm` file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gm {
    pub head: Head,
    /// Raw globname blob (name_size bytes); NUL-terminated strings packed
    /// inside. Access via [`Gm::string_at`].
    pub globname: Vec<u8>,
    /// i32 offsets into globname (one per "name" slot).
    pub names: Vec<i32>,
    /// i32 texture-name offsets into globname (one per texture).
    pub tname: Vec<i32>,
    pub materials: Vec<Material>,
    pub lights: Vec<Light>,
    pub labels: Vec<Label>,
    pub objects: Vec<Object>,
    pub triangles: Vec<Triangle>,
    pub vertex_buffers: Vec<VertexBuffer>,
    /// BSP collision data, present iff head.flags & FLAG_BSP_PRESENT.
    pub bsp: Option<Bsp>,
}

impl Gm {
    /// Read and parse a `.gm` file from disk.
    pub fn load(path: &Path) -> Result<Gm> {
        let bytes = fs::read(path)?;
        parse(&bytes)
    }

    /// Name string at a globname offset (lossy UTF-8; engine strings are
    /// ANSI/CP1251 in principle — model names are ASCII in practice).
    /// Returns None for out-of-range offsets.
    pub fn string_at(&self, offset: i32) -> Option<&str> {
        if offset < 0 {
            return None;
        }
        let start = offset as usize;
        if start > self.globname.len() {
            return None;
        }
        let rest = &self.globname[start..];
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        Some(std::str::from_utf8(&rest[..end]).unwrap_or("<invalid utf-8>")
            .split('\0')
            .next()
            .unwrap_or(""))
    }

    /// Object name by index (via names/table indirection).
    pub fn object_name(&self, i: usize) -> Option<&str> {
        let obj = self.objects.get(i)?;
        self.string_at(obj.name)
    }

    /// Texture name by index (tname → globname).
    pub fn texture_name(&self, i: usize) -> Option<&str> {
        let off = *self.tname.get(i)?;
        self.string_at(off)
    }

    /// Material name by index.
    pub fn material_name(&self, i: usize) -> Option<&str> {
        let m = self.materials.get(i)?;
        self.string_at(m.name)
    }

    /// Light name by index.
    pub fn light_name(&self, i: usize) -> Option<&str> {
        let l = self.lights.get(i)?;
        self.string_at(l.name)
    }

    /// Label name by index.
    pub fn label_name(&self, i: usize) -> Option<&str> {
        let l = self.labels.get(i)?;
        self.string_at(l.name)
    }

    /// Total vertex count across all vertex buffers.
    pub fn total_vertices(&self) -> usize {
        self.vertex_buffers.iter().map(|vb| vb.nverts()).sum()
    }
}

fn parse_head(r: &mut Reader<'_>) -> Result<Head> {
    Ok(Head {
        version: r.u32()?,
        flags: r.u32()?,
        name_size: r.u32()?,
        names: r.u32()?,
        ntextures: r.u32()?,
        nmaterials: r.u32()?,
        nlights: r.u32()?,
        nlabels: r.u32()?,
        nobjects: r.u32()?,
        ntriangles: r.u32()?,
        nvrtbuffs: r.u32()?,
        bbox_size: r.cvector()?,
        bbox_center: r.cvector()?,
        radius: r.f32()?,
    })
}

/// Counts are u32 from the file; guard against absurd values before sizing
/// allocations (a malformed/hostile file must not OOM the parser).
fn sane_count(n: u32, elem_size: usize, file_len: usize) -> Result<usize> {
    let n = n as usize;
    // Each element occupies at least 1 byte on disk (except zero counts);
    // anything implying more bytes than the file holds is corrupt.
    if elem_size > 0 && n > 0 && n.saturating_mul(elem_size) > file_len.saturating_mul(64) {
        return Err(Error::BadHeader {
            what: "count",
            detail: format!("count {n} x {elem_size} B exceeds plausible file size {file_len}"),
        });
    }
    Ok(n)
}

fn parse_materials(r: &mut Reader<'_>, n: usize) -> Result<Vec<Material>> {
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let group_name = r.i32()?;
        let name = r.i32()?;
        let diffuse = r.f32()?;
        let specular = r.f32()?;
        let gloss = r.f32()?;
        let self_illum = r.f32()?;
        let mut texture_type = [0i32; 4];
        let mut texture = [0i32; 4];
        for t in texture_type.iter_mut() {
            *t = r.i32()?;
        }
        for t in texture.iter_mut() {
            *t = r.i32()?;
        }
        out.push(Material {
            group_name,
            name,
            diffuse,
            specular,
            gloss,
            self_illum,
            texture_type,
            texture,
        });
    }
    Ok(out)
}

fn parse_lights(r: &mut Reader<'_>, n: usize) -> Result<Vec<Light>> {
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let flags = r.i32()?;
        let light_type = r.i32()?;
        let group_name = r.i32()?;
        let name = r.i32()?;
        let rr = r.f32()?;
        let gg = r.f32()?;
        let bb = r.f32()?;
        let range = r.f32()?;
        let pos = r.cvector()?;
        let mut atten = [0f32; 3];
        for a in atten.iter_mut() {
            *a = r.f32()?;
        }
        let inner = r.f32()?;
        let outer = r.f32()?;
        let falloff = r.f32()?;
        let dir = r.cvector()?;
        out.push(Light {
            flags,
            light_type,
            group_name,
            name,
            r: rr,
            g: gg,
            b: bb,
            range,
            pos,
            atten,
            inner,
            outer,
            falloff,
            dir,
        });
    }
    Ok(out)
}

fn parse_labels(r: &mut Reader<'_>, n: usize) -> Result<Vec<Label>> {
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let group_name = r.i32()?;
        let name = r.i32()?;
        let flags = r.i32()?;
        let mut m = [[0f32; 4]; 4];
        for row in m.iter_mut() {
            for v in row.iter_mut() {
                *v = r.f32()?;
            }
        }
        let mut bones = [0i32; 4];
        for b in bones.iter_mut() {
            *b = r.i32()?;
        }
        let mut weight = [0f32; 4];
        for w in weight.iter_mut() {
            *w = r.f32()?;
        }
        out.push(Label {
            group_name,
            name,
            flags,
            m,
            bones,
            weight,
        });
    }
    Ok(out)
}

fn parse_objects(r: &mut Reader<'_>, n: usize) -> Result<Vec<Object>> {
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let group_name = r.i32()?;
        let name = r.i32()?;
        let flags = r.i32()?;
        let center = r.cvector()?;
        let radius = r.f32()?;
        let vertex_buff = r.i32()?;
        let ntriangles = r.i32()?;
        let striangle = r.i32()?;
        let nvertices = r.i32()?;
        let svertex = r.i32()?;
        let material = r.i32()?;
        let mut lights = [0i32; 8];
        for l in lights.iter_mut() {
            *l = r.i32()?;
        }
        let mut bones = [0i32; 4];
        for b in bones.iter_mut() {
            *b = r.i32()?;
        }
        let atriangles = r.i32()?;
        out.push(Object {
            group_name,
            name,
            flags,
            center,
            radius,
            vertex_buff,
            ntriangles,
            striangle,
            nvertices,
            svertex,
            material,
            lights,
            bones,
            atriangles,
        });
    }
    Ok(out)
}

fn parse_triangles(r: &mut Reader<'_>, n: usize) -> Result<Vec<Triangle>> {
    let mut out = Vec::with_capacity(n.min(65536));
    for _ in 0..n {
        let v0 = r.u16()?;
        let v1 = r.u16()?;
        let v2 = r.u16()?;
        out.push(Triangle { v: [v0, v1, v2] });
    }
    Ok(out)
}

fn parse_vbuffs(r: &mut Reader<'_>, n: usize) -> Result<Vec<VertexBuffer>> {
    // The engine reads ALL descriptors in one ReadFile call (geom_static.cpp:158)
    // and only afterwards reads each data block (geom_static.cpp:171-176):
    // the file layout is [desc x n][data x n], NOT interleaved.
    let mut descs: Vec<(i32, i32)> = Vec::with_capacity(n.min(256));
    for k in 0..n {
        let vtype_off = r.pos;
        let vtype = r.i32()?;
        let size = r.i32()?;
        if size < 0 {
            return Err(Error::BadHeader {
                what: "vertex buffer size",
                detail: format!("negative size {size} at file offset {} (vtype at {vtype_off}, descriptor #{k})", r.pos - 4),
            });
        }
        // Validate the stride implied by the type bits is positive.
        let t = vtype as i64;
        let stride = 36 + (t & 3) * 8 + (t >> 2) * 8;
        if stride <= 0 {
            return Err(Error::BadHeader {
                what: "vertex buffer type",
                detail: format!("type {vtype} implies non-positive stride"),
            });
        }
        descs.push((vtype, size));
    }
    let mut out = Vec::with_capacity(n.min(256));
    for (vtype, size) in descs {
        let data = r.take(size as usize)?.to_vec();
        out.push(VertexBuffer { vtype, size: size as u32, data });
    }
    Ok(out)
}

fn parse_bsp(r: &mut Reader<'_>) -> Result<Bsp> {
    let nnodes = r.i32()?;
    let nvertices = r.i32()?;
    let ntriangles = r.i32()?;
    if nnodes < 0 || nvertices < 0 || ntriangles < 0 {
        return Err(Error::BadHeader {
            what: "BSP head",
            detail: format!("negative counts: {nnodes}/{nvertices}/{ntriangles}"),
        });
    }
    let mut nodes = Vec::with_capacity((nnodes as usize).min(65536));
    for _ in 0..nnodes {
        let norm = r.cvector()?;
        let pd = r.f32()?;
        let bits = r.u32()?;
        let face = r.i32()?;
        nodes.push(BspNode { norm, pd, bits, face });
    }
    let mut vertices = Vec::with_capacity((nvertices as usize).min(1 << 20));
    for _ in 0..nvertices {
        vertices.push(r.cvector()?);
    }
    let mut triangles = Vec::with_capacity((ntriangles as usize).min(1 << 20));
    for _ in 0..ntriangles {
        let mut v = [[0u8; 3]; 3];
        for corner in v.iter_mut() {
            corner[0] = r.take(1)?[0];
            corner[1] = r.take(1)?[0];
            corner[2] = r.take(1)?[0];
        }
        triangles.push(BspTriangle { v });
    }
    Ok(Bsp {
        nodes,
        vertices,
        triangles,
    })
}

/// Parse a `.gm` (RDF) file from raw bytes. Panic-free: malformed input
/// yields `Err`, never a panic or hang.
pub fn parse(bytes: &[u8]) -> Result<Gm> {
    let mut r = Reader::new(bytes);
    let head = parse_head(&mut r)?;

    // Sanity-guard the header counts before allocating anything driven by
    // them. The bound is generous (64x file size) — real files are far below.
    let name_size = sane_count(head.name_size, 1, bytes.len())?;
    let names = sane_count(head.names, 4, bytes.len())?;
    let ntextures = sane_count(head.ntextures, 4, bytes.len())?;
    let nmaterials = sane_count(head.nmaterials, 56, bytes.len())?;
    let nlights = sane_count(head.nlights, 80, bytes.len())?;
    let nlabels = sane_count(head.nlabels, 108, bytes.len())?;
    let nobjects = sane_count(head.nobjects, 104, bytes.len())?;
    let ntriangles = sane_count(head.ntriangles, 6, bytes.len())?;
    let nvrtbuffs = sane_count(head.nvrtbuffs, 8, bytes.len())?;

    let globname = r.take(name_size)?.to_vec();
    let mut names_off = Vec::with_capacity(names.min(1 << 20));
    for _ in 0..names {
        names_off.push(r.i32()?);
    }
    let mut tname = Vec::with_capacity(ntextures.min(1 << 16));
    for _ in 0..ntextures {
        tname.push(r.i32()?);
    }

    let materials = parse_materials(&mut r, nmaterials)?;
    let lights = parse_lights(&mut r, nlights)?;
    let labels = parse_labels(&mut r, nlabels)?;
    let objects = parse_objects(&mut r, nobjects)?;
    let triangles = parse_triangles(&mut r, ntriangles)?;
    let vertex_buffers = parse_vbuffs(&mut r, nvrtbuffs)?;

    let bsp = if head.flags & FLAG_BSP_PRESENT != 0 {
        Some(parse_bsp(&mut r)?)
    } else {
        None
    };

    Ok(Gm {
        head,
        globname,
        names: names_off,
        tname,
        materials,
        lights,
        labels,
        objects,
        triangles,
        vertex_buffers,
        bsp,
    })
}

// __APPEND__
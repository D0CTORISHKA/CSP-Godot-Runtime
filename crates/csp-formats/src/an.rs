//! Reader for `.an` — skeletal animation files of Storm Engine.
//!
//! # Layout (confirmed byte-exact against `amazon.an`, 181 944 bytes)
//!
//! Ground truth: `refs/storm-engine/src/libs/animation/src/an_file.h`:
//!
//! ```text
//! i32  nFrames
//! i32  nJoints
//! f32  framesPerSec          (header: 12 bytes)
//! i32  parent_index[nJoints]
//! f32  joint_pos[nJoints][3]          (rest/bind position of each bone)
//! f32  root_pos[nFrames][3]            (per-frame root translation)
//! f32  joint_angle[nJoints][nFrames][4]  (per-bone quaternion, bone-major)
//! ```
//!
//! Quaternion component order is (x, y, z, w) — the D3D/D3DX convention used
//! throughout the engine (`CVECTOR` = float3; quaternions are stored the way
//! D3DXQuaternion stores them). Verify visually at first render; the order is
//! the only part not yet pinned byte-exact (all sizes are).
//!
//! Cross-check with the real file:
//! `amazon.an` = 12 + 15·4 + 15·12 + 721·12 + 15·721·16 = 181 944 ✓
//! (nFrames = 721, nJoints = 15).

use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// One skeletal animation set.
#[derive(Debug, Clone)]
pub struct SkeletonAnimation {
    /// Number of animation frames.
    pub frame_count: u32,
    /// Number of bones/joints.
    pub bone_count: u32,
    /// Playback speed in frames per second.
    pub speed: f32,
    /// `parents[bone]` — index of the parent bone, or -1 for a root bone.
    pub parents: Vec<i32>,
    /// Bind/rest position of each bone: `bone_pos[bone] = [x, y, z]`.
    pub bone_pos: Vec<[f32; 3]>,
    /// Root translation per frame: `frame_pos[frame] = [x, y, z]`.
    pub frame_pos: Vec<[f32; 3]>,
    /// Per-bone rotation quaternions, bone-major:
    /// `rotations[bone][frame] = [x, y, z, w]`.
    pub rotations: Vec<Vec<[f32; 4]>>,
}

impl SkeletonAnimation {
    /// Total size in bytes implied by the header, for size validation.
    fn expected_size(frame_count: u64, bone_count: u64) -> u64 {
        12 + bone_count * 4 + bone_count * 12 + frame_count * 12 + bone_count * frame_count * 16
    }
}

/// Parse a `.an` animation from an in-memory buffer.
pub fn parse(bytes: &[u8]) -> Result<SkeletonAnimation> {
    if bytes.len() < 12 {
        return Err(Error::UnexpectedEof {
            needed: 12,
            available: bytes.len(),
        });
    }
    let frame_count = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as u64;
    let bone_count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as u64;
    let speed = f32::from_le_bytes(bytes[8..12].try_into().unwrap());

    // Sanity bounds before allocating: a corrupt header must not DoS us.
    if frame_count > 1_000_000 || bone_count > 100_000 {
        return Err(Error::BadHeader {
            what: "an header",
            detail: format!("absurd frame_count={frame_count} or bone_count={bone_count}"),
        });
    }

    let expected = SkeletonAnimation::expected_size(frame_count, bone_count);
    if bytes.len() as u64 != expected {
        return Err(Error::SizeMismatch {
            path: "<memory>".into(),
            expected,
            actual: bytes.len() as u64,
        });
    }

    let mut off = 12usize;
    let mut take = |n: usize| -> Result<&[u8]> {
        let end = off.checked_add(n).ok_or(Error::Msg("an: offset overflow".into()))?;
        if end > bytes.len() {
            return Err(Error::UnexpectedEof {
                needed: n,
                available: bytes.len().saturating_sub(off),
            });
        }
        let s = &bytes[off..end];
        off = end;
        Ok(s)
    };
    let f32x3 = |s: &[u8]| -> [f32; 3] {
        [
            f32::from_le_bytes(s[0..4].try_into().unwrap()),
            f32::from_le_bytes(s[4..8].try_into().unwrap()),
            f32::from_le_bytes(s[8..12].try_into().unwrap()),
        ]
    };
    let f32x4 = |s: &[u8]| -> [f32; 4] {
        [
            f32::from_le_bytes(s[0..4].try_into().unwrap()),
            f32::from_le_bytes(s[4..8].try_into().unwrap()),
            f32::from_le_bytes(s[8..12].try_into().unwrap()),
            f32::from_le_bytes(s[12..16].try_into().unwrap()),
        ]
    };

    let mut parents = Vec::with_capacity(bone_count as usize);
    for _ in 0..bone_count {
        let s = take(4)?;
        parents.push(i32::from_le_bytes(s.try_into().unwrap()));
    }

    let mut bone_pos = Vec::with_capacity(bone_count as usize);
    for _ in 0..bone_count {
        let s = take(12)?;
        bone_pos.push(f32x3(s));
    }

    let mut frame_pos = vec![[0.0f32; 3]; frame_count as usize];
    for fp in frame_pos.iter_mut() {
        let s = take(12)?;
        *fp = f32x3(s);
    }

    // Bone-major: for each bone, all frames' quaternions in a row.
    let mut rotations: Vec<Vec<[f32; 4]>> =
        (0..bone_count).map(|_| vec![[0.0f32; 4]; frame_count as usize]).collect();
    for rot in rotations.iter_mut() {
        for q in rot.iter_mut() {
            let s = take(16)?;
            *q = f32x4(s);
        }
    }

    Ok(SkeletonAnimation {
        frame_count: frame_count as u32,
        bone_count: bone_count as u32,
        speed,
        parents,
        bone_pos,
        frame_pos,
        rotations,
    })
}

/// Load and parse a `.an` file from disk.
pub fn load(path: impl AsRef<Path>) -> Result<SkeletonAnimation> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_animation() {
        // 2 frames, 2 bones: 12 + 2*4 + 2*12 + 2*12 + 2*2*16 = 132 bytes.
        let mut buf = Vec::new();
        buf.extend_from_slice(&2u32.to_le_bytes()); // frame_count
        buf.extend_from_slice(&2u32.to_le_bytes()); // bone_count
        buf.extend_from_slice(&30.0f32.to_le_bytes()); // speed
        buf.extend_from_slice(&[-1i32, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        buf.extend_from_slice(&[0.0f32; 6].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        buf.extend_from_slice(&[1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        // rotations: bone0 frame0..1, bone1 frame0..1 (unit quats)
        for _ in 0..4 {
            buf.extend_from_slice(&[0.0f32, 0.0, 0.0, 1.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        }
        assert_eq!(buf.len(), 132);
        let a = parse(&buf).unwrap();
        assert_eq!(a.frame_count, 2);
        assert_eq!(a.bone_count, 2);
        assert_eq!(a.speed, 30.0);
        assert_eq!(a.parents, vec![-1, 0]);
        assert_eq!(a.rotations.len(), 2);
        assert_eq!(a.rotations[1][0], [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn rejects_wrong_size() {
        let mut buf = vec![0u8; 12 + 4 + 12 + 12 + 16]; // looks like 1 frame, 1 bone
        buf[0..4].copy_from_slice(&1u32.to_le_bytes());
        buf[4..8].copy_from_slice(&1u32.to_le_bytes());
        buf.push(0); // one byte too many
        assert!(matches!(parse(&buf), Err(Error::SizeMismatch { .. })));
    }
}
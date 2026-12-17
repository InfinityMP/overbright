//! Camera tracks: the replay director's track cameras (see docs/formats.md,
//! Replays). Loaded by 0x44A6C0 into the camera manager 0x828770.
//!
//! ```text
//! 0x8003B200 route cameras    (track bundle, e.g. L4RA.BUN) — kind 1
//! 0x8003B201 generic cameras  (InGameRace/Drag/Drift/FreeRoam.bun) — kind 0
//! 0x8003B202 typed cameras    (InGameCommon.bun) — kind 2
//! └─ 0x0003B210 group: u32 key, u32 track count, then the tracks back to back
//!    track: 0x20-byte header {link pointers 0x00..0x0B (runtime), f32
//!           duration +0x0C, u8 entry count +0x10, u8 +0x11, char name[14]
//!           +0x12 ("Track %d")}, then count × 0x88-byte entries
//! ```
//!
//! The key (0x44A620): route groups {u16 road section, u16 direction bit}
//! (matched by 0x4429C0, at most 3000), generic groups an id (0x442980,
//! at most 256), typed groups a camera type matched in the type table
//! 0x7EC1F8 (at most 100).

use anyhow::{Result, bail};

use super::bundle::Chunk;
use super::reader::{FormatResult, Reader};

pub use super::camera_data::*;

fn parse_entry(e: Reader<'_>) -> FormatResult<CameraEntry> {
    let f = |o| e.f32_at(o);
    let flag = |o| e.u8_at(o).map(|v| v != 0);
    Ok(CameraEntry {
        mover: e.u8_at(0)?,
        blend: flag(1)?,
        spline: flag(2)?,
        eye_space: e.u8_at(4)?,
        look_space: e.u8_at(5)?,
        avoid: [flag(6)?, flag(7)?],
        frozen_frame: flag(8)?,
        shake: flag(9)?,
        start: f(0x0C)?,
        tangent: [f(0x10)?, f(0x14)?],
        eye: [e.vec3_at(0x18)?, e.vec3_at(0x24)?],
        look: [e.vec3_at(0x30)?, e.vec3_at(0x3C)?],
        fov: [f(0x48)?, f(0x4C)?],
        params: [[f(0x50)?, f(0x54)?], [f(0x58)?, f(0x5C)?], [f(0x60)?, f(0x64)?], [f(0x68)?, f(0x6C)?]],
        tail: e.array_at(0x70)?,
    })
}

/// The groups of one 0x8003B20x chunk.
pub fn parse_camera_tracks(chunk: Chunk<'_>) -> Result<Vec<CameraGroup>> {
    let Some(kind) = CameraKind::of_chunk(chunk.id) else { bail!("not a camera chunk: {:#x}", chunk.id) };
    let mut out = Vec::new();
    for g in chunk.children().filter(|c| c.id == GROUP) {
        let mut b = Reader::new(g.body);
        if b.len() < 8 {
            bail!("short camera group");
        }
        let (key, count) = (b.u32()?, b.u32()? as usize);
        // The count from the file reserves no more than the bytes can
        // hold (fuzzing: a lying count asked for gigabytes).
        let mut tracks = Vec::with_capacity(count.min(g.body.len() / TRACK_HEADER));
        for _ in 0..count {
            let Ok(h) = b.sub(TRACK_HEADER) else { bail!("truncated camera track") };
            let n = h.u8_at(0x10)? as usize;
            let Ok(mut body) = b.sub(n * ENTRY) else { bail!("truncated camera entries") };
            tracks.push(CameraTrack {
                name: h.cstr_at(0x12, 0x0E)?,
                duration: h.f32_at(0x0C)?,
                entries: body.records("camera entries", n, ENTRY, usize::MAX)?.map(|e| parse_entry(Reader::new(e))).collect::<FormatResult<_>>()?,
            });
        }
        out.push(CameraGroup { kind, key, tracks });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_built_group() {
        let mut entry = [0u8; ENTRY];
        entry[0] = 0x13;
        entry[2] = 1;
        entry[0x0C..0x10].copy_from_slice(&0.25f32.to_le_bytes());
        entry[0x48..0x4C].copy_from_slice(&50f32.to_le_bytes());
        let mut header = [0u8; TRACK_HEADER];
        header[0x0C..0x10].copy_from_slice(&1f32.to_le_bytes());
        header[0x10] = 1;
        header[0x12..0x19].copy_from_slice(b"Track 0");
        let mut group = Vec::new();
        group.extend_from_slice(&0x0001_00D1u32.to_le_bytes());
        group.extend_from_slice(&1u32.to_le_bytes());
        group.extend_from_slice(&header);
        group.extend_from_slice(&entry);
        let mut body = Vec::new();
        body.extend_from_slice(&GROUP.to_le_bytes());
        body.extend_from_slice(&(group.len() as u32).to_le_bytes());
        body.extend_from_slice(&group);
        let groups = parse_camera_tracks(Chunk { id: ROUTE_CAMERAS, body: &body, offset: 8 }).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].route_key(), (0xD1, 1));
        let t = &groups[0].tracks[0];
        assert_eq!((t.name.as_str(), t.duration, t.entries.len()), ("Track 0", 1.0, 1));
        let e = &t.entries[0];
        assert!(e.mover == 0x13 && e.spline && !e.blend);
        assert_eq!((e.start, e.fov[0]), (0.25, 50.0));
    }
}

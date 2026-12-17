//! A streaming section's light pack (container 0x80135000, loaded by
//! 0x48E0B0's 0x80135000 case): the street lamps and other lights that
//! light the cars (0x48E3D0), with a box tree to find the ones near a
//! point.
//!
//! * 0x135001 header (16-byte aligned): +0x08 u16 version 4, +0x0C the
//!   section number, +0x1C the light count.
//! * 0x135002 tree (16-byte aligned): +0x00 a pointer the loader points at
//!   +0x10, where 0x30-byte nodes start: f32 centre x, y, z at +0x00, i16
//!   +0x0E the child count (> 0) or minus the light count (a leaf), f32
//!   half extents at +0x10, i16 child or light indices from +0x1C.
//! * 0x135003 lights (16-byte aligned), 0x60 bytes each: u8 kind +0x04
//!   (0 ambient, 2 point, 3 spot), u8 +0x05, u8 on +0x07 (1), colour
//!   +0x0C (bytes red, green, blue), f32 position +0x10, outer radius
//!   +0x1C, spot direction +0x20, intensity +0x2C, inner radius +0x30,
//!   spot cone +0x34.

use glam::Vec3;

use crate::formats::bundle::Chunk;
use crate::formats::light_data::{Flare, FlarePack, LightNode, LightPack, WorldLight};
use crate::formats::reader::{FormatResult, Reader};

fn vec3(r: &Reader<'_>, at: usize) -> FormatResult<Vec3> {
    r.vec3_at(at).map(Vec3::from)
}

/// The chunk body from its first 16-byte boundary (the loader's
/// `(header + 0x17) & ~0xF`).
fn aligned<'a>(c: &Chunk<'a>) -> &'a [u8] {
    let pad = (16 - c.offset % 16) % 16;
    &c.body[pad.min(c.body.len())..]
}

impl LightPack {
    pub fn parse(container: Chunk) -> LightPack {
        let mut pack = LightPack::default();
        for c in container.children() {
            let mut b = Reader::new(aligned(&c));
            match c.id {
                0x135001 if b.len() >= 0x10 => pack.section = b.u32_at(0xC).unwrap_or(pack.section),
                0x135002 if b.len() >= 0x10 => {
                    let node = |n: Reader<'_>| -> FormatResult<LightNode> {
                        let count = n.i16_at(0xE)?;
                        let listed = (count.unsigned_abs() as usize).min((0x30 - 0x1C) / 2);
                        Ok(LightNode {
                            centre: vec3(&n, 0)?,
                            half: vec3(&n, 0x10)?,
                            count,
                            indices: (0..listed).map(|i| n.u16_at(0x1C + i * 2)).collect::<FormatResult<_>>()?,
                        })
                    };
                    // Whole 0x30-byte nodes: none of the reads can fail.
                    pack.nodes = b.skip(0x10).map_or_else(|_| Vec::new(), |()| b.whole_records(0x30).filter_map(|n| node(n).ok()).collect());
                }
                0x135003 => {
                    let light = |r: Reader<'_>| -> FormatResult<WorldLight> {
                        let colour = r.u32_at(0xC)?;
                        Ok(WorldLight {
                            kind: r.u8_at(4)?,
                            sub: r.u8_at(5)?,
                            on: r.u8_at(7)? == 1,
                            colour: [colour as u8, (colour >> 8) as u8, (colour >> 16) as u8],
                            position: vec3(&r, 0x10)?,
                            outer: r.f32_at(0x1C)?,
                            direction: vec3(&r, 0x20)?,
                            intensity: r.f32_at(0x2C)?,
                            inner: r.f32_at(0x30)?,
                            cone: r.f32_at(0x34)?,
                        })
                    };
                    pack.lights = b.whole_records(0x60).filter_map(|r| light(r).ok()).collect();
                }
                _ => {}
            }
        }
        pack
    }
}

impl FlarePack {
    /// `None` for a pack the loader would drop (no header, version ≠ 3).
    pub fn parse(container: Chunk) -> Option<FlarePack> {
        let mut pack = None;
        let mut count = 0;
        for c in container.children() {
            let b = Reader::new(aligned(&c));
            match c.id {
                0x135101 if b.len() >= 0x58 => {
                    if b.u32_at(8).ok()? != 3 {
                        return None;
                    }
                    count = b.u16_at(0x50).ok()? as usize;
                    pack = Some(FlarePack { section: b.u32_at(0x54).ok()?, min: vec3(&b, 0x30).ok()?, max: vec3(&b, 0x40).ok()?, flares: Vec::new() });
                }
                0x135102 => {
                    let Some(p) = pack.as_mut() else { continue };
                    let flare = |r: Reader<'_>| -> FormatResult<Flare> {
                        Ok(Flare { position: vec3(&r, 0x10)?, direction: vec3(&r, 0x20)?, kind: r.u8_at(0x2C)?, flags: r.u8_at(0x2D)? })
                    };
                    p.flares = b.whole_records(0x30).take(count).filter_map(|r| flare(r).ok()).collect();
                }
                _ => {}
            }
        }
        pack
    }
}

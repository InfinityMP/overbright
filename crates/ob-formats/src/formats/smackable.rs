//! Knock-over props ("smackables"): the track bundle's world-object infos
//! (`0x34026`) and each stream section's placements of them (`0x34027`),
//! both read by 0x5B0E40.
//! The data types are in [`super::smackable_data`]; the open-file reader is in `ob-asset-format` (`smackables`).
use glam::{Mat3, Mat4, Vec3};

use super::bundle::Chunk;
use super::reader::{FormatResult, Reader};
use super::smackable_data::{MATERIALS, ObjectInfo, ObjectInstance, SceneryGroup, SceneryLink};

pub fn parse_scenery_groups(chunk: Chunk<'_>) -> Vec<SceneryGroup> {
    let b = Reader::new(chunk.body);
    let mut out = Vec::new();
    let mut at = 0;
    // One group at `at`; `None` (the table ends) when it is cut off.
    let group = |at: usize| -> FormatResult<(SceneryGroup, usize)> {
        let count = b.u32_at(at + 0x30)? as usize;
        let size = (count * 2 + 0x37) & !3;
        let mut members = b.sub_at(at + 0x34, count * 2)?;
        Ok((
            SceneryGroup {
                name: b.cstr_at(at + 8, 0x20)?,
                hash: b.u32_at(at + 0x28)?,
                on: b.u32_at(at + 0x2C)? != 0,
                members: members.u16s("scenery group members", count, usize::MAX)?,
            },
            size,
        ))
    };
    while at + 0x34 <= b.len() {
        let Ok((g, size)) = group(at) else { break };
        out.push(g);
        at += size;
    }
    out
}

pub fn parse_scenery_links(chunk: Chunk<'_>) -> Vec<SceneryLink> {
    // Read straight from the body (0x5DF8B0 takes the chunk +8, unaligned).
    let link = |r: Reader<'_>| -> FormatResult<SceneryLink> {
        Ok(SceneryLink { section: r.i16_at(0)?, instance: r.i16_at(2)?, flags: r.u8_at(4)?, kind: r.u8_at(6)?, instance_flags: r.u16_at(4)? })
    };
    // Whole 8-byte records: no read fails.
    Reader::new(chunk.body).whole_records(8).filter_map(|r| link(r).ok()).collect()
}

fn hash(name: &str) -> u32 {
    super::hash::bin_hash(name)
}

pub fn parse_infos(chunk: Chunk<'_>) -> Vec<ObjectInfo> {
    let info = |r: Reader<'_>| -> FormatResult<ObjectInfo> {
        let material_hash = r.u32_at(0xDC)?;
        let mut inertia = [0f32; 9];
        for (i, v) in inertia.iter_mut().enumerate() {
            *v = r.f32_at(0x30 + 0x10 * (i / 3) + 4 * (i % 3))?;
        }
        Ok(ObjectInfo {
            name: r.cstr_at(0x08, 0x18)?,
            key: r.u32_at(0x80)?,
            mass: r.f32_at(0x20)?,
            inertia: Mat3::from_cols_array(&inertia),
            centre_of_mass: Vec3::from(r.vec3_at(0xB0)?),
            life: r.f32_at(0xC0)?,
            break_impulse: r.f32_at(0xC4)?,
            restitution: r.f32_at(0xCC)?.min(0.005),
            friction: r.f32_at(0xE0)?.max(0.3),
            material: MATERIALS.iter().position(|m| hash(m) == material_hash).unwrap_or(0),
            effects: r.u32_at(0x88)?,
        })
    };
    // Whole 0x100-byte records: no read fails.
    Reader::new(chunk.aligned(16)).whole_records(0x100).filter_map(|r| info(r).ok()).collect()
}

pub fn parse_instances(chunk: Chunk<'_>) -> Vec<ObjectInstance> {
    let mut b = Reader::new(chunk.aligned(16));
    let Ok(count) = b.u16_at(0x0C) else { return Vec::new() };
    if b.skip(0x10).is_err() {
        return Vec::new();
    }
    let instance = |r: Reader<'_>| -> FormatResult<ObjectInstance> {
        let mut m = [0f32; 16];
        for (i, v) in m.iter_mut().enumerate() {
            *v = r.f32_at(0x30 + 4 * i)?;
        }
        Ok(ObjectInstance {
            info_key: r.u32_at(0)?,
            scenery: r.u16_at(4)?,
            bbox_min: Vec3::from(r.vec3_at(0x10)?),
            bbox_max: Vec3::from(r.vec3_at(0x20)?),
            // Rows are the local axes and the position, so glam's
            // column-major load is local → world for column vectors.
            transform: Mat4::from_cols_array(&m),
        })
    };
    // Whole 0x70-byte records: no read fails.
    b.whole_records(0x70).take(count as usize).filter_map(|r| instance(r).ok()).collect()
}

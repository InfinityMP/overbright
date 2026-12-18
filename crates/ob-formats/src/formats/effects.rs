//! The parsers of the world's effect chunks: particle effect descriptions (`0x35021`), placed emitters (`0x35020`) and
//! horizon fog sources (`0x34250`). What the game does with them is in `ob-assets` (`particles`, `horizon_fog`).

use glam::{Mat4, Vec3};

use super::bundle::{self, read_f32, read_u32};
use super::effect_data::{Cubic, Description, HorizonSource, Placed};

/// Chunk id of the emitter descriptions.
pub const DESCRIPTION_CHUNK: u32 = 0x35021;
/// One description record.
const DESCRIPTION_SIZE: usize = 0x220;
/// The track sections' placed emitters (chunk 0x35020).
pub const PLACED_EMITTERS: u32 = 0x35020;

/// The light-and-fog record chunk (0x5E01A0).
pub const HORIZON_SOURCES: u32 = 0x0003_4250;
/// 0x5E01A0 links only version 2.
const HORIZON_VERSION: u32 = 2;
const HORIZON_RECORD: usize = 0x64;
/// The horizon fog's list (0x88F1C8 + 6 · 8).
const HORIZON_TYPE: u32 = 6;

fn cubic(r: &[u8], at: usize) -> Cubic {
    Cubic(std::array::from_fn(|row| std::array::from_fn(|c| read_f32(r, at + row * 16 + c * 4))))
}

impl Description {
    pub fn parse(r: &[u8]) -> Description {
        let f = |o| read_f32(r, o);
        let v = |o| Vec3::new(f(o), f(o + 4), f(o + 8));
        Description {
            name: bundle::read_cstr(r, 0x180, 0x40),
            hash: read_u32(r, 8),
            texture: read_u32(r, 0xC),
            group: read_u32(r, 0x10),
            spherical: r[0x18] == 0,
            columns_log2: r[0x19],
            rows_log2: r[0x1A],
            fps: r[0x1B],
            random_frame: r[0x1C] != 0,
            random_flip: r[0x1D] != 0,
            carried: r[0x1E] != 0,
            aspect: (r[0x1F] as i8).clamp(0, 3) as u8,
            orientation: r[0x20] & 0xF,
            low_detail: r[0x21] != 0,
            on_time: [f(0x24), f(0x28)],
            off_time: [f(0x2C), f(0x30)],
            rate: [f(0x34), f(0x38)],
            life: [f(0x3C), f(0x40)],
            speed: [f(0x44), f(0x48)],
            spin_range: f(0x4C),
            cone: f(0x50),
            inherit: [f(0x54), f(0x58)],
            offset: v(0x60),
            extent: v(0x70),
            range: f(0x80),
            gravity: f(0x84),
            drag: f(0x88),
            max_pixels: f(0x8C),
            color: cubic(r, 0x100),
            size: cubic(r, 0x140),
            marker_group: read_u32(r, 0x5C),
            key_times: std::array::from_fn(|i| f(0x90 + i * 4)),
            key_colors: std::array::from_fn(|k| std::array::from_fn(|c| f(0xA0 + k * 16 + c * 4))),
        }
    }
}

/// Every description of a bundle (`0x35021` chunks, version 4).
pub fn parse_descriptions(data: &[u8]) -> Vec<Description> {
    let mut out = Vec::new();
    bundle::walk(bundle::chunks(data, 0), &mut |c| {
        if c.id != DESCRIPTION_CHUNK {
            return;
        }
        let b = c.aligned(16);
        if b.len() < 16 || read_u32(b, 8) != 4 {
            return;
        }
        let count = read_u32(b, 0xC) as usize;
        for r in b[16..].chunks_exact(DESCRIPTION_SIZE).take(count) {
            out.push(Description::parse(r));
        }
    });
    out
}

/// A 0x35020 chunk's emitters; `aligned` is its body from the first
/// 16-byte boundary (0x491C70's `+0x17 & ~0xF`).
pub fn parse_placed(aligned: &[u8]) -> Vec<Placed> {
    if aligned.len() < 0x10 || read_u32(aligned, 8) != 6 {
        return Vec::new();
    }
    let count = read_u32(aligned, 0xC) as usize;
    aligned[0x10..]
        .chunks_exact(0xD0)
        .take(count)
        .enumerate()
        .map(|(i, r)| Placed {
            section: read_u32(aligned, 0),
            index: i as u32,
            name: bundle::read_cstr(r, 0x90, 0x40),
            description: read_u32(r, 0xC),
            state: read_u32(r, 0x10),
            switch: read_u32(r, 0x2C),
            transform: Mat4::from_cols_array(&std::array::from_fn(|i| read_f32(r, 0x40 + 4 * i))),
        })
        .collect()
}

/// The track file's horizon fog sources, in file order.
pub fn parse_sources(track_bun: &[u8]) -> Vec<HorizonSource> {
    let mut out = Vec::new();
    bundle::walk(bundle::chunks(track_bun, 0), &mut |c| {
        if c.id != HORIZON_SOURCES || c.is_container() {
            return;
        }
        // (body + 0xF) & ~0xF, as 0x5E01AF does with the header + 0x17.
        let b = c.aligned(16);
        if b.len() < 0x10 || read_u32(b, 8) != HORIZON_VERSION {
            return;
        }
        let count = read_u32(b, 0xC) as usize;
        for k in 0..count {
            let r = 0x10 + k * HORIZON_RECORD;
            if r + HORIZON_RECORD > b.len() {
                break;
            }
            if read_u32(b, r + 8) != HORIZON_TYPE {
                continue;
            }
            out.push(HorizonSource {
                index: k as u32,
                colour: [read_f32(b, r + 0xC), read_f32(b, r + 0x10), read_f32(b, r + 0x14)],
                position: Vec3::new(read_f32(b, r + 0x20), read_f32(b, r + 0x24), read_f32(b, r + 0x28)),
                full: read_f32(b, r + 0x2C),
                start: read_f32(b, r + 0x34),
            });
        }
    });
    out
}

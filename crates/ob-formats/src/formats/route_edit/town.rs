//! Test data, used by the tests of several crates (`#[path]`): a small open-world route file.

use glam::Vec2;

/// A route file with two crossing streets, written by the engine itself
/// from an empty one: street 1 runs along x, street 2 along y, crossing in
/// the middle of both.
pub fn town() -> Vec<u8> {
    let mut data = Vec::new();
    let mut record = |id: u16, from: Vec2, to: Vec2| {
        let n = 21;
        let mut head = [0u8; 0x8C];
        head[0x0A..0x0C].copy_from_slice(&id.to_le_bytes());
        head[0x34..0x36].copy_from_slice(&(n as u16).to_le_bytes());
        head[0x70] = 0x41;
        head[0x86] = 1;
        head[0x8A] = 1;
        data.extend_from_slice(&head);
        let t = (to - from).normalize();
        let step = from.distance(to) / (n - 1) as f32;
        for k in 0..n {
            let p = from + t * step * k as f32;
            let mut raw = [0u8; 0x38];
            raw[0..4].copy_from_slice(&p.x.to_le_bytes());
            raw[4..8].copy_from_slice(&p.y.to_le_bytes());
            raw[0x0C..0x10].copy_from_slice(&(u32::from(id) | 0x1000 | 0x3F << 19).to_le_bytes());
            raw[0x10..0x12].copy_from_slice(&((step * 256.0) as u16).to_le_bytes());
            for w in [0x14, 0x16] {
                raw[w..w + 2].copy_from_slice(&(8u16 * 256).to_le_bytes());
            }
            raw[0x18..0x1A].copy_from_slice(&((t.x * 32767.0) as i16).to_le_bytes());
            raw[0x1A..0x1C].copy_from_slice(&((t.y * 32767.0) as i16).to_le_bytes());
            raw[0x1C..0x20].fill(0xFF);
            (raw[0x26], raw[0x2A]) = (48, 48);
            raw[0x2C..0x36].fill(20);
            data.extend_from_slice(&raw);
        }
    };
    record(1, Vec2::new(0.0, 0.0), Vec2::new(400.0, 0.0));
    record(2, Vec2::new(200.0, -200.0), Vec2::new(200.0, 200.0));
    let mut out = Vec::new();
    for (id, body) in [(0x34121u32, data), (0x34122, vec![0; 4]), (0x34123, Vec::new())] {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
    }
    out
}

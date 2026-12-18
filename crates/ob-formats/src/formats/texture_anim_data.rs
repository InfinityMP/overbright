//! The texture animations' type ([`super::texture_anim`] reads them from the original's chunks).

#[derive(Clone, Debug)]
pub struct TextureAnimation {
    pub name: String,
    pub hash: u32,
    pub fps: u32,
    pub frames: Vec<u32>,
}

impl TextureAnimation {
    /// The texture shown at `seconds` since the start.
    pub fn frame_at(&self, seconds: f32) -> u32 {
        let n = self.frames.len().max(1);
        let i = (seconds * self.fps as f32) as usize % n;
        // No frames (a damaged record): texture 0, which nothing matches.
        self.frames.get(i).copied().unwrap_or(0)
    }
}

ob_core::persist!(TextureAnimation { name, hash, fps, frames });

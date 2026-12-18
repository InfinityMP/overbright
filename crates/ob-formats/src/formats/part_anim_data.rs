//! A car's part animations (hood, trunk, doors) as the game uses them. The parser of the original's file, with its
//! layout, is [`super::zam`]; the open-file reader is in `ob-asset-format` (`anim`).

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};

/// The animation suffixes 0x433AD0 builds names from (`<CAR>` + suffix,
/// hashed with 0x43DB80), by channel (0 hood, 1 trunk, 2 / 3 left / right
/// door) and animation; with the rest matrix 0x433F40 pairs each with
/// (index into [`PartAnimations::pivots`]).
pub const NAMES: [&[(&str, usize)]; 4] = [
    &[
        ("_ZAM_HOOD_REG", 0),
        ("_ZAM_HOOD_FRONT", 1),
        ("_ZAM_LEFT_HOOD_SPLIT", 2),
        ("_ZAM_RIGHT_HOOD_SPLIT", 3),
        ("_ZAM_FRONT_HOOD_SPLIT", 4),
        ("_ZAM_BACK_HOOD_SPLIT", 5),
    ],
    &[("_ZAM_TRUNK_REG", 12)],
    &[
        ("_ZAM_LEFT_DOOR_REG", 6),
        ("_ZAM_LEFT_DOOR_SCISSOR", 7),
        ("_ZAM_LEFT_DOOR_SUICIDE", 8),
        ("_ZAM_LEFT_DOOR_WIDE1", 13),
        ("_ZAM_LEFT_DOOR_WIDE2", 14),
        ("_ZAM_LEFT_DOOR_WIDE3", 15),
        ("_ZAM_LEFT_DOOR_WIDE4", 16),
    ],
    &[
        ("_ZAM_RIGHT_DOOR_REG", 9),
        ("_ZAM_RIGHT_DOOR_SCISSOR", 10),
        ("_ZAM_RIGHT_DOOR_SUICIDE", 11),
        ("_ZAM_RIGHT_DOOR_WIDE1", 17),
        ("_ZAM_RIGHT_DOOR_WIDE2", 18),
        ("_ZAM_RIGHT_DOOR_WIDE3", 19),
        ("_ZAM_RIGHT_DOOR_WIDE4", 20),
    ],
];

/// One part animation: its rotation keys and, when it moves, its
/// translation keys (car space), a key per frame.
#[derive(Clone, Debug, Default)]
pub struct Animation {
    /// Native channel header +0x0A, copied into instance +0x64 (0x6E2110).
    pub frames: u16,
    pub rotations: Vec<Quat>,
    pub translations: Vec<Vec3>,
}

impl Animation {
    /// Native duration in frames includes the terminal frame; sampling
    /// itself clamps at the last key (0x6E7801).
    pub fn length(&self) -> f32 {
        self.frames as f32
    }

    /// Native 0x6E7790 clamps key indices; 0x6E7300 → 0x6E4450
    /// interpolates quaternions linearly along the short arc, then normalizes.
    /// Exact keys are copied without normalization (0x6E7670).
    pub fn sample(&self, frame: f32) -> (Quat, Option<Vec3>) {
        let at = |n: usize| -> (usize, usize, f32) {
            let f = frame.clamp(0.0, (n.max(1) - 1) as f32);
            let i = f.floor() as usize;
            (i, (i + 1).min(n.max(1) - 1), f - i as f32)
        };
        let q = if self.rotations.is_empty() {
            Quat::IDENTITY
        } else {
            let (i, j, s) = at(self.rotations.len());
            let a = self.rotations[i];
            if s == 0.0 || i == j { a } else {
                let b = self.rotations[j];
                let b = if a.dot(b) <= 0.0 { -b } else { b };
                (a + (b - a) * s).normalize()
            }
        };
        let t = if self.translations.is_empty() {
            None
        } else {
            let (i, j, s) = at(self.translations.len());
            Some(self.translations[i].lerp(self.translations[j], s))
        };
        (q, t.filter(|t| t.abs().max_element() >= 1e-6))
    }
}

/// The keys of one channel as its bank holds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    /// Components per key: 4 for a rotation, 3 for a translation that moves, else 0.
    pub width: u32,
    /// The keys one after the other.
    pub values: Vec<f32>,
    /// The channel header's frame count.
    pub frames: u16,
}

/// A car's part animations.
#[derive(Clone, Debug, Default)]
pub struct PartAnimations {
    /// The rest matrices (chunk 0x37100), column-major car space.
    pub pivots: Vec<Mat4>,
    /// By suffix (`_ZAM_HOOD_REG` …).
    pub animations: HashMap<String, Animation>,
}

impl PartAnimations {
    /// The animations of the car `car` from its banks' channels, in the file's order, and its rest matrices.
    pub fn from_parts(car: &str, channels: Vec<(String, Keys)>, pivots: Vec<Mat4>) -> Result<PartAnimations, String> {
        let mut out = PartAnimations { pivots, ..Default::default() };
        let prefix = car.to_ascii_uppercase();
        for (name, keys) in channels {
            let Some(rest) = name.strip_prefix(&prefix) else { continue };
            let (base, kind) = match (rest.strip_suffix("_q"), rest.strip_suffix("_t")) {
                (Some(b), _) => (b, 'q'),
                (_, Some(b)) => (b, 't'),
                _ => continue,
            };
            let a = out.animations.entry(base.to_string()).or_default();
            // Paired q/t duration headers agree in all 29 shipped banks.
            a.frames = keys.frames;
            match (kind, keys.width) {
                ('q', 4) => {
                    a.rotations = keys.values.chunks_exact(4).map(|k| Quat::from_xyzw(k[0], k[1], k[2], k[3])).collect()
                }
                ('t', 3) => a.translations = keys.values.chunks_exact(3).map(|k| Vec3::new(k[0], k[1], k[2])).collect(),
                _ => {}
            }
        }
        if out.pivots.len() < 21 {
            return Err(format!("{} rest matrices", out.pivots.len()));
        }
        Ok(out)
    }

    /// Channel `channel`'s animation `variant` (0x433AD0's second
    /// argument) and its rest matrix.
    pub fn get(&self, channel: usize, variant: usize) -> Option<(&Animation, Mat4)> {
        let &(name, pivot) = NAMES.get(channel)?.get(variant)?;
        Some((self.animations.get(name)?, *self.pivots.get(pivot)?))
    }
}

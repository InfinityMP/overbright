//! One decoded animation channel as the game samples it. The decoder of the original's banks is [`super::eagl`]; the
//! open-file reader is in `ob-asset-format` (`anim`).

use std::fmt;

/// A fully decoded channel: `frames[f][k]` is the value written to pose float
/// `slots[k]` at integer frame `f`.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// Sub-channel type(s) that produced the data (0x0A, 0x0B, 0x15).
    pub kinds: Vec<u16>,
    /// Pose float indices written (see module docs).
    pub slots: Vec<u16>,
    /// Frame count from the compound header (+0x0A).
    pub frame_count: usize,
    pub frames: Vec<Vec<f32>>,
}

impl Channel {
    /// Value at fractional frame `t`, matching the game's evaluators: clamp to
    /// [0, n-1], then component-wise linear interpolation between the two
    /// neighbouring frames (`0x6EFE40` for 0x0A/0x0B, `0x6E86C0` loop for
    /// 0x15). Quaternions are lerped component-wise and NOT renormalised by the
    // prov: inferred formats.eagl.sample_each
    /// channel evaluator (normalisation, if any, happens later - **inferred**).
    /// Constant slots of 0x15 are identical in every frame so lerp is a no-op.
    /// [`Channel::sample`] without its vector: `f(k, value)` for each
    /// value in turn (the same arithmetic).
    pub fn sample_each(&self, t: f32, mut f: impl FnMut(usize, f32)) {
        let n = self.frames.len();
        if n == 0 {
            return;
        }
        let f_ = t.floor();
        let i = f_ as usize;
        // `i >= n - 1`, not `i + 1 >= n`: a huge `t` saturates `i` to
        // usize::MAX, and `i + 1` wrapped to 0.
        if !(t > 0.0) || i >= n - 1 {
            let row = if !(t > 0.0) { &self.frames[0] } else { &self.frames[n - 1] };
            for (k, &x) in row.iter().enumerate() {
                f(k, x);
            }
            return;
        }
        let a = t - f_;
        for (k, (x, y)) in self.frames[i].iter().zip(&self.frames[i + 1]).enumerate() {
            f(k, x + (y - x) * a);
        }
    }

    pub fn sample(&self, t: f32) -> Vec<f32> {
        let n = self.frames.len();
        if n == 0 {
            return Vec::new();
        }
        if !(t > 0.0) {
            return self.frames[0].clone();
        }
        let f = t.floor();
        let i = f as usize;
        if i >= n - 1 {
            return self.frames[n - 1].clone();
        }
        let a = t - f;
        self.frames[i].iter().zip(&self.frames[i + 1]).map(|(x, y)| x + (y - x) * a).collect()
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "kinds={:x?} slots={:?} frames={}", self.kinds, self.slots, self.frame_count)
    }
}

impl Channel {
    /// The frame count.
    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// Slots 20–22 (translation) or 12–14 (scale) as x, y, z at frame `t`,
    /// by the slots the channel writes (a 0x15 channel lists them out of
    /// order: 21, 22, 20 for the door slats).
    pub fn vec3(&self, t: f32) -> glam::Vec3 {
        let v = self.sample(t);
        let base = self.slots.iter().copied().min().unwrap_or(0);
        let mut out = [0.0; 3];
        for (k, &s) in self.slots.iter().enumerate() {
            if let (Some(o), Some(&x)) = (out.get_mut((s - base) as usize), v.get(k)) {
                *o = x;
            }
        }
        glam::Vec3::from(out)
    }

    /// Slots 16–19 as a quaternion x, y, z, w at frame `t`, normalised.
    pub fn quat(&self, t: f32) -> glam::Quat {
        let v = self.sample(t);
        if v.len() < 4 {
            return glam::Quat::IDENTITY;
        }
        glam::Quat::from_xyzw(v[0], v[1], v[2], v[3]).normalize()
    }
}

ob_core::persist!(Channel { kinds, slots, frame_count, frames });

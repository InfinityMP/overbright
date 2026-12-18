//! A character's skeleton as the game poses it. The decoder of the original's objects is [`super::eagl`]; the
//! open-file reader is in `ob-asset-format` (`anim`).

use glam::{Mat4, Quat, Vec3};

/// One bone of a skeleton (0x70 bytes).
#[derive(Clone, Debug)]
pub struct Bone {
    pub parent: i32,
    pub scale: Vec3,
    pub rotation: Quat,
    pub translation: Vec3,
    /// The inverse bind matrix (column-major, from the file's row-vector
    /// matrix).
    pub inverse_bind: Mat4,
}

#[derive(Clone, Debug)]
pub struct Skeleton {
    /// The skeleton record's +0x00 (its low half is the animations'
    /// compound +0x02).
    pub hash: u32,
    /// The name of `__Skeleton:::<name>` hashed (BinHash("Bip11")), what
    /// an instance names.
    pub name_hash: u32,
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// The bind pose as the 12-float bone blocks the channels write.
    pub fn bind_pose(&self) -> Vec<f32> {
        let mut p = vec![0.0; self.bones.len() * 12];
        for (i, b) in self.bones.iter().enumerate() {
            p[i * 12..i * 12 + 3].copy_from_slice(&b.scale.to_array());
            p[i * 12 + 4..i * 12 + 8].copy_from_slice(&b.rotation.to_array());
            p[i * 12 + 8..i * 12 + 11].copy_from_slice(&b.translation.to_array());
        }
        p
    }

    /// Model-space bone matrices from a pose (0x6E3B10: scale, then
    /// rotation, then translation, under the parent's).
    pub fn model_matrices(&self, pose: &[f32]) -> Vec<Mat4> {
        let mut out: Vec<Mat4> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let at = |k: usize| pose.get(i * 12 + k).copied().unwrap_or(0.0);
            let scale = Vec3::new(at(0), at(1), at(2));
            let q = Quat::from_xyzw(at(4), at(5), at(6), at(7));
            let q = if q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY };
            let local = Mat4::from_scale_rotation_translation(scale, q, Vec3::new(at(8), at(9), at(10)));
            let parent = usize::try_from(b.parent).ok().filter(|&p| p < i).map(|p| out[p]);
            out.push(parent.map_or(local, |p| p * local));
        }
        out
    }

    /// The skin palette (0x431400, skinned bank): each bone's model matrix
    /// after its inverse bind matrix.
    pub fn skin_matrices(&self, pose: &[f32]) -> Vec<Mat4> {
        self.model_matrices(pose).iter().zip(&self.bones).map(|(m, b)| *m * b.inverse_bind).collect()
    }
}

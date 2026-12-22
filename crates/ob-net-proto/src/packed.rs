//! The compact pose (behind [`crate::features::COMPACT_POSE`], #795): a [`Pose`] quantised into [`PACKED_LEN`] fixed bytes
//! (the full pose is about 83 bytes in postcard), and the batch the server sends down ([`PoseBatch`]: several cars in
//! one datagram).
//!
//! The layout is fixed and little-endian; there is no state between poses, so a lost datagram costs one pose and
//! nothing after it (a delta chain would need the server to track what each receiver holds). Precision, worst case
//! per field (the receiver's interpolation sees only the quantised value, the same at every frame rate):
//!
//! | field | bytes | step | range |
//! |---|---|---|---|
//! | `seq`, `sent_us` | 2, 4 | exact | the whole range |
//! | `epoch` | 1 | exact | |
//! | `activity` (3 bits), `gear + 1` (4 bits) | 1 | exact | gears -1 to 14 |
//! | `lights` | 1 | exact | |
//! | `position` | 3 x 3 | 1/512 m (error 1 mm an axis) | +-16 km |
//! | `velocity` | 3 x 2 | 1/128 m/s (error 4 mm/s) | +-256 m/s |
//! | `orientation` | 6 | smallest three, 15 bits each, 0 is a code of its own (turn error under 0.01 degrees) | unit quaternion |
//! | `spin` | 3 x 1 | 1/8 rad/s | +-15.9 rad/s (the game does not draw from it) |
//! | `steer` | 1 | 1/127 | -1 to 1 |
//! | `throttle`, `brake` | 1 each | 1/255 | 0 to 1 |
//! | `rpm` | 2 | 2 rpm | 0 to 131,070 |
//! | `speed` | 2 | 1/128 m/s | +-256 m/s |
//!
//! The steps are far below what a car seen from a few metres away shows on a 4K screen. A pose outside a range (a car
//! thrown out of the world) is not sent compact at all: both sides ask [`PackedPose::fits`] and send the full pose.
//!
//! The orientation is stored with its largest component positive (q and -q are the same turn; the receiver's blend
//! picks the short way).

use crate::{Activity, Pose, lights};
use serde::de::{Error as DeError, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Bytes of a [`PackedPose`].
pub const PACKED_LEN: usize = 40;
/// Cars in one [`PoseBatch`]: at most 10 x (5 + 40) bytes and the length fit [`crate::MAX_DATAGRAM`].
pub const MAX_POSE_BATCH: usize = 10;

const POS_UNIT: f32 = 512.0;
const VEL_UNIT: f32 = 128.0;
const SPIN_UNIT: f32 = 8.0;
const RPM_UNIT: f32 = 2.0;
const Q_MAX: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// The code of a component of 0; the codes run from 0 to twice this.
const Q_ZERO: f32 = 16383.0;

/// A pose in [`PACKED_LEN`] bytes (see the module).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedPose(pub [u8; PACKED_LEN]);

impl Serialize for PackedPose {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(PACKED_LEN)?;
        for b in &self.0 {
            t.serialize_element(b)?;
        }
        t.end()
    }
}

impl<'de> Deserialize<'de> for PackedPose {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = PackedPose;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "{PACKED_LEN} bytes")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<PackedPose, A::Error> {
                let mut out = [0u8; PACKED_LEN];
                for (i, b) in out.iter_mut().enumerate() {
                    *b = a.next_element()?.ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                Ok(PackedPose(out))
            }
        }
        d.deserialize_tuple(PACKED_LEN, V)
    }
}

/// One car of a [`PoseBatch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchedPose {
    pub player: u32,
    pub pose: PackedPose,
}

/// Several cars' poses in one datagram (server to client), 1 to [`MAX_POSE_BATCH`] of them, in the order the server
/// made them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoseBatch(pub Vec<BatchedPose>);

fn put_i24(out: &mut [u8], v: f32) {
    let q = (v * POS_UNIT).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
    out[..3].copy_from_slice(&q.to_le_bytes()[..3]);
}

fn get_i24(b: &[u8]) -> f32 {
    let q = i32::from_le_bytes([b[0], b[1], b[2], if b[2] & 0x80 != 0 { 0xFF } else { 0 }]);
    q as f32 / POS_UNIT
}

fn put_i16(out: &mut [u8], v: f32, unit: f32) {
    let q = (v * unit).round().clamp(-32768.0, 32767.0) as i16;
    out[..2].copy_from_slice(&q.to_le_bytes());
}

fn get_i16(b: &[u8], unit: f32) -> f32 {
    f32::from(i16::from_le_bytes([b[0], b[1]])) / unit
}

/// The smallest-three code of a quaternion.
fn pack_quat(q: [f32; 4]) -> u64 {
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let q = if n > 1e-6 { q.map(|v| v / n) } else { [0.0, 0.0, 0.0, 1.0] };
    let mut big = 0;
    for i in 1..4 {
        if q[i].abs() > q[big].abs() {
            big = i;
        }
    }
    let sign = if q[big] < 0.0 { -1.0 } else { 1.0 };
    let mut code = (big as u64) << 45;
    let mut shift = 30;
    for (i, v) in q.iter().enumerate() {
        if i == big {
            continue;
        }
        let u = ((v * sign / Q_MAX + 1.0) * Q_ZERO).round().clamp(0.0, 2.0 * Q_ZERO) as u64;
        code |= u << shift;
        shift -= 15;
    }
    code
}

fn unpack_quat(code: u64) -> [f32; 4] {
    let big = (code >> 45) as usize & 3;
    let mut q = [0.0f32; 4];
    let mut shift = 30;
    let mut sum = 0.0;
    for (i, slot) in q.iter_mut().enumerate() {
        if i == big {
            continue;
        }
        let u = ((code >> shift) & 0x7FFF) as f32;
        *slot = (u - Q_ZERO) / Q_ZERO * Q_MAX;
        sum += *slot * *slot;
        shift -= 15;
    }
    q[big] = (1.0 - sum).max(0.0).sqrt();
    q
}

impl PackedPose {
    /// Whether every value of `p` is inside the compact form's ranges, so only the documented rounding is lost. A pose
    /// that does not fit goes out as the full pose.
    pub fn fits(p: &Pose) -> bool {
        let within = |v: f32, m: f32| v.abs() <= m;
        p.position.iter().all(|v| within(*v, 16_383.0))
            && p.velocity.iter().all(|v| within(*v, 255.0))
            && within(p.speed, 255.0)
            && (0.0..=131_070.0).contains(&p.rpm)
            && (-1..=14).contains(&p.gear)
    }

    /// The compact form of `p` (values outside a field's range saturate; NaN becomes 0).
    pub fn pack(p: &Pose) -> Self {
        let mut o = [0u8; PACKED_LEN];
        o[0..2].copy_from_slice(&p.seq.to_le_bytes());
        o[2..6].copy_from_slice(&p.sent_us.to_le_bytes());
        o[6] = p.epoch;
        o[7] = (p.activity as u8 & 7) | (((i16::from(p.gear) + 1).clamp(0, 15) as u8) << 3);
        o[8] = p.lights & lights::ALL;
        for i in 0..3 {
            put_i24(&mut o[9 + 3 * i..], p.position[i]);
            put_i16(&mut o[18 + 2 * i..], p.velocity[i], VEL_UNIT);
            o[30 + i] = ((p.spin[i] * SPIN_UNIT).round().clamp(-127.0, 127.0) as i8) as u8;
        }
        o[24..30].copy_from_slice(&pack_quat(p.orientation).to_le_bytes()[..6]);
        o[33] = ((p.steer.clamp(-1.0, 1.0) * 127.0).round() as i8) as u8;
        o[34] = (p.throttle.clamp(0.0, 1.0) * 255.0).round() as u8;
        o[35] = (p.brake.clamp(0.0, 1.0) * 255.0).round() as u8;
        o[36..38].copy_from_slice(&((p.rpm / RPM_UNIT).round().clamp(0.0, 65535.0) as u16).to_le_bytes());
        put_i16(&mut o[38..], p.speed, VEL_UNIT);
        PackedPose(o)
    }

    /// The pose these bytes stand for, or `None` when they are not one (an unknown activity, a bit that is not
    /// defined).
    pub fn unpack(&self) -> Option<Pose> {
        let b = &self.0;
        let activity = match b[7] & 7 {
            0 => Activity::FreeRoam,
            1 => Activity::Racing,
            2 => Activity::Paused,
            3 => Activity::CareerRace,
            4 => Activity::Shop,
            5 => Activity::Scene,
            6 => Activity::Menus,
            _ => return None,
        };
        if b[7] & 0x80 != 0 || b[8] & !lights::ALL != 0 || b[29] & 0x80 != 0 {
            return None;
        }
        let mut p = Pose {
            seq: u16::from_le_bytes([b[0], b[1]]),
            sent_us: u32::from_le_bytes([b[2], b[3], b[4], b[5]]),
            epoch: b[6],
            activity,
            gear: ((b[7] >> 3) & 15) as i8 - 1,
            lights: b[8],
            orientation: unpack_quat(u64::from_le_bytes([b[24], b[25], b[26], b[27], b[28], b[29], 0, 0])),
            steer: f32::from(b[33] as i8) / 127.0,
            throttle: f32::from(b[34]) / 255.0,
            brake: f32::from(b[35]) / 255.0,
            rpm: f32::from(u16::from_le_bytes([b[36], b[37]])) * RPM_UNIT,
            speed: get_i16(&b[38..], VEL_UNIT),
            ..Pose::default()
        };
        for i in 0..3 {
            p.position[i] = get_i24(&b[9 + 3 * i..]);
            p.velocity[i] = get_i16(&b[18 + 2 * i..], VEL_UNIT);
            p.spin[i] = f32::from(b[30 + i] as i8) / SPIN_UNIT;
        }
        Some(p)
    }
}

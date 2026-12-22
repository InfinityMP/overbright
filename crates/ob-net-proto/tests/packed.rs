//! The compact pose (the `COMPACT_POSE` feature, #795): its size, its precision per field over many poses (the documented steps in
//! `packed.rs`), refusal of bytes that are no pose, the batch's cap and golden bytes of the two new datagrams.

use ob_net_proto::codec::{decode_datagram, encode_datagram};
use ob_net_proto::*;

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / ((1u64 << 31) as f32)
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
}

fn random_pose(r: &mut Rng) -> Pose {
    let mut q = [r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)];
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
    q = q.map(|v| v / n);
    Pose {
        seq: (r.f() * 65535.0) as u16,
        sent_us: (r.f() * 4.0e9) as u32,
        epoch: (r.f() * 255.0) as u8,
        activity: [
            Activity::FreeRoam,
            Activity::Racing,
            Activity::Paused,
            Activity::CareerRace,
            Activity::Shop,
            Activity::Scene,
            Activity::Menus,
        ][(r.f() * 6.99) as usize],
        position: [r.range(-5000.0, 5000.0), r.range(-5000.0, 5000.0), r.range(-100.0, 400.0)],
        velocity: [r.range(-90.0, 90.0), r.range(-90.0, 90.0), r.range(-20.0, 20.0)],
        orientation: q,
        spin: [r.range(-8.0, 8.0), r.range(-8.0, 8.0), r.range(-8.0, 8.0)],
        steer: r.range(-1.0, 1.0),
        throttle: r.f(),
        brake: r.f(),
        rpm: r.range(0.0, 9000.0),
        speed: r.range(-30.0, 90.0),
        gear: (r.f() * 7.0) as i8 - 1,
        lights: (r.f() * 63.0) as u8,
    }
}

/// A pose as every receiver of its compact form sees it.
fn quantised(p: &Pose) -> Pose {
    PackedPose::pack(p).unpack().expect("a pose")
}

/// The angle between two unit quaternions, degrees (from their distance: an arc cosine near 1 is too coarse).
fn angle_deg(a: [f32; 4], b: [f32; 4]) -> f64 {
    let dot: f64 = a.iter().zip(b).map(|(x, y)| f64::from(*x) * f64::from(y)).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let d2: f64 = a.iter().zip(b).map(|(x, y)| (f64::from(*x) - sign * f64::from(y)).powi(2)).sum();
    (4.0 * (d2.sqrt() / 2.0).asin()).to_degrees()
}

#[test]
fn the_precision_is_what_the_module_says() {
    let mut r = Rng(7);
    let (mut worst_q, mut worst_p, mut worst_v) = (0.0f64, 0.0f32, 0.0f32);
    for _ in 0..20_000 {
        let p = random_pose(&mut r);
        let q = PackedPose::pack(&p).unpack().expect("a pose");
        // Exact fields.
        assert_eq!(
            (q.seq, q.sent_us, q.epoch, q.activity, q.gear, q.lights),
            (p.seq, p.sent_us, p.epoch, p.activity, p.gear, p.lights)
        );
        for i in 0..3 {
            worst_p = worst_p.max((q.position[i] - p.position[i]).abs());
            worst_v = worst_v.max((q.velocity[i] - p.velocity[i]).abs());
            assert!((q.spin[i] - p.spin[i]).abs() <= 1.0 / 16.0 + 1e-4);
        }
        assert!((q.speed - p.speed).abs() <= 1.0 / 256.0 + 1e-4);
        assert!((q.steer - p.steer).abs() <= 0.5 / 127.0 + 1e-5);
        assert!((q.throttle - p.throttle).abs() <= 0.5 / 255.0 + 1e-5);
        assert!((q.brake - p.brake).abs() <= 0.5 / 255.0 + 1e-5);
        assert!((q.rpm - p.rpm).abs() <= 1.0 + 1e-3);
        worst_q = worst_q.max(angle_deg(q.orientation, p.orientation));
        let n: f32 = q.orientation.iter().map(|v| v * v).sum();
        assert!((n - 1.0).abs() < 1e-4, "unit quaternion: {n}");
        assert!(q.validate().is_ok());
    }
    eprintln!("worst: position {worst_p} m, velocity {worst_v} m/s, orientation {worst_q} degrees");
    assert!(worst_p <= 1.0 / 1024.0 + 3e-4, "{worst_p}");
    assert!(worst_v <= 1.0 / 256.0 + 1e-4, "{worst_v}");
    assert!(worst_q <= 0.01, "{worst_q} degrees");
}

#[test]
fn quantising_twice_changes_nothing() {
    let mut r = Rng(11);
    for _ in 0..2000 {
        let p = quantised(&random_pose(&mut r));
        let again = quantised(&p);
        assert_eq!(
            Pose { orientation: [0.0; 4], ..again },
            Pose { orientation: [0.0; 4], ..p },
            "the second pass changes nothing but the turn"
        );
        // The server unpacks a pose and packs it again for the batch: where two components are nearly equal the largest
        // can change, and the turn moves by one more step at most.
        assert!(angle_deg(again.orientation, p.orientation) < 0.01, "and the turn moves by one step at most");
    }
}

#[test]
fn out_of_range_values_saturate_and_nan_is_zero() {
    let p = Pose {
        position: [200_000.0, -200_000.0, f32::NAN],
        velocity: [5000.0, -5000.0, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        spin: [500.0, -500.0, 0.0],
        steer: 9.0,
        throttle: -3.0,
        rpm: 1e9,
        gear: 100,
        ..Pose::default()
    };
    let q = PackedPose::pack(&p).unpack().unwrap();
    assert!(q.position[0] > 16_383.0 && q.position[1] < -16_383.0 && q.position[2] == 0.0);
    assert!(q.velocity[0] > 255.0 && q.velocity[1] < -255.0);
    assert!(!PackedPose::fits(&p), "such a pose goes out as the full pose");
    let fits = |f: fn(&mut Pose)| {
        let mut p = Pose { orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() };
        f(&mut p);
        PackedPose::fits(&p)
    };
    assert!(fits(|_| {}) && fits(|p| p.position = [16_383.0, -16_383.0, 0.0]) && fits(|p| p.gear = -1));
    assert!(!fits(|p| p.position[1] = 16_384.0) && !fits(|p| p.velocity[2] = -256.0) && !fits(|p| p.speed = 300.0));
    assert!(!fits(|p| p.gear = 15) && !fits(|p| p.rpm = 2e5) && !fits(|p| p.position[0] = f32::NAN));
    assert!((q.spin[0] - 127.0 / 8.0).abs() < 1e-4);
    assert_eq!((q.steer, q.throttle, q.gear), (1.0, 0.0, 14));
    assert!(q.rpm > 131_000.0);
}

#[test]
fn a_pose_is_40_bytes_and_a_datagram_is_far_smaller_than_before() {
    let mut r = Rng(3);
    let p = random_pose(&mut r);
    let old = encode_datagram(&DatagramUp::Pose(p)).unwrap().len();
    let new = encode_datagram(&DatagramUp::PoseQ(PackedPose::pack(&p))).unwrap().len();
    assert_eq!(new, 1 + PACKED_LEN);
    eprintln!("up: {old} bytes before, {new} now");
    assert!(new * 2 <= old + 4, "{new} vs {old}");
    // Down: the biggest batch fits the datagram cap with the largest player numbers.
    let items = vec![BatchedPose { player: u32::MAX, pose: PackedPose::pack(&p) }; MAX_POSE_BATCH];
    let b = encode_datagram(&DatagramDown::PoseBatch(PoseBatch(items))).unwrap();
    assert!(b.len() <= MAX_DATAGRAM, "{}", b.len());
    let one = encode_datagram(&DatagramDown::PoseBatch(PoseBatch(vec![BatchedPose {
        player: 3,
        pose: PackedPose::pack(&p),
    }])))
    .unwrap();
    assert_eq!(one.len(), 2 + 1 + PACKED_LEN);
    let old_down = encode_datagram(&DatagramDown::Pose { player: 3, pose: p }).unwrap().len();
    eprintln!("down, one car: {old_down} bytes before, {} now; ten cars: {} bytes", one.len(), b.len());
}

#[test]
fn bytes_that_are_no_pose_are_refused() {
    let mut r = Rng(5);
    let good = PackedPose::pack(&random_pose(&mut r));
    for (i, v) in [(7usize, 7u8), (7, 0x80 | 1), (8, 64), (8, 0xFF), (29, 0x80)] {
        let mut bad = good;
        bad.0[i] = v;
        let b = encode_datagram(&DatagramUp::PoseQ(bad)).unwrap();
        assert!(decode_datagram::<DatagramUp>(&b).is_err(), "byte {i} = {v:#x}");
    }
    // Too short, too long, an empty batch and one over the cap.
    let b = encode_datagram(&DatagramUp::PoseQ(good)).unwrap();
    assert_eq!(decode_datagram::<DatagramUp>(&b[..b.len() - 1]), Err(DecodeError::Malformed));
    let mut long = b.clone();
    long.push(0);
    assert_eq!(decode_datagram::<DatagramUp>(&long), Err(DecodeError::Trailing));
    for n in [0, MAX_POSE_BATCH + 1] {
        let items = vec![BatchedPose { player: 1, pose: good }; n];
        let b = encode_datagram(&DatagramDown::PoseBatch(PoseBatch(items)));
        if let Ok(b) = b {
            assert!(decode_datagram::<DatagramDown>(&b).is_err(), "{n} cars");
        }
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut r = Rng(9);
    for _ in 0..20_000 {
        let n = (r.f() * 120.0) as usize;
        let mut bytes: Vec<u8> = (0..n).map(|_| (r.f() * 255.0) as u8).collect();
        if let Some(t) = bytes.first_mut() {
            *t = (r.f() * 3.99) as u8; // tag 3 is PoseQ (up) and PoseBatch (down), 0 to 2 the older ones
        }
        let _ = decode_datagram::<DatagramUp>(&bytes);
        let _ = decode_datagram::<DatagramDown>(&bytes);
    }
}

#[test]
fn full_poses_still_decode() {
    let mut r = Rng(1);
    let p = random_pose(&mut r);
    let up = encode_datagram(&DatagramUp::Pose(p)).unwrap();
    assert_eq!(decode_datagram::<DatagramUp>(&up).unwrap(), DatagramUp::Pose(p));
    let down = encode_datagram(&DatagramDown::Pose { player: 4, pose: p }).unwrap();
    assert_eq!(decode_datagram::<DatagramDown>(&down).unwrap(), DatagramDown::Pose { player: 4, pose: p });
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Golden bytes: the layout is the wire format. If this fails the layout changed: a released build reads it another way, so it needs
/// a new feature bit or version and new vectors, not an edit of these.
#[test]
fn golden_bytes() {
    let p = Pose {
        seq: 300,
        sent_us: 1_000_000,
        epoch: 1,
        activity: Activity::Racing,
        position: [1.0, 2.0, -3.0],
        velocity: [0.5, 0.0, -0.5],
        orientation: [0.0, 0.0, 0.0, 1.0],
        spin: [0.0, 0.0, 1.0],
        steer: -0.5,
        throttle: 1.0,
        brake: 0.0,
        rpm: 5000.0,
        speed: 12.0,
        gear: -1,
        lights: lights::HEADLIGHTS | lights::BRAKE,
    };
    let packed = PackedPose::pack(&p);
    assert_eq!(PROTOCOL_VERSION, 6);
    let up = hex(&encode_datagram(&DatagramUp::PoseQ(packed)).unwrap());
    let down =
        hex(&encode_datagram(&DatagramDown::PoseBatch(PoseBatch(vec![BatchedPose { player: 2, pose: packed }])))
            .unwrap());
    if std::env::var("PRINT_VECTORS").is_ok() {
        println!("up   {up}\ndown {down}");
    }
    assert_eq!(up, GOLDEN_UP);
    assert_eq!(down, GOLDEN_DOWN);
}

const GOLDEN_UP: &str = "032c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006";
const GOLDEN_DOWN: &str = "0301022c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006";

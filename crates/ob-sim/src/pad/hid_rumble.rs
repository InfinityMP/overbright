//! Rumble for PlayStation pads through their HID output report.
//!
//! Windows.Gaming.Input gives a DualShock 4 or a DualSense no force-feedback
//! motors (it lists the pad as a plain "other class" device), and DirectInput
//! has none for them either, so the Rumble extra reaches such a pad only by
//! writing the pad's own output report, the way other games (and SDL's HIDAPI
//! drivers, whose public descriptions of the report layouts this follows; the
//! code is ours) do.
//!
//! Report layouts (byte offsets from the report id; the motor bytes are
//! 0..255, left = the large, strong motor, right = the small, weak one):
//!
//! | pad | connection | id | length | flags | right | left |
//! |---|---|---|---|---|---|---|
//! | DualShock 4 | USB | 0x05 | 32 | [1] = 0x01 | [4] | [5] |
//! | DualShock 4 | Bluetooth | 0x11 | 78 | [1] = 0xC4, [3] = 0x01 | [6] | [7] |
//! | DualSense | USB | 0x02 | 48 | [1] = 0x03, [39] = 0x04 | [3] | [4] |
//! | DualSense | Bluetooth | 0x31 | 78 | [2] = 0x10, [3] = 0x03, [41] = 0x04 | [5] | [6] |
//!
//! The flags select what the report sets: the DualShock 4's bit 0 is "motors"
//! (bits 1 and 2 are the lightbar colour and its flashing), the DualSense's
//! bits 0 and 1 of the first valid-flag byte are "compatible vibration" and
//! "haptics select" (the lightbar, player LEDs, triggers and audio have their
//! own bits in the second one). Only the motor bits are set, so the pad keeps
//! its lightbar colour and every other state: nothing is read back or
//! assumed. The Bluetooth reports carry a CRC-32 (the seed byte 0xA2 first,
//! then the report's first 74 bytes) in their last four bytes, little endian;
//! the DualSense's byte [1] holds a 4-bit sequence number in its high nibble.
//! Which connection a pad has follows from its output report's length
//! (32 or 48 bytes over USB, 78 over Bluetooth). The DualSense's USB report
//! is 47 bytes of data plus the id, 48 in all; its descriptor's "63" is only
//! the size of the larger buffers Linux's driver allocates, and a pad whose
//! length is reported as 63 or 64 gets the same layout zero-padded. The
//! second valid-flag byte's bit 2 (offset 38 of the data, "compatible
//! vibration 2", as SDL and Linux's hid-playstation set it) asks newer
//! firmware for the improved rumble emulation; older firmware ignores it,
//! and without it newer firmware ignores the motor bytes.

use std::time::Duration;

/// Sony's vendor id.
pub const SONY: u16 = 0x054C;

/// The PlayStation pads the output report is known for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// DualShock 4 (054c:05c4, 054c:09cc).
    Ds4,
    /// DualSense and DualSense Edge (054c:0ce6, 054c:0df2).
    Ds5,
}

/// The family of a pad's ids, None for every other pad.
pub fn family(vid: u16, pid: u16) -> Option<Family> {
    match (vid, pid) {
        (SONY, 0x05C4 | 0x09CC) => Some(Family::Ds4),
        (SONY, 0x0CE6 | 0x0DF2) => Some(Family::Ds5),
        _ => None,
    }
}

/// A report is resent this often while a motor runs (a pad may stop its
/// motors when it hears nothing for a few seconds).
pub const KEEPALIVE: Duration = Duration::from_secs(1);

/// The Bluetooth reports' length.
const BT_LEN: usize = 78;

/// CRC-32 (IEEE, reflected, as zlib) of `seed` then `data`.
fn crc32(seed: u8, data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in std::iter::once(&seed).chain(data) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// A motor level 0..1 as the report's byte.
pub fn motor(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The output report of `family` for a pad whose output report is `len`
/// bytes long (the first byte is the report id), with the motors set;
/// None when `len` is not one of that pad's report lengths. `seq` is the
/// DualSense's Bluetooth sequence number.
pub fn report(family: Family, len: usize, seq: u8, strong: u8, weak: u8) -> Option<Vec<u8>> {
    let mut r = vec![0u8; len];
    match (family, len) {
        (Family::Ds4, 32) => {
            r[0] = 0x05;
            r[1] = 0x01;
            (r[4], r[5]) = (weak, strong);
        }
        (Family::Ds4, BT_LEN) => {
            r[0] = 0x11;
            r[1] = 0xC4;
            r[3] = 0x01;
            (r[6], r[7]) = (weak, strong);
        }
        (Family::Ds5, 48 | 63 | 64) => {
            r[0] = 0x02;
            r[1] = 0x03;
            (r[3], r[4]) = (weak, strong);
            r[39] = 0x04;
        }
        (Family::Ds5, BT_LEN) => {
            r[0] = 0x31;
            r[1] = (seq & 0x0F) << 4;
            r[2] = 0x10;
            r[3] = 0x03;
            (r[5], r[6]) = (weak, strong);
            r[41] = 0x04;
        }
        _ => return None,
    }
    if len == BT_LEN {
        let crc = crc32(0xA2, &r[..BT_LEN - 4]);
        r[BT_LEN - 4..].copy_from_slice(&crc.to_le_bytes());
    }
    Some(r)
}

/// An open HID device that takes output reports (Windows' HID file; a
/// test's recorder).
pub trait Sink: Send {
    /// The device's output report length (the report id included).
    fn output_len(&self) -> usize;
    /// Writes one report; false when the device refused it.
    fn write(&mut self, report: &[u8]) -> bool;
}

/// Opens the HID device of a pad with these ids; the second number counts
/// the pads with the same ids that already have one (a second identical pad
/// gets the next device).
pub type Opener = Box<dyn FnMut(u16, u16, usize) -> Option<Box<dyn Sink>> + Send>;

/// One pad's rumble through its output report.
pub struct HidRumble {
    sink: Box<dyn Sink>,
    family: Family,
    seq: u8,
    /// The motors as last written (strong, weak bytes) and the report's
    /// length.
    last: (u8, u8),
}

impl HidRumble {
    /// The pad's rumble on `sink`; None when its report length is not one
    /// of `family`'s.
    pub fn new(sink: Box<dyn Sink>, family: Family) -> Option<HidRumble> {
        report(family, sink.output_len(), 0, 0, 0)?;
        Some(HidRumble { sink, family, seq: 0, last: (0, 0) })
    }

    /// The report's length (32 or 48 over USB, 78 over Bluetooth).
    pub fn len(&self) -> usize {
        self.sink.output_len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Bluetooth (the long report) rather than USB.
    pub fn bluetooth(&self) -> bool {
        self.len() == BT_LEN
    }

    fn send(&mut self, strong: u8, weak: u8) -> bool {
        let Some(r) = report(self.family, self.sink.output_len(), self.seq, strong, weak) else { return false };
        self.seq = self.seq.wrapping_add(1);
        self.last = (strong, weak);
        self.sink.write(&r)
    }

    /// Sets the motors (0..1) when they differ from the last write.
    pub fn set(&mut self, strong: f32, weak: f32) -> bool {
        let m = (motor(strong), motor(weak));
        m == self.last || self.send(m.0, m.1)
    }

    /// Whether a motor runs (the report is then resent every [`KEEPALIVE`]).
    pub fn running(&self) -> bool {
        self.last != (0, 0)
    }

    /// Writes the current motors again.
    pub fn resend(&mut self) -> bool {
        let (s, w) = self.last;
        self.send(s, w)
    }
}

impl Drop for HidRumble {
    fn drop(&mut self) {
        if self.running() {
            self.send(0, 0);
        }
    }
}

#[cfg(windows)]
pub mod win;

/// The system's HID opener (Windows); None elsewhere (Linux's kernel
/// drivers give these pads an evdev force-feedback node).
pub fn system_opener() -> Option<Opener> {
    #[cfg(windows)]
    return Some(win::opener());
    #[cfg(not(windows))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Rec(usize, Arc<Mutex<Vec<Vec<u8>>>>);
    impl Sink for Rec {
        fn output_len(&self) -> usize {
            self.0
        }
        fn write(&mut self, r: &[u8]) -> bool {
            self.1.lock().unwrap().push(r.to_vec());
            true
        }
    }

    fn pad(len: usize, family: Family) -> (HidRumble, Arc<Mutex<Vec<Vec<u8>>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        (HidRumble::new(Box::new(Rec(len, log.clone())), family).unwrap(), log)
    }

    #[test]
    fn crc_matches_the_standard_check_value() {
        // CRC-32 of "123456789" is 0xCBF43926; the seed byte is part of the data.
        assert_eq!(crc32(b'1', b"23456789"), 0xCBF4_3926);
    }

    #[test]
    fn ids() {
        assert_eq!(family(0x054C, 0x09CC), Some(Family::Ds4));
        assert_eq!(family(0x054C, 0x05C4), Some(Family::Ds4));
        assert_eq!(family(0x054C, 0x0CE6), Some(Family::Ds5));
        assert_eq!(family(0x054C, 0x0DF2), Some(Family::Ds5));
        assert_eq!(family(0x045E, 0x02FF), None);
        assert_eq!(family(0x057E, 0x2009), None);
    }

    #[test]
    fn ds4_usb_report_sets_only_the_motors() {
        let r = report(Family::Ds4, 32, 0, 200, 50).unwrap();
        assert_eq!(r.len(), 32);
        assert_eq!(&r[..6], &[0x05, 0x01, 0, 0, 50, 200]);
        // No colour, no flash, no volume: everything else stays zero and unselected.
        assert!(r[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn ds4_bluetooth_report_has_its_crc() {
        let r = report(Family::Ds4, 78, 0, 255, 128).unwrap();
        assert_eq!(&r[..8], &[0x11, 0xC4, 0, 0x01, 0, 0, 128, 255]);
        let crc = u32::from_le_bytes(r[74..].try_into().unwrap());
        assert_eq!(crc, crc32(0xA2, &r[..74]));
        assert!(r[8..74].iter().all(|&b| b == 0));
    }

    #[test]
    fn ds5_reports() {
        let u = report(Family::Ds5, 48, 0, 10, 20).unwrap();
        assert_eq!(u.len(), 48);
        assert_eq!(&u[..5], &[0x02, 0x03, 0, 20, 10]);
        assert!(u[5..39].iter().all(|&b| b == 0));
        assert_eq!(u[39], 0x04);
        assert!(u[40..].iter().all(|&b| b == 0));
        let b = report(Family::Ds5, 78, 5, 10, 20).unwrap();
        assert_eq!(&b[..7], &[0x31, 0x50, 0x10, 0x03, 0, 20, 10]);
        assert!(b[7..41].iter().all(|&x| x == 0));
        assert_eq!(b[41], 0x04);
        assert!(b[42..74].iter().all(|&x| x == 0));
        assert_eq!(u32::from_le_bytes(b[74..].try_into().unwrap()), crc32(0xA2, &b[..74]));
        // The sequence number wraps in its nibble.
        assert_eq!(report(Family::Ds5, 78, 17, 0, 0).unwrap()[1], 0x10);
    }

    /// The DualSense's output report as SDL's DS5EffectsState_t and Linux's
    /// dualsense_output_report_common lay it out: byte offsets of the data
    /// (after the id) of the fields this module writes.
    #[test]
    fn ds5_matches_the_reference_struct_offsets() {
        // valid_flag0, valid_flag1, motor_right, motor_left, ... valid_flag2 at 38,
        // 47 bytes of data in all (lightbar rgb at 44..47).
        const FLAG0: usize = 0;
        const RIGHT: usize = 2;
        const LEFT: usize = 3;
        const FLAG2: usize = 38;
        const DATA: usize = 47;
        let u = report(Family::Ds5, 1 + DATA, 0, 0xAA, 0x55).unwrap();
        assert_eq!(u[0], 0x02);
        let d = &u[1..];
        assert_eq!(d[FLAG0], 0x01 | 0x02, "compatible vibration + haptics select");
        assert_eq!(d[RIGHT], 0x55, "right = the small motor");
        assert_eq!(d[LEFT], 0xAA, "left = the large motor");
        assert_eq!(d[FLAG2], 0x04, "compatible vibration 2");
        // Bluetooth: id 0x31, seq << 4, tag 0x10, then the same data, then the CRC.
        let b = report(Family::Ds5, 78, 3, 0xAA, 0x55).unwrap();
        assert_eq!((b[0], b[1], b[2]), (0x31, 0x30, 0x10));
        let d = &b[3..3 + DATA];
        assert_eq!((d[FLAG0], d[RIGHT], d[LEFT], d[FLAG2]), (3, 0x55, 0xAA, 0x04));
        // Seed 0xA2, then the first 74 bytes, little endian at the end.
        assert_eq!(u32::from_le_bytes(b[74..].try_into().unwrap()), crc32(0xA2, &b[..74]));
    }

    #[test]
    fn ds5_usb_length_variants_share_the_layout() {
        let a = report(Family::Ds5, 48, 0, 9, 8).unwrap();
        for len in [63, 64] {
            let r = report(Family::Ds5, len, 0, 9, 8).unwrap();
            assert_eq!(&r[..48], &a[..]);
            assert!(r[48..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn other_lengths_are_refused() {
        assert!(report(Family::Ds4, 63, 0, 1, 1).is_none());
        assert!(report(Family::Ds5, 32, 0, 1, 1).is_none());
        assert!(report(Family::Ds5, 62, 0, 1, 1).is_none());
        assert!(HidRumble::new(Box::new(Rec(10, Default::default())), Family::Ds4).is_none());
    }

    #[test]
    fn writes_only_changes_and_stops_on_drop() {
        let (mut p, log) = pad(32, Family::Ds4);
        assert!(!p.bluetooth());
        p.set(0.0, 0.0);
        assert!(log.lock().unwrap().is_empty(), "zero motors on an idle pad send nothing");
        p.set(1.0, 0.5);
        p.set(1.0, 0.5);
        assert_eq!(log.lock().unwrap().len(), 1);
        assert!(p.running());
        p.resend();
        assert_eq!(log.lock().unwrap().len(), 2);
        {
            let l = log.lock().unwrap();
            assert_eq!(l[1], l[0]);
        }
        drop(p);
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(&l[2][4..6], &[0, 0]);
    }

    #[test]
    fn a_pad_left_idle_sends_nothing_on_drop() {
        let (p, log) = pad(48, Family::Ds5);
        drop(p);
        assert!(log.lock().unwrap().is_empty());
    }
}

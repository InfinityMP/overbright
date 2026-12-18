//! The tagged values of an EA audio header ("PT", "GSTR"): part of every stored stream and bank sample, so the decoder
//! reads them whether the stream came from an open file or from the original archive.

/// A big-endian value of `n` bytes, sign-extended for 1–3 (0x72A195).
fn be(b: &[u8]) -> i32 {
    let v = b.iter().fold(0u32, |a, &x| (a << 8) | x as u32);
    match b.len() {
        1 if v > 0x7F => v as i32 - 0x100,
        2 if v > 0x7FFF => v as i32 - 0x1_0000,
        3 if v > 0x7F_FFFF => v as i32 - 0x100_0000,
        _ => v as i32,
    }
}

/// The tagged values after "PT\0\0" (0x72AAF8): 0xFC padding is skipped, 0xFF ends, 0xFD / 0xFE carry nothing,
/// otherwise a size byte (0xFF: a 4-byte size follows) and a big-endian value (read when under 5 bytes).
pub fn tags(d: &[u8], mut o: usize) -> Vec<(u8, Option<i32>)> {
    let mut out = Vec::new();
    while o < d.len() {
        while o < d.len() && d[o] == 0xFC {
            o += 1;
        }
        let Some(&t) = d.get(o) else { break };
        if t == 0xFF {
            break;
        }
        o += 1;
        if t == 0xFD || t == 0xFE {
            out.push((t, None));
            continue;
        }
        let Some(&n) = d.get(o) else { break };
        o += 1;
        let mut n = n as usize;
        if n == 0xFF {
            let Some(size) = d.get(o..o + 4) else { break };
            n = be(size) as usize;
            o += 4;
        }
        let v = (n < 5 && o + n <= d.len()).then(|| be(&d[o..o + n]));
        out.push((t, v));
        o += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_values_are_signed_big_endian() {
        let d = [0x85, 2, 0x1D, 0xF4, 0x13, 1, 0x7F, 0x99, 1, 0xF0, 0xFD, 0xFF];
        let t = tags(&d, 0);
        assert_eq!(t[0], (0x85, Some(7668)));
        assert_eq!(t[1], (0x13, Some(127)));
        assert_eq!(t[2], (0x99, Some(-16)));
        assert_eq!(t[3], (0xFD, None));
    }
}

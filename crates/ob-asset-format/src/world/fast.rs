//! A fast reader for the `sections/<n>.toml` text [`super::section_toml`] writes in its external-array form. It takes
//! the text line by line in the writer's own shapes and gives up (`None`) at anything else (an escape in a string, an
//! inline placement, another key order, a number the general reader would read differently); [`super::read_section`]
//! then reads the text with the general TOML parser. The two give the same section for every text this reader accepts
//! (checked by the tests of this module and, on a real install, by the unit's round trip).

use super::Info;

/// The instances' array descriptor as written.
pub(super) struct Desc {
    pub(super) file: String,
    pub(super) offset: usize,
    pub(super) count: usize,
    pub(super) digest: String,
}

pub(super) struct Scenery {
    pub(super) number: u32,
    pub(super) infos: Vec<Info>,
    pub(super) instances: Desc,
}

pub(super) struct Section {
    pub(super) number: u32,
    pub(super) scenery: Vec<Scenery>,
}

fn string(s: &str) -> Option<(&str, &str)> {
    let s = s.strip_prefix('"')?;
    let end = s.find('"')?;
    let body = &s[..end];
    if body.bytes().any(|b| b == b'\\' || b < 0x20) {
        return None;
    }
    Some((body, &s[end + 1..]))
}

fn uint(s: &str) -> Option<(u64, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    // A leading zero is a TOML error; leave it to the general reader.
    if n == 0 || (n > 1 && s.starts_with('0')) || n > 18 {
        return None;
    }
    Some((s[..n].parse().ok()?, &s[n..]))
}

/// A TOML float or integer written in plain decimal form, read as the general reader reads it: binary64, then binary32.
fn float(s: &str) -> Option<f32> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut i = usize::from(b.first() == Some(&b'-'));
    let n = digits(i);
    if n == 0 || (n > 1 && b[i] == b'0') {
        return None;
    }
    i += n;
    if b.get(i) == Some(&b'.') {
        let f = digits(i + 1);
        if f == 0 {
            return None;
        }
        i += 1 + f;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let e = digits(i);
        if e == 0 {
            return None;
        }
        i += e;
    }
    if i != b.len() {
        return None;
    }
    let v: f64 = s.parse().ok()?;
    let x = v as f32;
    (x.is_finite() && v.is_finite()).then_some(x)
}

fn hash(s: &str) -> Option<u32> {
    let h = s.strip_prefix("0x")?;
    (h.len() == 8 && h.bytes().all(|c| c.is_ascii_hexdigit())).then(|| u32::from_str_radix(h, 16).ok())?
}

fn descriptor(v: &str) -> Option<Desc> {
    let v = v.strip_prefix("{ file = ")?;
    let (file, v) = string(v)?;
    let v = v.strip_prefix(", offset = ")?;
    let (offset, v) = uint(v)?;
    let v = v.strip_prefix(", count = ")?;
    let (count, v) = uint(v)?;
    let v = v.strip_prefix(", layout = ")?;
    let (layout, v) = string(v)?;
    let v = v.strip_prefix(", digest = ")?;
    let (digest, v) = string(v)?;
    if v != " }" || layout != super::LAYOUT {
        return None;
    }
    Some(Desc {
        file: file.to_string(),
        offset: usize::try_from(offset).ok()?,
        count: usize::try_from(count).ok()?,
        digest: digest.to_string(),
    })
}

pub(super) fn section(text: &str) -> Option<Section> {
    let mut lines = text.lines();
    if lines.next()? != format!("schema = \"{}\"", super::SCHEMA_SECTION) {
        return None;
    }
    let number = u32::try_from(uint(lines.next()?.strip_prefix("number = ")?).filter(|r| r.1.is_empty())?.0).ok()?;
    let mut out = Section { number, scenery: Vec::new() };
    // The info being read: (name, lod, u_0x2c, radius, u_0x40).
    let mut info: Option<(String, Option<[u32; 3]>, u32, Option<f32>, u32)> = None;
    let flush = |info: &mut Option<(String, Option<[u32; 3]>, u32, Option<f32>, u32)>, out: &mut Section| {
        if let Some((name, lod, u_0x2c, radius, u_0x40)) = info.take() {
            let s = out.scenery.last_mut()?;
            s.infos.push(Info { name, lod: lod?, u_0x2c, radius_m: radius?, u_0x40 });
        }
        Some(())
    };
    let mut want_desc = false;
    let mut have_number = false;
    // The keys of the info being read, as bits: a key twice is a TOML error the general reader reports.
    let mut seen = 0u8;
    for l in lines {
        match l {
            "" => {}
            "[[scenery]]" => {
                flush(&mut info, &mut out)?;
                if want_desc {
                    return None;
                }
                out.scenery.push(Scenery {
                    number: 0,
                    infos: Vec::new(),
                    instances: Desc { file: String::new(), offset: 0, count: 0, digest: String::new() },
                });
                want_desc = true;
                have_number = false;
            }
            "[[scenery.info]]" => {
                flush(&mut info, &mut out)?;
                if want_desc || out.scenery.is_empty() {
                    return None;
                }
                info = Some((String::new(), None, 0, None, 0));
                seen = 0;
            }
            _ => {
                let (key, val) = l.split_once(" = ")?;
                match &mut info {
                    None => {
                        let s = out.scenery.last_mut()?;
                        match key {
                            "number" if want_desc && !have_number => {
                                have_number = true;
                                let (n, rest) = uint(val)?;
                                if !rest.is_empty() {
                                    return None;
                                }
                                s.number = u32::try_from(n).ok()?;
                            }
                            "instances" if want_desc && have_number => {
                                s.instances = descriptor(val)?;
                                want_desc = false;
                            }
                            _ => return None,
                        }
                    }
                    Some(i) => {
                        let bit = match key {
                            "name" => 1,
                            "lod" => 2,
                            "u_0x2c" => 4,
                            "radius_m" => 8,
                            "u_0x40" => 16,
                            _ => return None,
                        };
                        if seen & bit != 0 {
                            return None;
                        }
                        seen |= bit;
                        match key {
                            "name" => {
                                let (n, rest) = string(val)?;
                                if !rest.is_empty() {
                                    return None;
                                }
                                i.0 = n.to_string();
                            }
                            "lod" => {
                                let v = val.strip_prefix('[')?.strip_suffix(']')?;
                                let mut it = v.split(", ");
                                let mut h = [0u32; 3];
                                for slot in &mut h {
                                    let (s, rest) = string(it.next()?)?;
                                    if !rest.is_empty() {
                                        return None;
                                    }
                                    *slot = hash(s)?;
                                }
                                if it.next().is_some() {
                                    return None;
                                }
                                i.1 = Some(h);
                            }
                            "u_0x2c" | "u_0x40" => {
                                let (n, rest) = uint(val)?;
                                let n = u32::try_from(n).ok().filter(|_| rest.is_empty())?;
                                if key == "u_0x2c" { i.2 = n } else { i.4 = n }
                            }
                            "radius_m" => i.3 = Some(float(val)?),
                            _ => return None,
                        }
                    }
                }
            }
        }
    }
    flush(&mut info, &mut out)?;
    (!want_desc).then_some(out)
}

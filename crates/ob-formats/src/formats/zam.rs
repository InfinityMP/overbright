//! A car's part animations, `CARS\<CAR>\PARTS_ANIMATIONS.BIN` (loaded per
//! car at 0x61C68B; the "PartsAnimations" object 0x438070 keeps the car's
//! name hash at +0x24): the hood, trunk and door `_ZAM_` animations.
//!
//! * Chunk 0x00E34010 (loader 0x4348F0, 16-byte aligned body): an EAGL4
//!   animation bank, an ELF32 relocatable object (`.data`, `.symtab`,
//!   `.rel.data`; the relocated words are `.data` offsets). The symbol
//!   `__AnimationBank:::bank` points at the bank: +0x04 count, +0x10 the
//!   animation pointers, +0x14 their name pointers. Every bank holds one
//!   part animation as two channels, `<CAR>_ZAM_<NAME>_q` (rotation) and
//!   `_t` (translation). A channel: +0x00 type 0x1400000F, +0x08 u16 1,
//!   +0x0A u16 frame count, +0x0C the key block: +0x08 components per key
//!   (4 for `_q`: x, y, z, w; 3 for a moving `_t`, 0 for none), +0x0C the
//!   frame count, keys from +0x20 (raw floats, one key per frame at 30
//!   frames a second; **verified** from the data: 31 keys of a 0…−46° turn
//!   about y for the 240SX's HOOD_REG, its last key fully open).
//! * Chunk 0x00037100 (0x4381CE, 16-byte aligned): +0x04 the car's name
//!   hash, then from +0x10 21 row-vector 4×4 rest matrices, the pivots
//!   0x433F40 hands out by channel and animation: hood REG, FRONT, LEFT /
//!   RIGHT / FRONT / BACK_HOOD_SPLIT (+0x10…+0x150); left door REG,
//!   SCISSOR, SUICIDE (+0x190…); right door REG, SCISSOR, SUICIDE
//!   (+0x250…); trunk REG (+0x310); left door WIDE1–4 (+0x350…); right
//!   door WIDE1–4 (+0x450…).
//!
//! The data types are in [`super::part_anim_data`]; the game reads the file through `ob-asset-format` (`anim`).

use anyhow::{Context, Result, bail};
use glam::Mat4;

use super::bundle::chunks;
use super::part_anim_data::{Keys, PartAnimations};
use super::reader::{FormatResult, Reader};

/// Chunk ids.
pub const BANK: u32 = 0x00E3_4010;
pub const PIVOTS: u32 = 0x0003_7100;

impl PartAnimations {
    /// The file `data` of `CARS\<car>\PARTS_ANIMATIONS.BIN`.
    pub fn parse(data: &[u8], car: &str) -> Result<PartAnimations> {
        let (mut channels, mut pivots) = (Vec::new(), Vec::new());
        for c in chunks(data, 0) {
            match c.id {
                BANK => channels.extend(parse_bank(c.aligned(16)).context("animation bank")?),
                PIVOTS => pivots = parse_pivots(c.aligned(16))?,
                _ => {}
            }
        }
        PartAnimations::from_parts(car, channels, pivots).map_err(anyhow::Error::msg)
    }
}

/// The rest matrices of a pivots chunk's aligned body.
pub fn parse_pivots(body: &[u8]) -> Result<Vec<Mat4>> {
    let mut b = Reader::new(body);
    let matrix = |m: Reader<'_>| -> FormatResult<Mat4> {
        let mut v = [0f32; 16];
        for (i, x) in v.iter_mut().enumerate() {
            *x = m.f32_at(i * 4)?;
        }
        Ok(Mat4::from_cols_array(&v))
    };
    Ok(match b.skip(0x10) {
        Ok(()) => b.map_records(0x40, matrix)?,
        Err(_) => Vec::new(),
    })
}

/// The channels of one bank, by name.
pub fn parse_bank(elf: &[u8]) -> Result<Vec<(String, Keys)>> {
    let e = Reader::new(elf);
    if e.bytes_at(0, 4).ok() != Some(b"\x7fELF") {
        bail!("not an ELF object");
    }
    // Fuzzing: a cut-off header or symbol table is an error, not a panic.
    anyhow::ensure!(elf.len() >= 0x34, "ELF header");
    let shoff = e.u32_at(0x20)? as usize;
    let shnum = e.u16_at(0x30)? as usize;
    let section = |i: usize| -> Result<(u32, u32, usize, usize, u32)> {
        let s = e.sub_at(shoff + 40 * i, 40).ok().context("section header")?;
        Ok((s.u32_at(0)?, s.u32_at(4)?, s.u32_at(16)? as usize, s.u32_at(20)? as usize, s.u32_at(24)?))
    };
    let sections: Vec<_> = (0..shnum).map(section).collect::<Result<_>>()?;
    let (_, _, data_off, data_len, _) = *sections.get(1).context(".data")?;
    let data = e.sub_at(data_off, data_len).ok().context(".data bounds")?;
    let &(_, _, sym_off, sym_len, sym_link) = sections.iter().find(|s| s.1 == 2).context(".symtab")?;
    let &(_, _, str_off, _, _) = sections.get(sym_link as usize).context(".strtab")?;
    let cstr = |b: &Reader<'_>, at: usize| -> String { b.cstr_at(at, usize::MAX).unwrap_or_default() };
    // Compared in place: a copy of every symbol's name to its NUL was
    // quadratic in a table without NULs.
    let named_bank = |at: usize| e.data().get(at..).is_some_and(|s| s.starts_with(b"__AnimationBank"));
    let bank = (0..sym_len / 16)
        .map_while(|i| Some((e.u32_at(sym_off + 16 * i).ok()?, e.u32_at(sym_off + 16 * i + 4).ok()? as usize)))
        .find(|&(name, _)| named_bank(str_off + name as usize))
        .map(|(_, at)| at)
        .context("no bank symbol")?;
    let u = |at: usize| -> Result<usize> { Ok(data.u32_at(at).ok().context("bank bounds")? as usize) };
    let count = u(bank + 4)?;
    // The game has at most 21 channels per bank; every entry needs a 4-byte
    // pointer in `.data`, so a larger count is corrupt (and a count past
    // data.len() / 4 can not be backed by the tables anyway).
    anyhow::ensure!(count <= 256 && count <= data.len() / 4, "animation bank: {count} animations");
    let (anims, names) = (u(bank + 0x10)?, u(bank + 0x14)?);
    (0..count)
        .map(|i| {
            let a = u(anims + 4 * i)?;
            let name = cstr(&data, u(names + 4 * i)?);
            let keys = u(a + 0xC)?;
            let (comps, frames) = (u(keys + 8)? as u32, u(keys + 0xC)?);
            let n = (comps as usize).checked_mul(frames).context("key count")?;
            // The keys must fit in `.data`: no allocation before the check
            // (a shared key block times many animations amplified it).
            anyhow::ensure!(n <= data.len().saturating_sub(keys + 0x20) / 4, "animation keys: {n} floats do not fit");
            let floats = data.sub_at(keys + 0x20, n * 4).ok().context("keys")?.f32s("animation keys", n, usize::MAX)?;
            Ok((name, Keys { width: comps, values: floats, frames: data.u16_at(a + 0xA)? }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::part_anim_data::Animation;
    use glam::{Quat, Vec3};

    fn root() -> Option<std::path::PathBuf> {
        std::env::var_os("NFSU2_ROOT").map(Into::into)
    }

    fn load(root: &std::path::Path, car: &str) -> Option<PartAnimations> {
        let file = ob_core::game_fs::find_in(root, &format!("CARS/{car}"), "PARTS_ANIMATIONS.BIN")?;
        PartAnimations::parse(&ob_core::game_fs::read_file(&file).ok()?, car).ok()
    }

    #[test]
    #[cfg_attr(not(ob_private), ignore = "needs OB_PRIVATE (private captures and saves)")]
    fn authored_rx8_samples_match_original_evaluator() {
        let bytes=&crate::testkit::private("docs/evidence/fe-authored-animation/samples.bin");
        for (case,b) in bytes.chunks_exact(52).enumerate() {
            let f=|i:usize| f32::from_le_bytes(b[i*4..i*4+4].try_into().unwrap());
            let a=Animation { rotations:vec![Quat::from_xyzw(f(0),f(1),f(2),f(3)),Quat::from_xyzw(f(4),f(5),f(6),f(7))],..Default::default() };
            let q=a.sample(f(8)).0;
            assert!(q.abs_diff_eq(Quat::from_xyzw(f(9),f(10),f(11),f(12)),0.0000003),"native case {case}: {q:?}");
        }
    }

    #[test]
    fn orthogonal_quaternion_keys_take_native_negative_arc() {
        // 0x6E447C tests the FPU flags C0 | C3: zero dot takes the negative endpoint too.
        let a=Animation { rotations:vec![Quat::IDENTITY,Quat::from_xyzw(1.0,0.0,0.0,0.0)],..Default::default() };
        assert!(a.sample(0.25).0.abs_diff_eq(Quat::from_xyzw(-0.25,0.0,0.0,0.75).normalize(),1e-7));
    }

    #[test]
    fn native_rx8_duration_includes_terminal_frame() {
        let Some(root)=root() else { return };
        let a=load(&root,"RX8").expect("RX8 animations");
        let mut lengths:Vec<_>=a.animations.values().map(|a| a.length() as u32).collect();
        lengths.sort();
        assert_eq!(lengths,vec![27,28,28,28,28,28,28,28,28,28,28,30,30,30,30,30,30,31,31,31,31]);
    }

    #[test]
    fn the_240sx_hood_turns_up_about_its_rear_hinge() {
        let Some(root) = root() else { return };
        let a = load(&root, "240SX").expect("240SX animations");
        assert_eq!(a.pivots.len(), 21);
        assert_eq!(a.animations.len(), 21);
        let (hood, rest) = a.get(0, 0).unwrap();
        assert_eq!(hood.rotations.len(), 31);
        assert_eq!(hood.length(), 31.0);
        // Rest: the hinge at x 0.856, z 0.623, no turn.
        assert!((rest.w_axis.x - 0.856).abs() < 1e-3 && (rest.w_axis.z - 0.623).abs() < 1e-3);
        // The last key turns the hood's front (+x of the hinge) up.
        let (q, t) = hood.sample(hood.length());
        assert!(t.is_none());
        assert!((q * Vec3::X).z > 0.6);
        // The trunk opens its rear (−x of its hinge) up.
        let (trunk, _) = a.get(1, 0).unwrap();
        assert!((trunk.sample(trunk.length()).0 * Vec3::NEG_X).z > 0.6);
        // A scissor door moves its hinge.
        let (scissor, _) = a.get(2, 1).unwrap();
        assert!(scissor.sample(0.0).1.is_some());
    }
}

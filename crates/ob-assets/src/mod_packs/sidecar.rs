//! The save sidecar (docs/modding/asset-format/layering.md §8): which mod packs a profile was last saved with. A small
//! text file of Overbright's own, `<data home>/NFS Underground 2 Mods/<NAME>.toml`, beside the profiles' folder and
//! never inside it, so the native save file and the profiles' folder stay exactly what the original game reads.
//!
//! The game writes it with each profile save, only while a pack is on (a save made with none removes the file), and
//! reads it when a profile is loaded: a pack that affects play ("affects play" tag) and was on at the last save but
//! is off now, or has changed since, is reported ([`Notice`]), never silently. Nothing is deleted or changed in the
//! profile by a notice.
//!
//! It also holds the career car slots that hold an added car ([`Car`], docs/modding/add-on-cars.md): the profile file
//! keeps a car the original has in that slot, and the sidecar says which added car stands in for it while its pack
//! is on. And the add-on parts a profile's cars have fitted or bought (`[[added_part]]` tables,
//! [`crate::car::addon_parts`], docs/modding/add-on-parts.md). Each kind reads only its own tables, so a file written
//! with one kind or none of them still reads.

use std::path::{Path, PathBuf};

use ob_asset_format::modpack;

use ob_map::tools::map::format::MapMod;

/// The folder name beside the profiles' folder.
pub const FOLDER: &str = "NFS Underground 2 Mods";

/// One pack that was on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub id: String,
    pub version: String,
    /// It changes something a save depends on (races, placements, collision, or what its manifest says).
    pub affects_play: bool,
    /// The digest of a pack file (None for a folder pack).
    pub digest: Option<String>,
}

/// What a load found different from the save's last write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// An affects-play pack the save was made with is off or not installed.
    Missing { id: String, version: String },
    /// It is on, but another version or other content.
    Changed { id: String, was: String, now: String },
}

impl Notice {
    /// The line for a log or a page.
    pub fn line(&self) -> String {
        match self {
            Notice::Missing { id, version } => format!("this save was made with the mod pack {id} {version}, which is off now (nothing was changed in the save)"),
            Notice::Changed { id, was, now } => format!("this save was made with the mod pack {id} {was}; {now} is on now (nothing was changed in the save)"),
        }
    }
}

/// Whether a pack affects play: what its manifest says, or (the stricter value, layering.md §8) when its map data holds
/// races, placements, road or collision edits.
pub fn affects_play(manifest: &ob_asset_format::manifest::Manifest, map: Option<&MapMod>) -> bool {
    manifest.affects_play.unwrap_or(false)
        || map.is_some_and(|m| !m.props.is_empty() || !m.races.is_empty() || !m.collision.is_empty() || !m.roads.is_empty())
}

/// The digest of a pack file.
pub fn digest_of(p: &modpack::Installed) -> Option<String> {
    use ob_asset_format::bundle::{self, Bundle};
    match &p.source {
        modpack::Source::File(f) => Bundle::open(f, bundle::Kind::PackFile).ok().map(|b| b.digest().to_string()),
        modpack::Source::Folder(_) => None,
    }
}

/// A career car slot that holds an added car (a mod pack's). The profile file's slot holds `native`, a car the
/// original has, written as a new stock car; `check` is the digest of that slot's bytes as written
/// ([`slot_check`]), so a slot changed since (by the original, or by a session without the pack) is not taken over.
/// `check_before` is the digest of the slot the profile file held for this car before the save that wrote `check`:
/// the sidecar is written first, so should the profile's own write fail the file still matches one of the two.
/// The rest is the added car's state, as the profile file would hold it for a native car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Car {
    /// The career slot (0–4).
    pub slot: usize,
    /// The added car type.
    pub name: String,
    /// The car the profile file's slot holds in its place.
    pub native: String,
    pub check: u64,
    pub check_before: Option<u64>,
    /// Fitted parts that are not the stock ones: (part slot, part hash).
    pub installed: Vec<(u8, u32)>,
    /// Parts bought: (part slot, part hash).
    pub owned: Vec<(u8, u32)>,
    pub perf: Vec<u8>,
    pub perf_owned: Vec<u8>,
    pub perf_uniques: Vec<u8>,
    pub brands: Vec<u32>,
    pub spent: u32,
    /// The upgrade state's ten level floats, as bits.
    pub levels: Option<[u32; 10]>,
    /// The dyno settings, one per tuning mode.
    pub tuning: Vec<Vec<u8>>,
}

/// The digest a [`Car`] keeps of its slot's bytes in the profile file (64-bit FNV-1a).
pub fn slot_check(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3))
}

/// The [`slot_check`] of career slot `i` (0–4) of the profile file `save`.
pub fn slot_check_of(save: &ob_formats::formats::native_save::NativeSave, i: usize) -> Option<u64> {
    use ob_formats::formats::native_save::SLOT_LEN;
    let o = (i < 5).then(|| save.slot(i))?;
    save.payload.get(o..o + SLOT_LEN).map(slot_check)
}

impl Car {
    /// Whether the profile file's slot with the digest `digest` is the one this record was written with (or, after
    /// a save whose profile write failed, the one before it).
    pub fn matches(&self, digest: u64) -> bool {
        digest == self.check || self.check_before == Some(digest)
    }
}

/// The sidecar's text.
pub fn to_text(packs: &[Pack]) -> String {
    to_text_with(packs, &[])
}

/// The sidecar's text with the added cars' slots.
pub fn to_text_with(packs: &[Pack], cars: &[Car]) -> String {
    let mut t = String::from("# Overbright: the mod packs this profile was last saved with (the profile file itself is the original's format).\nformat = 1\n");
    for p in packs {
        t += &format!("\n[[pack]]\nid = {}\nversion = {}\naffects_play = {}\n", q(&p.id), q(&p.version), p.affects_play);
        if let Some(d) = &p.digest {
            t += &format!("digest = {}\n", q(d));
        }
    }
    let list = |v: &mut dyn Iterator<Item = String>| v.collect::<Vec<_>>().join(", ");
    for c in cars {
        t += &format!("\n[[car]]\nslot = {}\nname = {}\nnative = {}\ncheck = {}\n", c.slot, q(&c.name), q(&c.native), q(&format!("{:016x}", c.check)));
        if let Some(b) = c.check_before {
            t += &format!("check_before = {}\n", q(&format!("{b:016x}")));
        }
        t += &format!("installed = [{}]\n", list(&mut c.installed.iter().map(|(s, h)| format!("[{s}, {h}]"))));
        t += &format!("owned = [{}]\n", list(&mut c.owned.iter().map(|(s, h)| format!("[{s}, {h}]"))));
        t += &format!("perf = [{}]\n", list(&mut c.perf.iter().map(u8::to_string)));
        t += &format!("perf_owned = [{}]\n", list(&mut c.perf_owned.iter().map(u8::to_string)));
        t += &format!("perf_uniques = [{}]\n", list(&mut c.perf_uniques.iter().map(u8::to_string)));
        t += &format!("brands = [{}]\n", list(&mut c.brands.iter().map(u32::to_string)));
        t += &format!("spent = {}\n", c.spent);
        if let Some(l) = &c.levels {
            t += &format!("levels = [{}]\n", list(&mut l.iter().map(u32::to_string)));
        }
        t += &format!("tuning = [{}]\n", list(&mut c.tuning.iter().map(|b| q(&b.iter().map(|x| format!("{x:02x}")).collect::<String>()))));
    }
    t
}

/// The added cars' slots a sidecar text names (entries that do not read are left out).
pub fn parse_cars(text: &str) -> Vec<Car> {
    let Ok(t) = text.parse::<toml::Table>() else { return Vec::new() };
    let int = |v: &toml::Value| v.as_integer();
    let ints = |v: Option<&toml::Value>| -> Option<Vec<i64>> { v?.as_array()?.iter().map(int).collect() };
    let pairs = |v: Option<&toml::Value>| -> Option<Vec<(u8, u32)>> {
        v?.as_array()?
            .iter()
            .map(|p| {
                let p = p.as_array()?;
                Some((u8::try_from(int(p.first()?)?).ok()?, u32::try_from(int(p.get(1)?)?).ok()?))
            })
            .collect()
    };
    let bytes = |v: Option<&toml::Value>| -> Option<Vec<u8>> { ints(v)?.into_iter().map(|x| u8::try_from(x).ok()).collect() };
    let words = |v: Option<&toml::Value>| -> Option<Vec<u32>> { ints(v)?.into_iter().map(|x| u32::try_from(x).ok()).collect() };
    let hex = |s: &str| -> Option<Vec<u8>> {
        (s.len() % 2 == 0).then_some(())?;
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
    };
    t.get("car")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let v = v.as_table()?;
            let s = |k: &str| v.get(k).and_then(toml::Value::as_str);
            Some(Car {
                slot: usize::try_from(v.get("slot")?.as_integer()?).ok()?,
                name: s("name")?.to_string(),
                native: s("native")?.to_string(),
                check: u64::from_str_radix(s("check")?, 16).ok()?,
                check_before: match s("check_before") {
                    None => None,
                    Some(b) => Some(u64::from_str_radix(b, 16).ok()?),
                },
                installed: pairs(v.get("installed"))?,
                owned: pairs(v.get("owned"))?,
                perf: bytes(v.get("perf"))?,
                perf_owned: bytes(v.get("perf_owned"))?,
                perf_uniques: bytes(v.get("perf_uniques"))?,
                brands: words(v.get("brands"))?,
                spent: u32::try_from(v.get("spent")?.as_integer()?).ok()?,
                levels: match v.get("levels") {
                    None => None,
                    l => Some(words(l)?.try_into().ok()?),
                },
                tuning: v.get("tuning")?.as_array()?.iter().map(|b| hex(b.as_str()?)).collect::<Option<_>>()?,
            })
        })
        .collect()
}

fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The packs a sidecar text names (an unreadable text names none).
pub fn parse(text: &str) -> Vec<Pack> {
    let Ok(t) = text.parse::<toml::Table>() else { return Vec::new() };
    t.get("pack")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let v = v.as_table()?;
            let s = |k: &str| v.get(k).and_then(toml::Value::as_str).map(String::from);
            Some(Pack {
                id: s("id")?,
                version: s("version").unwrap_or_default(),
                affects_play: v.get("affects_play").and_then(toml::Value::as_bool).unwrap_or(false),
                digest: s("digest"),
            })
        })
        .collect()
}

/// What differs between the packs the save was made with and the packs that are on.
pub fn compare(saved: &[Pack], now: &[Pack]) -> Vec<Notice> {
    let mut out = Vec::new();
    for s in saved.iter().filter(|s| s.affects_play) {
        match now.iter().find(|n| n.id == s.id) {
            None => out.push(Notice::Missing { id: s.id.clone(), version: s.version.clone() }),
            Some(n) if n.version != s.version || (n.digest.is_some() && s.digest.is_some() && n.digest != s.digest) => {
                out.push(Notice::Changed { id: s.id.clone(), was: s.version.clone(), now: n.version.clone() })
            }
            Some(_) => {}
        }
    }
    out
}

/// `<root>/<NAME>.toml`; the name is made safe as a file name.
pub fn path_in(root: &Path, name: &str) -> PathBuf {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    root.join(format!("{}.toml", safe.to_lowercase()))
}

/// The folder in use: beside the profiles' folder (a trial run's copy has its own).
pub fn root() -> PathBuf {
    ob_core::platform::dirs::data_home().join(FOLDER)
}

/// Records `packs` for the profile `name` in `root`: a file when any pack is on, none when none is (and a file left
/// from an earlier save is removed).
pub fn write_in(root: &Path, name: &str, packs: &[Pack]) -> std::io::Result<()> {
    write_with_in(root, name, packs, &[], "", false)
}

/// [`write_in`] with what the profile keeps of pack content: the added cars' slots (`cars`) and `extra`, the text of
/// its add-on parts ([`crate::car::addon_parts::entries_text`]), appended as it is. A file when a pack is on, a slot
/// holds an added car or `extra` holds anything. `durable`: the file and folder flushed to the disk (the Durable
/// Saves option, as for the profile itself).
pub fn write_with_in(
    root: &Path,
    name: &str,
    packs: &[Pack],
    cars: &[Car],
    extra: &str,
    durable: bool,
) -> std::io::Result<()> {
    let path = path_in(root, name);
    if packs.is_empty() && cars.is_empty() && extra.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(root)?;
    ob_core::platform::fs::write_atomic(&path, (to_text_with(packs, cars) + extra).as_bytes(), durable)
}

/// The sidecar's text for `name` in `root` (None when there is no sidecar).
pub fn read_text_in(root: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(path_in(root, name)).ok()
}

/// The packs recorded for `name` in `root` (none when there is no sidecar).
pub fn read_in(root: &Path, name: &str) -> Vec<Pack> {
    std::fs::read_to_string(path_in(root, name)).map(|t| parse(&t)).unwrap_or_default()
}

/// The notices for loading the profile `name` against the packs on now.
pub fn check_in(root: &Path, name: &str, now: &[Pack]) -> Vec<Notice> {
    compare(&read_in(root, name), now)
}

/// With a profile save (before its file is written): records the packs that are on, the slots that hold an added
/// car and the profile's add-on parts (`extra`, see [`write_with_in`]) for `name` in `root`. A failed write is the
/// save's error: the profile file is then not written either, so the two stay a pair.
pub fn record_with_in(root: &Path, name: &str, cars: &[Car], extra: &str, durable: bool) -> std::io::Result<()> {
    write_with_in(root, name, &super::active(), cars, extra, durable)
}

/// The added cars' slots recorded for `name` (none when there is no sidecar).
pub fn read_cars(name: &str) -> Vec<Car> {
    std::fs::read_to_string(path_in(&root(), name)).map(|t| parse_cars(&t)).unwrap_or_default()
}

/// At a profile load: the notices, logged as warnings.
pub fn check(name: &str) -> Vec<Notice> {
    let n = check_in(&root(), name, &super::active());
    for x in &n {
        log::warn!("profile {name}: {}", x.line());
    }
    n
}

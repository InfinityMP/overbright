//! The sounds a mod pack brings (docs/modding/pack-sounds.md): files in open audio formats (WAV, FLAC, Ogg Vorbis, Ogg Opus,
//! MP3) that play in place of one of the game's own sounds, through the same event, volume, looping and positioning
//! the game's sound has. The sound is named by where the game keeps it:
//!
//! ```text
//! audio/sounds/<DIR>/<BANK>/<slot>.<ext>        a sound of a sound bank: SOUND/<DIR>/<BANK>.abk, the bank's slot
//!                                               (the number Studio's Sounds list shows): speech-like effects, ambience,
//!                                               menu and effect sounds
//! audio/speech/<BANK>/<entry>_<record>.<ext>    a line of a speech bank (UG2_Speech, nisaudio): the entry's id (decimal
//!                                               or 0x…) and the record's number (Studio's Speech list)
//! ```
//!
//! Nothing of the original's audio is ever copied into a pack: a pack holds only its own files. The folder and file
//! names match without regard to case. Of two packs that hold the same sound the one higher in the order plays. A name
//! the game does not have is refused by Studio and ignored with a log line by the game.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ob_core::dir_order::{Kind, find_ci, read_dir};

use crate::media::audio::{self, EXTENSIONS, Pcm};
use crate::media::{Limits, Res};

/// The folders of a pack that hold sounds.
pub const SOUNDS_DIR: &str = "audio/sounds";
pub const SPEECH_DIR: &str = "audio/speech";

/// A sound file's rate must be one the mixer resamples well (the audio limits' range).
pub const LIMITS: Limits = Limits::SOUND;

/// The folder `rel` (slash-separated) below `root`, each part matched without regard to case.
pub fn dir_ci(root: &Path, rel: &str) -> Option<PathBuf> {
    rel.split('/').try_fold(root.to_path_buf(), |p, part| find_ci(&p, part, Kind::Dir))
}

/// A bank's key from its file under the game folder (`SOUND/IG_GLOBAL/FX_Rain_MB.abk` → `IG_GLOBAL/FX_Rain_MB`); `None`
/// for anything that is not a sound bank.
pub fn bank_key(abk_path: &str) -> Option<String> {
    let p = abk_path.replace('\\', "/");
    let rest = p.get(..6).filter(|h| h.eq_ignore_ascii_case("SOUND/")).map(|_| &p[6..])?;
    let stem = rest.get(rest.len().checked_sub(4)?..).filter(|e| e.eq_ignore_ascii_case(".abk")).map(|_| &rest[..rest.len() - 4])?;
    (!stem.is_empty()).then(|| stem.to_string())
}

/// The ending of an audio file name and the rest.
fn split_audio(name: &str) -> Option<(&str, &str)> {
    let (stem, ext) = name.rsplit_once('.')?;
    EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)).then_some((stem, ext))
}

/// `7.ogg` → 7.
pub fn slot_of(file_name: &str) -> Option<u32> {
    let (stem, _) = split_audio(file_name)?;
    (!stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit())).then(|| stem.parse().ok()).flatten()
}

fn number(s: &str) -> Option<u32> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten(),
    }
}

/// `0x4024_1.flac` → (0x4024, 1).
pub fn line_of(file_name: &str) -> Option<(u32, u32)> {
    let (stem, _) = split_audio(file_name)?;
    let (e, r) = stem.split_once('_')?;
    Some((number(e)?, number(r)?))
}

/// What a pack's sound file replaces.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// A bank's slot: the bank's key (`IG_GLOBAL/FX_Rain_MB`) and the slot.
    Bank(String, u32),
    /// A speech line: the bank's name, the entry's id and the record.
    Line(String, u32, u32),
}

impl Target {
    /// The file name the pack keeps it under, with `ext` (relative to the pack folder).
    pub fn file(&self, ext: &str) -> String {
        match self {
            Target::Bank(b, s) => format!("{SOUNDS_DIR}/{b}/{s}.{ext}"),
            Target::Line(b, e, r) => format!("{SPEECH_DIR}/{b}/{e:#x}_{r}.{ext}"),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Target::Bank(b, s) => format!("sound {s} of bank {b}"),
            Target::Line(b, e, r) => format!("line {r} of entry {e:#x} of speech bank {b}"),
        }
    }
}

/// One file of a pack: what it replaces, where it is, which pack it is in.
#[derive(Clone, Debug)]
pub struct Item {
    pub target: Target,
    pub path: PathBuf,
    pub pack: String,
}

/// Every sound file of the pack folder `dir` (the files whose names do not read as a target are left out; Studio's check
/// names them). Sorted by target, then file name.
pub fn list_dir(dir: &Path, pack: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let subdirs = |p: &Path| -> Vec<(String, PathBuf)> {
        let mut v: Vec<_> = read_dir(p)
            .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path()))).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    let files = |p: &Path| -> Vec<(String, PathBuf)> {
        let mut v: Vec<_> = read_dir(p)
            .map(|rd| rd.flatten().filter(|e| e.path().is_file()).filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path()))).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    if let Some(root) = dir_ci(dir, SOUNDS_DIR) {
        for (d, dp) in subdirs(&root) {
            for (b, bp) in subdirs(&dp) {
                for (name, path) in files(&bp) {
                    if let Some(slot) = slot_of(&name) {
                        out.push(Item { target: Target::Bank(format!("{d}/{b}"), slot), path, pack: pack.to_string() });
                    }
                }
            }
        }
    }
    if let Some(root) = dir_ci(dir, SPEECH_DIR) {
        for (b, bp) in subdirs(&root) {
            for (name, path) in files(&bp) {
                if let Some((e, r)) = line_of(&name) {
                    out.push(Item { target: Target::Line(b.clone(), e, r), path, pack: pack.to_string() });
                }
            }
        }
    }
    out.sort_by(|a, b| a.target.cmp(&b.target).then_with(|| a.path.cmp(&b.path)));
    out
}

/// The sound files for the bank `key` over the pack folders `roots` (weakest first): per slot the strongest pack's file.
/// Empty (and nothing read) when no pack has sound folders.
pub fn bank_files(roots: &[(String, PathBuf)], key: &str) -> BTreeMap<u32, (String, PathBuf)> {
    let mut out = BTreeMap::new();
    let Some((d, b)) = key.split_once('/') else { return out };
    for (id, root) in roots {
        let Some(dir) = dir_ci(root, SOUNDS_DIR).and_then(|s| find_ci(&s, d, Kind::Dir)).and_then(|s| find_ci(&s, b, Kind::Dir)) else {
            continue;
        };
        for (slot, path) in keyed_files(&dir, slot_of) {
            out.insert(slot, (id.clone(), path));
        }
    }
    out
}

/// The lines of the speech bank `bank` over `roots`: per (entry id, record) the strongest pack's file.
pub fn speech_files(roots: &[(String, PathBuf)], bank: &str) -> BTreeMap<(u32, u32), (String, PathBuf)> {
    let mut out = BTreeMap::new();
    for (id, root) in roots {
        let Some(dir) = dir_ci(root, SPEECH_DIR).and_then(|s| find_ci(&s, bank, Kind::Dir)) else { continue };
        for (k, path) in keyed_files(&dir, line_of) {
            out.insert(k, (id.clone(), path));
        }
    }
    out
}

/// A folder's files that `key` reads as targets, in name order.
fn keyed_files<K>(dir: &Path, key: impl Fn(&str) -> Option<K>) -> Vec<(K, PathBuf)> {
    let Ok(rd) = read_dir(dir) else { return Vec::new() };
    let mut names: Vec<_> = rd.flatten().filter(|e| e.path().is_file()).filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path()))).collect();
    names.sort();
    names.into_iter().filter_map(|(n, p)| key(&n).map(|k| (k, p))).collect()
}

/// A sound file as the game uses it: decoded, one or two channels, at its rate.
#[derive(Debug)]
pub struct Loaded {
    pub rate: u32,
    pub channels: usize,
    /// Interleaved samples in −1..1.
    pub samples: Arc<[f32]>,
}

type Cache = Mutex<HashMap<(PathBuf, u64, u128), Result<Arc<Loaded>, String>>>;
static LOADED: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();

/// Decodes the sound file at `path` (read once per file and change: the cache is keyed by size and modification time).
pub fn load(path: &Path) -> Res<Arc<Loaded>> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot be read ({e})"))?;
    let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let key = (path.to_path_buf(), meta.len(), stamp);
    let cache = LOADED.get_or_init(Default::default);
    if let Some(r) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key) {
        return r.clone();
    }
    let r = audio::decode_file(path, &LIMITS).map(|Pcm { rate, channels, samples }| Arc::new(Loaded { rate, channels, samples: samples.into() }));
    let mut c = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    c.retain(|k, _| k.0 != key.0);
    c.insert(key, r.clone());
    r
}

impl Loaded {
    /// One channel at the game's bank scale (16-bit values as floats); two channels are averaged.
    pub fn mono_16bit_scale(&self) -> Vec<f32> {
        let ch = self.channels.max(1);
        self.samples.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32 * 32768.0).collect()
    }
}

#[cfg(test)]
mod tests;

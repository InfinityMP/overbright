//! The sounds and movies a mod brings in open formats (docs/modding/pack-sounds.md, replacement-movies.md): the files
//! under `audio/sounds`, `audio/speech` and `movies`, listed, added, checked and exported as the Browser's Media chip and
//! `media list|add|check|export` have them. A file is read the way the game reads it (the same decoders and limits), and the
//! place it names is checked against the game's own files, so a name the game would never look up is refused here.

use std::path::{Path, PathBuf};

use ob_assets::media::{Limits, audio, container};
use ob_assets::mod_packs::{movies, sounds};

/// What a file replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Sound(sounds::Target),
    Movie(String),
}

impl Place {
    pub fn describe(&self) -> String {
        match self {
            Place::Sound(t) => t.describe(),
            Place::Movie(n) => format!("movie {n}"),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Place::Sound(sounds::Target::Bank(..)) => "sound",
            Place::Sound(sounds::Target::Line(..)) => "speech",
            Place::Movie(_) => "movie",
        }
    }
}

/// One media file of a mod.
#[derive(Clone, Debug)]
pub struct Item {
    pub place: Place,
    /// Relative to the mod folder.
    pub rel: String,
    pub path: PathBuf,
    pub bytes: u64,
    /// What the file is (`Ogg Opus, 48000 Hz, 2 channels, 3.2 s`, `AV1 1920x1080, 25 fps, sound Opus`).
    pub what: String,
    /// Why it would not play or does not fit its place; the game ignores such a file and plays the original.
    pub problem: Option<String>,
}

/// The way a refusal reads: whether the command line was used wrongly or the file/the place is wrong.
#[derive(Debug)]
pub struct Refused {
    pub usage: bool,
    pub why: String,
}

fn refuse(why: impl Into<String>) -> Refused {
    Refused { usage: false, why: why.into() }
}
fn usage(why: impl Into<String>) -> Refused {
    Refused { usage: true, why: why.into() }
}

fn seconds(frames: Option<u64>, rate: u32) -> String {
    frames.filter(|_| rate > 0).map_or_else(String::new, |f| format!(", {:.1} s", f as f64 / f64::from(rate)))
}

/// What a sound file is, or why it cannot play.
pub fn describe_sound(path: &Path) -> Result<String, String> {
    let i = audio::probe(path, &sounds::LIMITS)?;
    Ok(format!("{:?}, {} Hz, {} channel{}{}", i.format, i.rate, i.channels, if i.channels == 1 { "" } else { "s" }, seconds(i.frames, i.rate)))
}

/// What a movie file is, or why it cannot play. The first picture is decoded: a file that opens but whose video does not
/// decode is named here, not found out by a player.
pub fn describe_movie(path: &Path) -> Result<String, String> {
    if !movies::is_av1_name(path) {
        let p = movies::open_file(path)?;
        let m = p.movie().ok_or("not a movie")?;
        return Ok(format!("EA VP6 {}x{}, {:.2} fps, {} frames", m.header.width, m.header.height, m.header.fps(), m.frames.len()));
    }
    let d = container::open(path, &Limits::MOVIE)?;
    let v = d.video();
    let mut s = format!("AV1 {}x{}", v.width, v.height);
    if v.fps > 0.0 {
        s += &format!(", {:.2} fps", v.fps);
    }
    if let Some(t) = v.duration {
        s += &format!(", {t:.1} s");
    }
    match d.audio() {
        Some(a) => s += &format!(", sound {} {} Hz", a.codec.trim_start_matches("A_").to_lowercase(), a.rate),
        None => match movies::sidecar_audio(path) {
            Some(side) => match describe_sound(&side) {
                Ok(w) => s += &format!(", sound from {} ({w})", side.file_name().and_then(|n| n.to_str()).unwrap_or("?")),
                Err(e) => s += &format!(", its sound file {} cannot play ({e})", side.display()),
            },
            None => s += ", no sound",
        },
    }
    // Decode the first picture.
    #[cfg(feature = "av1")]
    {
        let opts = ob_assets::media::player::Options::default();
        ob_assets::media::player::Av1Movie::open(path, movies::sidecar_audio(path).as_deref(), &opts)?;
    }
    Ok(s)
}

/// The game's movie called `name`, found in the game folder.
fn movie_exists(root: &Path, name: &str) -> bool {
    ob_assets::movie::path(root, name).is_some()
}

/// Whether the place exists in the game at `root`: `Ok` when it does, the reason when it does not. With no game folder
/// nothing can be checked (`Ok(false)`).
pub fn place_exists(root: Option<&Path>, place: &Place) -> Result<bool, String> {
    let Some(root) = root else { return Ok(false) };
    match place {
        Place::Movie(n) => movie_exists(root, n).then_some(true).ok_or_else(|| format!("the game has no movie `{n}` (see the Browser's Movies chip)")),
        Place::Sound(sounds::Target::Bank(key, slot)) => {
            let rel = format!("SOUND/{key}.abk");
            let data = ob_core::game_fs::read(root, &rel).map_err(|_| format!("the game has no sound bank `{key}` (SOUND/{key}.abk; see the Browser's Sounds chip)"))?;
            let bank = ob_audio::audio::banks::abk::Bank::parse(data).ok_or_else(|| format!("the game's bank {rel} does not read"))?;
            match bank.samples.get(*slot as usize) {
                Some(Some(_)) => Ok(true),
                _ => Err(format!("bank {key} has no sound {slot} (it has {} slots; see the Browser's Sounds chip)", bank.samples.len())),
            }
        }
        Place::Sound(sounds::Target::Line(bank, entry, record)) => {
            let viv = ob_asset_format::sound_archive::SoundArchive::mount_game(root).ok_or("the game's sound archive was not found")?;
            let b = ob_audio::audio::speech::Bank::load(&viv, bank).ok_or_else(|| format!("the game has no speech bank `{bank}` (UG2_Speech or nisaudio; see the Browser's Speech chip)"))?;
            let e = b.entries.iter().find(|e| u32::from(e.id) == *entry).ok_or_else(|| format!("speech bank {bank} has no entry {entry:#x} (see the Browser's Speech chip)"))?;
            if (*record as usize) < e.records.len() {
                Ok(true)
            } else {
                Err(format!("entry {entry:#x} of {bank} has {} records, so there is no record {record}", e.records.len()))
            }
        }
    }
}

/// The media files of the mod folder `dir`, checked: each file's description or problem, and (with `root`) whether the
/// game has the place it names.
pub fn list(dir: &Path, root: Option<&Path>) -> Vec<Item> {
    let mut out = Vec::new();
    let rel_of = |p: &Path| p.strip_prefix(dir).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| p.display().to_string());
    for it in sounds::list_dir(dir, "") {
        let place = Place::Sound(it.target);
        let (what, mut problem) = match describe_sound(&it.path) {
            Ok(w) => (w, None),
            Err(e) => (String::new(), Some(e)),
        };
        if problem.is_none() {
            problem = place_exists(root, &place).err();
        }
        out.push(Item { place, rel: rel_of(&it.path), bytes: std::fs::metadata(&it.path).map_or(0, |m| m.len()), path: it.path, what, problem });
    }
    if let Some(mdir) = ob_core::dir_order::find_ci(dir, movies::DIR, ob_core::dir_order::Kind::Dir)
        && let Ok(rd) = ob_core::dir_order::read_dir(&mdir)
    {
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort();
        for path in files {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            if !["vp6", "ivf", "webm", "mkv"].contains(&ext.as_str()) {
                continue; // a sound file next to an IVF is listed with its movie
            }
            let place = Place::Movie(stem);
            let (what, mut problem) = match describe_movie(&path) {
                Ok(w) => (w, None),
                Err(e) => (String::new(), Some(e)),
            };
            if problem.is_none() {
                problem = place_exists(root, &place).err();
            }
            out.push(Item { place, rel: rel_of(&path), bytes: std::fs::metadata(&path).map_or(0, |m| m.len()), path, what, problem });
        }
    }
    out
}

/// What the user names as the place: `kind` (sound, speech, movie) and the parts.
#[derive(Default, Debug)]
pub struct Named<'a> {
    pub kind: &'a str,
    pub bank: &'a str,
    pub slot: Option<&'a str>,
    pub entry: Option<&'a str>,
    pub record: Option<&'a str>,
    pub name: &'a str,
}

fn number(s: &str, what: &str) -> Result<u32, Refused> {
    let t = s.trim();
    match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16),
        None => t.parse(),
    }
    .map_err(|_| usage(format!("{what} `{s}` is not a number (decimal, or hexadecimal with 0x)")))
}

/// The place `n` names.
pub fn place_of(n: &Named) -> Result<Place, Refused> {
    match n.kind {
        "sound" => {
            let key = n.bank.trim().trim_matches('/').replace('\\', "/");
            let key = key.strip_prefix("SOUND/").or_else(|| key.strip_prefix("sound/")).unwrap_or(&key).trim_end_matches(".abk").to_string();
            if key.matches('/').count() != 1 || key.split('/').any(str::is_empty) || key.contains("..") {
                return Err(usage("--bank is the bank's folder and name below SOUND, as the Browser's Sounds chip shows it (IG_GLOBAL/FX_Rain_MB)"));
            }
            let slot = number(n.slot.ok_or_else(|| usage("--slot is needed: the sound's number in the bank"))?, "--slot")?;
            Ok(Place::Sound(sounds::Target::Bank(key, slot)))
        }
        "speech" => {
            let bank = n.bank.trim();
            if bank.is_empty() || bank.contains(['/', '\\', '.']) {
                return Err(usage("--bank is the speech bank's name (UG2_Speech, nisaudio)"));
            }
            let entry = number(n.entry.ok_or_else(|| usage("--entry is needed: the speech entry's id"))?, "--entry")?;
            let record = number(n.record.ok_or_else(|| usage("--record is needed: the line's number in the entry"))?, "--record")?;
            Ok(Place::Sound(sounds::Target::Line(bank.to_string(), entry, record)))
        }
        "movie" => {
            let name = n.name.trim();
            if name.is_empty() || name.contains(['/', '\\', '.']) {
                return Err(usage("--name is the movie's name without ending (Scene01, ealogo)"));
            }
            Ok(Place::Movie(name.to_string()))
        }
        other => Err(usage(format!("--kind is sound, speech or movie, not `{other}`"))),
    }
}

/// What [`add`] did.
#[derive(Debug)]
pub struct Added {
    pub place: Place,
    /// Relative to the mod folder.
    pub files: Vec<String>,
    pub what: String,
    /// What it replaced in the mod, when the mod had a file for the place.
    pub replaced: Vec<String>,
    /// Whether the place was checked against the game folder.
    pub checked: bool,
}

/// Reads `file` the way the game does and checks the place against the game (when `root` is known): what the file is, and
/// whether the place was checked. Nothing is written. Adding a file runs this first; the Studio dialog shows it live.
pub fn check_add(root: Option<&Path>, file: &Path, audio_file: Option<&Path>, place: &Place) -> Result<(String, bool), Refused> {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let what = match place {
        Place::Sound(_) => {
            if !audio::EXTENSIONS.contains(&ext.as_str()) {
                return Err(refuse(format!("`.{ext}` is not a sound format the game reads (wav, flac, ogg, oga, opus, mp3)")));
            }
            describe_sound(file).map_err(|e| refuse(format!("{} cannot be played: {e}", file.display())))?
        }
        Place::Movie(_) => {
            if !["vp6", "ivf", "webm", "mkv"].contains(&ext.as_str()) {
                return Err(refuse(format!("`.{ext}` is not a movie format the game reads (vp6, ivf, webm, mkv)")));
            }
            if audio_file.is_some() && ext != "ivf" {
                return Err(refuse("--audio is for an IVF movie; a WebM or Matroska movie carries its sound itself"));
            }
            if let Some(a) = audio_file {
                describe_sound(a).map_err(|e| refuse(format!("{} cannot be played: {e}", a.display())))?;
            }
            describe_movie(file).map_err(|e| refuse(format!("{} cannot be played: {e}", file.display())))?
        }
    };
    let checked = place_exists(root, place).map_err(refuse)?;
    Ok((what, checked))
}

/// Adds `file` to the mod folder `dir` as the replacement of `place`. The file must play and the place must exist in the
/// game (when `root` is known). An IVF movie takes `audio` as its soundtrack. Files the mod already has for the place are
/// replaced (listed in [`Added::replaced`]).
pub fn add(dir: &Path, root: Option<&Path>, file: &Path, audio_file: Option<&Path>, place: &Place) -> Result<Added, Refused> {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let (what, checked) = check_add(root, file, audio_file, place)?;
    let mut files = Vec::new();
    let mut replaced = Vec::new();
    let mut put = |rel: String, from: &Path| -> Result<(), Refused> {
        let to = dir.join(&rel);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| refuse(format!("cannot make {}: {e}", p.display())))?;
        }
        std::fs::copy(from, &to).map_err(|e| refuse(format!("cannot write {}: {e}", to.display())))?;
        files.push(rel);
        Ok(())
    };
    match place {
        Place::Sound(t) => {
            // One file per place: another ending of the same target would be ambiguous.
            for it in sounds::list_dir(dir, "").into_iter().filter(|i| &i.target == t) {
                if it.path != dir.join(t.file(&ext)) {
                    replaced.push(it.path.strip_prefix(dir).map_or_else(|_| it.path.display().to_string(), |r| r.display().to_string()));
                }
            }
            put(t.file(&ext), file)?;
        }
        Place::Movie(n) => {
            let base = format!("{}/{n}", movies::DIR);
            put(format!("{base}.{ext}"), file)?;
            if let Some(a) = audio_file {
                let aext = a.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                put(format!("{base}.{aext}"), a)?;
            }
            for e in ["vp6", "ivf", "webm", "mkv"] {
                if e != ext {
                    let old = dir.join(format!("{base}.{e}"));
                    if old.is_file() {
                        replaced.push(format!("{base}.{e}"));
                    }
                }
            }
        }
    }
    // The old files are listed, never deleted here: the game plays the first by ending (webm, mkv, ivf, vp6), so the user
    // is told which to take out.
    Ok(Added { place: place.clone(), files, what, replaced, checked })
}

/// Copies the mod's media files into `to` (a folder), keeping their relative names. Returns the files written.
pub fn export(dir: &Path, root: Option<&Path>, to: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for it in list(dir, root) {
        let dest = to.join(&it.rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("cannot make {}: {e}", p.display()))?;
        }
        std::fs::copy(&it.path, &dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
        out.push(it.rel);
    }
    Ok(out)
}

/// Where taken-out files wait to be put back: `<mod>/.editor/media-removed/<n>/<relative name>`, one numbered folder for each
/// removal (the newest is the highest number). Nothing here is ever deleted by Studio: taking a file out moves it, and a
/// removal that is put back moves it home.
fn trash(dir: &Path) -> PathBuf {
    dir.join(".editor").join("media-removed")
}

fn steps(dir: &Path) -> Vec<u32> {
    let mut v: Vec<u32> = std::fs::read_dir(trash(dir)).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    v.sort_unstable();
    v
}

/// What [`remove`] and [`restore`] moved.
#[derive(Debug)]
pub struct Moved {
    /// The files, relative to the mod folder.
    pub files: Vec<String>,
    pub place: String,
}

/// Takes the media file `rel` (as [`list`] names it) out of the mod, with the soundtrack file an IVF movie has beside it. The
/// files wait under `.editor/media-removed`; [`restore`] puts the last removal back.
pub fn remove(dir: &Path, rel: &str) -> Result<Moved, Refused> {
    let rel = rel.trim().replace('\\', "/");
    let all = list(dir, None);
    let Some(it) = all.iter().find(|i| i.rel.eq_ignore_ascii_case(&rel)) else {
        return Err(refuse(format!("the mod has no media file `{rel}` (media list shows them)")));
    };
    let mut files = vec![it.rel.clone()];
    if let Place::Movie(_) = it.place
        && let Some(side) = movies::sidecar_audio(&it.path)
        && let Ok(r) = side.strip_prefix(dir)
    {
        files.push(r.to_string_lossy().replace('\\', "/"));
    }
    let n = steps(dir).last().map_or(1, |n| n + 1);
    for f in &files {
        let to = trash(dir).join(n.to_string()).join(f);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| refuse(format!("cannot make {}: {e}", p.display())))?;
        }
        std::fs::rename(dir.join(f), &to).map_err(|e| refuse(format!("cannot take {f} out: {e}")))?;
    }
    Ok(Moved { files, place: it.place.describe() })
}

/// Puts the last removal back. Refused (nothing moved) when the mod has a file at one of the places by now.
pub fn restore(dir: &Path) -> Result<Moved, Refused> {
    let Some(n) = steps(dir).last().copied() else { return Err(refuse("nothing was taken out of this mod (or it was all put back)")) };
    let from = trash(dir).join(n.to_string());
    let mut files = Vec::new();
    fn walk(base: &Path, at: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Ok(r) = p.strip_prefix(base) {
                out.push(r.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    walk(&from, &from, &mut files);
    files.sort();
    if let Some(f) = files.iter().find(|f| dir.join(f).exists()) {
        return Err(refuse(format!("the mod has {f} again; take that out first (or keep it and leave the removed file where it is)")));
    }
    for f in &files {
        let to = dir.join(f);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| refuse(format!("cannot make {}: {e}", p.display())))?;
        }
        std::fs::rename(from.join(f), &to).map_err(|e| refuse(format!("cannot put {f} back: {e}")))?;
    }
    // The emptied folders of this step are left in place (nothing is deleted); the next restore looks at the next number
    // down, and an empty step is skipped.
    let place = files.first().cloned().unwrap_or_default();
    let _ = std::fs::rename(&from, trash(dir).join(format!("{n}.done")));
    Ok(Moved { files, place })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav() -> Vec<u8> {
        let n = 4410u32;
        let mut v = b"RIFF".to_vec();
        v.extend((36 + n * 2).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        v.extend([1, 0, 1, 0]);
        v.extend(22050u32.to_le_bytes());
        v.extend(44100u32.to_le_bytes());
        v.extend([2, 0, 16, 0]);
        v.extend(b"data");
        v.extend((n * 2).to_le_bytes());
        v.extend((0..n).flat_map(|i| (((i as f32 * 0.1).sin() * 8000.0) as i16).to_le_bytes()));
        v
    }

    #[test]
    fn a_sound_is_added_listed_checked_and_exported_and_bad_input_is_refused() {
        let d = std::env::temp_dir().join(format!("ob-media-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (m, out) = (d.join("mod"), d.join("out"));
        std::fs::create_dir_all(&m).unwrap();
        let f = d.join("rain.wav");
        std::fs::write(&f, wav()).unwrap();
        let place = place_of(&Named { kind: "sound", bank: "SOUND/IG_GLOBAL/FX_Rain_MB.abk", slot: Some("7"), ..Default::default() }).unwrap();
        let a = add(&m, None, &f, None, &place).unwrap();
        assert_eq!(a.files, ["audio/sounds/IG_GLOBAL/FX_Rain_MB/7.wav"]);
        assert!(!a.checked);
        let l = list(&m, None);
        assert_eq!(l.len(), 1);
        assert!(l[0].problem.is_none(), "{:?}", l[0].problem);
        assert!(l[0].what.contains("22050 Hz"), "{}", l[0].what);
        // A speech line, hex entry.
        let sp = place_of(&Named { kind: "speech", bank: "nisaudio", entry: Some("0x4024"), record: Some("1"), ..Default::default() }).unwrap();
        assert_eq!(add(&m, None, &f, None, &sp).unwrap().files, ["audio/speech/nisaudio/0x4024_1.wav"]);
        // Refusals: not a sound, wrong ending, bad names.
        std::fs::write(d.join("x.wav"), b"RIFF....WAVEjunk").unwrap();
        assert!(add(&m, None, &d.join("x.wav"), None, &place).unwrap_err().why.contains("cannot be played"));
        std::fs::write(d.join("x.txt"), b"x").unwrap();
        assert!(add(&m, None, &d.join("x.txt"), None, &place).unwrap_err().why.contains("not a sound format"));
        assert!(place_of(&Named { kind: "sound", bank: "../x", slot: Some("1"), ..Default::default() }).unwrap_err().usage);
        assert!(place_of(&Named { kind: "sound", bank: "A/B", slot: None, ..Default::default() }).unwrap_err().usage);
        assert!(place_of(&Named { kind: "tune", ..Default::default() }).unwrap_err().usage);
        // A damaged file already in the mod is listed with its problem.
        std::fs::write(m.join("audio/sounds/IG_GLOBAL/FX_Rain_MB/8.ogg"), b"OggS junk").unwrap();
        let l = list(&m, None);
        assert_eq!(l.iter().filter(|i| i.problem.is_some()).count(), 1);
        // Taking a file out moves it aside; put back, it is the same file; a second restore has nothing.
        let gone = remove(&m, "audio/speech/nisaudio/0x4024_1.wav").unwrap();
        assert_eq!(gone.files.len(), 1);
        assert!(!m.join("audio/speech/nisaudio/0x4024_1.wav").exists());
        assert!(remove(&m, "audio/nothing.wav").unwrap_err().why.contains("no media file"));
        assert_eq!(list(&m, None).len(), 2);
        // A file made again at the place blocks the restore, and nothing moves.
        std::fs::write(m.join("audio/speech/nisaudio/0x4024_1.wav"), wav()).unwrap();
        assert!(restore(&m).unwrap_err().why.contains("again"));
        std::fs::rename(m.join("audio/speech/nisaudio/0x4024_1.wav"), d.join("later.wav")).unwrap();
        assert_eq!(restore(&m).unwrap().files, ["audio/speech/nisaudio/0x4024_1.wav"]);
        assert_eq!(std::fs::read(m.join("audio/speech/nisaudio/0x4024_1.wav")).unwrap(), wav());
        assert!(restore(&m).unwrap_err().why.contains("nothing was taken out"));
        assert_eq!(export(&m, None, &out).unwrap().len(), 3);
        assert!(out.join("audio/speech/nisaudio/0x4024_1.wav").is_file());
    }
}

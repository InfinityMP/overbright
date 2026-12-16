//! EA's "big file" archives (`SDATA/sdat.viv`, a "BIG4"), read in place as
//! SPEED2.EXE's file library (realcore `big_vfs.cpp`) reads them.
//!
//! * **Mount** (0x486510, the audio system's start-up): `sdata/sdat.viv`
//!   is looked for under the install folder, else under the CD path
//!   (0x458890; the CD path is the game disc's drive, the first CD-ROM
//!   drive with `bin.dat` at its root, 0x5BF460 / 0x5BF3E0, else the
//!   registry's `CD Drive`, 0x5B7700; [`find_sound_archive`]). The big-file device is made (0x6F6750, one archive slot
//!   of 0x120 bytes and 12 open-file slots of 0x20), its name is put at
//!   the *front* of the file search path (0x6F6E7A with 1: the device
//!   name, ';', then the old path), and the archive is mounted (0x6F67D7:
//!   the first 0x40 bytes, the header size from them (0x6FA93B), the whole
//!   header read and kept, the archive appended to the device's list,
//!   0x6F805C).
//! * **Header kinds** (0x6FA8D0): big-endian 0xC0FB → 1 (header size =
//!   u16 at +2 plus 4, entries {3-byte offset, 3-byte size, name});
//!   "BIGF" or "Shp…" → 2, "BIG?" → 3 (header size = u32 BE at +0xC,
//!   entries from +0x10). Kind 3 takes its field width from the fourth
//!   character ('4' → 4 bytes, capped at 4). Each entry: offset (BE),
//!   size (BE), NUL-terminated name.
//! * **Lookup** (0x6F69E6 → 0x6FAA2E): an optional "bf:" and one leading
//!   '/' or '\' are dropped, "archive|name" picks one archive, otherwise
//!   the archives are tried in mount order; the entries are scanned in
//!   order and compared case-insensitively (0x6FA8A0 → tolower 0x75DED8),
//!   with no separator folding.
//! * **Order against loose files**: names without a device prefix go
//!   through the search path (0x6F78DC → the default device), which the
//!   mount starts with the big-file device, so a file in the archive wins
//!   over a loose file of the same name; loose files are found after it
// prov: inferred formats.viv.module
//!   (**inferred**: the default device's walk of the path list was not
//!   decompiled).

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::reader::Reader;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub offset: u64,
    pub size: u64,
    /// A loose file standing for the entry ([`Viv::mount_game`]): its bytes
    /// are that file's from `offset`; None for the archive's own entries.
    pub file: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Viv {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, &x| (a << 8) | x as u64)
}

/// The header kind (0x6FA8D0).
pub fn header_kind(h: &[u8]) -> u32 {
    if h.len() < 4 {
        return 0;
    }
    if h[0] == 0xC0 && h[1] == 0xFB {
        1
    } else if &h[..4] == b"BIGF" || &h[..3] == b"Shp" {
        2
    } else if &h[..3] == b"BIG" {
        3
    } else {
        0
    }
}

impl Viv {
    /// Parse a header already in memory (0x6FA93B / 0x6FAA2E). `None`
    /// for an unknown kind or a header cut off inside an entry.
    pub fn parse_header(path: PathBuf, h: &[u8]) -> Option<Viv> {
        let kind = header_kind(h);
        let r = Reader::new(h);
        let (o, end, width_off, width_size) = match kind {
            1 => (6usize, be(r.bytes_at(2, 2).ok()?) as usize + 4, 3usize, 3usize),
            2 | 3 => {
                let w = if kind == 3 { (r.u8_at(3).ok()?.wrapping_sub(b'0') as usize).min(4) } else { 4 };
                (0x10usize, be(r.bytes_at(0xC, 4).ok()?) as usize, 4usize, w)
            }
            _ => return None,
        };
        // The directory: the header up to its declared end.
        let mut dir = Reader::new(r.bytes_at(0, end.min(h.len())).ok()?);
        dir.seek(o.min(dir.len())).ok()?;
        let mut entries = Vec::new();
        while dir.remaining() > width_off + width_size {
            let offset = be(dir.bytes(width_off).ok()?);
            let size = be(dir.bytes(width_size).ok()?);
            let name = String::from_utf8_lossy(dir.cstr().ok()?).into_owned();
            if name.is_empty() {
                break;
            }
            entries.push(Entry { name, offset, size, file: None });
        }
        Some(Viv { path, entries })
    }

    /// Mount an archive: read its first 0x40 bytes, then the whole header.
    pub fn open(path: &Path) -> Option<Viv> {
        let mut f = ob_core::game_fs::open_reader(path).ok()?;
        let mut first = [0u8; 0x40];
        f.read_exact(&mut first).ok()?;
        let size = match header_kind(&first) {
            1 => be(&first[2..4]) as usize + 4,
            2 | 3 => be(&first[0xC..0x10]) as usize,
            _ => return None,
        };
        // A header longer than the file cannot be read whole (read_exact
        // fails below); refuse it before reserving its size.
        if size as u64 > f.seek(SeekFrom::End(0)).ok()? {
            return None;
        }
        let mut h = vec![0u8; size.max(0x40)];
        f.seek(SeekFrom::Start(0)).ok()?;
        f.read_exact(&mut h).ok()?;
        Viv::parse_header(path.to_path_buf(), &h)
    }

    /// The game's mount (0x486510): the archive where [`find_sound_archive`]
    /// finds it, then the loose files ([`loose_entries`]).
    pub fn mount_game(root: &Path) -> Option<Viv> {
        Viv::mount_found(root, &find_sound_archive(root))
    }

    /// [`Viv::mount_game`] for a search already made: the archive's entries
    /// first (a name in the archive wins), then the loose files under the
    /// game folder not in it, as the original's file search finds a name
    /// the archive does not hold (the big-file device heads the search
    /// path, 0x6F6E7A; the loose files after it). None when there is
    /// neither.
    pub fn mount_found(root: &Path, search: &ArchiveSearch) -> Option<Viv> {
        let archive = search.found.as_ref().and_then(|f| Viv::open(&f.0));
        let loose = loose_entries(root);
        let mut v = match archive {
            Some(v) => v,
            None if loose.is_empty() => return None,
            None => Viv { path: root.to_path_buf(), entries: Vec::new() },
        };
        for e in loose {
            if v.find(&e.name).is_none() {
                v.entries.push(e);
            }
        }
        Some(v)
    }
}

/// The streamed-audio archive: the EA Trax music and the speech.
pub const SOUND_ARCHIVE: &str = "SDATA/sdat.viv";

/// The archive entries the EA Trax music plays from.
pub const MUSIC_ENTRIES: [&str; 2] = ["pfdata/MusicSFx.mpf", "pfdata/MusicSFx.mus"];

/// The archive's folders an install may hold unpacked at the game folder's
/// top (the archive's names are `pfdata/…` and `speech/…`; the original
/// asks for `PFData/MusicSFX.mpf`, 0x789C48, and finds such loose files
/// when there is no archive — a player's install with a top-level
/// `pfdata` folder and no archive has music in the original).
pub const LOOSE_FOLDERS: [&str; 2] = ["pfdata", "speech"];

/// The loose files of [`LOOSE_FOLDERS`] under `root` (names found without
/// case), as entries named as in the archive (`pfdata/MusicSFx.mus`).
pub fn loose_entries(root: &Path) -> Vec<Entry> {
    let mut v = Vec::new();
    for dir in LOOSE_FOLDERS {
        let Some(names) = ob_core::game_fs::list(root, dir) else { continue };
        for n in names {
            let rel = format!("{dir}/{n}");
            // find_file answers files only (a folder is None).
            let Some(path) = ob_core::game_fs::find_file(root, &rel) else { continue };
            let len = ob_core::game_fs::open_reader(&path).ok().and_then(|mut f| f.seek(SeekFrom::End(0)).ok());
            if let Some(size) = len {
                v.push(Entry { name: rel, offset: 0, size, file: Some(path) });
            }
        }
    }
    v
}

/// Where [`find_sound_archive`] looked and what it found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveSearch {
    /// The archive and where it came from ("the game folder", "the game
    /// disc in D:\", …).
    pub found: Option<(PathBuf, String)>,
    /// Each place looked at, in order.
    pub looked_in: Vec<String>,
}

/// The archive as the original finds it (traced): 0x486510 passes
/// `sdata/sdat.viv` to 0x458890, which opens it in the install folder (the
/// working folder), and when that fails under the CD path (0x813AA0 +0x34,
/// set by 0x5B7A20 from 0x86E8B0: the game disc's drive `X:\` found by
/// 0x5BF460, else the registry's `CD Drive`, 0x5B7700) followed by the same
/// name. The CD path is `ob_core::platform::cd_path` (Windows only).
pub fn find_sound_archive(root: &Path) -> ArchiveSearch {
    find_sound_archive_in(root, ob_core::platform::cd_path())
}

/// [`find_sound_archive`] with the CD path given.
pub fn find_sound_archive_in(root: &Path, cd: Option<(PathBuf, String)>) -> ArchiveSearch {
    let mut looked_in = vec![format!("the game folder ({})", root.join(SOUND_ARCHIVE).display())];
    let here = find_ci(root, SOUND_ARCHIVE).filter(|p| ob_core::game_fs::is_file(root, SOUND_ARCHIVE) || p.is_file());
    if let Some(p) = here {
        return ArchiveSearch { found: Some((p, "the game folder".into())), looked_in };
    }
    match cd {
        Some((dir, what)) => {
            let p = find_ci(&dir, SOUND_ARCHIVE).unwrap_or_else(|| dir.join(SOUND_ARCHIVE));
            looked_in.push(format!("{what} ({})", p.display()));
            if p.is_file() {
                return ArchiveSearch { found: Some((p, what)), looked_in };
            }
        }
        None if cfg!(windows) => looked_in.push("no game disc and no CD Drive in the registry".into()),
        None => {}
    }
    ArchiveSearch { found: None, looked_in }
}

/// What the game folder holds of the music ([`music_files`]): the archive,
/// the loose files and the music entries, for the start-up log, the support
/// file and the game-folder check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicFiles {
    /// The archive's path and size, when there is a file of that name.
    pub archive: Option<(PathBuf, u64)>,
    /// Where the archive came from, and every place looked at.
    pub search: ArchiveSearch,
    /// The archive's entries could be read (a known header kind).
    pub readable: bool,
    /// The game folder, for the loose files' place in the messages.
    pub root: PathBuf,
    /// Every entry, the archive's then the loose files not in it: (name,
    /// size, whether it lies inside its file, the loose file).
    pub entries: Vec<(String, u64, bool, Option<PathBuf>)>,
}

impl MusicFiles {
    fn entry(&self, name: &str) -> Option<&(String, u64, bool, Option<PathBuf>)> {
        self.entries.iter().find(|e| e.0.eq_ignore_ascii_case(name))
    }

    /// Every place looked at: the archive's, then the loose folder.
    pub fn looked_in(&self) -> Vec<String> {
        let mut v = self.search.looked_in.clone();
        v.push(format!("loose files in the game folder ({})", self.root.join("pfdata").display()));
        v
    }

    /// Why the music cannot play, if it cannot (one line, naming the file).
    pub fn problem(&self) -> Option<String> {
        let loose = self.entries.iter().any(|e| e.3.is_some());
        if self.archive.is_none() && !loose {
            return Some(format!(
                "no music files found ({SOUND_ARCHIVE} or pfdata/MusicSFx.mpf and .mus, which hold the music; \
                 looked in: {}). Copy them from the game disc or a full install into the game folder",
                self.looked_in().join("; ")
            ));
        }
        for want in MUSIC_ENTRIES {
            match self.entry(want) {
                None => {
                    return Some(match &self.archive {
                        Some((path, len)) if !self.readable => {
                            format!("{} ({len} bytes) is not a readable archive (damaged or cut short)", path.display())
                        }
                        Some((path, _)) => format!("{} holds no {want}, and there is no loose {want}", path.display()),
                        None => format!("no {want} (looked in: {})", self.looked_in().join("; ")),
                    });
                }
                Some((_, size, false, file)) => {
                    let (path, len) = match (file, &self.archive) {
                        (Some(f), _) => (f.clone(), *size),
                        (None, Some((p, l))) => (p.clone(), *l),
                        (None, None) => (PathBuf::new(), 0),
                    };
                    return Some(format!(
                        "{}: {want} ({size} bytes) lies past the file's end ({len} bytes): the file is cut short",
                        path.display()
                    ));
                }
                Some(_) => {}
            }
        }
        None
    }

    /// The in-game speech bank the game loads for `language`
    /// ([`super::speech_banks::pick`] on these entries).
    pub fn speech_bank(&self, language: &str) -> Option<&'static str> {
        super::speech_banks::pick(language, |n| self.entry(n).is_some())
    }

    /// Why the in-game voices (Rachel's and the others') stay silent for
    /// the game language `language`, if they do (one line, naming the file).
    pub fn speech_problem(&self, language: &str) -> Option<String> {
        let loose = self.entries.iter().any(|e| e.3.is_some());
        if self.archive.is_none() && !loose {
            return Some(format!(
                "no speech files found ({SOUND_ARCHIVE} or a speech folder with UG2_Speech.big, .csi, .evt and .idx; \
                 looked in: {})",
                self.search.looked_in.join("; ")
            ));
        }
        let Some(bank) = self.speech_bank(language) else {
            let what = "speech/UG2_Speech.big, or a language's own such as speech/UG2_Speech_GR.big";
            return Some(match &self.archive {
                Some((path, _)) if !self.readable => format!("{} is not a readable archive (damaged or cut short)", path.display()),
                Some((path, _)) => format!("{} holds no in-game speech bank ({what}), and there is no loose one", path.display()),
                None => format!("no in-game speech bank ({what}) in the game folder's speech folder"),
            });
        };
        for ext in ["big", "csi", "evt", "idx"] {
            let want = format!("speech/{bank}.{ext}");
            match self.entry(&want) {
                None => return Some(format!("the speech bank speech/{bank} has no {want}")),
                Some((_, size, false, _)) => {
                    return Some(format!("{want} ({size} bytes) lies past the file's end: the file is cut short"));
                }
                Some(_) => {}
            }
        }
        None
    }

    /// The in-game speech bank in words when it is a language's own
    /// (`German voices (speech/UG2_Speech_GR)`), `None` for the English
    /// bank or none.
    pub fn speech_words(&self, language: &str) -> Option<String> {
        let bank = self.speech_bank(language).filter(|b| *b != super::speech_banks::BANKS[0])?;
        let of = super::speech_banks::bank_language(bank).unwrap_or("?");
        let note = if of.eq_ignore_ascii_case(language) {
            String::new()
        } else {
            format!(", used because this copy has no {language} bank")
        };
        Some(format!("{of} voices (speech/{bank}){note}"))
    }

    /// Where the music comes from, in words ("the game folder", "the game
    /// disc in D:\", "loose files in the game folder's pfdata folder"),
    /// when it was found.
    pub fn source(&self) -> Option<&str> {
        match self.entry(MUSIC_ENTRIES[1])? {
            (.., Some(_)) => Some("loose files in the game folder's pfdata folder"),
            _ => self.search.found.as_ref().map(|f| f.1.as_str()),
        }
    }

    /// The lines for the support file: where it was looked for, the
    /// archive, the loose files, the music entries and the verdict.
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![format!("looked in: {}", self.looked_in().join("; "))];
        match &self.archive {
            None => v.push(format!("{SOUND_ARCHIVE}: MISSING")),
            Some((p, len)) => {
                v.push(format!(
                    "{SOUND_ARCHIVE}: {len} bytes ({}), from {}{}",
                    p.display(),
                    self.search.found.as_ref().map_or("?", |f| f.1.as_str()),
                    if self.readable { "" } else { ", NOT READABLE" }
                ));
            }
        }
        for (name, size, inside, file) in &self.entries {
            v.push(format!(
                "  {name}: {size} bytes{}{}",
                file.as_ref().map_or_else(String::new, |f| format!(" (loose: {})", f.display())),
                if *inside { "" } else { " (PAST THE FILE'S END)" }
            ));
        }
        let banks: Vec<&str> = super::speech_banks::BANKS
            .iter()
            .copied()
            .filter(|b| self.entry(&super::speech_banks::big_of(b)).is_some())
            .collect();
        v.push(format!("speech banks (table 0x7ECFA8): {}", if banks.is_empty() { "NONE".into() } else { banks.join(", ") }));
        match self.problem() {
            Some(p) => v.push(format!("music: CANNOT PLAY: {p}")),
            None => v.push(format!("music: files present, from {}", self.source().unwrap_or("?"))),
        }
        v
    }
}

/// The music's files for `root` ([`MusicFiles`]; reads only the archive's
/// header).
pub fn music_files(root: &Path) -> MusicFiles {
    music_files_of(root, find_sound_archive(root))
}

/// [`music_files`] for a search already made.
pub fn music_files_of(root: &Path, search: ArchiveSearch) -> MusicFiles {
    let path = search.found.as_ref().map(|f| f.0.clone());
    let len =
        path.as_ref().and_then(|p| ob_core::game_fs::open_reader(p).ok()).and_then(|mut f| f.seek(SeekFrom::End(0)).ok());
    let archive = path.zip(len);
    let viv = archive.as_ref().and_then(|a| Viv::open(&a.0));
    let mut entries: Vec<(String, u64, bool, Option<PathBuf>)> = viv
        .as_ref()
        .zip(archive.as_ref())
        .map(|(v, a)| {
            v.entries.iter().map(|e| (e.name.clone(), e.size, e.offset.saturating_add(e.size) <= a.1, None)).collect()
        })
        .unwrap_or_default();
    for e in loose_entries(root) {
        if !entries.iter().any(|x| x.0.eq_ignore_ascii_case(&e.name)) {
            entries.push((e.name, e.size, true, e.file));
        }
    }
    MusicFiles { readable: viv.is_some(), archive, search, root: root.to_path_buf(), entries }
}

impl Viv {
    /// The entry for a name (0x6F69E6's rules: "bf:" and one leading
    /// slash dropped, compared case-insensitively).
    pub fn find(&self, name: &str) -> Option<&Entry> {
        let mut n = name.strip_prefix("bf:").unwrap_or(name);
        if n.starts_with('/') || n.starts_with('\\') {
            n = &n[1..];
        }
        if let Some((_, rest)) = n.split_once('|') {
            n = rest;
        }
        self.entries.iter().find(|e| e.name.eq_ignore_ascii_case(n))
    }

    /// Read `len` bytes at `at` within an entry (clamped to the entry).
    pub fn read_range(&self, e: &Entry, at: u64, len: usize) -> Option<Vec<u8>> {
        let at = at.min(e.size);
        let len = (len as u64).min(e.size - at) as usize;
        let mut f = ob_core::game_fs::open_reader(e.file.as_ref().unwrap_or(&self.path)).ok()?;
        // An entry past the file's end cannot be read whole (read_exact
        // fails below); refuse it before reserving its size.
        if e.offset.saturating_add(at).saturating_add(len as u64) > f.seek(SeekFrom::End(0)).ok()? {
            return None;
        }
        f.seek(SeekFrom::Start(e.offset + at)).ok()?;
        let mut v = vec![0u8; len];
        f.read_exact(&mut v).ok()?;
        Some(v)
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.find(name)?;
        self.read_range(e, 0, e.size as usize)
    }
}

/// A path under `root` matched component by component without case
/// ([`ob_core::game_fs::find`], which this names for older callers).
pub fn find_ci(root: &Path, rel: &str) -> Option<PathBuf> {
    ob_core::game_fs::find(root, rel)
}

/// The game's file lookup for a name without a device: the mounted
/// archive first (it heads the search path), then the loose file.
pub fn read_game_file(viv: Option<&Viv>, root: &Path, name: &str) -> Option<Vec<u8>> {
    if let Some(v) = viv.and_then(|v| v.read(name)) {
        return Some(v);
    }
    ob_core::game_fs::read(root, name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #802: the game-folder check names the in-game speech bank: a
    /// German edition's `UG2_Speech_GR` in words, a missing bank or a
    /// missing file of it as a problem; an English copy says nothing.
    #[test]
    fn the_check_names_the_speech_bank() {
        let dir = std::env::temp_dir().join(format!("ob-viv-speech-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("speech")).unwrap();
        std::fs::write(dir.join("speech/nisaudio.big"), b"n").unwrap();
        let files = || music_files_of(&dir, find_sound_archive_in(&dir, None));
        let p = files().speech_problem("German").unwrap();
        assert!(p.contains("no in-game speech bank (speech/UG2_Speech.big, or a language's own"), "{p}");
        for ext in ["big", "csi", "evt"] {
            std::fs::write(dir.join(format!("speech/UG2_Speech_GR.{ext}")), b"x").unwrap();
        }
        let p = files().speech_problem("German").unwrap();
        assert_eq!(p, "the speech bank speech/UG2_Speech_GR has no speech/UG2_Speech_GR.idx");
        std::fs::write(dir.join("speech/ug2_speech_gr.IDX"), b"x").unwrap();
        let f = files();
        assert_eq!(f.speech_problem("German"), None);
        assert_eq!(f.speech_problem("English"), None);
        assert_eq!(f.speech_words("German").as_deref(), Some("German voices (speech/UG2_Speech_GR)"));
        assert_eq!(
            f.speech_words("English").as_deref(),
            Some("German voices (speech/UG2_Speech_GR), used because this copy has no English bank")
        );
        assert!(f.lines().iter().any(|l| l == "speech banks (table 0x7ECFA8): UG2_Speech_GR"), "{:?}", f.lines());
        for ext in ["big", "csi", "evt", "idx"] {
            std::fs::write(dir.join(format!("speech/UG2_Speech.{ext}")), b"x").unwrap();
        }
        let f = files();
        assert_eq!((f.speech_problem("English"), f.speech_words("English")), (None, None));
        assert_eq!(f.speech_words("German").as_deref(), Some("German voices (speech/UG2_Speech_GR)"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn big4_header_entries() {
        let mut h = b"BIG4".to_vec();
        h.extend_from_slice(&0u32.to_le_bytes());
        h.extend_from_slice(&1u32.to_be_bytes());
        h.extend_from_slice(&0x30u32.to_be_bytes());
        h.extend_from_slice(&0x40u32.to_be_bytes());
        h.extend_from_slice(&5u32.to_be_bytes());
        h.extend_from_slice(b"a/B.txt\0");
        h.resize(0x40, 0);
        let v = Viv::parse_header(PathBuf::new(), &h).unwrap();
        assert_eq!(v.entries.len(), 1);
        assert_eq!((v.entries[0].offset, v.entries[0].size), (0x40, 5));
        assert!(v.find("bf:/A/b.TXT").is_some());
        assert!(v.find("a\\b.txt").is_none());
    }
}

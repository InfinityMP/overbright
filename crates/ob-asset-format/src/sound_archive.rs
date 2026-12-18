//! The streamed audio as the game reads it: the archive `SDATA/sdat.viv` (the EA Trax music and the speech) where the
//! original finds it, the loose files that stand in for it, and the typed tables of its control files
//! ([`SoundArchive::speech_bank`], [`SoundArchive::music_map`]).
//!
//! With a base set mounted, the archive's bytes are slices of the set's stored items ([`ob_core::game_fs::Pieces`]):
//! the streams are `lines.bin` and `streams.bin` themselves, and the control files are their shadow in the residual,
//! which the `audio-streams` kind has proven to hold the values of `bank.toml` and `map.toml` ([`crate::streams`]).
//! Without one they are the player's own archive. Nothing of a stream is decoded here: the stream decoders are the
//! audio crate's.

use crate::streams::SpeechBank;
use ob_formats::formats::mpf::Tables;
use ob_formats::formats::speech_banks;
use ob_formats::formats::viv::Viv;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// One file of the streamed audio.
#[derive(Clone, Debug)]
pub struct StreamFile {
    pub name: String,
    pub offset: u64,
    pub size: u64,
    /// A loose file standing for the entry ([`SoundArchive::mount_game`]): its bytes are that file's from `offset`;
    /// None for the archive's own entries.
    pub file: Option<PathBuf>,
}

/// The mounted archive with the loose files beside it.
#[derive(Clone, Debug)]
pub struct SoundArchive {
    pub path: PathBuf,
    pub entries: Vec<StreamFile>,
}

impl SoundArchive {
    /// The archive file at `path` alone; `None` when its header does not read.
    pub fn open_file(path: &Path) -> Option<SoundArchive> {
        let v = Viv::open(path)?;
        let entries = v.entries.into_iter().map(|e| StreamFile { name: e.name, offset: e.offset, size: e.size, file: None });
        Some(SoundArchive { path: v.path, entries: entries.collect() })
    }

    /// The game's mount (0x486510): the archive where [`find_sound_archive`]
    /// finds it, then the loose files ([`loose_entries`]).
    pub fn mount_game(root: &Path) -> Option<SoundArchive> {
        SoundArchive::mount_found(root, &find_sound_archive(root))
    }

    /// [`SoundArchive::mount_game`] for a search already made: the archive's entries
    /// first (a name in the archive wins), then the loose files under the
    /// game folder not in it, as the original's file search finds a name
    /// the archive does not hold (the big-file device heads the search
    /// path, 0x6F6E7A; the loose files after it). None when there is
    /// neither.
    pub fn mount_found(root: &Path, search: &ArchiveSearch) -> Option<SoundArchive> {
        let archive = search.found.as_ref().and_then(|f| SoundArchive::open_file(&f.0));
        let loose = loose_entries(root);
        let mut v = match archive {
            Some(v) => v,
            None if loose.is_empty() => return None,
            None => SoundArchive { path: root.to_path_buf(), entries: Vec::new() },
        };
        for e in loose {
            if v.find(&e.name).is_none() {
                v.entries.push(e);
            }
        }
        Some(v)
    }

    /// The entry for a name (0x6F69E6's rules: "bf:" and one leading
    /// slash dropped, compared case-insensitively).
    pub fn find(&self, name: &str) -> Option<&StreamFile> {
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
    pub fn read_range(&self, e: &StreamFile, at: u64, len: usize) -> Option<Vec<u8>> {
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

    /// What the engine reads of the control files of `speech/<bank>` (`.csi`, `.evt`, `.idx`); `None` when one is
    /// missing.
    pub fn speech_bank(&self, bank: &str) -> Option<SpeechBank> {
        let idx = self.read(&format!("speech/{bank}.idx"))?;
        let evt = self.read(&format!("speech/{bank}.evt"))?;
        let csi = self.read(&format!("speech/{bank}.csi"))?;
        Some(SpeechBank::from_files(&csi, &evt, &idx))
    }

    /// The in-game speech bank for the game language (0x484250, [`speech_banks`]): its name.
    pub fn in_game_bank(&self, language: &str) -> Option<&'static str> {
        speech_banks::pick(language, |n| self.find(n).is_some())
    }

    /// The EA Trax music map; `None` when it is missing or is no music map.
    pub fn music_map(&self) -> Option<Tables> {
        Tables::parse(&self.read(MUSIC_ENTRIES[0])?)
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
pub fn loose_entries(root: &Path) -> Vec<StreamFile> {
    let mut v = Vec::new();
    for dir in LOOSE_FOLDERS {
        let Some(names) = ob_core::game_fs::list(root, dir) else { continue };
        for n in names {
            let rel = format!("{dir}/{n}");
            // find_file answers files only (a folder is None).
            let Some(path) = ob_core::game_fs::find_file(root, &rel) else { continue };
            let len = ob_core::game_fs::open_reader(&path).ok().and_then(|mut f| f.seek(SeekFrom::End(0)).ok());
            if let Some(size) = len {
                v.push(StreamFile { name: rel, offset: 0, size, file: Some(path) });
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
    let here = ob_core::game_fs::find(root, SOUND_ARCHIVE).filter(|p| ob_core::game_fs::is_file(root, SOUND_ARCHIVE) || p.is_file());
    if let Some(p) = here {
        return ArchiveSearch { found: Some((p, "the game folder".into())), looked_in };
    }
    match cd {
        Some((dir, what)) => {
            let p = ob_core::game_fs::find(&dir, SOUND_ARCHIVE).unwrap_or_else(|| dir.join(SOUND_ARCHIVE));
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
    /// ([`speech_banks::pick`] on these entries).
    pub fn speech_bank(&self, language: &str) -> Option<&'static str> {
        speech_banks::pick(language, |n| self.entry(n).is_some())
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
        let bank = self.speech_bank(language).filter(|b| *b != speech_banks::BANKS[0])?;
        let of = speech_banks::bank_language(bank).unwrap_or("?");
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
        let banks: Vec<&str> = speech_banks::BANKS
            .iter()
            .copied()
            .filter(|b| self.entry(&speech_banks::big_of(b)).is_some())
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
    let viv = archive.as_ref().and_then(|a| SoundArchive::open_file(&a.0));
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
    fn names_are_found_as_the_original_finds_them() {
        let f = StreamFile { name: "a/B.txt".into(), offset: 0x40, size: 5, file: None };
        let v = SoundArchive { path: PathBuf::new(), entries: vec![f] };
        assert!(v.find("bf:/A/b.TXT").is_some());
        assert!(v.find("a\\b.txt").is_none());
    }
}

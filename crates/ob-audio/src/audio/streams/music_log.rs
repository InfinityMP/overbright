//! The music's log lines (no native counterpart): what the start-up found
//! of the EA Trax files, a song or score piece that cannot start or
//! decode, and the first song that starts, so a silent music has a reason
//! in the log.

use super::music::{DecodeEnd, Mpf};
use ob_asset_format::sound_archive::{self, SoundArchive};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The start-up's line: `Ok` (an info line) when the music can play,
/// `Err` (a warning) naming the file and why not.
pub(super) fn start_line(files: &sound_archive::MusicFiles, viv: Option<&SoundArchive>, mpf: Option<&Mpf>) -> Result<String, String> {
    if let Some(p) = files.problem() {
        return Err(format!("music: none will play: {p}"));
    }
    let Some(viv) = viv else {
        return Err(format!("music: none will play: {} could not be opened", sound_archive::SOUND_ARCHIVE));
    };
    let Some(mpf) = mpf else {
        return Err(format!(
            "music: none will play: pfdata/MusicSFx.mpf in {} is not a music map Overbright reads (damaged or replaced)",
            viv.path.display()
        ));
    };
    let size = |n: &str| viv.find(n).map_or(0, |e| e.size);
    Ok(format!(
        "music: from {} ({}): MusicSFx.mus {} bytes, {} streams, {} events",
        files.source().unwrap_or("?"),
        viv.find(sound_archive::MUSIC_ENTRIES[1]).and_then(|e| e.file.clone()).unwrap_or_else(|| viv.path.clone()).display(),
        size(sound_archive::MUSIC_ENTRIES[1]),
        mpf.samples.len(),
        mpf.events.len(),
    ))
}

/// Log [`start_line`].
pub(super) fn log_start(files: &sound_archive::MusicFiles, viv: Option<&SoundArchive>, mpf: Option<&Mpf>) {
    match start_line(files, viv, mpf) {
        Ok(l) => ob_core::log_file::fact(&l),
        Err(l) => log::warn!("{l}"),
    }
}

static NOT_STARTED: AtomicBool = AtomicBool::new(false);
static FIRST_SONG: AtomicBool = AtomicBool::new(false);
static DECODE_FAILS: AtomicU32 = AtomicU32::new(0);
/// Decode failures logged before the rest are only counted.
const DECODE_FAILS_LOGGED: u32 = 4;

/// A song or score piece that could not start (once per run: the music
/// manager retries every few seconds).
pub(super) fn not_started(what: &str, why: &str) {
    if !NOT_STARTED.swap(true, Ordering::Relaxed) {
        log::warn!("music: {what} not started: {why} (further ones not logged)");
    }
}

/// The first song that starts in a run.
pub(super) fn song_started(i: usize, side: &str, gain: f32) {
    if !FIRST_SONG.swap(true, Ordering::Relaxed) {
        ob_core::log_file::fact(&format!("music: first song started: EA Trax song {i} ({side}, volume {gain:.2})"));
    }
}

/// A decoder that ended early (a dropped track is not a failure).
pub(super) fn decode_ended(what: &str, end: Result<(), DecodeEnd>) {
    let Err(end) = end else { return };
    if end == DecodeEnd::Dropped {
        return;
    }
    let n = DECODE_FAILS.fetch_add(1, Ordering::Relaxed);
    if n < DECODE_FAILS_LOGGED {
        log::warn!(
            "music: {what} cannot play: {end}{}",
            if n + 1 == DECODE_FAILS_LOGGED { " (further ones not logged)" } else { "" }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_the_archive_says_so() {
        let dir = std::env::temp_dir().join(format!("ob-music-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(&dir).unwrap();
        let e = start_line(&sound_archive::music_files_of(&dir, sound_archive::find_sound_archive_in(&dir, None)), None, None).unwrap_err();
        assert!(e.contains("no music files found") && e.contains("looked in: the game folder"), "{e}");
        // An archive cut short to its first bytes: not readable.
        std::fs::create_dir_all(dir.join("SDATA")).unwrap();
        std::fs::write(dir.join("SDATA/sdat.viv"), b"BIG4\0\0\0\0").unwrap();
        let e = start_line(&sound_archive::music_files_of(&dir, sound_archive::find_sound_archive_in(&dir, None)), None, None).unwrap_err();
        assert!(e.contains("is not a readable archive"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_archive_without_the_music_names_the_entry() {
        let dir = std::env::temp_dir().join(format!("ob-music-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(dir.join("sdata")).unwrap();
        // A BIG4 with one speech entry and no music (lower-case folder: found without case).
        let mut h = b"BIG4".to_vec();
        h.extend_from_slice(&0u32.to_le_bytes());
        h.extend_from_slice(&1u32.to_be_bytes());
        h.extend_from_slice(&0x40u32.to_be_bytes());
        h.extend_from_slice(&0x40u32.to_be_bytes());
        h.extend_from_slice(&4u32.to_be_bytes());
        h.extend_from_slice(b"speech/a.big\0");
        h.resize(0x44, 0);
        std::fs::write(dir.join("sdata/SDAT.VIV"), &h).unwrap();
        let e = start_line(&sound_archive::music_files_of(&dir, sound_archive::find_sound_archive_in(&dir, None)), None, None).unwrap_err();
        assert!(e.contains("holds no pfdata/MusicSFx.mpf, and there is no loose"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The original's order (0x458890): the game folder, then the CD path
    /// (the game disc or the registry's CD Drive), each logged as looked at.
    #[test]
    fn the_cd_path_is_tried_after_the_game_folder() {
        let base = std::env::temp_dir().join(format!("ob-music-{}-{}", std::process::id(), line!()));
        let (game, disc) = (base.join("game"), base.join("disc"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(disc.join("SDATA")).unwrap();
        std::fs::write(disc.join("SDATA/sdat.viv"), b"BIG4").unwrap();
        let cd = Some((disc.clone(), "the game disc in X:".to_string()));
        let s = sound_archive::find_sound_archive_in(&game, cd.clone());
        assert_eq!(s.found.as_ref().map(|f| f.1.as_str()), Some("the game disc in X:"));
        assert_eq!(s.looked_in.len(), 2);
        assert!(s.looked_in[1].starts_with("the game disc in X: ("), "{:?}", s.looked_in);
        // The game folder's own copy wins.
        std::fs::create_dir_all(game.join("sdata")).unwrap();
        std::fs::write(game.join("sdata/sdat.viv"), b"BIG4").unwrap();
        let s = sound_archive::find_sound_archive_in(&game, cd.clone());
        assert_eq!(s.found.as_ref().map(|f| f.1.as_str()), Some("the game folder"));
        assert_eq!(s.looked_in.len(), 1);
        // Neither: every place is named.
        std::fs::remove_file(game.join("sdata/sdat.viv")).unwrap();
        std::fs::remove_file(disc.join("SDATA/sdat.viv")).unwrap();
        let f = sound_archive::music_files_of(&game, sound_archive::find_sound_archive_in(&game, cd));
        let p = f.problem().unwrap();
        assert!(p.contains("looked in: the game folder (") && p.contains("; the game disc in X: ("), "{p}");
        assert!(p.contains("; loose files in the game folder ("), "{p}");
        assert!(f.lines().iter().any(|l| l.starts_with("looked in: ")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// An install with the archive unpacked at its top (#413): a lower-case
    /// `pfdata` folder with the music and no SDATA. The music plays from
    /// the loose files, named as in the archive, found without case.
    #[test]
    fn loose_music_at_the_top_of_the_game_folder() {
        let dir = std::env::temp_dir().join(format!("ob-music-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(dir.join("pfdata")).unwrap();
        std::fs::write(dir.join("pfdata/MusicSFx.mpf"), b"mpf").unwrap();
        std::fs::write(dir.join("pfdata/musicsfx.MUS"), b"music bytes").unwrap();
        let search = sound_archive::find_sound_archive_in(&dir, None);
        assert!(search.found.is_none());
        let v = SoundArchive::mount_found(&dir, &search).expect("the loose files mount");
        assert_eq!(v.read("pfdata/MusicSFx.mus").as_deref(), Some(&b"music bytes"[..]));
        let e = v.find("PFData/MusicSFX.mpf").expect("the original's spelling");
        assert_eq!(v.read_range(e, 1, 2).as_deref(), Some(&b"pf"[..]));
        let f = sound_archive::music_files_of(&dir, search.clone());
        assert_eq!(f.problem(), None);
        assert_eq!(f.source(), Some("loose files in the game folder's pfdata folder"));
        assert!(f.lines().iter().any(|l| l.contains("pfdata/musicsfx.MUS: 11 bytes (loose: ")), "{:?}", f.lines());
        // An archive's entry wins over a loose file of the same name.
        std::fs::create_dir_all(dir.join("SDATA")).unwrap();
        let mut h = b"BIG4".to_vec();
        h.extend_from_slice(&0u32.to_le_bytes());
        h.extend_from_slice(&1u32.to_be_bytes());
        h.extend_from_slice(&0x40u32.to_be_bytes());
        h.extend_from_slice(&0x40u32.to_be_bytes());
        h.extend_from_slice(&3u32.to_be_bytes());
        h.extend_from_slice(b"pfdata/MusicSFx.mus\0");
        h.resize(0x40, 0);
        h.extend_from_slice(b"ARC");
        std::fs::write(dir.join("SDATA/sdat.viv"), &h).unwrap();
        let search = sound_archive::find_sound_archive_in(&dir, None);
        let v = SoundArchive::mount_found(&dir, &search).unwrap();
        assert_eq!(v.read("pfdata/MusicSFx.mus").as_deref(), Some(&b"ARC"[..]));
        assert_eq!(v.read("pfdata/MusicSFx.mpf").as_deref(), Some(&b"mpf"[..]), "the loose one the archive lacks");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_game_folder_has_its_music() {
        let root = ob_core::game_root();
        let v = SoundArchive::mount_game(&root).unwrap();
        let mpf = v.music_map().map(|t| Mpf::from_tables(&t)).unwrap();
        let l = start_line(&sound_archive::music_files(&root), Some(&v), Some(&mpf)).unwrap();
        assert!(l.contains("43 streams") && l.contains("from the game folder"), "{l}");
    }
}

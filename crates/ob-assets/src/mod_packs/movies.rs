//! Replacement movies in the mounted packs (docs/modding/replacement-movies.md): a file `movies/<name>.<ext>` of a pack
//! plays in place of the game's movie of that name: `.vp6` in the original's movie format (the one the game reads from
//! `MOVIES/`), or AV1 video in an IVF, WebM or Matroska file (`.ivf`, `.webm`, `.mkv`; an IVF's sound is a file with the
//! same name next to it). The pack's name for a movie is the name the game asks for (`Scene01`), or the file name the
//! original builds for it (`Scene01_fr`), without regard to case. With no pack that holds such a file nothing here reads
//! anything and the game opens the movie it always did; a file that does not play falls back to the original.

use std::path::{Path, PathBuf};

use ob_core::dir_order::{Kind, find_ci};

use crate::game_assets::Resolved;
use crate::media::{audio, container};
use crate::movie::Player;

/// The folder of a pack that holds replacement movies.
pub const DIR: &str = "movies";

/// The endings tried for one name, in order: the open formats first, the original's last.
const ENDINGS: [&str; 4] = ["webm", "mkv", "ivf", "vp6"];

/// The names (without ending) a pack may call the movie `name` by, in order: the name as asked, the file the original
/// builds.
fn stems(name: &str) -> Vec<String> {
    let mut v = vec![name.to_string()];
    let built = crate::movie::file_name(name);
    let built = built.strip_suffix(".vp6").unwrap_or(&built).to_string();
    if !built.eq_ignore_ascii_case(name) {
        v.push(built);
    }
    v
}

/// The replacement files of the movie `name` in the pack folders `roots` (weakest first): the strongest pack's first,
/// as (pack id, file). A pack gives one file: its first by name, then by ending.
pub fn files_in(roots: &[(String, PathBuf)], name: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for (id, root) in roots.iter().rev() {
        let Some(dir) = find_ci(root, DIR, Kind::Dir) else { continue };
        let found = stems(name).iter().find_map(|stem| ENDINGS.iter().find_map(|e| find_ci(&dir, &format!("{stem}.{e}"), Kind::File)));
        if let Some(p) = found {
            out.push((id.clone(), p));
        }
    }
    out
}

/// The sound file of an IVF movie: the same name with a sound ending, in the same folder.
pub fn sidecar_audio(movie: &Path) -> Option<PathBuf> {
    let (dir, stem) = (movie.parent()?, movie.file_stem()?.to_str()?);
    audio::EXTENSIONS.iter().find_map(|e| find_ci(dir, &format!("{stem}.{e}"), Kind::File))
}

/// Whether `file` is an AV1 movie by its ending.
pub fn is_av1_name(file: &Path) -> bool {
    file.extension().and_then(|e| e.to_str()).is_some_and(|e| container::EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// A pack's movie as a player: the original's format or AV1. The error is why it cannot play.
pub fn open_file(file: &Path) -> Result<Player, String> {
    open_file_as(file, false)
}

/// [`open_file`] for the game: an AV1 movie is opened without waiting for its first picture (a file that does not decode is
/// found by the player's `broken`, and the original plays).
pub fn open_file_lazy(file: &Path) -> Result<Player, String> {
    open_file_as(file, true)
}

fn open_file_as(file: &Path, lazy: bool) -> Result<Player, String> {
    if is_av1_name(file) {
        #[cfg(feature = "av1")]
        {
            let side = sidecar_audio(file);
            return if lazy { Player::open_av1_lazy(file, side.as_deref()) } else { Player::open_av1(file, side.as_deref()) };
        }
        #[cfg(not(feature = "av1"))]
        return Err("this build has no AV1 decoder".into());
    }
    let p = Player::open(file).map_err(|e| format!("{e:#}"))?;
    if !p.playable() {
        return Err("it holds no video frames".into());
    }
    Ok(p)
}

/// What [`open_in`] chose.
pub struct Opened {
    /// The player of the movie to show, `None` when there is no movie file (the screen ends at once, as in the original).
    pub player: Option<Player>,
    /// What the game's own resolver gave for the original; `None` when a pack's movie plays (the original is not looked for).
    pub resolved: Option<Resolved>,
    /// The pack whose movie plays, when one does.
    pub pack: Option<String>,
}

/// Opens the movie `name` of the game at `game`: a mounted pack's replacement when it plays, else the original's
/// (`game_assets::resolve_movie`). A pack file that does not read is named in the log and the next weaker pack's, then
/// the original, is used.
pub fn open_in(game: &Path, roots: &[(String, PathBuf)], name: &str) -> Opened {
    for (id, file) in files_in(roots, name) {
        match open_file_lazy(&file) {
            Ok(p) => {
                log::info!("movie {name}: replaced by {} from mod pack {id}", file.display());
                return Opened { player: Some(p), resolved: None, pack: Some(id) };
            }
            Err(e) => log::warn!("movie {name}: {} of mod pack {id} cannot be played ({e}); the original movie plays", file.display()),
        }
    }
    let r = crate::game_assets::resolve_movie(game, name);
    let player = r.file.as_ref().and_then(|p| match Player::open(p) {
        Ok(p) => Some(p),
        Err(e) => {
            log::warn!("movie {}: {e}", p.display());
            None
        }
    });
    Opened { player, resolved: Some(r), pack: None }
}

/// The original's movie `name` alone (a pack's movie that stopped playing is replaced by it).
pub fn open_original(game: &Path, name: &str) -> Opened {
    open_in(game, &[], name)
}

/// [`open_in`] over the packs mounted in this run.
pub fn open(game: &Path, name: &str) -> Opened {
    open_in(game, &super::roots(), name)
}

/// The most of a pack's movie the game reads ahead into the system's file cache: a long AV1 movie is streamed, not warmed.
const READ_AHEAD_MAX: u64 = 64 << 20;

/// The file the game will read the movie `name` from, for reading ahead: a mounted pack's (when it is small enough to
/// warm), else the original's.
pub fn path(game: &Path, name: &str) -> Option<PathBuf> {
    match files_in(&super::roots(), name).into_iter().next() {
        Some((_, f)) => std::fs::metadata(&f).is_ok_and(|m| m.len() <= READ_AHEAD_MAX).then_some(f),
        None => crate::movie::path(game, name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A movie of `frames` video frames (the chunks the container walk reads; the frames are not decoded here).
    fn movie(frames: u32, width: u16) -> Vec<u8> {
        let chunk = |tag: &[u8; 4], p: &[u8]| {
            let mut v = tag.to_vec();
            v.extend((p.len() as u32 + 8).to_le_bytes());
            v.extend(p);
            v
        };
        let mut h = vec![0u8; 24];
        h[4..6].copy_from_slice(&width.to_le_bytes());
        h[6..8].copy_from_slice(&16u16.to_le_bytes());
        h[8..12].copy_from_slice(&frames.to_le_bytes());
        h[16..20].copy_from_slice(&30u32.to_le_bytes());
        h[20..22].copy_from_slice(&1u16.to_le_bytes());
        let mut out = chunk(b"MVhd", &h);
        for i in 0..frames {
            out.extend(chunk(if i == 0 { b"MV0K" } else { b"MV0F" }, &[0u8; 8]));
        }
        out
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ob-movies-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn no_pack_plays_the_original_movie_as_before() {
        let d = dir("native");
        let game = d.join("game");
        write(&game.join("MOVIES/Scene01_fr.vp6"), &movie(3, 640));
        let o = open_in(&game, &[], "Scene01");
        assert_eq!(o.pack, None);
        assert_eq!(o.player.unwrap().movie().unwrap().header.width, 640);
        assert_eq!(o.resolved.unwrap().file, Some(game.join("MOVIES/Scene01_fr.vp6")));
        // A pack without a movies folder is no change either.
        let pack = d.join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        let o = open_in(&game, &[("p".into(), pack)], "Scene01");
        assert_eq!(o.pack, None);
        assert_eq!(o.player.unwrap().movie().unwrap().header.width, 640);
        // A name with no file at all ends at once (no player), as the original's missing movie does.
        assert!(open_in(&game, &[], "Nothing").player.is_none());
    }

    #[test]
    fn a_pack_movie_replaces_the_original_without_regard_to_case_and_the_stronger_pack_wins() {
        let d = dir("replace");
        let game = d.join("game");
        write(&game.join("MOVIES/Scene01_fr.vp6"), &movie(3, 640));
        let (weak, strong) = (d.join("weak"), d.join("strong"));
        write(&weak.join("movies/scene01.VP6"), &movie(2, 320));
        write(&strong.join("Movies/Scene01_fr.vp6"), &movie(2, 800));
        let roots = [("weak".to_string(), weak.clone()), ("strong".to_string(), strong)];
        let o = open_in(&game, &roots, "Scene01");
        assert_eq!(o.pack.as_deref(), Some("strong"));
        assert_eq!(o.player.unwrap().movie().unwrap().header.width, 800);
        // Only the weaker pack holds the other movie: it plays; a movie no pack holds is the original's.
        write(&weak.join("movies/ealogo.vp6"), &movie(2, 100));
        write(&game.join("MOVIES/ealogo_fr.vp6"), &movie(3, 640));
        let o = open_in(&game, &roots, "ealogo");
        assert_eq!((o.pack.as_deref(), o.player.unwrap().movie().unwrap().header.width), (Some("weak"), 100));
        let o = open_in(&game, &roots[..1], "Scene01");
        assert_eq!(o.pack.as_deref(), Some("weak"));
        let o = open_in(&game, &[], "Scene01");
        assert_eq!(o.pack, None);
    }

    #[test]
    fn a_broken_or_empty_pack_movie_falls_back_to_the_next_then_the_original() {
        let d = dir("broken");
        let game = d.join("game");
        write(&game.join("MOVIES/Scene01_fr.vp6"), &movie(3, 640));
        let (weak, strong) = (d.join("weak"), d.join("strong"));
        write(&weak.join("movies/Scene01.vp6"), &movie(2, 320));
        write(&strong.join("movies/Scene01.vp6"), b"not a movie at all");
        let roots = [("weak".to_string(), weak.clone()), ("strong".to_string(), strong.clone())];
        // The strong pack's file does not read: the weaker pack's plays.
        let o = open_in(&game, &roots, "Scene01");
        assert_eq!((o.pack.as_deref(), o.player.unwrap().movie().unwrap().header.width), (Some("weak"), 320));
        // A movie with no video frames is as unusable.
        write(&weak.join("movies/Scene01.vp6"), &movie(0, 320));
        write(&strong.join("movies/Scene01.vp6"), &[]);
        let o = open_in(&game, &roots, "Scene01");
        assert_eq!(o.pack, None);
        assert_eq!(o.player.unwrap().movie().unwrap().header.width, 640);
    }
}

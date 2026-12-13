//! Bringing files from other tools into a mod: the one trait every importer implements and the registry the
//! Studio import dialog reads. An importer says whether it knows a file ([`Importer::detect`]), what it finds in
//! it before anything is written ([`Importer::verdicts`], shown as Studio's checks list), and brings it into the
//! mod ([`Importer::import`]). Nothing is written until the player takes Import, and nothing is ever written over
//! a file the mod has.
//!
//! The car importer ([`car::Car`]) reads a car folder of the community's tools, the sound importer ([`sound::Sound`]) an
//! engine sound pack of the Car Sound Tuner and the script importer ([`script::Script`]) an endscript; the stub importer ([`Stub`]) reads a small text file (`.obstub`: the line `OBSTUB 1`, then any text) and copies
//! it to the mod's `imports` folder.

pub mod car;
pub mod script;
pub mod sound;

use std::fmt;
use std::path::{Path, PathBuf};

use crate::session::Level;

/// One line of the verdict list: how it stands and what it says (the checks list's own levels).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub level: Level,
    pub text: String,
}

impl Verdict {
    pub fn new(level: Level, text: impl Into<String>) -> Verdict {
        Verdict { level, text: text.into() }
    }
}

/// Whether a verdict list lets the file in: no error among it.
pub fn importable(v: &[Verdict]) -> bool {
    !v.is_empty() && v.iter().all(|x| x.level != Level::Error)
}

/// Why an import did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// No importer knows the file.
    Unknown,
    /// The mod already has a file where this one would go.
    Exists(PathBuf),
    /// The disk refused (the reason).
    Disk(String),
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failed::Unknown => write!(f, "No importer knows this file"),
            Failed::Exists(p) => write!(f, "The mod has {} already; nothing was written over it", p.display()),
            Failed::Disk(e) => write!(f, "The disk refused: {e}"),
        }
    }
}

/// An importer for one kind of file from another tool.
pub trait Importer {
    /// Its short name (the dialog says "Read as <name>").
    fn name(&self) -> &'static str;
    /// Whether the file is one this importer reads (by its name and first bytes; cheap, reads no more than a head).
    fn detect(&self, file: &Path) -> bool;
    /// What the importer finds in the file, before anything is written. An error stops the import.
    fn verdicts(&self, file: &Path, mod_dir: &Path) -> Vec<Verdict>;
    /// Bring the file into the mod in `mod_dir`; the files written, relative to the mod.
    fn import(&self, file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed>;
}

/// Every importer, in the order they are asked.
pub fn importers() -> Vec<Box<dyn Importer>> {
    vec![Box::new(car::Car::new()), Box::new(sound::Sound::new()), Box::new(script::Script::new()), Box::new(Stub)]
}

/// The first importer that knows `file`.
pub fn detect(file: &Path) -> Option<Box<dyn Importer>> {
    importers().into_iter().find(|i| i.detect(file))
}

/// What the dialog shows for `file`: the importer's name and its verdicts, or the one verdict that nothing knows it.
pub fn inspect(file: &Path, mod_dir: &Path) -> (Option<&'static str>, Vec<Verdict>) {
    if !file.is_file() && !file.is_dir() {
        let what = if file.as_os_str().is_empty() { "Type the path of a file or folder to bring in" } else { "No such file or folder" };
        let level = if file.as_os_str().is_empty() { Level::Info } else { Level::Error };
        return (None, vec![Verdict::new(level, what)]);
    }
    match detect(file) {
        Some(i) => (Some(i.name()), i.verdicts(file, mod_dir)),
        None => (None, vec![Verdict::new(Level::Error, Failed::Unknown.to_string())]),
    }
}

/// Import `file` into the mod: the importer that knows it, after its verdicts allow it.
pub fn import(file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed> {
    let i = detect(file).ok_or(Failed::Unknown)?;
    i.import(file, mod_dir)
}

/// The stub importer: `.obstub` files.
pub struct Stub;

/// The first line of a stub file.
pub const STUB_HEAD: &str = "OBSTUB 1";
/// The folder of the mod the stub's files go to.
pub const STUB_DIR: &str = "imports";

impl Stub {
    fn target(file: &Path, mod_dir: &Path) -> Option<PathBuf> {
        Some(Path::new(STUB_DIR).join(file.file_name()?)).map(|rel| mod_dir.join(rel))
    }
}

impl Importer for Stub {
    fn name(&self) -> &'static str {
        "Stub file"
    }

    fn detect(&self, file: &Path) -> bool {
        file.extension().is_some_and(|e| e.eq_ignore_ascii_case("obstub"))
    }

    fn verdicts(&self, file: &Path, mod_dir: &Path) -> Vec<Verdict> {
        let Ok(text) = std::fs::read_to_string(file) else {
            return vec![Verdict::new(Level::Error, "The file does not read as text")];
        };
        let mut v = vec![];
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some(STUB_HEAD) {
            v.push(Verdict::new(Level::Error, format!("The first line is not {STUB_HEAD}")));
        } else {
            v.push(Verdict::new(Level::Info, format!("Stub file, version 1, {} lines", lines.clone().count())));
        }
        if text.lines().skip(1).all(|l| l.trim().is_empty()) {
            v.push(Verdict::new(Level::Warning, "The file says nothing after its first line"));
        }
        match Self::target(file, mod_dir) {
            Some(t) if t.exists() => v.push(Verdict::new(Level::Error, "The mod has a file of this name already")),
            Some(_) => v.push(Verdict::new(Level::Info, format!("Goes in {STUB_DIR}/ of the mod"))),
            None => v.push(Verdict::new(Level::Error, "The file has no name")),
        }
        v
    }

    fn import(&self, file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed> {
        if !importable(&self.verdicts(file, mod_dir)) {
            return Err(Failed::Disk("the file did not pass its checks".into()));
        }
        let to = Self::target(file, mod_dir).ok_or(Failed::Unknown)?;
        if to.exists() {
            return Err(Failed::Exists(to));
        }
        let disk = |e: std::io::Error| Failed::Disk(e.to_string());
        std::fs::create_dir_all(to.parent().unwrap_or(mod_dir)).map_err(disk)?;
        let bytes = std::fs::read(file).map_err(disk)?;
        ob_core::platform::fs::write_atomic(&to, &bytes, false).map_err(disk)?;
        Ok(vec![to.strip_prefix(mod_dir).map(Path::to_path_buf).unwrap_or(to)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> ((), PathBuf, PathBuf) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let t = std::env::temp_dir().join(format!("ob-studio-import-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let m = t.join("mod");
        std::fs::create_dir_all(&m).unwrap();
        ((), m, t.join("a.obstub"))
    }

    #[test]
    fn a_stub_file_is_detected_and_imported_once() {
        let (_t, m, f) = dirs();
        std::fs::write(&f, "OBSTUB 1\nhello\n").unwrap();
        assert!(detect(&f).is_some());
        let (name, v) = inspect(&f, &m);
        assert_eq!(name, Some("Stub file"));
        assert!(importable(&v), "{v:?}");
        assert_eq!(import(&f, &m).unwrap(), vec![PathBuf::from("imports/a.obstub")]);
        assert_eq!(std::fs::read_to_string(m.join("imports/a.obstub")).unwrap(), "OBSTUB 1\nhello\n");
        // The second time it is refused, and the first is not touched.
        assert!(!importable(&inspect(&f, &m).1));
        assert!(matches!(import(&f, &m), Err(Failed::Disk(_) | Failed::Exists(_))));
    }

    #[test]
    fn the_registry_names_the_sound_and_script_importers() {
        let t = std::env::temp_dir().join(format!("ob-studio-import-reg-{}", std::process::id()));
        std::fs::create_dir_all(t.join("scripts/CarSoundData")).unwrap();
        std::fs::write(t.join("a.end"), "[VERSN2]\n").unwrap();
        assert_eq!(detect(&t.join("a.end")).map(|i| i.name()), Some("Script file"));
        assert_eq!(detect(&t).map(|i| i.name()), Some("Sound pack"));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn bad_files_get_an_error_verdict_and_write_nothing() {
        let (_t, m, f) = dirs();
        std::fs::write(&f, "nope\n").unwrap();
        assert!(!importable(&inspect(&f, &m).1));
        assert!(import(&f, &m).is_err());
        assert!(!m.join("imports").exists());
        let other = f.with_extension("txt");
        std::fs::write(&other, "x").unwrap();
        let (name, v) = inspect(&other, &m);
        assert_eq!((name, importable(&v)), (None, false));
        assert_eq!(import(&other, &m), Err(Failed::Unknown));
        assert!(!importable(&inspect(&m.join("missing.obstub"), &m).1));
        assert_eq!(inspect(Path::new(""), &m).0, None, "no file typed: no reader");
    }

    #[test]
    fn an_empty_stub_warns_but_still_goes_in() {
        let (_t, m, f) = dirs();
        std::fs::write(&f, "OBSTUB 1\n").unwrap();
        let v = inspect(&f, &m).1;
        assert!(v.iter().any(|x| x.level == Level::Warning));
        assert!(importable(&v));
    }
}

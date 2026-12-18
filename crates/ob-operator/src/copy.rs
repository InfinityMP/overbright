//! The operator's folder: is it a copy of the game the simulation can run on?
use ob_core::fingerprint::{self, State, Verdict};
use std::fmt;
use std::path::{Path, PathBuf};

/// The gameplay data hash (`data=` of a run's header, docs/modding/asset-format/runs.md "Portable runs") of the game's
/// own data with no gameplay mod in force. A server mounts no mod, so this is the hash of every copy it accepts.
pub const OWN_DATA: u64 = 0;

/// Why a folder is not a usable copy, in words an operator can act on ([`fmt::Display`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyError {
    /// No folder was given.
    NotSet,
    /// The path is not a folder.
    NotAFolder(PathBuf),
    /// Files the simulation reads are not there (the names, relative to the folder).
    Missing { dir: PathBuf, files: Vec<String> },
    /// Files that are there but are not the known edition's (modified, another version or damaged).
    Different { dir: PathBuf, files: Vec<String> },
    /// A file could not be read.
    Unreadable { file: String, why: String },
    /// The files are the right ones but the tables could not be read from them.
    Tables(String),
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CopyError::NotSet => write!(
                f,
                "no game folder is set: give --game-dir (or OVERBRIGHT_SERVER_GAME_DIR) the folder of your own copy of Need for Speed Underground 2"
            ),
            CopyError::NotAFolder(p) => write!(f, "{} is not a folder: give the folder of your own copy of the game", p.display()),
            CopyError::Missing { dir, files } => write!(
                f,
                "{} is missing game files ({}): it is not a complete copy of Need for Speed Underground 2",
                dir.display(),
                files.join(", ")
            ),
            CopyError::Different { dir, files } => write!(
                f,
                "{} is not the edition Overbright's online checks are made for ({} differ): use an unmodified copy of version 1.2; \
                 runs recorded on other data cannot be verified here",
                dir.display(),
                files.join(", ")
            ),
            CopyError::Unreadable { file, why } => write!(f, "{file} cannot be read: {why}"),
            CopyError::Tables(why) => write!(f, "the game's tables cannot be read from the folder: {why}"),
        }
    }
}

impl std::error::Error for CopyError {}

/// A folder checked to be an unmodified copy of the known edition.
#[derive(Clone, Debug)]
pub struct OperatorCopy {
    root: PathBuf,
    edition: &'static str,
}

impl OperatorCopy {
    /// Checks `dir`: it is a folder, holds every data file the simulation reads and each one is the known edition's
    /// (SHA-256, about 27 MB read; SPEED2.EXE is not needed and never read). Plain errors otherwise.
    pub fn open(dir: &Path) -> Result<OperatorCopy, CopyError> {
        if !dir.is_dir() {
            return Err(CopyError::NotAFolder(dir.to_path_buf()));
        }
        let print = fingerprint::compute(dir);
        let mut missing = Vec::new();
        for f in &print.files {
            if f.file == fingerprint::EXE || fingerprint::OPTIONAL.contains(&f.file) {
                continue;
            }
            match &f.state {
                State::Missing => missing.push(f.file.to_string()),
                State::Unreadable(why) => return Err(CopyError::Unreadable { file: f.file.to_string(), why: why.clone() }),
                State::Read { .. } => {}
            }
        }
        if !missing.is_empty() {
            return Err(CopyError::Missing { dir: dir.to_path_buf(), files: missing });
        }
        match print.verdict() {
            Verdict::Known(edition) => Ok(OperatorCopy { root: dir.to_path_buf(), edition }),
            Verdict::Unknown(files) => Err(CopyError::Different { dir: dir.to_path_buf(), files }),
        }
    }

    /// The folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The known edition's name.
    pub fn edition(&self) -> &'static str {
        self.edition
    }

    /// The gameplay data hash of this copy: what a run's `data=` must equal to re-simulate here ([`OWN_DATA`]).
    pub fn data_hash(&self) -> u64 {
        OWN_DATA
    }
}

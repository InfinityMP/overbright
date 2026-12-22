//! The world state file (`ob.state`, docs/developing/state-file.md): a [`WorldSnapshot`] written to bytes and read
//! back, so a world's state can go to another process or another PC and continue there.
//!
//! The file is a fixed header (the magic, the format version, the body's length and its xxh3-64 checksum, all little
//! endian) and a body, the [`StateFile`] in postcard (serde's compact binary form: every float as its bits, so a read
//! gives the very bits written). A file of another format version is refused with a message saying which side is
//! older; the body's layout is the snapshot's Rust types, so any change to them bumps [`VERSION`].
use super::snapshot::WorldSnapshot;
use anyhow::{Context, Result, bail, ensure};

/// The file's first eight bytes.
pub const MAGIC: [u8; 8] = *b"OBSTATE\0";
/// The format version this build writes and the only one it reads. Bump it with every change to a type the snapshot
/// holds (the field list in docs/developing/state-file-fields.txt changes with it).
pub const VERSION: u32 = 4;
/// The state file's usual name.
pub const FILE_NAME: &str = "ob.state";
/// The header: magic (8), version (u32), body length (u64), body checksum (xxh3-64, u64).
pub const HEADER_LEN: usize = 8 + 4 + 8 + 8;

/// What a state file holds.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct StateFile {
    /// The build that wrote it (its version), for the reader's messages and the dump.
    pub written_by: String,
    /// The world's state.
    pub world: WorldSnapshot,
    /// The run loop's frame-to-tick clock (`World::advance_frame`'s `TickClock`), when the writer ran the world by
    /// drawn frames: with it, the frames after a restore cut into the same ticks as the uninterrupted run's.
    pub clock: Option<ob_core::frame_clock::TickClock>,
}

impl StateFile {
    /// A state file of `world` (and the run loop's `clock`), written by this build.
    pub fn new(world: WorldSnapshot, clock: Option<ob_core::frame_clock::TickClock>) -> StateFile {
        StateFile { written_by: env!("CARGO_PKG_VERSION").to_string(), world, clock }
    }

    /// The file's bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let body = postcard::to_stdvec(self).context("encoding the world state")?;
        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(body.len() as u64).to_le_bytes());
        out.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&body).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// A state file read from `bytes`; refused with a message when it is no state file, of another format version,
    /// cut short or damaged.
    pub fn from_bytes(bytes: &[u8]) -> Result<StateFile> {
        let body = body(bytes)?;
        let (file, rest) = postcard::take_from_bytes::<StateFile>(body).context("reading the world state")?;
        ensure!(rest.is_empty(), "the world state has {} bytes after its end", rest.len());
        Ok(file)
    }

    /// Written to `path`.
    pub fn write(&self, path: &std::path::Path) -> Result<()> {
        std::fs::write(path, self.to_bytes()?).with_context(|| format!("writing {}", path.display()))
    }

    /// Read from `path`.
    pub fn read(path: &std::path::Path) -> Result<StateFile> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        StateFile::from_bytes(&bytes).with_context(|| format!("{} is no usable state file", path.display()))
    }

    /// Every field, one per line in nesting order (pretty JSON; a float that is not finite shows as `null`), under a
    /// line naming the format and the build that wrote it.
    pub fn dump(&self) -> Result<String> {
        let json = serde_json::to_string_pretty(self).context("dumping the world state")?;
        Ok(format!("# {FILE_NAME} format version {VERSION}, written by Overbright {}\n{json}\n", self.written_by))
    }
}

/// The format version a file's header names (it may be one this build does not read).
pub fn version_of(bytes: &[u8]) -> Result<u32> {
    ensure!(bytes.len() >= HEADER_LEN && bytes[..8] == MAGIC, "not a world state file ({FILE_NAME})");
    Ok(u32::from_le_bytes(bytes[8..12].try_into().unwrap()))
}

/// The body of a state file of this build's format version, its length and checksum checked.
fn body(bytes: &[u8]) -> Result<&[u8]> {
    let version = version_of(bytes)?;
    if version < VERSION {
        bail!(
            "the world state file is format version {version}, older than this build's {VERSION}: it was written by an \
             older Overbright and cannot be read here"
        );
    }
    if version > VERSION {
        bail!(
            "the world state file is format version {version}, newer than this build's {VERSION}: it was written by a \
             newer Overbright; update to read it"
        );
    }
    let len = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
    let sum = u64::from_le_bytes(bytes[20..28].try_into().unwrap());
    let body = &bytes[HEADER_LEN..];
    ensure!(body.len() as u64 == len, "the world state file is cut short or too long ({} of {len} bytes)", body.len());
    ensure!(xxhash_rust::xxh3::xxh3_64(body) == sum, "the world state file is damaged (its checksum does not match)");
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header of `version` over an empty body.
    fn header(version: u32) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&version.to_le_bytes());
        b.extend_from_slice(&0u64.to_le_bytes());
        b.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&[]).to_le_bytes());
        b
    }

    fn refusal(bytes: &[u8]) -> String {
        format!("{:#}", StateFile::from_bytes(bytes).err().expect("refused"))
    }

    #[test]
    fn an_older_or_newer_format_version_is_refused_with_a_message() {
        let older = refusal(&header(VERSION - 1));
        assert!(
            older.contains("older than this build's") && older.contains(&format!("version {}", VERSION - 1)),
            "{older}"
        );
        let newer = refusal(&header(VERSION + 1));
        assert!(newer.contains("newer than this build's") && newer.contains("update"), "{newer}");
        assert_eq!(version_of(&header(VERSION + 7)).unwrap(), VERSION + 7);
    }

    #[test]
    fn no_state_file_a_short_one_and_a_damaged_one_are_refused() {
        assert!(refusal(b"PNG not a state").contains("not a world state file"));
        let mut cut = header(VERSION);
        cut[12] = 9;
        assert!(refusal(&cut).contains("cut short"));
        let mut bad = header(VERSION);
        bad.push(0);
        bad[12] = 1;
        assert!(refusal(&bad).contains("damaged"));
    }
}

//! The game's packed files (`.lzc`: a bundle in one JDLZ block) as their content. A base set keeps such a file as it is
//! (docs/modding/asset-format/textures.md), so the content is unpacked from the original's bytes with a set mounted too.

use ob_formats::formats::jdlz;
use std::path::Path;

/// The content of a file read whole: what it unpacks to, or the file itself when it is not packed.
pub fn unpack(data: Vec<u8>) -> Result<Vec<u8>, String> {
    if data.starts_with(jdlz::MAGIC) { jdlz::decompress(&data).map_err(|e| format!("{e:#}")) } else { Ok(data) }
}

/// The content of the game file `rel` under the game folder `root`.
pub fn read(root: &Path, rel: &str) -> Result<Vec<u8>, String> {
    let data = ob_core::game_fs::read(root, rel).map_err(|e| format!("reading {rel}: {e}"))?;
    unpack(data).map_err(|e| format!("{rel}: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_plain_file_is_its_own_content() {
        assert_eq!(super::unpack(b"abcd".to_vec()).unwrap(), b"abcd");
        assert!(super::unpack(b"JDLZ".to_vec()).is_err());
    }
}

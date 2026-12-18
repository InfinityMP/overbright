//! The language string table (LANGUAGES/<language>.bin, chunk 0x39000).
//!
//! The table's layout and the character map are in `ob_asset_format::string_tables`, which reads the open file where the
//! mounted base set holds it.
//!
//! The hash is `bin_hash` of the label (e.g. "DEFAULT_STRING").

use std::collections::HashMap;

use anyhow::{Error, Result};

pub struct Strings {
    pub map: HashMap<u32, String>,
}

impl Strings {
    /// The table of a language file's bytes.
    pub fn parse(file: &[u8]) -> Result<Strings> {
        ob_asset_format::string_tables::parse_original(file).map(|map| Strings { map }).map_err(Error::msg)
    }

    /// The table of the game file `file` (`LANGUAGES/English.bin`).
    pub fn load(root: &std::path::Path, file: &str) -> Result<Strings> {
        let map = ob_asset_format::string_tables::load(&ob_core::game_fs::path(root, file)).map_err(Error::msg)?;
        Ok(Strings { map })
    }

    pub fn get(&self, hash: u32) -> Option<&str> {
        self.map.get(&hash).map(String::as_str)
    }

    /// The text for a label name, or the name itself.
    pub fn label(&self, name: &str) -> String {
        self.get(ob_formats::formats::hash::bin_hash(name)).map_or_else(|| name.to_string(), str::to_string)
    }
}

#[cfg(test)]
mod menu_text_tests {
    /// The long dialog texts the menus show (R8) are read from the player's
    /// language file by hash, like every other menu text: each is there,
    /// pinned by the SHA-256 of its English text (the source carries none).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn dialog_texts_come_from_the_language_file() {
        const TEXTS: [(u32, &str); 10] = [
            (0x3F92_0248, "8fda98ff80e551468d44bd1dde6166398318372d6a5875acae8cbabdd2c7a0f3"),
            (0x60D2_4D65, "0f2b3fd80ee0a3ef315614b92180823ae9d18482d8b6385a3ca00d940989fbaf"),
            (0x20B3_0CD8, "8e9f0d577970b93e3cf9448ce39357e04e89302b9c0c340df00ec2b98ab8acdf"),
            (0xD649_BE08, "131ad2811235d1665933eab9c8f1025022a7699c11fadee4bd8d693fbddaaf14"),
            (0xA9E9_66D7, "2aa0216ddab2b0a0aa791c50809b66ddbb919dbc60131a349753cd5359e869fa"),
            (0x7185_1654, "f34b868ffa038e36e1597d2dcbd375e3168939b2d322a4a702c42e5f52e11c4c"),
            (0xD366_20FE, "27e56232b2d45da720c73d13bc554bcecb5af3f8b0d22994d4563e1958b717e4"),
            (0x9038_54F0, "3220505fcce82b663635bff8f7b73179cfd4379a72d290c5a5d02a17c8a4b2e1"),
            (0xD1AC_60BE, "7eef067c9064b86420cfb9c9817129d1e70d4aa14f35a94c4d9c3bdb80748d15"),
            (0x2A9B_A6F9, "59bb3c8d661e5a401940d900f563a912f187a15ba8e52f84055101fff1fb17e1"),
        ];
        let root = crate::testkit::game_root();
        let file = ob_core::game_fs::read(&root, "LANGUAGES/English.bin").expect("LANGUAGES/English.bin");
        let strings = super::Strings::parse(&file).expect("the English strings");
        for (hash, sha) in TEXTS {
            let text = strings.get(hash).unwrap_or_else(|| panic!("text {hash:#010x} not in English.bin"));
            assert_eq!(ob_core::fingerprint::sha256_hex(text.as_bytes()), sha, "text {hash:#010x}");
        }
    }
}

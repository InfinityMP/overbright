//! Which in-game speech bank the game loads (traced in SPEED2.EXE, the
//! speech bank's load 0x484250).
//!
//! * **Table** 0x7ECFA8: six 16-byte records of file names {`.big`,
//!   `.csi`, `.evt`, `.idx`}: `speech/UG2_Speech.*` (English), then
//!   `UG2_Speech_FR`, `_GR`, `_IT`, `_JP`, `_SP`.
//! * **Language → record** (0x484319, the switch on the speech object's
//!   language 0x82B884 +0xC, set by 0x468F30 from SetLanguage 0x512360,
//!   so the game language 0x7F70D0; jump table 0x4844DC): French (1) → FR,
//!   German (2) → GR, Italian (3) → IT, Spanish (4) → SP, Japanese (10) →
//!   JP; English and every other language (Dutch, Swedish, Danish, Korean,
//!   Chinese, Thai) → the unsuffixed English record.
//! * **Fallback** (0x484352..0x4843A3): the record is used when its `.big`
//!   exists (0x57CAD0, the file layer: the mounted archive, then loose
//!   files); otherwise the English record's; otherwise the records from FR
//!   on in table order, the first whose `.big` exists. Only the `.big` is
//!   tested; the record's `.evt`, `.idx` and `.csi` are then loaded
//!   (0x4843B1, 0x484410, 0x484470). The original's walk has no end
//!   test: with no bank at all it reads past the table; here the walk ends
//!   with the table and the game runs without speech.
//! * The other speech and music names are not per language: `speech/
//!   nisaudio.*` (0x7893C0..) and `PFData/MusicSFX.*` (0x789C48) are one
//!   name each in every edition.

/// The table 0x7ECFA8's bank names (`speech/<name>.big` etc.).
pub const BANKS: [&str; 6] =
    ["UG2_Speech", "UG2_Speech_FR", "UG2_Speech_GR", "UG2_Speech_IT", "UG2_Speech_JP", "UG2_Speech_SP"];

/// The language each record of [`BANKS`] is for, in words.
pub const BANK_LANGUAGES: [&str; 6] = ["English", "French", "German", "Italian", "Japanese", "Spanish"];

/// The record of [`BANKS`] the game language picks first (the switch at
/// 0x484319), by the language's name (Overbright's names, any case:
/// "German"); every language without a bank of its own is English's 0.
pub fn bank_for_language(language: &str) -> usize {
    match language.to_ascii_lowercase().as_str() {
        "french" => 1,
        "german" => 2,
        "italian" => 3,
        "japanese" => 4,
        "spanish" => 5,
        _ => 0,
    }
}

/// The `.big` of a bank (the file whose presence picks it).
pub fn big_of(bank: &str) -> String {
    format!("speech/{bank}.big")
}

/// The bank the game loads for `language` (0x484352..0x4843A3), `has`
/// answering whether a file exists (an archive entry or a loose file, by
/// name without case): the language's bank, else English's, else the
/// first of the others in table order whose `.big` exists. `None` when no
/// bank's `.big` exists.
pub fn pick(language: &str, has: impl Fn(&str) -> bool) -> Option<&'static str> {
    let first = bank_for_language(language);
    std::iter::once(first).chain(0..BANKS.len()).map(|i| BANKS[i]).find(|b| has(&big_of(b)))
}

/// The language of a bank name ([`BANK_LANGUAGES`]), any case.
pub fn bank_language(bank: &str) -> Option<&'static str> {
    BANKS.iter().position(|b| b.eq_ignore_ascii_case(bank)).map(|i| BANK_LANGUAGES[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has<'a>(files: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
        move |n| files.iter().any(|f| f.eq_ignore_ascii_case(n))
    }

    #[test]
    fn each_language_picks_its_record() {
        let all: Vec<String> = BANKS.iter().map(|b| big_of(b)).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        for (lang, bank) in [
            ("English", "UG2_Speech"),
            ("French", "UG2_Speech_FR"),
            ("german", "UG2_Speech_GR"),
            ("Italian", "UG2_Speech_IT"),
            ("Spanish", "UG2_Speech_SP"),
            ("Japanese", "UG2_Speech_JP"),
            ("Dutch", "UG2_Speech"),
            ("Swedish", "UG2_Speech"),
            ("Danish", "UG2_Speech"),
            ("Korean", "UG2_Speech"),
            ("Russian", "UG2_Speech"),
        ] {
            assert_eq!(pick(lang, has(&all)), Some(bank), "{lang}");
        }
    }

    #[test]
    fn missing_bank_falls_back_to_english_then_table_order() {
        // A German-only archive: every language ends on the German bank.
        let gr = ["speech/UG2_Speech_GR.big"];
        for lang in ["English", "French", "German", "Dutch"] {
            assert_eq!(pick(lang, has(&gr)), Some("UG2_Speech_GR"), "{lang}");
        }
        // English before the table's order.
        let en_it = ["speech/UG2_Speech_IT.big", "SPEECH/ug2_speech.BIG"];
        assert_eq!(pick("French", has(&en_it)), Some("UG2_Speech"));
        // Table order: FR before GR.
        let fr_gr = ["speech/UG2_Speech_GR.big", "speech/UG2_Speech_FR.big"];
        assert_eq!(pick("Spanish", has(&fr_gr)), Some("UG2_Speech_FR"));
        // Only the .big counts.
        assert_eq!(pick("German", has(&["speech/UG2_Speech_GR.idx"])), None);
        assert_eq!(pick("English", has(&[])), None);
    }

    #[test]
    fn bank_language_words() {
        assert_eq!(bank_language("ug2_speech_gr"), Some("German"));
        assert_eq!(bank_language("UG2_Speech"), Some("English"));
        assert_eq!(bank_language("nisaudio"), None);
    }
}

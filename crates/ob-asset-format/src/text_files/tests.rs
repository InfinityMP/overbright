use super::*;
use crate::roads_text::testkit;

fn utf16_file(t: &str) -> Vec<u8> {
    [0xFF, 0xFE].into_iter().chain(t.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}

fn round(path: &str, b: &[u8]) -> Option<String> {
    let unit = crate::import::unit_of(path);
    let (i, _) = testkit::kind_round(&TEXT_FILES, &unit, &[(path, b.to_vec())]);
    let item = item_of(path).unwrap();
    i.0.get(&item).map(|b| String::from_utf8(b.clone()).unwrap())
}

#[test]
fn credits_and_licences_keep_every_line() {
    let b = utf16_file("PRODUCER\r\nÆ “Q”\r\n\r\n");
    let t = round("CREDITS/UK_ENGLISH.TXT", &b).unwrap();
    assert_eq!(parse_credits(&t).unwrap(), ["PRODUCER", "Æ “Q”", "", ""]);
    assert_eq!(parse_credits(&t).unwrap(), credit_lines(&b));
    assert!(!t.contains("bom") && !t.contains("line_ending"), "{t}");
    for (path, b, has) in [
        ("LANGUAGES/agree.eng", &b"A \x93licence\x94\r\nB"[..], "encoding = \"windows-1252\""),
        ("LANGUAGES/agree.kor", &utf16_file("가\nB")[..], "line_ending = \"lf\""),
        ("LANGUAGES/agree.chi", &b"\xEF\xBB\xBFa\r\nb"[..], "bom = true"),
    ] {
        let t = round(path, b).unwrap();
        assert!(t.contains(has), "{path}: {t}");
    }
    // Mixed line ends and a byte the encoding lacks: the file stays whole.
    assert!(round("CREDITS/UK_ENGLISH.TXT", &utf16_file("a\r\nb\nc")).is_none());
    assert!(round("LANGUAGES/agree.eng", b"\x81").is_none());
}

fn save_file(texts: &[&str]) -> Vec<u8> {
    let t = texts.iter().map(|t| (t.to_string(), 1)).collect();
    SaveTexts { locale: "ENGLISH".into(), header: b"LOCH1234LOCI".to_vec(), texts: t }.encode()
}

#[test]
fn save_texts_round_trip_and_read_as_the_game_reads_them() {
    let b = save_file(&["Yes", "a\u{a0}b", ""]);
    let t = round("memcard/LOCALE_ENGLISH.loc", &b).unwrap();
    assert_eq!(parse_memcard(&t).unwrap(), ["Yes", "a b", ""]);
    assert_eq!(parse_memcard(&t).unwrap(), save_texts(&b));
    // A language with save texts only gets its manifest with them.
    let (i, _) = testkit::kind_round(&TEXT_FILES, "text-polish", &[("memcard/LOCALE_POLISH.loc", b)]);
    assert!(crate::strings::parse_language(std::str::from_utf8(&i.0["text/polish/language.toml"]).unwrap()).is_ok());
}

#[test]
fn cues_round_trip_and_need_their_end() {
    let b: Vec<u8> = [[1u8, 0, 0, 0, 1, 2, 3, 4], [9, 0, 2, 0, 5, 6, 7, 8], [0xFF, 0xFF, 0, 0, 0, 0, 0, 0]].concat();
    let t = round("SUBTITLES/DemoScene", &b).unwrap();
    assert!(t.contains("{ time = 9, label_hash = \"0x08070605\", u_0x02 = 2 }"), "{t}");
    assert!(round("SUBTITLES/DemoScene", &b[..16]).is_none());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_text_file_of_the_install_round_trips() {
    let Some(root) = testkit::install() else { return };
    let mut n = 0;
    for dir in ["CREDITS", "memcard", "SUBTITLES", "LANGUAGES"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let path = format!("{dir}/{}", e.file_name().to_string_lossy());
            if place(&path).is_none() {
                assert!(dir == "LANGUAGES", "{path} has no place");
                continue;
            }
            let b = std::fs::read(e.path()).unwrap();
            let (i, decoded) = testkit::kind_round(&TEXT_FILES, &crate::import::unit_of(&path), &[(&path, b)]);
            if decoded == 0 {
                eprintln!("kept whole: {path}");
            }
            assert!(decoded == 1 && i.0.contains_key(&item_of(&path).unwrap()), "{path}");
            n += 1;
        }
    }
    eprintln!("{n} text files");
    assert!(n > 40, "{n}");
}

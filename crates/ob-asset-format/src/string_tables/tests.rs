use super::*;
use crate::roads_text::testkit;

/// A language file with a map (0x81 is ’, 0x90 starts a pair) and these (label hash, bytes).
fn file(first: u32, texts: &[(u32, &[u8])]) -> Vec<u8> {
    let mut region = first.to_le_bytes().to_vec();
    region.resize(CHARMAP_LEN, 0);
    for (k, v) in [(0x81usize, 0x2019u16), (0x90, 2), (2 * 128, 0xAC00)] {
        region[4 + 2 * k..6 + 2 * k].copy_from_slice(&v.to_le_bytes());
    }
    let rows: Vec<(u32, std::borrow::Cow<[u8]>)> = texts.iter().map(|t| (t.0, t.1.into())).collect();
    let mut f = Vec::new();
    crate::region_items::put_chunk(TABLE, &join(&region, &rows), &mut f);
    f
}

#[test]
fn a_table_round_trips_with_its_map_and_odd_bytes() {
    let texts: &[(u32, &[u8])] = &[(9, b"It\x81s \"new\"\n"), (3, b""), (5, b"\x90\x80 pair"), (7, b"\xE9")];
    let f = file(256, texts);
    let (i, n) = testkit::kind_round(&STRING_TABLES, "text-english", &[("LANGUAGES/English.bin", f.clone())]);
    assert_eq!((n, i.0.len()), (1, 3));
    let t = String::from_utf8(i.0["text/english/strings.toml"].clone()).unwrap();
    assert!(t.contains("text = \"It’s \\\"new\\\"\\n\""), "{t}");
    assert!(t.contains("bytes = \"hex:908020"), "a pair has no single byte: {t}");
    let m = parse_original(&f).unwrap();
    assert_eq!((m[&9].as_str(), m[&5].as_str(), m[&7].as_str()), ("It’s \"new\"\n", "\u{AC00} pair", "é"));
    assert_eq!(open_strings(&t, &i.0["text/english/charmap.bin"]).unwrap(), m);
    let l = std::str::from_utf8(&i.0["text/english/language.toml"]).unwrap();
    assert!(crate::strings::parse_language(l).is_ok(), "{l}");
    // A map the engine does not read: every string is its bytes.
    let f = file(985, texts);
    let (i, n) = testkit::kind_round(&STRING_TABLES, "text-korean", &[("LANGUAGES/Korean.bin", f)]);
    let t = String::from_utf8(i.0["text/korean/strings.toml"].clone()).unwrap();
    assert_eq!((n, t.matches("bytes = ").count(), t.matches("text = ").count()), (1, 4, 0));
}

#[test]
fn a_layout_the_encoder_does_not_write_stays_whole() {
    let mut f = file(256, &[(9, b"one"), (3, b"two")]);
    // The second text's offset into the first one.
    let at = 8 + TABLE_AT + 4;
    f[at] = 1;
    let (i, n) = testkit::kind_round(&STRING_TABLES, "text-english", &[("LANGUAGES/English.bin", f)]);
    assert_eq!((n, i.0.len()), (0, 0));
}

#[test]
fn damaged_files_are_refused() {
    let region = vec![0u8; CHARMAP_LEN];
    let t = |body: &str| open_strings(&format!("schema = \"ob.strings/1.0\"\n{body}"), &region).unwrap_err().rule;
    assert_eq!(t("string = [{ hash = \"0x00000001\" }, { hash = \"0x00000001\" }]"), Rule::Txt2);
    assert_eq!(t("string = [{ hash = \"0x00000001\", text = \"a\", bytes = \"hex:41\" }]"), Rule::Txt3);
    assert_eq!(t("string = [{ hash = \"0x00000001\", bytes = \"hex:4100\" }]"), Rule::Txt3);
    assert_eq!(t("string = [{ hash = \"0x00000001\", label = \"NOT_IT\" }]"), Rule::Txt4);
    assert_eq!(open_strings("schema = \"ob.strings/1.0\"\n", &region[1..]).unwrap_err().rule, Rule::Txt6);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_language_of_the_install_round_trips() {
    let Some(root) = testkit::install() else { return };
    let (mut files, mut strings, mut as_bytes) = (0, 0, Vec::new());
    for e in std::fs::read_dir(root.join("LANGUAGES")).unwrap().flatten() {
        let path = format!("LANGUAGES/{}", e.file_name().to_string_lossy());
        let Some(l) = language_of(&path) else { continue };
        let b = std::fs::read(e.path()).unwrap();
        let (i, n) = testkit::kind_round(&STRING_TABLES, &format!("text-{l}"), &[(&path, b.clone())]);
        assert_eq!(n, 1, "{path}");
        let t = std::str::from_utf8(&i.0[&format!("text/{l}/strings.toml")]).unwrap();
        let open = open_strings(t, &i.0[&format!("text/{l}/charmap.bin")]).unwrap();
        let want = parse_original(&b).unwrap();
        assert!(open == want && !want.is_empty(), "{path}");
        let m = std::str::from_utf8(&i.0[&format!("text/{l}/language.toml")]).unwrap();
        crate::strings::parse_language(m).unwrap_or_else(|r| panic!("{path}: {r}"));
        let bytes = t.matches("\nbytes = ").count();
        if bytes > 0 {
            as_bytes.push((l, bytes, want.len()));
        }
        (files, strings) = (files + 1, strings + want.len());
    }
    eprintln!("{files} files, {strings} strings; as bytes {as_bytes:?}");
    assert_eq!(files, 14);
    assert_eq!(as_bytes.iter().map(|l| &l.0[..]).collect::<Vec<_>>(), ["korean"]);
}

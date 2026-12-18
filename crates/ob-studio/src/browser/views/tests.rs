use super::*;

fn item(kind: Kind, name: &str, line: &str) -> Item {
    Item { kind, name: name.into(), line: line.into(), facts: vec![], data: Data::Movie(Movie::default()) }
}

#[test]
fn find_needs_every_word_in_the_name_or_line() {
    let all = vec![item(Kind::Movies, "Scene01", "25.0 s · 512 × 512"), item(Kind::Movies, "DragTut", "tutorial"), item(Kind::Movies, "Scene05", "12 s")];
    assert_eq!(find(&all, ""), [0, 1, 2]);
    assert_eq!(find(&all, "scene"), [0, 2]);
    assert_eq!(find(&all, "SCENE 512"), [0]);
    assert!(find(&all, "zebra").is_empty());
    assert!(is_view(Kind::Menus) && !is_view(Kind::Models) && !is_view(Kind::Sounds));
}

#[test]
fn a_cover_is_named_by_the_setup_hash_of_its_mastheads_name() {
    let names = cover_names(["FHM_MASTHEAD_01", "FHM_MASTHEAD_02", "FHM_BG_01", "ZOOM_MASTHEAD_01"].into_iter());
    assert_eq!(names.len(), 2);
    let h = ob_formats::formats::hash::bin_hash("MAGAZINE_SETUP_FHM");
    assert!(names.contains(&(h, "FHM".to_string())));
}

#[test]
fn the_original_plays_a_movie_by_its_rules() {
    assert!(movie_when("FMVOpening").starts_with("At the game's start"));
    assert!(movie_when("blank").starts_with("At the game's start"));
    assert!(movie_when("Scene01").contains("career"));
    assert!(movie_when("Scene05").contains("shop"));
    assert!(movie_when("DragTut").contains("tutorial"));
    assert!(movie_when("DriftTut").contains("Scene20"));
    assert!(movie_when("Scene12").contains("event"));
}

/// A movie file of one `MVhd` chunk: 512 × 256, 100 frames at 25 a second.
fn movie_file() -> Vec<u8> {
    let mut p = vec![0u8; 24];
    p[4..6].copy_from_slice(&512u16.to_le_bytes());
    p[6..8].copy_from_slice(&256u16.to_le_bytes());
    p[8..12].copy_from_slice(&100u32.to_le_bytes());
    p[16..20].copy_from_slice(&25u32.to_le_bytes());
    p[20..22].copy_from_slice(&1u16.to_le_bytes());
    let mut f = b"MVhd".to_vec();
    f.extend_from_slice(&(8 + p.len() as u32).to_le_bytes());
    f.extend_from_slice(&p);
    f
}

#[test]
fn movies_read_only_their_header_and_say_what_the_original_would_open() {
    let dir = std::env::temp_dir().join(format!("ob-views-movies-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("MOVIES")).unwrap();
    std::fs::write(dir.join("MOVIES").join("Scene01_en.vp6"), movie_file()).unwrap();
    let items = movies(&dir, "English");
    let it = items.iter().find(|i| i.name == "Scene01").expect("a movie the game asks for");
    let Data::Movie(m) = &it.data else { panic!("a movie") };
    assert_eq!((m.size, m.frames), ((512, 256), 100));
    assert!((m.seconds() - 4.0).abs() < 1e-3);
    assert!(it.line.starts_with("4.0 s"), "{}", it.line);
    // The original builds Scene01_fr.vp6 and plays nothing when it is missing; this game opens the English file.
    let opens = m.rules.iter().find(|r| r.0 == "Opens").unwrap();
    assert!(opens.1.contains("instead"), "{opens:?}");
    // A movie the folder lacks is listed and says so.
    let drag = items.iter().find(|i| i.name == "DragTut").unwrap();
    assert_eq!(drag.line, "not in this game folder");
    let Data::Movie(d) = &drag.data else { panic!() };
    assert!(d.file.is_none() && d.rules.iter().any(|r| r.1.contains("plays nothing")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn speech_lines_are_the_records_of_each_entry() {
    use ob_audio::audio::speech::Bank;
    use ob_formats::formats::speech_data::Entry;
    let entry = Entry {
        id: 0x1234,
        selector: 2,
        keys: 2,
        records: vec![(0, vec![1, 2]), (0x100, vec![3, 4])],
        end: 0x300,
        unit: 0x100,
        base: 0x1000,
        history: 0,
        ring: (0, vec![]),
        unions: vec![],
        enabled: None,
    };
    let bank = Bank { entries: vec![entry], ..Default::default() };
    let v = speech("UG2_Speech", &bank);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].name, "UG2_Speech 1234 · line 1");
    assert_eq!(v[1].line, "512 bytes · keys 03 04");
    let Data::Speech(s) = &v[1].data else { panic!() };
    assert_eq!((s.entry, s.record, s.bytes), (0x1234, 1, 512));
    assert_eq!(find(&v, "keys 03"), [1]);
}

#[test]
fn a_font_sample_sets_the_pen_by_advance_and_kerning() {
    use ob_formats::formats::fe_font_data::Glyph;
    let glyph = |advance: f32, kerning: Vec<(u16, f32)>| Glyph { width: 5.0, height: 8.0, x: 0.0, y: 0.0, x_offset: 0.0, y_offset: 0.0, advance, kerning };
    let mut glyphs = ob_core::fxhash::FxHashMap::default();
    glyphs.insert('A' as u32, glyph(10.0, vec![]));
    glyphs.insert('V' as u32, glyph(9.0, vec![('A' as u16, -2.0)]));
    let font = Font { name: "T".into(), texture: "t".into(), line_height: 12.0, texture_size: [64.0, 64.0], glyphs };
    let s = FontSheet { font, texture: None };
    // V after A is pulled in by 2; the character the font lacks has no glyph and no step.
    assert_eq!(s.set("AV?A"), [('A', 0.0), ('V', 8.0), ('A', 17.0)]);
}

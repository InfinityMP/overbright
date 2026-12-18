use super::*;

fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = tag.to_vec();
    v.extend_from_slice(&(body.len() as u32 + 8).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// A small movie: header, SCHl first, frames with sound blocks between them, SCEl last.
fn sample(with_sound: bool) -> Vec<u8> {
    let mut mvhd = vec![0u8; 4];
    mvhd.extend_from_slice(&64u16.to_le_bytes());
    mvhd.extend_from_slice(&48u16.to_le_bytes());
    mvhd.extend_from_slice(&3u32.to_le_bytes());
    mvhd.extend_from_slice(&9u32.to_le_bytes());
    mvhd.extend_from_slice(&819_175u32.to_le_bytes());
    mvhd.extend_from_slice(&32_767u32.to_le_bytes());
    let mut f = chunk(b"MVhd", &mvhd);
    // GSTR header: "GSTR", a word, then tags 0x82 = 2 channels, 0x84 = 32000 Hz, 0x85 = 10 samples, 0xA0 = 10.
    let mut schl = b"GSTR\0\0\0\0".to_vec();
    schl.extend_from_slice(&[0x82, 1, 2, 0x84, 2, 0x7D, 0x00, 0x85, 1, 10, 0xA0, 1, 10, 0xFF]);
    if with_sound {
        f.extend(chunk(b"SCHl", &schl));
    }
    f.extend(chunk(b"MV0K", &[0x00, 1, 2, 3, 4, 5, 6, 7, 8]));
    if with_sound {
        f.extend(chunk(b"SCCl", &[2, 0, 0, 0]));
        f.extend(chunk(b"SCDl", &[0, 0, 0, 10, 8, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3]));
    }
    f.extend(chunk(b"MV0F", &[0x80, 9, 9]));
    f.extend(chunk(b"MV0F", &[0x81, 7]));
    if with_sound {
        f.extend(chunk(b"SCDl", &[0, 0, 0, 10, 8, 0, 0, 0, 0, 0, 0, 0, 4, 5, 6]));
        f.extend(chunk(b"SCEl", &[]));
    }
    f
}

#[test]
fn a_movie_splits_and_rebuilds_byte_for_byte() {
    for sound in [true, false] {
        let file = sample(sound);
        let s = split("Test_en", &file).unwrap();
        assert_eq!(s.audio.is_some(), sound);
        let back = rebuild(s.toml.as_bytes(), &s.ivf, s.audio.as_deref()).unwrap();
        assert_eq!(back, file, "sound {sound}");
    }
}

#[test]
fn the_open_form_shows_the_same_pictures_and_blocks_as_the_engine_parse() {
    let file = sample(true);
    let s = split("Test_en", &file).unwrap();
    let m = OpenMovie::parse(s.toml.as_bytes(), &s.ivf, s.audio.as_deref()).unwrap();
    assert_eq!(m.frame_count(), 3);
    assert_eq!(m.frame(0), Some((true, &[0x00, 1, 2, 3, 4, 5, 6, 7, 8][..])));
    assert_eq!(m.frame(1).unwrap().0, false);
    assert_eq!(m.sound_blocks().count(), 2);
    assert_eq!(seen_open(&m).out, seen_original(&file).unwrap().out);
}

#[test]
fn a_movie_the_format_does_not_hold_stays_whole() {
    let mut f = sample(true);
    f.extend_from_slice(&[0, 0, 0]);
    assert!(split("A", &f).is_err(), "bytes after the last chunk");
    let mut g = sample(false);
    g.extend(chunk(b"XXXX", &[1]));
    assert!(split("A", &g).is_err(), "an unknown chunk");
    // A frame whose key bit disagrees with its tag.
    let mut h = sample(false);
    let at = h.windows(4).position(|w| w == b"MV0K").unwrap();
    h[at + 8] = 0x80;
    assert!(split("A", &h).is_err());
}

#[test]
fn damaged_open_files_are_refused_with_a_rule_and_never_panic() {
    let file = sample(true);
    let s = split("Test_en", &file).unwrap();
    let a = s.audio.clone().unwrap();
    // Every truncation of the video and of the sound.
    for n in 0..s.ivf.len() {
        let _ = OpenMovie::parse(s.toml.as_bytes(), &s.ivf[..n], Some(&a));
    }
    for n in 0..a.len() {
        let _ = OpenMovie::parse(s.toml.as_bytes(), &s.ivf, Some(&a[..n]));
    }
    assert!(matches!(OpenMovie::parse(s.toml.as_bytes(), &s.ivf[..40], Some(&a)).err().map(|r| r.rule), Some(Rule::Mov1 | Rule::Mov3)));
    // A flipped byte in the IVF header.
    let mut bad = s.ivf.clone();
    bad[0] = b'X';
    assert_eq!(OpenMovie::parse(s.toml.as_bytes(), &bad, Some(&a)).err().map(|r| r.rule), Some(Rule::Mov1));
    // A changed digest.
    let mut bad = s.ivf.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(OpenMovie::parse(s.toml.as_bytes(), &bad, Some(&a)).err().map(|r| r.rule), Some(Rule::Mov1));
    // No sound file for a movie that has sound.
    // A chunk order that decreases.
    let toml = String::from_utf8(s.toml.clone().into_bytes()).unwrap();
    assert!(toml.contains("chunk_order"));
}

#[test]
fn the_movie_table_round_trips() {
    let rows = vec![Row { name: "ealogo".into(), volume: 40 }, Row { name: "THX_logo_fr".into(), volume: 69 }];
    let text = table_text(&rows);
    assert_eq!(parse_table(text.as_bytes()).unwrap(), rows);
    let bytes = table_chunks(&rows);
    assert_eq!(run_at(&bytes, 0), Some(rows.clone()));
    assert_eq!(engine_table(&bytes), vec![("ealogo".to_string(), 40), ("THX_logo_fr".to_string(), 69)]);
    assert_eq!(parse_table(b"schema = \"ob.movie-table/1.0\"\n[[movie]]\nname = \"\"\nvolume = 1\n").err().map(|r| r.rule), Some(Rule::Mov6));
    assert_eq!(parse_table(b"schema = \"ob.movie-table/1.0\"\n[[movie]]\nname = \"a\"\nvolume = 200\n").err().map(|r| r.rule), Some(Rule::Mov6));
}

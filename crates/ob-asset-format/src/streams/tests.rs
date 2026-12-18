use super::*;

fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = tag.to_vec();
    v.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// A one-channel EA-XA stream of `frames` samples in one block.
fn stream(frames: u32, header_frames: u32) -> Vec<u8> {
    let mut h = b"PT\0\0".to_vec();
    h.extend_from_slice(&[0x82, 1, 1, 0x84, 2, 0x56, 0x22, 0x85, 4]);
    h.extend_from_slice(&header_frames.to_be_bytes());
    h.push(0xFF);
    let mut out = chunk(b"SCHl", &h);
    let mut blk = frames.to_le_bytes().to_vec();
    blk.extend_from_slice(&[0; 20]);
    out.extend(chunk(b"SCDl", &blk));
    out.extend(chunk(b"SCEl", &[]));
    out
}

#[test]
fn a_stream_is_checked_against_its_header() {
    let s = stream(28, 28);
    let i = check_stream(&s).unwrap();
    assert_eq!((i.codec, i.channels, i.rate_hz, i.frames, i.len), (10, 1, 22050, 28, s.len()));
    // Trailing bytes after the SCEl are not part of the stream.
    let mut more = s.clone();
    more.extend_from_slice(&[9; 5]);
    assert_eq!(check_stream(&more).unwrap().len, s.len());
    assert_eq!(check_stream(&stream(28, 30)).err().map(|r| r.rule), Some(Rule::Aud10));
    for n in 0..s.len() {
        assert_eq!(check_stream(&s[..n]).err().map(|r| r.rule), Some(Rule::Aud10), "cut at {n}");
    }
    let mut bad = s.clone();
    bad[0] = b'X';
    assert!(check_stream(&bad).is_err());
}

#[test]
fn a_music_map_reads_back_and_refuses_what_lies_outside_it() {
    let t = Tables {
        nodes: vec![RawNode { kind: 1, stream_id: 0, next: 1 }, RawNode { kind: 2, stream_id: 1, next: 0 }],
        events: vec![0, 1],
        streams: vec![(0, 100), (256, 200)],
    };
    let toml = music_toml("MusicSFx", &t, 4096);
    let (name, back, n) = parse_music_toml(toml.as_bytes()).unwrap();
    assert_eq!((name.as_str(), back, n), ("MusicSFx", t, 4096));
    let bad = toml.replace("start_node = 1", "start_node = 7");
    assert_eq!(parse_music_toml(bad.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud7));
    let off = toml.replace("offset = 256", "offset = 200");
    assert_eq!(parse_music_toml(off.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud7));
}

#[test]
fn a_speech_bank_reads_back_the_values_it_was_written_from() {
    let b = SpeechBank {
        switches: vec![("SW_A".into(), 0x1234)],
        events: vec![Event {
            id: 0x21,
            lifetime: 4,
            priority: 2,
            keys: 2,
            limits: 0,
            chance: 100,
            flags: 0,
            values: 2,
            alternatives: vec![Alternative {
                weight: 3,
                chance: 50,
                mode: 1,
                state: 0,
                steps: vec![Step { entry: 7, entry_component: 0, entry_mode: 1, constraints: vec![Constraint { mask: 0xFF, component: 1, slot: 0 }] }],
            }],
        }],
        event_switches: vec!["SW_A".into()],
        entries: vec![Entry {
            id: 7,
            selector: 0xFFFF,
            keys: 2,
            records: vec![(0, vec![1, 2]), (0x200, vec![3, 4])],
            end: 0x400,
            unit: 0x100,
            base: 0,
            history: 2,
            ring: (0, vec![0xFF, 0xFF]),
            unions: vec![u32::MAX, u32::MAX],
            enabled: None,
        }],
    };
    let toml = speech_toml("UG2_Speech", &b, 99);
    let (name, back, n) = parse_speech_toml(toml.as_bytes()).unwrap();
    assert_eq!((name.as_str(), n), ("UG2_Speech", 99));
    assert_eq!(back.describe(), b.describe());
    // Keys that do not match the unions are refused.
    let bad = toml.replace("keys = [1, 2]", "keys = [1]");
    assert_eq!(parse_speech_toml(bad.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud6));
    assert!(parse_speech_toml(b"schema = \"ob.speech-bank/1.0\"").is_err());
}

#[test]
fn a_file_that_is_not_an_archive_stays_whole() {
    let bytes = vec![1u8, 2, 3, 4];
    let f = crate::graduate::InputFile {
        path: "SDATA/sdat.viv",
        bytes: bytes.clone().into(),
        original_size: 4,
        sha256: [0; 32],
    };
    let input = UnitInput { unit: "global", form: crate::graduate::Form::Original, files: vec![f] };
    let d = AUDIO_STREAMS.decode(&input).unwrap();
    assert!(d.items.is_empty());
    assert_eq!(d.files[0].nodes.len(), 1);
}

use super::*;

/// A bank of two slots: one EA-XA sample of 56 samples (a raw block and an ADPCM block), and an absent slot.
fn bank() -> Vec<u8> {
    let mut d = vec![0u8; 0x80];
    d[..4].copy_from_slice(b"ABKC");
    d[0x18..0x1C].copy_from_slice(&0x40u32.to_le_bytes());
    d[0x1C..0x20].copy_from_slice(&0x5Cu32.to_le_bytes());
    d[0x40..0x44].copy_from_slice(b"BNKl");
    d[0x44..0x46].copy_from_slice(&5u16.to_le_bytes());
    d[0x46..0x48].copy_from_slice(&2u16.to_le_bytes());
    d[0x54..0x58].copy_from_slice(&12u32.to_le_bytes());
    d[0x60..0x64].copy_from_slice(b"PT\0\0");
    d[0x64..0x72].copy_from_slice(&[0x82, 1, 1, 0x84, 2, 0x56, 0x22, 0x85, 1, 0x38, 0x88, 1, 0x40, 0xFF]);
    d.push(0xEE);
    d.resize(0x80 + 61, 0);
    d.push(0x1C);
    d.resize(0x80 + 76, 0x11);
    let n = d.len() as u32;
    d[0x14..0x18].copy_from_slice(&n.to_le_bytes());
    d[0x38..0x3C].copy_from_slice(&n.to_le_bytes());
    d
}

#[test]
fn a_bank_index_reads_back_and_matches_its_image() {
    let image = bank();
    let i = BankIndex::of_image(&image).unwrap();
    assert_eq!(i.sounds.len(), 2);
    assert!(i.sounds[0].present && !i.sounds[1].present);
    assert_eq!((i.sounds[0].frames, i.sounds[0].rate_hz, i.sounds[0].data_offset, i.sounds[0].data_size), (56, 22050, 0x80, 76));
    let toml = i.to_toml("FE/FE_MB", "FE_MB.bin", &image);
    let f = parse_bank_toml(toml.as_bytes()).unwrap();
    assert_eq!(f.index, i);
    check_bank(&f, &image).unwrap();
    // A changed sample count is AUD.2; a changed image is AUD.1.
    let bad = toml.replace("frames = 56", "frames = 28");
    assert_eq!(check_bank(&parse_bank_toml(bad.as_bytes()).unwrap(), &image).err().map(|r| r.rule), Some(Rule::Aud2));
    let mut other = image.clone();
    *other.last_mut().unwrap() ^= 1;
    assert_eq!(check_bank(&f, &other).err().map(|r| r.rule), Some(Rule::Aud1));
    assert_eq!(check_bank(&f, &image[..100]).err().map(|r| r.rule), Some(Rule::Aud1));
}

#[test]
fn damaged_banks_never_panic() {
    let image = bank();
    for n in 0..image.len() {
        let _ = BankIndex::of_image(&image[..n]);
    }
    for i in 0..image.len() {
        let mut b = image.clone();
        b[i] ^= 0xFF;
        let _ = BankIndex::of_image(&b);
    }
    for t in ["", "schema = 1", "schema = \"ob.sound-bank/1.0\"", "schema = \"ob.sound-bank/2.0\"\nbank = \"a\""] {
        assert!(parse_bank_toml(t.as_bytes()).is_err());
    }
}

fn fx() -> Fx {
    let m = |kind, p2, p| FxModule { kind, channels: 0, p2, p4: p, p6: p.map(|v| v + 1) };
    let mut configs: Vec<FxConfig> = (0..6).map(|_| FxConfig::default()).collect();
    configs[1] = FxConfig {
        modules: vec![m(0, 0, None), m(1, 0, Some(4000)), m(7, 180, Some(35)), m(9, 0, None)],
        links: vec![FxLink { from: 0, to: 1, u_0x08: 0, input: 1, u_0x0a: 0 }, FxLink { from: 1, to: 2, u_0x08: 3, input: 2, u_0x0a: 7 }],
    };
    Fx { version: 0x0B00, configs }
}

#[test]
fn a_reverb_preset_rebuilds_byte_for_byte_and_through_its_text() {
    let f = fx();
    let bytes = f.encode();
    assert_eq!(&bytes[..4], b"FX\x0B\x00");
    assert_eq!(Fx::parse(&bytes), Some(f.clone()));
    let (name, back) = Fx::from_toml(f.to_toml("Garage").as_bytes()).unwrap();
    assert_eq!((name.as_str(), &back), ("Garage", &f));
    assert_eq!(back.encode(), bytes);
    // Every cut and every flipped byte is refused or read, never a panic.
    for n in 0..bytes.len() {
        assert!(Fx::parse(&bytes[..n]).is_none());
    }
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 0x55;
        let _ = Fx::parse(&b);
    }
    // Five configurations, a kind above 9, a link to nothing.
    let five = f.to_toml("G").replacen("[[config]]\nmodule = []\nlink = []\n", "", 1);
    assert_eq!(Fx::from_toml(five.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud9));
    let kind = f.to_toml("G").replace("kind = 9", "kind = 10");
    assert_eq!(Fx::from_toml(kind.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud9));
    let link = f.to_toml("G").replace("to = 2", "to = 9");
    assert_eq!(Fx::from_toml(link.as_bytes()).err().map(|r| r.rule), Some(Rule::Aud9));
}

#[test]
fn a_mix_map_reads_back_the_words_it_was_written_from() {
    let raw = Raw {
        sections: vec![Section {
            controls: vec![[0x6000_0010, 0x3E8, 0x4000_0020]],
            threed: vec![(0x0100_0030, vec![[0x1000, 0x10000, 0, 50, 0, 200]])],
            events: vec![[0x0200_0040, 600, 0x6000_0010, 0x4000_0024, 12, 0, 60]],
            subs: vec![Channel { id: 0x0002_0050, w1: 0x03E8_0000, out: Some(1), words: vec![0x4000_0020, 0x8000_0060], map: None }],
            masters: vec![Channel { id: 0x1001_0070, w1: 0x8000, out: None, words: vec![0x2_0050], map: Some((1, vec![0x10000])) }],
        }],
    };
    let text = mix_toml("MAPOUTPUTDRG", &raw);
    let (name, back) = parse_mix_toml(text.as_bytes()).unwrap();
    assert_eq!((name.as_str(), back), ("MAPOUTPUTDRG", raw.clone()));
    // A variant count that disagrees with the id, a word count that disagrees, a missing `out`.
    assert_eq!(parse_mix_toml(text.replace("id = 0x01000030", "id = 0x02000030").as_bytes()).err().map(|r| r.rule), Some(Rule::Aud8));
    assert_eq!(parse_mix_toml(text.replace("out = 0x00000001\n", "").as_bytes()).err().map(|r| r.rule), Some(Rule::Aud8));
    let many = format!("schema = \"{MIX_SCHEMA}\"\nname = \"X\"\n{}", "[[section]]\n".repeat(33));
    assert!(parse_mix_toml(many.as_bytes()).is_err());
}

#[test]
fn the_paths_of_the_files_name_their_items() {
    assert_eq!(bank_key("SOUND/IG_GLOBAL/ENV_COMMON_MB.abk").as_deref(), Some("IG_GLOBAL/ENV_COMMON_MB"));
    assert_eq!(bank_key("sound/FE/x.ABK").as_deref(), Some("FE/x"));
    assert_eq!(bank_key("SOUND/a b/x.abk"), None);
    assert_eq!(sub_of("audio-engine"), "engine");
    assert_eq!(file_kind("SOUND/ENGINE/GIN_A.GIN"), Some(FileKind::Recording));
    assert_eq!(file_kind("SOUND/EVT_SYS/x.csi"), None);
}

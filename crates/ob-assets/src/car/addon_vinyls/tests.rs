//! The add-on vinyls' rules on a made-up part database and made-up pictures (no game data).

use super::*;

const KIND_FLAMES: u8 = 8;

fn db() -> PartDb {
    let mut db = PartDb::default();
    db.groups = vec![bin_hash("PEUGOT"), bin_hash("FOCUS"), bin_hash("VINYL")];
    let kind = SLOT_TYPES[0x40];
    let base = |hash, group| Part {
        hash,
        slot: kind,
        kind: 0,
        level: 1,
        group,
        flag: 0,
        name: 0,
        attributes: 0xFFFF,
        model: 0xFFFF,
    };
    db.parts = vec![base(0xA1, 2), base(0xA2, 2)];
    db.slot_groups = vec![[bin_hash("VINYL"), 0]; 0xAA];
    db.strings = b"STOCK\0\0\0".to_vec();
    db
}

fn png(path: &Path, rgba: [u8; 4]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::RgbaImage::from_pixel(8, 8, image::Rgba(rgba)).save(path).unwrap();
}

fn pack(name: &str, toml: &str, art: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ob-vinyl-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vinyls")).unwrap();
    std::fs::write(dir.join(FILE), toml).unwrap();
    for (id, car) in art {
        png(&dir.join(IMAGES).join(id).join(format!("{car}.png")), [255, 0, 0, 255]);
    }
    dir
}

const FLAMES: &str = "[[vinyl]]\nid = \"flames_pro\"\ngroup = \"Flames\"\nremap = true\nlabel = \"Pro Flames\"\n";

fn walk(db: &PartDb, car: &str, slot: usize) -> Vec<u32> {
    db.slot_parts(car, slot).iter().map(|p| p.hash).collect()
}

#[test]
fn groups_are_found_by_name_or_number() {
    assert_eq!(group_kind("Flames"), Some(KIND_FLAMES));
    assert_eq!(group_kind("flame"), Some(KIND_FLAMES));
    assert_eq!(group_kind("Flame Set"), Some(9));
    assert_eq!(group_kind("VINYL_GROUP_TEAR_SET"), Some(1));
    assert_eq!(group_kind("tear"), Some(0));
    assert_eq!(group_kind("12"), Some(12));
    assert_eq!(group_kind("99"), None);
    assert_eq!(group_kind("nonsense"), None);
}

#[test]
fn a_declaration_file_reads() {
    let t = "[[vinyl]]\nid = \"flames_pro\"\ngroup = 8\nlevel = 2\nremap = true\ncolours = 2\nlabel = \"Pro Flames\"\ncars = [\"PEUGOT\"]\n";
    let v = read_declarations(t, "pk", Path::new("/x")).unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].id.as_str(), v[0].kind, v[0].level, v[0].colours, v[0].remap), ("FLAMES_PRO", 8, 2, 2, true));
    assert_eq!(v[0].cars, Cars::List(vec!["PEUGOT".into()]));
    assert_eq!(v[0].hash(), bin_hash("OB_FLAMES_PRO"));
    assert_eq!(v[0].texture(), "OB_FLAMES_PRO");
    assert!(read_declarations("[[vinyl]]\nid = \"A\"\n", "pk", Path::new("/x")).unwrap_err().contains("group"));
    assert!(read_declarations("[[vinyl]]\nid = \"A\"\ngroup = \"zzz\"\n", "pk", Path::new("/x")).is_err());
    assert_eq!(read_declarations("", "pk", Path::new("/x")).unwrap(), vec![]);
}

#[test]
fn a_vinyl_is_listed_only_for_cars_with_its_art_and_sits_last() {
    let dir = pack("listed", FLAMES, &[("FLAMES_PRO", "PEUGOT")]);
    let mut d = db();
    let before: Vec<Vec<u32>> =
        [("PEUGOT", 0x40), ("FOCUS", 0x40), ("PEUGOT", 0x43)].iter().map(|&(c, s)| walk(&d, c, s)).collect();
    assert_eq!(before[0], vec![0xA1, 0xA2]);
    let decls = read_declarations(FLAMES, "pk", &dir).unwrap();
    let r = apply(&mut d, &decls);
    assert_eq!((r.vinyls.len(), r.refused.len()), (1, 0), "{:?}", r.refused);
    let h = bin_hash("OB_FLAMES_PRO");
    // Every layer slot of the car with art meets it last; the original's places do not move; a car without art
    // sees nothing.
    for slot in 0x40..=0x43 {
        assert_eq!(walk(&d, "PEUGOT", slot), vec![0xA1, 0xA2, h], "slot {slot:#x}");
    }
    assert_eq!(walk(&d, "FOCUS", 0x40), before[1]);
    let p = d.find("PEUGOT", 0x41, Some(h), None).unwrap();
    assert_eq!((p.kind, p.level), (KIND_FLAMES, 1));
    assert_eq!(d.attribute(p, bin_hash("TEXTURE")).and_then(|i| d.string(i)).as_deref(), Some("OB_FLAMES_PRO"));
    assert_eq!(d.attribute(p, bin_hash("REMAP")), Some(1));
    assert_eq!(d.attribute(p, bin_hash("NUMREMAPCOLOURS")), Some(3));
    assert_eq!(d.attribute(p, bin_hash("NUMCOLOURS")), Some(0x10));
    assert_eq!(d.string(p.name as u32).as_deref(), Some("Pro Flames"));
    assert!(d.in_added_walk(p));
    assert!(d.find("FOCUS", 0x40, Some(h), None).is_none());
    // The indexed walk and the scan agree.
    assert_eq!(d.slot_parts("PEUGOT", 0x40).len(), d.slot_parts_scan("PEUGOT", 0x40).len());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn with_no_declaration_nothing_changes() {
    let mut d = db();
    let before = walk(&d, "PEUGOT", 0x40);
    let r = apply(&mut d, &[]);
    assert_eq!(r, Applied::default());
    assert_eq!(walk(&d, "PEUGOT", 0x40), before);
    assert_eq!(d.groups.len(), 3);
}

#[test]
fn refusals_leave_the_rest() {
    let toml = format!(
        "{FLAMES}\n[[vinyl]]\nid = \"no_art\"\ngroup = 8\n\n[[vinyl]]\nid = \"flames_pro\"\ngroup = 8\n\n[[vinyl]]\nid = \"bad\"\ngroup = 8\nlevel = 4\n"
    );
    let dir = pack("refused", &toml, &[("FLAMES_PRO", "PEUGOT"), ("FLAMES_PRO", "NOCAR"), ("BAD", "PEUGOT")]);
    let mut d = db();
    let r = apply(&mut d, &read_declarations(&toml, "pk", &dir).unwrap());
    assert_eq!(r.vinyls.len(), 1);
    assert_eq!(r.vinyls[0].cars, vec!["PEUGOT".to_string()], "a car the database lacks is skipped");
    let why: Vec<&str> = r.refused.iter().map(|x| x.why.as_str()).collect();
    assert!(why.iter().any(|w| w.contains("no picture")), "{why:?}");
    assert!(why.iter().any(|w| w.contains("declared twice")), "{why:?}");
    assert!(why.iter().any(|w| w.contains("level 4")), "{why:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pictures_become_the_compositors_image_and_mask() {
    let dir = pack("images", FLAMES, &[("FLAMES_PRO", "PEUGOT")]);
    let v = &read_declarations(FLAMES, "pk", &dir).unwrap()[0];
    let (img, mask) = images(v, "PEUGOT").unwrap();
    assert_eq!((img.width, img.height), (SIDE, SIDE), "scaled to the skin");
    assert_eq!(img.hash, bin_hash("PEUGOT_OB_FLAMES_PRO"));
    assert_eq!(mask.hash, bin_hash("PEUGOT_OB_FLAMES_PRO_MASK"));
    assert_eq!(&img.decode_rgba()[..4], &[255, 0, 0, 255]);
    assert_eq!(mask.decode_rgba()[1], 255, "an opaque picture replaces the skin");
    // A mask file wins over alpha: its green channel.
    png(&dir.join(IMAGES).join("FLAMES_PRO").join("PEUGOT.mask.png"), [0, 64, 0, 255]);
    assert_eq!(images(v, "PEUGOT").unwrap().1.decode_rgba()[1], 64);
    // Half-transparent pixels blend.
    png(&dir.join(IMAGES).join("FLAMES_PRO").join("FOCUS.png"), [0, 255, 0, 100]);
    assert_eq!(images(v, "FOCUS").unwrap().1.decode_rgba()[1], 50);
    assert_eq!(v.art_cars(), vec!["FOCUS".to_string(), "PEUGOT".to_string()], "the mask file is no car");
    assert!(images(v, "CIVIC").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn check_names_problems_before_the_game_is_read() {
    let toml = format!("{FLAMES}\n[[vinyl]]\nid = \"none\"\ngroup = 8\n");
    let dir = pack("check", &toml, &[("FLAMES_PRO", "PEUGOT"), ("FLAMES_PRO", "GHOST")]);
    let v = read_declarations(&toml, "pk", &dir).unwrap();
    let c = check(&v, &["PEUGOT".to_string()]);
    assert!(c[0].as_deref().unwrap().contains("no car GHOST"), "{c:?}");
    assert!(c[1].as_deref().unwrap().contains("no picture"), "{c:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_cars_of_a_vinyl_come_back_sorted_under_every_listing_order() {
    use ob_core::dir_order::{Order, set_order};
    // Pictures made in a scrambled order, one of them with a car name in lower case and one with a mask.
    let dir = pack("order", FLAMES, &[("FLAMES_PRO", "SUPRA"), ("FLAMES_PRO", "CIVIC"), ("FLAMES_PRO", "PEUGOT")]);
    png(&dir.join(IMAGES).join("FLAMES_PRO").join("a3.png"), [0, 255, 0, 255]);
    png(&dir.join(IMAGES).join("FLAMES_PRO").join("CIVIC.mask.png"), [0, 0, 0, 255]);
    let decls = read_declarations(FLAMES, "pk", &dir).unwrap();
    let want = vec!["A3", "CIVIC", "PEUGOT", "SUPRA"];
    for o in [Order::Native, Order::Reverse, Order::Shuffle(1), Order::Shuffle(77)] {
        set_order(o);
        assert_eq!(decls[0].art_cars(), want, "{o:?}");
    }
    set_order(Order::Native);
    let _ = std::fs::remove_dir_all(dir);
}

use super::*;

fn ok(text: &str) -> (HudLayout, Vec<(String, String)>) {
    parse(text).expect("a layout")
}

#[test]
fn a_layout_reads_offsets_scales_and_hides() {
    let (l, bad) = ok(r#"
schema = "ob.hud-layout/1.0"
[object."HUD_SingleRace/0x0000AB12"]
dx = 12
dy = -8.5
scale = 1.25
[object."HUD_Drag/0xDEADBEEF"]
hidden = true
"#);
    assert!(bad.is_empty());
    let a = l.of("HUD_SingleRace").unwrap()[&0xAB12];
    assert_eq!((a.dx, a.dy, a.scale, a.hidden), (12.0, -8.5, 1.25, false));
    assert!(l.of("HUD_Drag").unwrap()[&0xDEAD_BEEF].hidden);
}

#[test]
fn a_wrong_entry_is_left_out_and_named() {
    let (l, bad) = ok(r#"
schema = "ob.hud-layout/1.0"
[object."HUD_SingleRace/0x1"]
dx = 1e9
[object."HUD_SingleRace/0x2"]
scale = 0
[object."HUD_SingleRace/0x3"]
colour = "red"
[object."nonsense"]
dx = 1
[object."HUD_SingleRace/0x4"]
dx = 3
"#);
    let keys: Vec<&str> = bad.iter().map(|b| b.0.as_str()).collect();
    assert_eq!(keys.len(), 4, "{bad:?}");
    assert_eq!(l.of("HUD_SingleRace").unwrap().len(), 1);
    assert_eq!(l.of("HUD_SingleRace").unwrap()[&4].dx, 3.0);
}

#[test]
fn a_file_that_is_no_layout_is_refused() {
    assert!(parse("not toml [").unwrap_err().contains("TOML"));
    assert!(parse("[object]").unwrap_err().contains("schema"));
    assert!(parse("schema = \"ob.hud-layout/2.0\"").unwrap_err().contains("2.0"));
}

#[test]
fn the_stronger_pack_replaces_the_whole_entry() {
    let (mut a, _) = ok("schema = \"ob.hud-layout/1.0\"\n[object.\"P/0x1\"]\ndx = 1\ndy = 2\n");
    let (b, _) = ok("schema = \"ob.hud-layout/1.0\"\n[object.\"P/0x1\"]\ndx = 5\n[object.\"P/0x2\"]\nhidden = true\n");
    a.over(b);
    let p = a.of("P").unwrap();
    assert_eq!((p[&1].dx, p[&1].dy), (5.0, 0.0));
    assert!(p[&2].hidden);
}

#[test]
fn a_missing_or_bad_file_gives_no_layout() {
    let dir = std::env::temp_dir().join(format!("hud-layout-{}", ob_core::unique_tag()));
    std::fs::create_dir_all(dir.join("frontend/ui")).unwrap();
    assert!(read_pack("none", &dir).is_none());
    std::fs::write(dir.join(FILE), "schema = [").unwrap();
    assert!(read_pack("bad", &dir).is_none());
    std::fs::write(dir.join(FILE), "schema = \"ob.hud-layout/1.0\"\n[object.\"P/0x1\"]\ndx = 2\n").unwrap();
    assert_eq!(read_pack("good", &dir).unwrap().of("P").unwrap()[&1].dx, 2.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn anchors_read_words_and_pairs() {
    assert_eq!(parse_anchor("left"), Ok((-1, 0)));
    assert_eq!(parse_anchor("bottom"), Ok((0, 1)));
    assert_eq!(parse_anchor("centre"), Ok((0, 0)));
    assert_eq!(parse_anchor("center"), Ok((0, 0)));
    assert_eq!(parse_anchor("top-right"), Ok((1, -1)));
    assert_eq!(parse_anchor("bottom-centre"), Ok((0, 1)));
    assert!(parse_anchor("left-right").is_err());
    assert!(parse_anchor("upper").is_err());
    assert!(parse_anchor("").is_err());
    let (l, bad) = ok("schema = \"ob.hud-layout/1.0\"\n[object.\"P/0x1\"]\nanchor = \"top-left\"\n[object.\"P/0x2\"]\nanchor = 3\n");
    assert_eq!(l.of("P").unwrap()[&1].anchor, Some((-1, -1)));
    assert_eq!(bad.len(), 1);
    assert!(!l.of("P").unwrap()[&1].is_identity());
}

fn object(guid: u32, parent: Option<u32>) -> ob_formats::formats::feng_data::Object {
    use ob_formats::formats::feng_data::{Attributes, Kind, Object};
    Object {
        kind: Kind::Group,
        hash: guid,
        guid,
        flags: 0,
        resource: 0,
        parent,
        attributes: Attributes { words: [0; 37], len: 37 },
        image_flags: 0,
        text: String::new(),
        label: None,
        justify: 0,
        leading: 0,
        max_width: 0,
        scripts: Vec::new(),
        messages: Vec::new(),
        disabled: false,
    }
}

#[test]
fn the_native_template_reads_back_as_no_change() {
    let package = ob_formats::formats::feng_data::Package {
        name: "HUD_Test.fng".into(),
        path: String::new(),
        resources: Vec::new(),
        objects: vec![object(0xAB12, None), object(0xAB13, Some(0xAB12)), object(0xAB14, Some(0xFFFF))],
        buttons: Vec::new(),
    };
    let text = native_template([&package]);
    assert!(text.contains("top-level"));
    let (l, bad) = ok(&text);
    assert!(bad.is_empty(), "{bad:?}");
    let p = l.of("HUD_Test").unwrap();
    assert_eq!(p.len(), 3);
    assert!(p.values().all(Adjust::is_identity));
}

#[test]
fn a_written_layout_reads_back_the_same() {
    let (l, _) = ok("schema = \"ob.hud-layout/1.0\"\n[object.\"P/0x1\"]\ndx = 12\ndy = -8.5\nscale = 1.25\nhidden = true\nanchor = \"bottom-right\"\n[object.\"P/0x2\"]\n[object.\"Q/0xAB\"]\nanchor = \"centre\"\n");
    let text = l.write();
    let (back, bad) = ok(&text);
    assert!(bad.is_empty(), "{bad:?}\n{text}");
    assert_eq!(back, l, "{text}");
    for a in ANCHORS {
        assert_eq!(parse_anchor(anchor_word(a)), Ok(a));
    }
}

use super::merge::Applied;
use super::*;
use crate::roads_text::testkit;
use ob_formats::formats::feng_data::Kind as ObjectKind;

const DIALOG: &str = include_str!("../../../../docs/modding/asset-format/examples/ui/frontend/ui/packages/UI_DemoDialog.toml");
const FONT_TEXT: &str = include_str!("../../../../docs/modding/asset-format/examples/ui/frontend/ui/fonts/demo_font.toml");

fn dialog() -> Pkg {
    Pkg::parse(DIALOG).unwrap_or_else(|r| panic!("{r}"))
}

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    [&id.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body].concat()
}

/// A tree without the order of its keys and of its numbers' store.
fn plain(d: &tree::Doc) -> String {
    use tree::V;
    fn table(t: &tree::Table, nums: &[tree::Num]) -> String {
        let mut v: Vec<String> = t.entries().iter().map(|(k, v)| format!("{k:?}: {}", value(v, nums))).collect();
        v.sort();
        format!("{{{}}}", v.join(", "))
    }
    fn value(v: &V, nums: &[tree::Num]) -> String {
        let list = |v: Vec<String>| format!("[{}]", v.join(", "));
        match v {
            V::Nums(a, b) => list(nums[*a as usize..(*a + *b) as usize].iter().map(|n| format!("{:?}", V::Num(*n))).collect()),
            V::Arr(a) => list(a.iter().map(|v| value(v, nums)).collect()),
            V::Tab(t) => table(t, nums),
            V::Tabs(t) => list(t.iter().map(|t| table(t, nums)).collect()),
            v => format!("{v:?}"),
        }
    }
    table(&d.root, &d.nums)
}

/// The rule and the field a text is refused with.
fn refused(src: &str) -> (Rule, String) {
    let r = Pkg::parse(src).expect_err("a refused text");
    (r.rule, r.field.clone().unwrap_or_default())
}

#[test]
fn the_example_package_and_font_are_whole_files_and_round_trip() {
    let p = dialog();
    assert_eq!(p.package.objects.len(), 3);
    assert_eq!(p.package.objects[1].kind, ObjectKind::Image);
    let bytes = p.encode().unwrap();
    let back = Pkg::from_bytes(&bytes).expect("the model holds its own bytes");
    assert_eq!(back, p);
    assert_eq!(Pkg::parse(&p.write()).unwrap(), p, "the writer's text is the same package");
    assert_eq!(feng::parse(&bytes).unwrap(), p.package, "the engine's reader sees the same");
    let f = FontDoc::parse(FONT_TEXT).unwrap_or_else(|r| panic!("{r}"));
    let body = f.encode().unwrap();
    assert_eq!(FontDoc::from_bytes(&body).expect("the model holds its own bytes"), f);
    assert_eq!(FontDoc::parse(&f.write()).unwrap(), f);
    let e = f.engine().unwrap();
    assert_eq!((e.name.as_str(), e.line_height, e.glyphs.len()), ("demo_font", 20.0, 3));
    assert_eq!(e.glyphs[&0x56].kerning, vec![(0x41, -2.0)]);
}

#[test]
fn both_readers_of_the_text_give_the_same_tree() {
    for src in [DIALOG, FONT_TEXT, &dialog().write(), &FontDoc::parse(FONT_TEXT).unwrap().write()] {
        assert_eq!(plain(&tree::fast(src).expect("the writers' TOML is in the fast reader's reach")), plain(&tree::general(src).unwrap()));
    }
}

#[test]
fn a_wrong_package_is_refused_with_its_rule_and_place() {
    let cases: &[(&str, &str, Rule, &str)] = &[
        ("name = \"UI_DemoDialog.fng\"", "name = \"a b.fng\"", Rule::Ui1, "name"),
        ("id = 2\n", "id = 1\n", Rule::Ui2, "object[1].id"),
        ("id = 2\nname_hash = \"0xB94E5A33\"\nname = \"DemoBacking\"\nkind = \"image\"\nresource = 1\nparent = 1",
         "id = 2\nname_hash = \"0xB94E5A33\"\nname = \"DemoBacking\"\nkind = \"image\"\nresource = 1\nparent = 3",
         Rule::Ui3, "object[1].parent"),
        ("kind = \"image\"\nresource = 1", "kind = \"image\"\nresource = 9", Rule::Ui4, "object[1].resource"),
        ("chain = \"0x0016A259\"", "chain = \"0x0016A25A\"", Rule::Ui8, "object[1].script[0].chain"),
        ("target_word = 7\nbase = [0.0, -12.5, 10.0]", "target_word = 20\nbase = [0.0, -12.5, 10.0]", Rule::Ui7,
         "object[1].script[2].track[1].target_word"),
        ("name = \"FADEIN\"", "name = \"FADEOUT\"", Rule::Ui10, "object[1].script[2].name"),
        ("size = [400.0, 160.0, 1.0]", "size = [400.0, 160.0]", Rule::Ui16, "object[1].state.size"),
        ("delta = [0, 0, 0, 255]", "delta = [0, 0, 0]", Rule::Ui7, "object[1].script[2].track[0].keys"),
    ];
    for (from, to, rule, field) in cases {
        assert!(DIALOG.contains(from), "{from}");
        let (r, f) = refused(&DIALOG.replacen(from, to, 1));
        assert_eq!((r, f.as_str()), (*rule, *field), "{to}");
    }
    let (r, f) = refused(&DIALOG.replacen("resource = 2\nparent = 1", "resource = 2\nparent = 1\nshiny = 1", 1));
    assert!(f.contains("shiny"), "an unknown key is refused with its name: {r:?} {f}");
}

#[test]
fn no_text_of_any_kind_panics_a_reader() {
    for src in [DIALOG, FONT_TEXT] {
        let b = src.as_bytes();
        for i in (0..b.len()).step_by(7) {
            let mut cut = b.to_vec();
            cut.truncate(i);
            let mut turned = b.to_vec();
            turned[i] = b"[]{}\"=,#\n0x-.e"[i % 14];
            for v in [cut, turned] {
                let Ok(s) = std::str::from_utf8(&v) else { continue };
                if let Some(t) = tree::fast(s) {
                    assert_eq!(plain(&t), plain(&tree::general(s).unwrap_or_else(|r| panic!("only the fast reader takes it: {r}\n{s}"))), "{s}");
                }
                let _ = Pkg::parse(s);
                let _ = FontDoc::parse(s);
                let _ = Index::parse(s);
                let _ = merge::package(s, "UI_DemoDialog", Some(&dialog().package));
            }
        }
    }
}

#[test]
fn an_index_round_trips() {
    let mut x = Index { file: "GLOBAL/InGameRace.bun".into(), texture_packs: 1, ..Default::default() };
    x.packages = vec!["HUD_A".into(), "HUD_B".into()];
    assert_eq!(Index::parse(&x.write()).unwrap(), x);
    let same = Index { file: "GLOBAL/GlobalB.lzc".into(), same_as: Some(GLOBALB.into()), ..Default::default() };
    assert_eq!(Index::parse(&same.write()).unwrap(), same);
    assert!(Index::parse(&x.write().replace("HUD_A", "../HUD_A")).is_err());
}

/// A menu file with a plain package and a font: items, exact rebuild, the same model; a second package of one name, or
/// one whose bytes the model does not hold, leaves the file whole.
#[test]
fn a_menu_file_is_written_whole_or_not_at_all() {
    let package = dialog().encode().unwrap();
    let font = FontDoc::parse(FONT_TEXT).unwrap().encode().unwrap();
    let file = [chunk(PACKAGE, &package), chunk(0x1234, b"keep"), chunk(FONT, &font)].concat();
    let (items, decoded) = testkit::kind_round(&UI, "global", &[("GLOBAL/GLOBALA.BUN", file.clone())]);
    assert_eq!(decoded, 2);
    let mut paths: Vec<String> = items.paths();
    paths.sort();
    assert_eq!(
        paths,
        ["ui/global_globala/fonts/demo_font.toml", "ui/global_globala/index.toml", "ui/global_globala/packages/UI_DemoDialog.toml"]
    );
    let twice = [chunk(PACKAGE, &package), file.clone()].concat();
    let mut odd = package.clone();
    odd.extend_from_slice(b"more");
    for bad in [twice, [chunk(PACKAGE, &odd), file].concat()] {
        let (items, decoded) = testkit::kind_round(&UI, "global", &[("GLOBAL/GLOBALA.BUN", bad)]);
        assert_eq!((items.paths().len(), decoded), (0, 0));
    }
}

fn changed(src: &str, below: &Package) -> (Package, Vec<String>) {
    match merge::package(src, "UI_DemoDialog", Some(below)).unwrap_or_else(|r| panic!("{r}")) {
        Applied::Changed(p, bad) => (p, bad.iter().map(|r| format!("{} {}", r.rule.id(), r.field.clone().unwrap_or_default())).collect()),
        Applied::Added(_) => panic!("the package exists"),
    }
}

const HEAD: &str = "schema = \"ob.fe-package/1.1\"\nname = \"UI_DemoDialog.fng\"\n";

#[test]
fn a_pack_changes_one_element_and_leaves_the_rest() {
    let below = dialog().package;
    let (p, bad) = changed(
        &format!("{HEAD}[[object]]\nid = 2\n[object.state]\nposition = [10.0, 20.0, 10.0]\ncolor_bgra = [0, 0, 255, 255]\n"),
        &below,
    );
    assert_eq!(bad, Vec::<String>::new());
    let mut want = below.clone();
    want.objects[1].attributes.words[..4].copy_from_slice(&[0, 0, 255, 255]);
    for (w, v) in want.objects[1].attributes.words[7..10].iter_mut().zip([10f32, 20.0, 10.0]) {
        *w = v.to_bits();
    }
    assert_eq!(p, want, "only the named fields differ");
    // A whole copy of the package changes nothing, nor does a file with one whole object.
    let one = one_object(DIALOG, 2).unwrap().unwrap();
    assert!(one.contains("id = 2") && !one.contains("id = 3"));
    assert_eq!(changed(&one, &below), (below.clone(), vec![]));
    assert_eq!(one_object(DIALOG, 9).unwrap(), None);
    assert_eq!(changed(DIALOG, &below), (below.clone(), vec![]));
    assert_eq!(changed(HEAD, &below), (below, vec![]));
}

#[test]
fn a_pack_hides_adds_and_replaces_elements_and_a_wrong_entry_is_left_out_alone() {
    let below = dialog().package;
    let src = format!(
        r#"{HEAD}
[[resource]]
name = "MY_PICTURE.tga"
kind = "texture"
[[object]]
id = 3
disabled = true
[object.text]
text = "Hallo"
[[object]]
id = 2
responses = [{{ message = "0xBDFD2DF9", disabled = true }}]
[[object.script]]
name = "HIDE"
disabled = true
[[object.script]]
name = "FADEIN"
length_ms = 100
[[object.script.track]]
param = 6
target_word = 0
length_ms = 100
keys = [{{ time_ms = 0, delta = [0, 0, 0, 0] }}]
[[object]]
id = 77
parent = 1
[[object]]
id = 1
op = "add"
[[object]]
id = 50
op = "add"
name = "Mine"
kind = "image"
resource = "my_picture.TGA"
parent = 1
[object.state]
color_bgra = [255, 255, 255, 255]
pivot = [0.0, 0.0, 0.0]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
size = [64.0, 64.0, 1.0]
uv = [0.0, 0.0, 1.0, 1.0]
"#
    );
    let (p, bad) = changed(&src, &below);
    // HIDE is what INIT of object 2 chains to, so that entry is refused as a whole.
    assert_eq!(bad, ["UI.8 object[id = 2].script[0].chain", "MRG.1 object[id = 77]", "MRG.2 object[id = 1]"]);
    assert!(p.objects[2].disabled && p.objects[2].text == "Hallo");
    assert_eq!(p.objects[1], below.objects[1]);
    let mine = p.objects.last().unwrap();
    assert_eq!((mine.guid, mine.resource, mine.parent, mine.attributes.len), (50, 3, Some(1), 21));
    let (p, bad) = changed(&src.replace("name = \"HIDE\"\ndisabled", "name = \"HIDE\"\nflags = 1\n#"), &below);
    assert_eq!(bad.len(), 2, "{bad:?}");
    let fade = &p.objects[1].scripts[2];
    assert_eq!((fade.length, fade.tracks.len(), fade.tracks[0].keys.len()), (100, 2, 1));
    assert_eq!(fade.tracks[1], below.objects[1].scripts[2].tracks[1]);
    assert!(p.objects[1].messages.is_empty());
}

#[test]
fn a_package_file_for_no_package_of_the_game_is_refused_and_a_new_one_is_added() {
    let r = merge::package(HEAD, "UI_DemoDialog", None).unwrap_err();
    assert_eq!(r.rule, Rule::Mrg1);
    let add = DIALOG.replacen("path =", "op = \"add\"\npath =", 1);
    assert_eq!(merge::package(&add, "UI_DemoDialog", None).unwrap(), Applied::Added(dialog().package));
    assert_eq!(merge::package(&add, "UI_DemoDialog", Some(&dialog().package)).unwrap_err().rule, Rule::Mrg2);
    assert_eq!(merge::package(HEAD, "UI_Other", Some(&dialog().package)).unwrap_err().rule, Rule::Ui1);
}

#[test]
fn a_pack_changes_one_glyph_of_a_font() {
    let below = FontDoc::parse(FONT_TEXT).unwrap().engine().unwrap();
    let src = "schema = \"ob.font/1.0\"\nname = \"demo_font\"\nline_height_px = 24\nglyph = [\n  { code = 0x41, advance_px = 20 },\n  { code = 0x42, advance_px = 20 },\n]\n";
    let Applied::Changed(f, bad) = merge::font(src, "DEMO_FONT", Some(&below)).unwrap() else { panic!() };
    assert_eq!(bad.len(), 1, "B is no glyph of the font");
    assert_eq!((f.line_height, f.glyphs[&0x41].advance, f.glyphs[&0x41].width), (24.0, 20.0, 12.0));
    assert_eq!(f.glyphs[&0x56], below.glyphs[&0x56]);
    let whole = merge::font(FONT_TEXT, "demo_font", Some(&below)).unwrap();
    assert_eq!(whole, Applied::Changed(below, vec![]));
}

// ---- the game's files -------------------------------------------------------------------------------------------

const MENU_FILES: &[&str] = &[
    FRONTB,
    GLOBALB_PACKED,
    GLOBALB,
    "GLOBAL/GLOBALA.BUN",
    "GLOBAL/InGameCommon.lzc",
    "GLOBAL/InGameCommon.bun",
    "GLOBAL/InGameRace.bun",
    "GLOBAL/InGameFreeRoam.bun",
    "GLOBAL/InGameDrag.bun",
    "GLOBAL/InGameDrift.bun",
    "GLOBAL/InGamePerformanceTuning.bun",
    "GLOBAL/HUD_CustomTextures_ALL.bin",
];

fn menu_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<String> = MENU_FILES.iter().map(|s| s.to_string()).collect();
    let mut l: Vec<String> = std::fs::read_dir(root.join("LANGUAGES"))
        .unwrap()
        .filter_map(|e| Some(format!("LANGUAGES/{}", e.ok()?.file_name().to_str()?)))
        .filter(|n| n.to_ascii_lowercase().ends_with(".bin"))
        .collect();
    l.sort();
    v.extend(l);
    v.into_iter().map(|f| (f.clone(), std::fs::read(ob_core::game_fs::path(root, &f)).unwrap())).collect()
}

/// Every menu package and every font of the game: the bytes are held by the model, the text gives the same bytes, and
/// the engine's own reader of the original gives the same package or font as the text.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_package_and_font_of_the_game_round_trips_and_loads_the_same() {
    use rayon::prelude::*;
    let root = testkit::install().expect("NFSU2_ROOT");
    let (mut packages, mut fonts) = (0, 0);
    for (file, bytes) in menu_files(&root) {
        let data = content(&bytes).unwrap();
        let mut found = Vec::new();
        walk(chunks(&data, 0), &mut |c| {
            if IDS.contains(&c.id) {
                found.push(c);
            }
        });
        found.par_iter().for_each(|c| {
            let text;
            if c.id == FONT {
                let f = FontDoc::from_bytes(c.body).unwrap_or_else(|| panic!("{file}: a font the model does not hold"));
                text = f.write();
                let back = FontDoc::parse(&text).unwrap_or_else(|r| panic!("{file} {}: {r}", f.name));
                assert!(back.encode().unwrap() == c.body, "{file} {}", f.name);
                assert_eq!(back.engine().unwrap(), fe_font::parse(c.body).unwrap(), "{file} {}", f.name);
                let below = back.engine().unwrap();
                assert_eq!(merge::font(&text, &f.name, Some(&below)).unwrap(), Applied::Changed(below, vec![]));
            } else {
                let b = feng::package_bytes(c).expect("a package unpacks");
                let engine = feng::parse(&b).unwrap();
                let p = Pkg::from_bytes(&b).unwrap_or_else(|| panic!("{file}: {} is not held by the model", engine.name));
                text = p.write();
                let back = Pkg::parse(&text).unwrap_or_else(|r| panic!("{file} {}: {r}", engine.name));
                assert!(back.encode().unwrap() == b, "{file} {}", engine.name);
                assert_eq!(back.package, engine, "{file} {}", engine.name);
                // As a pack's file, a whole copy changes nothing.
                let same = merge::package(&text, package::stem(&engine.name).unwrap(), Some(&engine)).unwrap();
                assert_eq!(same, Applied::Changed(engine, vec![]));
            }
            let quick = tree::fast(&text).expect("the fast reader takes the writers' text");
            assert!(plain(&quick) == plain(&tree::general(&text).unwrap()), "{file}");
        });
        fonts += found.iter().filter(|c| c.id == FONT).count();
        packages += found.iter().filter(|c| c.id != FONT).count();
    }
    println!("{packages} packages, {fonts} fonts");
    assert!(packages > 200 && fonts > 30);
}

/// Every menu file goes through its kind: all its packages and fonts are items, the file rebuilds exactly and both
/// models are equal; the packed copy of a plain file only points to it.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_menu_file_of_the_game_is_written() {
    let root = testkit::install().expect("NFSU2_ROOT");
    let files = menu_files(&root);
    let of = |keep: &dyn Fn(&str) -> bool| -> Vec<(&str, Vec<u8>)> {
        files.iter().filter(|(f, _)| keep(f)).map(|(f, b)| (f.as_str(), b.clone())).collect()
    };
    let globalb = |f: &str| f == GLOBALB || f == GLOBALB_PACKED;
    let sets: [(&'static dyn Kind, &str, Vec<(&str, Vec<u8>)>); 4] = [
        (&UI, "frontend", of(&|f| f == FRONTB)),
        (&UI, "global", of(&|f| f.starts_with("GLOBAL/") && !globalb(f))),
        (&UI, "text-english", of(&|f| f.starts_with("LANGUAGES/"))),
        (&TEXTURES_FRONTB, "frontend", of(&|f| f == FRONTB)),
    ];
    for (kind, unit, files) in sets {
        let (items, _) = testkit::kind_round(kind, unit, &files);
        let bytes: usize = items.0.values().map(|b| b.len()).sum();
        println!("{unit} {}: {} items, {} KB", kind.name(), items.0.len(), bytes / 1024);
        if kind.name() == "ui" {
            for (f, _) in &files {
                let x = items.0.get(&format!("{}/index.toml", dir_of(f))).unwrap_or_else(|| panic!("{f} is not written"));
                let x = Index::parse(std::str::from_utf8(x).unwrap()).unwrap();
                assert_eq!(x.same_as.is_some(), f.ends_with("InGameCommon.lzc"), "{f}");
            }
        }
    }
    let input = UnitInput {
        unit: "global",
        form: crate::graduate::Form::Original,
        files: files
            .iter()
            .filter(|f| globalb(&f.0))
            .map(|(p, b)| InputFile { path: p, bytes: Cow::Borrowed(b), original_size: b.len() as u64, sha256: [0; 32] })
            .collect(),
    };
    let own = UI_GLOBALB.files(&input);
    assert_eq!(own[GLOBALB_PACKED].index.same_as.as_deref(), Some(GLOBALB));
    assert_eq!(own[GLOBALB].parts.len(), 19);
}

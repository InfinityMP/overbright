//! UI art from mod packs: fonts read and layer in load order, a broken file falls back, textures are found in the
//! UI folders, and with nothing mounted nothing is read.

use super::*;

/// A minimal font chunk body: name, texture name, `FNTF` header and `glyphs` (code, advance) cells.
fn font_bytes(name: &str, texture: &str, line: i32, glyphs: &[(u16, i16)]) -> Vec<u8> {
    let mut b = vec![0u8; 0x200 + 0x50 + glyphs.len() * 16 + 8];
    b[..name.len()].copy_from_slice(name.as_bytes());
    b[0x100..0x100 + texture.len()].copy_from_slice(texture.as_bytes());
    let h = 0x200;
    b[h..h + 4].copy_from_slice(b"FNTF");
    b[h + 0x0A..h + 0x0C].copy_from_slice(&(glyphs.len() as u16).to_le_bytes());
    let table = 0x50u32;
    b[h + 0x14..h + 0x18].copy_from_slice(&table.to_le_bytes());
    let kern = (0x50 + glyphs.len() * 16) as u32;
    b[h + 0x18..h + 0x1C].copy_from_slice(&kern.to_le_bytes());
    b[h + 0x24..h + 0x28].copy_from_slice(&line.to_le_bytes());
    b[h + 0x40..h + 0x44].copy_from_slice(&(1.0f32 / 256.0).to_le_bytes());
    b[h + 0x44..h + 0x48].copy_from_slice(&(1.0f32 / 256.0).to_le_bytes());
    for (i, (code, adv)) in glyphs.iter().enumerate() {
        let g = h + table as usize + i * 16;
        b[g..g + 2].copy_from_slice(&code.to_le_bytes());
        b[g + 2] = 8;
        b[g + 3] = 12;
        b[g + 14..g + 16].copy_from_slice(&adv.to_le_bytes());
    }
    b
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-uiart-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn png(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255])).save(path).unwrap();
}

#[test]
fn nothing_mounted_reads_nothing() {
    let _l = super::super::test_lock();
    mount(&[]);
    assert!(texture_dirs().is_empty());
    let mut fonts = HashMap::new();
    apply_fonts(&mut fonts, "English");
    assert!(fonts.is_empty());
}

#[test]
fn fonts_layer_in_load_order_and_a_broken_one_falls_back() {
    let _l = super::super::test_lock();
    let weak = scratch("weak");
    let strong = scratch("strong");
    put(&weak, "frontend/ui/fonts/TESTFONT.bin", &font_bytes("TESTFONT", "TESTFONT", 20, &[(65, 5)]));
    put(&weak, "frontend/ui/fonts/OTHER.bin", &font_bytes("OTHER", "OTHER", 14, &[(66, 6)]));
    put(&strong, "frontend/ui/fonts/TESTFONT.bin", &font_bytes("TESTFONT", "TESTFONT", 30, &[(65, 9)]));
    put(&strong, "frontend/ui/fonts/OTHER.bin", b"not a font");
    mount(&[("weak".into(), weak), ("strong".into(), strong)]);
    let mut fonts = HashMap::new();
    apply_fonts(&mut fonts, "English");
    let t = &fonts[&bin_hash("TESTFONT")];
    assert_eq!(t.line_height, 30.0, "the stronger pack wins");
    assert_eq!(t.glyphs[&65].advance, 9.0);
    assert_eq!(fonts[&bin_hash("OTHER")].line_height, 14.0, "the broken file leaves the weaker pack's font");
    mount(&[]);
}

#[test]
fn texture_folders_come_strongest_first() {
    let _l = super::super::test_lock();
    let a = scratch("ta");
    let b = scratch("tb");
    png(&a.join("frontend/textures/images/HUD_X.png"));
    png(&b.join("global/textures/images/ui/0x0000ABCD.png"));
    mount(&[("a".into(), a.clone()), ("b".into(), b.clone())]);
    assert_eq!(texture_dirs(), vec![b.join(GLOBAL_IMAGES), a.join(FRONTEND_IMAGES)]);
    mount(&[]);
}

#[test]
fn stems_name_hashes_or_names() {
    assert_eq!(stem_hash("0x0000ABCD"), 0xABCD);
    assert_eq!(stem_hash("0000abcd"), 0xABCD);
    assert_eq!(stem_hash("hud_x"), upper_hash("HUD_X"));
}

#[test]
fn a_bad_font_names_its_reason() {
    let d = scratch("bad");
    put(&d, "a.bin", &font_bytes("A", "A", 0, &[(65, 5)]));
    assert!(read_font(&d.join("a.bin"), None).unwrap_err().contains("line height"));
    put(&d, "b.bin", &font_bytes("B", "B", 12, &[]));
    assert_eq!(read_font(&d.join("b.bin"), None).unwrap_err(), "no glyphs");
    assert!(read_font(&d.join("none.bin"), None).is_err());
}

#[test]
fn a_broken_texture_falls_back_to_the_weaker_pack_and_the_original() {
    use crate::render::enh::assets::texture_pack::{Domain, load_first, roots};
    let _l = super::super::test_lock();
    let weak = scratch("fw");
    let strong = scratch("fs");
    png(&weak.join("frontend/textures/images/HUD_X.png"));
    put(&strong, "frontend/textures/images/HUD_X.png", b"not a png");
    put(&strong, "frontend/textures/images/HUD_Y.png", b"not a png");
    mount(&[("weak".into(), weak.clone()), ("strong".into(), strong.clone())]);
    let r = roots(Domain::Ui);
    assert_eq!(r, vec![strong.join(FRONTEND_IMAGES), weak.join(FRONTEND_IMAGES)]);
    let (from, rep) = load_first(&r, upper_hash("HUD_X"), "HUD_X", 4096).expect("the weaker pack's file");
    assert_eq!(from, &weak.join(FRONTEND_IMAGES));
    assert_eq!((rep.width, rep.height), (4, 4));
    assert!(load_first(&r, upper_hash("HUD_Y"), "HUD_Y", 4096).is_none(), "nothing readable: the original is drawn");
    mount(&[]);
    assert!(roots(Domain::Ui).is_empty(), "no pack: the native path");
}

#[test]
fn a_languages_own_fonts_are_found_by_its_lower_case_key_and_only_for_it() {
    let _l = super::super::test_lock();
    let p = scratch("lang-fonts");
    put(&p, "text/klingon/fonts/PIQAD.bin", &font_bytes("PIQAD", "PIQAD", 22, &[(65, 7)]));
    mount(&[("p".into(), p)]);
    let mut own = HashMap::new();
    apply_fonts(&mut own, "Klingon");
    assert_eq!(own[&bin_hash("PIQAD")].line_height, 22.0);
    let mut other = HashMap::new();
    apply_fonts(&mut other, "German");
    assert!(other.is_empty(), "another language does not get it");
    mount(&[]);
}

const DIALOG: &str = include_str!("../../../../../docs/modding/asset-format/examples/ui/frontend/ui/packages/UI_DemoDialog.toml");

fn packages() -> FxHashMap<String, Package> {
    let Applied::Added(p) = merge::package(&DIALOG.replacen("path =", "op = \"add\"\npath =", 1), "UI_DemoDialog", None).unwrap() else {
        panic!("a new package")
    };
    [("UI_DemoDialog".to_string(), p)].into_iter().collect()
}

/// Two packs change the same package: both count, the stronger one where they meet; a file that does not read leaves
/// what is below it, and no pack leaves the packages alone.
#[test]
fn package_files_layer_in_load_order() {
    let _l = super::super::test_lock();
    mount(&[]);
    let native = packages();
    let mut p = packages();
    apply_packages(&mut p);
    assert_eq!(p, native);
    let head = "schema = \"ob.fe-package/1.1\"\nname = \"UI_DemoDialog.fng\"\n";
    let (weak, strong, broken) = (scratch("pw"), scratch("ps"), scratch("pb"));
    put(&weak, "frontend/ui/packages/UI_DemoDialog.toml", format!("{head}[[object]]\nid = 3\n[object.text]\ntext = \"weak\"\nwrap_width = 100\n").as_bytes());
    put(&strong, "frontend/ui/packages/ui_demodialog.toml", format!("{head}[[object]]\nid = 3\n[object.text]\ntext = \"strong\"\n").as_bytes());
    put(&strong, "frontend/ui/packages/NOT_THERE.toml", head.replace("UI_DemoDialog", "NOT_THERE").as_bytes());
    put(&broken, "frontend/ui/packages/UI_DemoDialog.toml", b"not toml [");
    mount(&[("weak".into(), weak), ("strong".into(), strong.clone()), ("broken".into(), broken)]);
    apply_packages(&mut p);
    assert_eq!(p.len(), 1, "a change of a package the game does not have adds nothing");
    let o = &p["UI_DemoDialog"].objects[2];
    assert_eq!((o.text.as_str(), o.max_width), ("strong", 100));
    assert_eq!(p["UI_DemoDialog"].objects[..2], native["UI_DemoDialog"].objects[..2]);
    mount(&[]);
    assert_eq!(counts(&strong, "English"), (0, 0, 2));
}

/// An open font file changes the font of the same pack's binary file and the one below.
#[test]
fn an_open_font_file_changes_single_glyphs() {
    let _l = super::super::test_lock();
    let d = scratch("openfont");
    put(&d, "frontend/ui/fonts/TESTFONT.bin", &font_bytes("TESTFONT", "TESTFONT", 20, &[(65, 5), (66, 6)]));
    put(&d, "frontend/ui/fonts/TESTFONT.toml", b"schema = \"ob.font/1.0\"\nname = \"TESTFONT\"\nglyph = [{ code = 65, advance_px = 11 }]\n");
    mount(&[("d".into(), d)]);
    let mut fonts = HashMap::new();
    apply_fonts(&mut fonts, "English");
    let f = &fonts[&bin_hash("TESTFONT")];
    assert_eq!((f.glyphs[&65].advance, f.glyphs[&66].advance, f.line_height), (11.0, 6.0, 20.0));
    mount(&[]);
}

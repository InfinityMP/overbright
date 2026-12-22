//! The HUD workspace: its rows and keys, its layout at every size of the matrix, and its edits as steps of the mod's
//! history, on the real game's HUD (needs the player's game files) and without the game.

use std::path::PathBuf;

use ob_assets::frontend::assets::Assets;
use ob_menus::frontend::hud::preview::MODES;
use ob_studio::hud::Edit;

use super::Studio;
use super::hud::{Act, FIELDS, Field, Page, SIZES, Source};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;

fn dir(tag: &str) -> PathBuf {
    let d = ob_testkit::temp_dir(format!("ob-studio-hud-{tag}-{}", std::process::id())).join("m");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(ob_map::tools::map::store::FILE), "overbright-map 1\nname = M\n").unwrap();
    d
}

fn ready() -> (Page, PathBuf) {
    let root = crate::testkit::game_root();
    let a = Assets::load(&root).unwrap();
    (Page::with_assets(a), root)
}

fn draw(p: &mut Page, ctx: &egui::Context, size: (u32, u32), sc: f32, inner: egui::Rect, root: &std::path::Path, text: Option<&str>) {
    for _ in 0..3 {
        let mut out = ctx.run_ui(raw_input(size, sc, 1, vec![]), |ui| {
            p.draw(ui, inner, true, Some(Source { game: Some(root), dir: None, text }));
        });
        out.textures_delta.clear();
    }
}

#[test]
fn without_the_game_it_says_so_and_without_a_mod_it_says_that() {
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let mut p = Page::new();
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    draw(&mut p, &ctx, (1280, 800), 1.0, inner, std::path::Path::new("."), None);
    let mut out = ctx.run_ui(raw_input((1280, 800), 1.0, 2, vec![]), |ui| {
        assert!(p.draw(ui, inner, false, None).is_none());
        assert!(p.draw(ui, inner, false, Some(Source { game: None, dir: None, text: None })).is_none());
    });
    out.textures_delta.clear();
    assert!(p.last.rows.is_empty() && p.last.preview.is_none());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn keys_walk_the_rows_then_the_fields_and_every_edit_is_an_act() {
    let (mut p, root) = ready();
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
    draw(&mut p, &ctx, (1280, 800), 1.0, inner, &root, None);
    assert!(p.parts().len() >= 3);
    // Mode and size cycle with ← →.
    assert_eq!((p.mode, p.size), (0, 4));
    assert!(p.change(1, false).is_none());
    assert!(p.step_focus(1) && p.change(-1, false).is_none());
    assert_eq!((p.mode, p.size), (1, 3), "← → on the mode row changed the mode, on the size row the size");
    assert!(p.step_focus(1));
    assert_eq!(p.activate(), Some(Act::Start), "row 3 is Start from the native layout");
    // An element: select, open its fields, change each.
    assert!(p.step_focus(1) && p.selected.is_some());
    let g = p.selected.unwrap();
    assert!(p.activate().is_none() && p.inside);
    let part = p.selected_part().unwrap().clone();
    let mut want = |f: Field, d: i32, big: bool, e: Edit| {
        p.field = FIELDS.iter().position(|x| *x == f).unwrap();
        p.layout = Default::default();
        assert_eq!(p.change(d, big), Some(Act::Edit { package: part.package.clone(), guid: g, edit: e }), "{f:?}");
    };
    want(Field::X, 1, false, Edit::Dx(1.0));
    want(Field::X, -1, true, Edit::Dx(-10.0));
    want(Field::Y, 1, true, Edit::Dy(10.0));
    want(Field::Size, 1, false, Edit::Scale(1.05));
    want(Field::Shown, 1, false, Edit::Hidden(true));
    want(Field::Anchor, 1, false, Edit::Anchor(Some((-1, -1))));
    want(Field::Anchor, -1, false, Edit::Anchor(Some((1, 1))));
    want(Field::Reset, 1, false, Edit::Reset);
    assert!(p.back() && !p.inside && !p.back());
    assert_eq!(MODES.len(), 4);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn it_draws_inside_its_slab_at_each_size() {
    let (mut p0, root) = ready();
    let text = {
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
        draw(&mut p0, &ctx, (1280, 800), 1.0, inner, &root, None);
        let first = p0.parts()[0].clone();
        let mut l = ob_assets::hud_layout::HudLayout::default();
        ob_studio::hud::apply(&mut l, &first.package, first.guid, Edit::Anchor(Some((1, 1))));
        l.write()
    };
    let mut drawn = 0;
    let report = ob_testkit::matrix::run("hud", &ob_testkit::matrix::STANDARD, &super::matrix::INPUTS, |size, input| {
        if super::matrix::too_small(size) {
            return vec![];
        }
        drawn += 1;
        let sc = super::matrix::scale_of(size);
        let (lw, lh) = (size.w as f32 / sc, size.h as f32 / sc);
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let mut p = Page::with_assets(Assets::load(&root).unwrap());
        let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(lw - 100.0, lh - 150.0));
        let keys = input != ob_look::legends::InputKind::Mouse;
        for _ in 0..3 {
            let mut out = ctx.run_ui(raw_input((size.w, size.h), sc, 1, vec![]), |ui| {
                p.draw(ui, inner, keys, Some(Source { game: Some(&root), dir: None, text: Some(&text) }));
            });
            out.textures_delta.clear();
        }
        let dr = &p.last;
        let inside = inner.expand(1.0);
        let mut bad = vec![];
        for r in dr.rows.iter().chain(dr.preview.iter()).chain(&dr.thumbs) {
            if !inside.contains_rect(*r) {
                bad.push(format!("{r:?} outside {inner:?}"));
            }
        }
        let Some(pv) = dr.preview else { return vec!["no picture".into()] };
        if dr.thumbs.len() != SIZES.len() || dr.rows.len() < 3 {
            bad.push("the matrix or the rows are missing".into());
        }
        if dr.thumbs.iter().any(|t| t.intersects(pv)) {
            bad.push("a small screen meets the big one".into());
        }
        if dr.rows.iter().any(|r| r.intersects(pv)) {
            bad.push("a row meets the picture".into());
        }
        if dr.boxes.is_empty() {
            bad.push("no element drawn".into());
        }
        bad
    });
    report.finish("hud");
    assert!(drawn >= 12, "{drawn}");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_edit_is_one_step_that_writes_the_layout_and_the_page_shows_it() {
    let d = dir("edit");
    let maps = d.parent().unwrap().to_path_buf();
    let mut s = Studio::new(maps.clone(), Some("m"));
    s.game = Some(Some(crate::testkit::game_root()));
    s.nav.workspace = Workspace::Hud;
    for _ in 0..40 {
        frames(&mut s, (1280, 800), 1.0, 2);
        if !s.hud.parts().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert!(!s.hud.parts().is_empty(), "the game's HUD was read");
    let part = s.hud.parts()[0].clone();
    s.hud_act(Act::Edit { package: part.package.clone(), guid: part.guid, edit: Edit::Anchor(Some((-1, 1))) });
    let file = std::fs::read_to_string(d.join(ob_studio::hud::FILE)).unwrap();
    assert!(file.contains("anchor = \"bottom-left\""), "{file}");
    frames(&mut s, (1280, 800), 1.0, 2);
    assert_eq!(s.hud.parts().iter().find(|q| q.guid == part.guid).unwrap().place, (-1, 1));
    // Start refuses over a layout; Reset takes the last entry and the file with it.
    s.hud_act(Act::Start);
    assert!(std::fs::read_to_string(d.join(ob_studio::hud::FILE)).unwrap().lines().count() < 10);
    s.hud_act(Act::Edit { package: part.package, guid: part.guid, edit: Edit::Reset });
    assert!(!d.join(ob_studio::hud::FILE).exists());
    let _ = std::fs::remove_dir_all(&maps);
}

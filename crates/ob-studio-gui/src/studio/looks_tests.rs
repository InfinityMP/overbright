//! The Looks page: its rows, the paint program's hand-off (with a stand-in program, never a real one) and layout, on a
//! small synthetic region (no game files).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};
use ob_studio::looks::window::Opener;
use ob_studio::looks::{Domain, Entry, Looks, Origin, TextureId};

use super::Studio;
use super::looks::{self, Act, Button, Page, Source, halves, split_at};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use ob_assets::world::World;

fn region() -> World {
    let mut w = World::flat(100.0);
    for k in 0..3u32 {
        w.textures.insert(
            10 + k,
            Texture {
                name: format!("TEX_{k}"),
                hash: 10 + k,
                width: 4,
                height: 4,
                format: PixelFormat::Rgba8,
                mip_count: 1,
                data: vec![200u8; 64].into(),
                palette: vec![],
                alpha_test: false,
                blend: Blend::None,
                rendering_order: 0,
                late_buckets: false,
                scroll: Scroll::default(),
            },
        );
    }
    w
}

fn id(h: u32) -> TextureId {
    TextureId::new(Domain::World, h)
}

fn looks_text(origin: Origin) -> String {
    let mut l = Looks::default();
    l.entries.insert(
        id(11),
        Entry { id: id(11), name: "TEX_1".into(), origin, image: "0123456789abcdef".into(), width: 4, height: 4 },
    );
    l.write()
}

#[derive(Default, Clone)]
struct Rec(Arc<Mutex<Vec<PathBuf>>>);

impl Opener for Rec {
    fn open(&self, p: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(p.to_path_buf());
        Ok(())
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-looks-{tag}-{}", std::process::id())).join("m");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(ob_map::tools::map::store::FILE), "overbright-map 1\nname = M\n").unwrap();
    d
}

fn src<'a>(w: &'a World, d: &'a Path, e: &'a Path, text: Option<&'a str>) -> Source<'a> {
    Source { region: "L4RA", world: w, cars: None, mod_props: 0, dir: d, edir: e, looks_text: text }
}

#[test]
fn rows_are_the_painted_textures_then_the_search_and_say_where_they_are_from() {
    let w = region();
    let d = dir("rows");
    let e = d.join(".editor");
    let text = looks_text(Origin::Game);
    let mut p = Page::new();
    p.ensure(&src(&w, &d, &e, Some(&text)));
    assert_eq!(p.rows().len(), 1, "no search: only what the mod paints");
    assert_eq!(p.rows()[0].painted, Some(Origin::Game));
    p.query = "tex".into();
    p.ensure(&src(&w, &d, &e, Some(&text)));
    let names: Vec<_> = p.rows().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["TEX_1", "TEX_0", "TEX_2"], "the painted one once, first");
    assert_eq!(p.rows()[1].used, super::words::NOT_USED_HERE);
    p.query = "0x0000000C".into();
    p.ensure(&src(&w, &d, &e, Some(&text)));
    assert_eq!(p.rows().len(), 1);
    assert_eq!(p.rows()[0].id, id(12));
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn keys_and_pad_reach_the_three_buttons() {
    let w = region();
    let d = dir("keys");
    let e = d.join(".editor");
    let mut p = Page::new();
    p.query = "tex".into();
    p.ensure(&src(&w, &d, &e, None));
    assert_eq!(p.activate(), Some(Act::Open { id: id(10), blank: false }));
    assert!(p.step_focus(1));
    assert_eq!(p.blank_act(), Some(Act::Open { id: id(11), blank: true }));
    assert_eq!(p.pick_act(), Some(Act::Pick));
    p.step_button(1);
    assert_eq!(p.button, Button::Blank);
    assert_eq!(p.activate(), Some(Act::Open { id: id(11), blank: true }));
    p.step_button(1);
    assert_eq!(p.activate(), Some(Act::Pick));
    p.select(12);
    p.ensure(&src(&w, &d, &e, None));
    assert_eq!(p.focused().map(|r| r.id), Some(id(12)), "a picked texture is the focused row");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn opening_uses_the_stand_in_program_and_shows_watching() {
    let w = region();
    let d = dir("open");
    let e = d.join(".editor");
    let rec = Rec::default();
    let mut p = Page::new();
    p.opener = Box::new(rec.clone());
    p.ensure(&src(&w, &d, &e, None));
    p.open(&src(&w, &d, &e, None), id(10), false).unwrap();
    let opened = rec.0.lock().unwrap().clone();
    assert_eq!(opened, [d.join("work/looks/world/TEX_0.png")]);
    assert!(opened[0].is_file());
    assert!(p.watch_state().is_some_and(|s| s.running));
    assert!(p.note.as_deref().is_some_and(|n| n.contains("TEX_0")));
    // A texture the game does not have is said.
    assert!(p.open(&src(&w, &d, &e, None), id(99), false).is_err());
    assert!(p.open(&src(&w, &d, &e, None), TextureId::new(Domain::Car, 10), false).is_err());
    drop(p);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn ctrl_6_opens_looks_and_it_draws_without_a_mod() {
    let d = dir("ctrl6");
    let mut s = Studio::new(d.parent().unwrap().to_path_buf(), Some("m"));
    frames(&mut s, (1280, 800), 1.0, 1);
    let key = egui::Event::Key {
        key: egui::Key::Num6,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl: true, command: true, ..Default::default() },
    };
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key]));
    assert_eq!(s.nav.workspace, Workspace::Looks);
    assert_eq!(s.address().to_string(), "ob://m/@looks");
    let (_, l) = frames(&mut s, (960, 600), 1.0, 2);
    assert!(l.problems().is_empty(), "{:?}", l.problems());
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn it_draws_inside_its_slab_at_each_size() {
    let w = region();
    let d = dir("matrix");
    let e = d.join(".editor");
    let text = looks_text(Origin::Game);
    let mut drawn = 0;
    let report = ob_testkit::matrix::run("looks", &ob_testkit::matrix::STANDARD, &super::matrix::INPUTS, |size, input| {
        if super::matrix::too_small(size) {
            return vec![];
        }
        drawn += 1;
        let sc = super::matrix::scale_of(size);
        let (lw, lh) = (size.w as f32 / sc, size.h as f32 / sc);
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let mut p = Page::new();
        p.query = "tex".into();
        p.opener = Box::new(Rec::default());
        p.side_by_side = drawn % 2 == 0;
        p.swapped = drawn % 3 == 0;
        let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(lw - 100.0, lh - 150.0));
        let keys = input != ob_look::legends::InputKind::Mouse;
        for _ in 0..3 {
            let mut out = ctx.run_ui(raw_input((size.w, size.h), sc, 1, vec![]), |ui| {
                p.draw(ui, inner, keys, true, Some(src(&w, &d, &e, Some(&text))));
            });
            out.textures_delta.clear();
        }
        let dr = &p.last;
        let inside = inner.expand(1.0);
        let mut bad = vec![];
        for r in dr.rows.iter().chain(dr.viewer.iter()).chain(&dr.buttons).chain(dr.search.iter()).chain(dr.strip.iter()).chain(&dr.pictures) {
            if !inside.contains_rect(*r) {
                bad.push(format!("{r:?} outside {inner:?}"));
            }
        }
        if dr.rows.is_empty() || dr.viewer.is_none() || dr.buttons.len() != 3 {
            bad.push("no rows, no viewer or not three buttons".into());
        }
        let v = dr.viewer.unwrap_or(egui::Rect::NOTHING);
        for r in &dr.switches {
            if !v.expand(1.0).contains_rect(*r) {
                bad.push(format!("a switch {r:?} leaves the viewer"));
            }
        }
        match (&dr.slider, p.side_by_side) {
            (Some(sl), false) => {
                if !sl.frame.contains(egui::pos2(sl.divider_x, sl.frame.center().y)) {
                    bad.push("the divider is off the picture".into());
                }
            }
            (None, true) => {}
            _ => bad.push("the layout does not match the choice".into()),
        }
        if dr.rows.iter().any(|r| r.intersects(v)) {
            bad.push("a row overlaps the viewer".into());
        }
        if dr.buttons.iter().any(|b| !v.expand(1.0).contains_rect(*b)) {
            bad.push("a button leaves the viewer".into());
        }
        if dr.strip.is_some_and(|s| dr.rows.iter().any(|r| r.intersects(s)) || v.intersects(s)) {
            bad.push("the strip meets a row or the viewer".into());
        }
        bad
    });
    report.finish("looks");
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn the_browsers_open_in_looks_goes_to_looks_for_a_texture_the_mod_does_not_paint() {
    let d = dir("fromb");
    let mut s = Studio::new(d.parent().unwrap().to_path_buf(), Some("m"));
    frames(&mut s, (1280, 800), 1.0, 1);
    s.browser_act(super::browser::Act::OpenTexture { hash: 0x1A2B, name: "ROAD".into() });
    assert_eq!(s.nav.workspace, Workspace::Looks);
    assert_eq!(s.looks.query, "0x00001A2B");
    assert!(s.verdict.is_none(), "no command-line hint: {:?}", s.verdict);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn a_click_on_a_surface_names_its_texture() {
    use ob_formats::formats::solid::{Material, Solid, Vertex};
    let mut w = region();
    let v = |x: f32, y: f32| Vertex { position: [x, y, 0.0], color: [255; 4], uv: [0.0; 2] };
    w.solids.push(Solid {
        name: "ROAD".into(),
        hash: 1,
        bbox_min: [-50.0, -50.0, 0.0],
        bbox_max: [50.0, 50.0, 0.0],
        textures: vec![11],
        vertices: vec![v(-50.0, -50.0), v(50.0, -50.0), v(50.0, 50.0)],
        normals: vec![],
        light_materials: vec![],
        indices: vec![0, 1, 2],
        materials: vec![Material { texture_slot: 0, light_material: 0xFF, first_index: 0, index_count: 3, flags: 0 }],
        mesh_flags: 0,
        markers: vec![],
        light_markers: vec![],
    });
    w.placements.push(ob_assets::world::Placement {
        solid: w.solids.len() - 1,
        low_solid: None,
        mid_solid: None,
        transform: glam::Mat4::IDENTITY,
        section: 1,
        flags: 0,
        cull_radius: 100.0,
    });
    // A big piece (over the prop pick's size limit) is still picked: down onto the triangle.
    let p = crate::editor::viewport::pick_texture(&w, glam::Vec3::new(20.0, -10.0, 8.0), -glam::Vec3::Z, &|_| false).unwrap();
    assert_eq!((p.hash, p.name.as_str()), (11, "TEX_1"));
    assert!((p.distance - 8.0).abs() < 1e-3);
    // Beside the triangle, or hidden by the view: nothing.
    assert!(crate::editor::viewport::pick_texture(&w, glam::Vec3::new(-20.0, 30.0, 8.0), -glam::Vec3::Z, &|_| false).is_none());
    assert!(crate::editor::viewport::pick_texture(&w, glam::Vec3::new(20.0, -10.0, 8.0), -glam::Vec3::Z, &|_| true).is_none());
}

/// A region with a 4x4 flat texture, a non-square 8x2 one with a mip chain, and the mod's pictures for both.
fn slider_world() -> World {
    let mut w = region();
    let mut data = vec![200u8; 8 * 2 * 4];
    data.extend(vec![50u8; (4 + 2 + 1) * 4]); // the mips: 4x1, 2x1, 1x1
    let mut t = w.textures[&10].clone();
    t.hash = 20;
    t.name = "WIDE".into();
    t.width = 8;
    t.height = 2;
    t.mip_count = 4;
    t.data = data.into();
    w.textures.insert(20, t);
    w
}

fn paint_png(e: &Path, image: &str, w: u32, h: u32, rgba: [u8; 4]) {
    let png = ob_studio::looks::encode_png(w, h, &rgba.repeat((w * h) as usize)).unwrap();
    let p = ob_studio::looks::work::store_path(e, image);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, png).unwrap();
}

fn looks_of(hash: u32, w: u32, h: u32) -> String {
    let mut l = Looks::default();
    l.entries.insert(id(hash), Entry { id: id(hash), name: "T".into(), origin: Origin::Game, image: "feedfacefeedface".into(), width: w, height: h });
    l.write()
}

/// Draw the page `n` times at `size`, with the pointer events on the first of them; the last output, and every
/// texture upload seen on the way (id -> first pixel).
fn run(p: &mut Page, w: &World, d: &Path, e: &Path, text: &str, size: (f32, f32), events: Vec<egui::Event>) -> (egui::FullOutput, std::collections::HashMap<egui::TextureId, [u8; 4]>) {
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(size.0 - 100.0, size.1 - 150.0));
    let mut seen = std::collections::HashMap::new();
    let mut last = egui::FullOutput::default();
    for i in 0..4 {
        let mut raw = raw_input((size.0 as u32, size.1 as u32), 1.0, i, vec![]);
        if i == 2 {
            raw.events = events.clone();
        }
        last = ctx.run_ui(raw, |ui| {
            p.draw(ui, inner, true, false, Some(src(w, d, e, Some(text))));
        });
        // Take the uploads (egui complains in debug builds about a dropped, unapplied delta).
        let mut delta = std::mem::take(&mut last.textures_delta);
        for (tid, deltas) in &delta.set {
            for delta in deltas {
                if let egui::ImageData::Color(img) = &delta.image {
                    seen.insert(*tid, img.pixels[0].to_array());
                }
            }
        }
        delta.clear();
    }
    (last, seen)
}

#[test]
fn the_divider_moves_by_keys_pad_and_stick_and_stays_inside() {
    let mut p = Page::new();
    assert_eq!(p.split, 0.5);
    assert!(p.nudge(looks::STEP));
    assert!((p.split - 0.55).abs() < 1e-6);
    assert!(p.nudge(-looks::BIG_STEP));
    assert!((p.split - 0.30).abs() < 1e-6);
    p.to_end(true);
    assert_eq!(p.split, 1.0);
    assert!(!p.nudge(looks::STEP), "at the end it does not move");
    p.to_end(false);
    assert_eq!(p.split, 0.0);
    assert!(!p.nudge(-looks::STEP));
    // The stick: a resting stick (drift) does nothing, a pushed one moves the divider its way.
    assert!(!p.stick(0.2));
    assert!(p.stick(1.0) && p.split > 0.0);
    let before = p.split;
    assert!(p.stick(-1.0) && p.split < before);
    p.swap_sides();
    assert!(p.swapped);
    p.toggle_layout();
    assert!(p.side_by_side);
}

#[test]
fn the_shell_sends_keys_and_pad_to_the_divider() {
    let d = dir("shellkeys");
    let mut s = Studio::new(d.parent().unwrap().to_path_buf(), Some("m"));
    frames(&mut s, (1280, 800), 1.0, 1);
    s.nav.workspace = Workspace::Looks;
    frames(&mut s, (1280, 800), 1.0, 2);
    let key = |k: egui::Key, ctrl: bool, shift: bool| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, shift, ..Default::default() },
    };
    let press = |s: &mut Studio, e: egui::Event| {
        s.frame(raw_input((1280, 800), 1.0, 0, vec![e]));
    };
    press(&mut s, key(egui::Key::ArrowRight, false, false));
    assert!((s.looks.split - 0.55).abs() < 1e-6, "{}", s.looks.split);
    press(&mut s, key(egui::Key::ArrowLeft, false, true));
    assert!((s.looks.split - 0.30).abs() < 1e-6, "{}", s.looks.split);
    press(&mut s, key(egui::Key::End, false, false));
    assert_eq!(s.looks.split, 1.0);
    press(&mut s, key(egui::Key::Home, false, false));
    assert_eq!(s.looks.split, 0.0);
    press(&mut s, key(egui::Key::R, true, false));
    assert!(s.looks.swapped);
    press(&mut s, key(egui::Key::T, true, false));
    assert!(s.looks.side_by_side);
    // With words in the search field the plain arrows are the field's; Ctrl+arrow still moves the divider.
    s.looks.query = "road".into();
    s.looks.split = 0.5;
    press(&mut s, key(egui::Key::ArrowRight, false, false));
    assert_eq!(s.looks.split, 0.5);
    press(&mut s, key(egui::Key::ArrowRight, true, false));
    assert!((s.looks.split - 0.55).abs() < 1e-6, "{}", s.looks.split);
    // The pad: the D-pad moves it, X chooses the button, the stick follows.
    let k = ob_look::legends::InputKind::Xbox;
    s.looks.query.clear();
    s.looks.split = 0.5;
    s.pad(super::nav::Pad::Right, k);
    assert!((s.looks.split - 0.55).abs() < 1e-6);
    s.pad(super::nav::Pad::Left, k);
    s.pad(super::nav::Pad::Left, k);
    assert!((s.looks.split - 0.45).abs() < 1e-6);
    s.pad(super::nav::Pad::X, k);
    assert_eq!(s.looks.button, Button::Blank);
    assert!(s.stick(1.0, k) && s.looks.split > 0.45);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn the_mouse_drags_the_divider_and_a_press_puts_it_there() {
    let w = slider_world();
    let d = dir("mouse");
    let e = d.join(".editor");
    paint_png(&e, "feedfacefeedface", 4, 4, [255, 0, 0, 255]);
    let text = looks_of(10, 4, 4);
    let mut p = Page::new();
    let (out, _) = run(&mut p, &w, &d, &e, &text, (1280.0, 800.0), vec![]);
    let _ = out;
    let fr = p.last.slider.as_ref().expect("the divider view").frame;
    assert_eq!(p.split, 0.5);
    // A press a quarter in, then the drag to three quarters.
    let at = |f: f32| egui::pos2(fr.left() + fr.width() * f, fr.center().y);
    let down = |pos| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(1180.0, 650.0));
    let mut frame = |i: usize, events: Vec<egui::Event>, p: &mut Page| {
        let mut raw = raw_input((1280, 800), 1.0, i, vec![]);
        raw.events = events;
        let mut out = ctx.run_ui(raw, |ui| {
            p.draw(ui, inner, true, false, Some(src(&w, &d, &e, Some(&text))));
        })
        .textures_delta
        .clear();
    };
    for i in 0..3 {
        frame(i, vec![], &mut p);
    }
    frame(3, vec![egui::Event::PointerMoved(at(0.25)), down(at(0.25))], &mut p);
    frame(4, vec![], &mut p);
    assert!((p.split - 0.25).abs() < 0.02, "a press puts the divider there: {}", p.split);
    frame(5, vec![egui::Event::PointerMoved(at(0.75))], &mut p);
    frame(6, vec![], &mut p);
    assert!((p.split - 0.75).abs() < 0.02, "a drag moves it: {}", p.split);
    frame(7, vec![egui::Event::PointerButton { pos: at(0.75), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }, egui::Event::PointerMoved(at(0.1))], &mut p);
    frame(8, vec![], &mut p);
    assert!((p.split - 0.75).abs() < 0.02, "after the release it stays: {}", p.split);
    // The pure maps.
    assert_eq!(split_at(fr, fr.left() - 50.0), 0.0);
    assert_eq!(split_at(fr, fr.right() + 50.0), 1.0);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn each_half_shows_its_own_image_cut_from_the_same_rectangle() {
    let pic = egui::Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(110.0, 70.0));
    let [l, r] = halves(pic, 0.3);
    let (lr, luv) = l.unwrap();
    let (rr, ruv) = r.unwrap();
    assert_eq!((lr.left(), lr.right(), rr.left(), rr.right()), (10.0, 40.0, 40.0, 110.0));
    assert_eq!((luv.left(), luv.right(), ruv.left(), ruv.right()), (0.0, 0.3, 0.3, 1.0));
    assert!(lr.top() == rr.top() && lr.bottom() == rr.bottom() && luv.top() == ruv.top() && luv.bottom() == ruv.bottom());
    // Pixel scale: screen width per image width is the same on both sides.
    assert!(((lr.width() / luv.width()) - (rr.width() / ruv.width())).abs() < 1e-3);
    assert!(halves(pic, 0.0)[0].is_none() && halves(pic, 0.0)[1].is_some());
    assert!(halves(pic, 1.0)[1].is_none() && halves(pic, 1.0)[0].is_some());

    // On the screen: the original's texture on the left of the divider, the mod's on the right, and their pixels.
    let w = slider_world();
    let d = dir("halves");
    let e = d.join(".editor");
    paint_png(&e, "feedfacefeedface", 4, 4, [255, 0, 0, 255]);
    let text = looks_of(10, 4, 4);
    for swapped in [false, true] {
        let mut p = Page::new();
        p.split = 0.3;
        p.swapped = swapped;
        let (out, seen) = run(&mut p, &w, &d, &e, &text, (1280.0, 800.0), vec![]);
        let sl = p.last.slider.clone().unwrap();
        let (o, m) = (sl.original.unwrap(), sl.mine.unwrap());
        assert_ne!(o, m);
        assert_eq!(seen[&o], [157, 157, 157, 200], "the original's pixels are the game's (premultiplied, as for every picture)");
        assert_eq!(seen[&m], [255, 0, 0, 255], "the mod's pixels are the mod's picture");
        assert_eq!(sl.left, Some(if swapped { m } else { o }));
        assert_eq!(sl.right, Some(if swapped { o } else { m }));
        // The drawn meshes: each texture only on its side of the divider, cut at the same place of the image.
        let mut on_left = vec![];
        let mut on_right = vec![];
        for cs in &out.shapes {
            if let egui::epaint::Shape::Mesh(mesh) = &cs.shape
                && (mesh.texture_id == o || mesh.texture_id == m)
            {
                let (x0, x1) = mesh.vertices.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.pos.x), a.1.max(v.pos.x)));
                let (u0, u1) = mesh.vertices.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.uv.x), a.1.max(v.uv.x)));
                if x1 <= sl.divider_x + 0.01 {
                    on_left.push((mesh.texture_id, u0, u1));
                } else if x0 >= sl.divider_x - 0.01 {
                    on_right.push((mesh.texture_id, u0, u1));
                }
            }
        }
        let (lt, rt) = if swapped { (m, o) } else { (o, m) };
        assert!(on_left.iter().any(|&(t, a, b)| t == lt && a == 0.0 && (b - 0.3).abs() < 1e-3), "{on_left:?}");
        assert!(on_right.iter().any(|&(t, a, b)| t == rt && (a - 0.3).abs() < 1e-3 && b == 1.0), "{on_right:?}");
        assert!(on_left.iter().all(|&(t, ..)| t == lt) && on_right.iter().all(|&(t, ..)| t == rt));
    }
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn non_square_and_mip_levelled_textures_keep_their_shape_in_the_slider() {
    let w = slider_world();
    let d = dir("shape");
    let e = d.join(".editor");
    paint_png(&e, "feedfacefeedface", 8, 2, [0, 255, 0, 255]);
    let text = looks_of(20, 8, 2);
    for size in [(960.0, 600.0), (1920.0, 1080.0), (3840.0, 2160.0)] {
        let mut p = Page::new();
        let (_, seen) = run(&mut p, &w, &d, &e, &text, size, vec![]);
        let sl = p.last.slider.clone().unwrap_or_else(|| panic!("no slider at {size:?}: {:?} rows {}", p.last, p.rows().len()));
        let ratio = sl.frame.width() / sl.frame.height();
        assert!((ratio - 4.0).abs() < 0.2, "8x2 keeps its shape at {size:?}: {ratio}");
        assert_eq!(seen[&sl.original.unwrap()], [157, 157, 157, 200], "the top mip level, not a lower one");
        assert_eq!(seen[&sl.mine.unwrap()], [0, 255, 0, 255]);
    }
    // A mod picture of another size fills the original's frame (one scale for both halves).
    paint_png(&e, "feedfacefeedface", 4, 4, [0, 0, 255, 255]);
    let mut p = Page::new();
    run(&mut p, &w, &d, &e, &text, (1280.0, 800.0), vec![]);
    let sl = p.last.slider.clone().unwrap();
    assert!((sl.frame.width() / sl.frame.height() - 4.0).abs() < 0.2);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

#[test]
fn no_two_shortcuts_meet_in_looks() {
    use super::nav::{Key, KEYS, key_command};
    // The page's own Ctrl keys differ from each other and are no shell command's key.
    let own = looks::CTRL_KEYS;
    for (i, k) in own.iter().enumerate() {
        assert!(!own[i + 1..].contains(k), "{k:?} twice in Looks");
        let c = key_command(Key { key: *k, ctrl: true, shift: false, alt: false });
        assert!(c.is_none(), "Ctrl+{k:?} is the shell's {c:?}");
    }
    // The shell's own key table has each key text once (the table Help lists).
    for (i, r) in KEYS.iter().enumerate() {
        assert!(!KEYS[i + 1..].iter().any(|o| o.keys == r.keys), "{} is on two commands", r.keys);
    }
}

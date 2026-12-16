//! The collision layer: the menu's words, the drawing (a reference image of
//! a small made-up region on the Map and in the 3D view, drawn through
//! egui's tessellator and filled on the CPU, so the picture is the same on
//! every machine) and, with the game files, the original's invisible walls.
//!
//! `OB_BLESS=1` writes the reference image again (look at it before
//! committing: tests/reference/collision-layer.png).

use egui::{Color32, Pos2, Rect};
use glam::{Vec2, Vec3};

use super::*;
use ob_core::draw::camera::Camera;
use ob_formats::formats::collision::{BarrierGroup, CollisionFace, FLAG_QUAD, FLAG_TALL, FLAG_WALL};

#[test]
fn the_toggle_has_three_states_named_as_in_the_docs() {
    assert_eq!(Show::ALL.map(Show::label), ["Off", "Invisible barriers", "All collision"]);
    assert_eq!(Show::parse("invisible"), Some(Show::Invisible));
    assert_eq!(Show::parse("all"), Some(Show::All));
    assert_eq!(Show::parse("walls"), None);
    assert_eq!(Show::default(), Show::Off);
}

#[test]
fn the_command_line_picks_the_layer_and_the_camera() {
    let c =
        crate::editor::app::Cli::parse(["--collision", "all", "--camera", "1,2,3,90,-30"].map(String::from)).unwrap();
    assert_eq!(c.collision, Some(Show::All));
    assert_eq!(c.camera, Some([1.0, 2.0, 3.0, 90.0, -30.0]));
    assert!(crate::editor::app::Cli::parse(["--collision", "x"].map(String::from)).is_err());
    assert!(crate::editor::app::Cli::parse(["--camera", "1,2"].map(String::from)).is_err());
}

fn face(flags: u8, group: u8, v: [Vec3; 4]) -> CollisionFace {
    let q = |f: f32| (f * 8.0) as i16;
    CollisionFace {
        vertices: v,
        corners: 4,
        surface: 1,
        flags,
        group,
        bounds: 0,
        x: v.map(|p| q(p.x)),
        y: v.map(|p| q(p.y)),
    }
}

/// A wall along `a` → `b`, 0..`h` (tall: as the game replaces its corners).
fn wall(flags: u8, group: u8, a: Vec2, b: Vec2, h: f32) -> CollisionFace {
    let flags = flags | FLAG_WALL | FLAG_QUAD;
    let (lo, hi) = if flags & FLAG_TALL != 0 { (-2048.0, 2048.0) } else { (0.0, h) };
    face(flags, group, [a.extend(lo), a.extend(hi), b.extend(hi), b.extend(lo)])
}

/// The made-up region: a 60 m square street block on a floor, its north
/// and east sides behind a building's skin, the south side bare (an
/// invisible wall), a tall invisible wall across the road west of it, and a
/// career barrier across the road north.
fn region() -> Layer {
    let p = |x, y| Vec2::new(x, y);
    let faces = vec![
        wall(0, 0, p(0.0, 0.0), p(60.0, 0.0), 6.0),
        wall(0, 0, p(60.0, 0.0), p(60.0, 60.0), 6.0),
        wall(0, 0, p(60.0, 60.0), p(0.0, 60.0), 6.0),
        wall(FLAG_TALL, 0, p(-30.0, -20.0), p(-30.0, 80.0), 0.0),
        wall(0, 1, p(-20.0, 90.0), p(80.0, 90.0), 8.0),
        face(
            FLAG_QUAD,
            0,
            [
                Vec3::new(-60.0, -40.0, 0.0),
                Vec3::new(120.0, -40.0, 0.0),
                Vec3::new(120.0, 120.0, 0.0),
                Vec3::new(-60.0, 120.0, 0.0),
            ],
        ),
    ];
    // The building's skin 0.5 m inside the north and east walls.
    let skin = |a: Vec3, b: Vec3| {
        let (c, d) = (b + Vec3::Z * 8.0, a + Vec3::Z * 8.0);
        [[a, b, c], [a, c, d]]
    };
    let mut scenery = Vec::new();
    scenery.extend(skin(Vec3::new(59.5, 0.0, 0.0), Vec3::new(59.5, 60.0, 0.0)));
    scenery.extend(skin(Vec3::new(60.0, 59.5, 0.0), Vec3::new(0.0, 59.5, 0.0)));
    let groups = ["NONE", "BARRIERS_CAREER1"].map(|n| BarrierGroup { hash: 0, name: n.to_string() });
    collision::build(&faces, &groups, &scenery)
}

#[test]
fn the_made_up_region_sorts_its_walls() {
    let l = region();
    assert_eq!(l.counts(), collision::Counts { invisible: 2, barriers: 1, visible: 2, floors: 1 });
}

const W: u32 = 640;
const H: u32 = 360;

/// The layer drawn: the Map on the left half (all collision), the 3D view
/// on the right (invisible barriers), each with its legend.
fn draw() -> image::RgbaImage {
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let layer = region();
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(W as f32, H as f32));
    let raw = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    // Once for the fonts, then the frame drawn; the font atlas comes in
    // pieces over both.
    let mut deltas = Vec::new();
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let frame = ctx.run_ui(raw(), |ui| {
            let left = Rect::from_min_max(Pos2::ZERO, Pos2::new(W as f32 / 2.0, H as f32));
            let right = Rect::from_min_max(Pos2::new(W as f32 / 2.0, 0.0), Pos2::new(W as f32, H as f32));
            let painter = ui.painter_at(left);
            painter.rect_filled(left, 0.0, colour::PAGE);
            paint_map(&layer, Show::All, &Scope::ALL, &painter, Vec2::new(30.0, 40.0), 1.2, left);
            legend(&layer, Show::All, &Scope::ALL, false, &painter, left);
            let painter = ui.painter_at(right);
            painter.rect_filled(right, 0.0, Color32::from_rgb(40, 44, 48));
            // From the south-west, 25 m up, looking north-east and down.
            let cam = Camera::looking_at(Vec3::new(-70.0, -60.0, 25.0), Vec3::new(30.0, 40.0, 0.0));
            paint_3d(&layer, Show::Invisible, &Scope::ALL, &Overlay::new(&painter, &cam, right));
            legend(&layer, Show::Invisible, &Scope::ALL, true, &painter, right);
        });
        deltas.push(frame.textures_delta);
        shapes = frame.shapes;
    }
    let image = rasterize(&ctx, &deltas, shapes);
    // Applied by the rasterizer above.
    deltas.iter_mut().for_each(egui::TexturesDelta::clear);
    image
}

/// egui's output filled on the CPU: each mesh's triangles, vertex colours
/// times the font texture, premultiplied "over" blending, clipped.
fn rasterize(
    ctx: &egui::Context,
    deltas: &[egui::TexturesDelta],
    shapes: Vec<egui::epaint::ClippedShape>,
) -> image::RgbaImage {
    let mut tex: std::collections::HashMap<egui::TextureId, (usize, usize, Vec<Color32>)> = Default::default();
    for (id, delta) in deltas.iter().flat_map(|d| d.set.iter()).flat_map(|(id, ds)| ds.iter().map(move |d| (id, d))) {
        let egui::ImageData::Color(img) = &delta.image;
        let (w, h) = (img.size[0], img.size[1]);
        let e = tex.entry(*id).or_insert_with(|| (w, h, vec![Color32::TRANSPARENT; w * h]));
        let [x0, y0] = delta.pos.unwrap_or([0, 0]);
        if delta.pos.is_none() {
            *e = (w, h, vec![Color32::TRANSPARENT; w * h]);
        }
        for y in 0..h {
            for x in 0..w {
                e.2[(y0 + y) * e.0 + x0 + x] = img.pixels[y * w + x];
            }
        }
    }
    let mut px = vec![[0f32; 4]; (W * H) as usize];
    for prim in ctx.tessellate(shapes, 1.0) {
        let egui::epaint::Primitive::Mesh(m) = prim.primitive else { continue };
        let t = tex.get(&m.texture_id);
        let clip = prim.clip_rect.intersect(Rect::from_min_size(Pos2::ZERO, egui::vec2(W as f32, H as f32)));
        for tri in m.indices.chunks_exact(3) {
            let v = [m.vertices[tri[0] as usize], m.vertices[tri[1] as usize], m.vertices[tri[2] as usize]];
            let (p0, p1, p2) = (v[0].pos, v[1].pos, v[2].pos);
            let area = (p1.x - p0.x) * (p2.y - p0.y) - (p2.x - p0.x) * (p1.y - p0.y);
            if area.abs() < 1e-9 {
                continue;
            }
            let lo = p0.min(p1).min(p2).max(clip.min);
            let hi = p0.max(p1).max(p2).min(clip.max);
            for y in lo.y.floor() as i32..hi.y.ceil() as i32 {
                for x in lo.x.floor() as i32..hi.x.ceil() as i32 {
                    let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(p) {
                        continue;
                    }
                    let w0 = ((p1.x - p.x) * (p2.y - p.y) - (p2.x - p.x) * (p1.y - p.y)) / area;
                    let w1 = ((p2.x - p.x) * (p0.y - p.y) - (p0.x - p.x) * (p2.y - p.y)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let mix = |f: fn(&egui::epaint::Vertex) -> f32| w0 * f(&v[0]) + w1 * f(&v[1]) + w2 * f(&v[2]);
                    let mut c = [
                        mix(|v| v.color.r() as f32),
                        mix(|v| v.color.g() as f32),
                        mix(|v| v.color.b() as f32),
                        mix(|v| v.color.a() as f32),
                    ];
                    if let Some((tw, th, texels)) = t {
                        let (u, vv) = (mix(|v| v.uv.x), mix(|v| v.uv.y));
                        let tx = ((u * *tw as f32) as usize).min(tw - 1);
                        let ty = ((vv * *th as f32) as usize).min(th - 1);
                        let s = texels[ty * tw + tx];
                        let k = [s.r(), s.g(), s.b(), s.a()];
                        for i in 0..4 {
                            c[i] *= k[i] as f32 / 255.0;
                        }
                    }
                    let d = &mut px[(y as u32 * W + x as u32) as usize];
                    let a = c[3] / 255.0;
                    for i in 0..4 {
                        d[i] = c[i] + d[i] * (1.0 - a);
                    }
                }
            }
        }
    }
    image::RgbaImage::from_fn(W, H, |x, y| {
        let c = px[(y * W + x) as usize];
        image::Rgba([c[0].round().min(255.0) as u8, c[1].round().min(255.0) as u8, c[2].round().min(255.0) as u8, 255])
    })
}

#[test]
fn the_layer_draws_as_the_reference_image() {
    let got = draw();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference/collision-layer.png");
    if std::env::var_os("OB_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        got.save(&path).unwrap();
        return;
    }
    let want =
        image::open(&path).unwrap_or_else(|e| panic!("{}: {e} (OB_BLESS=1 writes it)", path.display())).to_rgba8();
    assert_eq!(want.dimensions(), got.dimensions());
    // Glyph edges may round differently: at most 0.2 % of the pixels off by
    // more than 8 levels.
    let off = want.pixels().zip(got.pixels()).filter(|(a, b)| (0..3).any(|i| a.0[i].abs_diff(b.0[i]) > 8)).count();
    if off * 500 > (W * H) as usize {
        let fail = path.with_file_name("collision-layer.got.png");
        let _ = got.save(&fail);
        panic!("{off} pixels differ from {} (this run's picture: {})", path.display(), fail.display());
    }
    // The picture holds each kind's colour.
    for c in [key::INVISIBLE, key::BARRIER, key::VISIBLE] {
        assert!(got.pixels().any(|p| p.0[..3] == [c.r(), c.g(), c.b()]), "{c:?} drawn");
    }
}

/// With the game's files: the airport's invisible wall a player meets at the
/// intro's start (docs/formats/career-3.md "The airport's invisible wall":
/// pack 240, from (1716.6, −892.3) to (1724.1, −850.1), z −2048..2048, the
/// original stops there) shows as invisible.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_airports_invisible_wall_shows() {
    let root = crate::testkit::game_root();
    let world = ob_assets::world::World::load(&root, "L4RA").unwrap();
    let camera = Camera::new(Vec3::ZERO, 0.0, 0.0);
    let dir = std::env::temp_dir();
    let s = EditorState::new(root, "L4RA", dir, "fixture", Default::default(), world, camera);
    let layer = layer_of(&s);
    let c = layer.counts();
    eprintln!("L4RA: {c:?}, {} faces read", layer.read);
    let (a, b) = (Vec2::new(1716.6, -892.3), Vec2::new(1724.1, -850.1));
    let at =
        |w: &Wall| (w.a.distance(a) < 0.5 && w.b.distance(b) < 0.5) || (w.a.distance(b) < 0.5 && w.b.distance(a) < 0.5);
    let wall = layer.walls.iter().find(|w| at(w)).expect("the airport wall in the layer");
    assert!(wall.tall && wall.group == 0, "{wall:?}");
    assert_eq!(wall.kind(), collision::WallKind::Invisible, "{wall:?}");
    let bare: f32 = wall.bare.iter().map(|(t0, t1)| t1 - t0).sum();
    assert!(bare > 0.5, "mostly bare: {wall:?}");
    // Every barrier group's wall is a barrier, and most of the region's
    // walls stand behind scenery.
    assert!(c.barriers > 10_000 && c.visible > c.invisible, "{c:?}");
}

/// The collision in play, face by face (pack order).
fn listed_of(s: &EditorState) -> Vec<String> {
    s.session.world.ground.listed_faces().map(|f| format!("{f:?}")).collect()
}

/// One frame of the layer's overlay in a 1600 x 960 view with `events`.
fn frame(o: &mut CollisionOverlay, s: &mut EditorState, ctx: &egui::Context, events: Vec<egui::Event>) -> bool {
    use crate::editor::app::Overlay as _;
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 960.0));
    let input = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
    let mut taken = false;
    let _ = crate::editor::run_headless(ctx, input, |ui| taken = o.overlay(s, ui.ctx(), ui.painter(), rect));
    taken
}

/// A left click at `at` (pointer moved there first, pressed, released).
fn click(o: &mut CollisionOverlay, s: &mut EditorState, ctx: &egui::Context, at: Pos2) -> bool {
    let b = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(o, s, ctx, vec![egui::Event::PointerMoved(at)]);
    let took = frame(o, s, ctx, vec![b(true)]);
    frame(o, s, ctx, vec![b(false)]);
    took
}

/// With the game's files, in the 3D view: Edit ▸ Draw wall and two clicks
/// on the plaza make one undo step whose wall the layer shows (built again)
/// and the world collides with; a click selects it and Del removes it;
/// undo and redo give the same collision. A click on the airport's
/// invisible wall selects that original face, Remove wall takes it out of
/// the layer and the game's collision, Undo brings it back.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn walls_are_drawn_picked_and_removed_with_the_mouse() {
    let root = crate::testkit::game_root();
    let world = ob_assets::world::World::load(&root, "L4RA").unwrap();
    let spot = Vec3::new(-327.0, -535.0, 21.269472);
    let spot = spot.truncate().extend(world.collision().ground_at(spot).unwrap().0);
    let camera = Camera::looking_at(spot + Vec3::new(0.0, 12.0, 5.0), spot);
    let dir = std::env::temp_dir();
    let mut s = EditorState::new(root, "L4RA", dir, "fixture", Default::default(), world, camera);
    s.collision = Show::Invisible;
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 960.0));
    let ctx = egui::Context::default();
    let mut o = CollisionOverlay::default();
    frame(&mut o, &mut s, &ctx, vec![]);
    let before = o.layer(&s).counts();
    let original = listed_of(&s);

    s.draw = Some(Draw::Wall { first: None });
    let cam = s.camera;
    let on = |p: Vec3| super::super::camera::project(&cam, rect, p).unwrap();
    let (a, b) = (on(spot - Vec3::X * 6.0), on(spot + Vec3::X * 6.0));
    assert!(click(&mut o, &mut s, &ctx, a), "the first end");
    assert!(click(&mut o, &mut s, &ctx, b), "the second end");
    assert_eq!(s.session.undo.undo_label(), Some("Draw wall"));
    let [CollisionEdit::Wall { from, to, height, .. }] = s.session.map.collision.as_slice() else {
        panic!("{:?}", s.session.map.collision)
    };
    assert!(
        from.truncate().distance((spot - Vec3::X * 6.0).truncate()) < 1.5
            && to.truncate().distance((spot + Vec3::X * 6.0).truncate()) < 1.5,
        "{from} {to}"
    );
    assert_eq!(*height, 2.0);
    let drawn = o.layer(&s).counts();
    // The box's four sides (invisible where no scenery stands at them).
    assert_eq!(drawn.invisible + drawn.visible, before.invisible + before.visible + 4, "{before:?} → {drawn:?}");
    assert!(drawn.invisible > before.invisible);
    let with_wall = listed_of(&s);

    // Select it and remove it (Del), then undo and redo.
    s.draw = None;
    assert!(click(&mut o, &mut s, &ctx, on(spot + Vec3::Z)), "a click on the drawn wall");
    let p = s.wall.clone().expect("the drawn wall selected");
    assert_eq!(p.key, Target::Drawn("wall-1".into()));
    crate::editor::props::delete_selection(&mut s);
    assert!(s.session.map.collision.is_empty());
    assert_eq!(s.session.undo.undo_label(), Some("Remove wall-1"));
    assert_eq!(o.layer(&s).counts(), before);
    assert!(listed_of(&s) == original, "the original's collision");
    s.session.undo();
    assert!(listed_of(&s) == with_wall, "undo: the wall again");
    s.session.undo();
    assert!(listed_of(&s) == original, "undo: no wall");
    s.session.redo();
    assert!(listed_of(&s) == with_wall, "redo: the wall");
    s.session.undo();

    // The airport's invisible wall.
    let (wa, wb) = (Vec2::new(1716.6, -892.3), Vec2::new(1724.1, -850.1));
    let mid = wa.lerp(wb, 0.5);
    let floor = s.session.world.collision().ground_at(mid.extend(500.0)).map_or(0.0, |(z, _)| z);
    let normal = (wb - wa).perp().normalize();
    s.camera = Camera::looking_at((mid + normal * 25.0).extend(floor + 3.0), mid.extend(floor + 1.5));
    let at = super::super::camera::project(&s.camera, rect, mid.extend(floor + 1.5)).unwrap();
    assert!(click(&mut o, &mut s, &ctx, at), "a click on the airport wall");
    let p = s.wall.clone().expect("a wall selected");
    let Target::Original(corners) = &p.key else { panic!("{p:?}") };
    assert_eq!(p.what, "Invisible wall");
    let wall_at = |l: &Layer| l.walls.iter().any(|w| w.corners == *corners);
    assert!(wall_at(o.layer(&s)));
    crate::editor::props::delete_selection(&mut s);
    assert_eq!(s.session.undo.undo_label(), Some("Remove wall"));
    assert!(!wall_at(o.layer(&s)), "removed from the layer");
    let key = ob_assets::world::face_key(corners);
    let listed = |s: &EditorState| {
        s.session
            .world
            .ground
            .listed_faces()
            .any(|f| ob_assets::world::face_key(&f.vertices[..f.corners.clamp(3, 4)]) == key)
    };
    assert!(!listed(&s), "removed from the game's collision");
    s.session.undo();
    assert!(listed(&s) && wall_at(o.layer(&s)), "undo brings it back");
    assert!(listed_of(&s) == original);
}

/// Walls drawn and picked on the Map and in Top (the overview), with the
/// game's files: x/y from the mouse and the floor's height, the same
/// collision as the wall drawn in the 3D view, a click picks it, Del and
/// undo/redo are exact, and a point drawn within a few points of the first
/// wall's end snaps to it (Alt: not).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn walls_are_drawn_and_picked_in_top() {
    let root = crate::testkit::game_root();
    let spot = Vec3::new(-327.0, -535.0, 21.269472);
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 960.0));
    let (a, b) = (Vec3::new(-333.0, -535.0, 0.0), Vec3::new(-321.0, -535.0, 0.0));
    let new_state = || {
        let world = ob_assets::world::World::load(&root, "L4RA").unwrap();
        let z = world.collision().ground_at(spot).unwrap().0;
        let camera =
            Camera::looking_at(spot.truncate().extend(z) + Vec3::new(0.0, 12.0, 5.0), spot.truncate().extend(z));
        let mut s =
            EditorState::new(root.clone(), "L4RA", std::env::temp_dir(), "fixture", Default::default(), world, camera);
        s.collision = Show::Invisible;
        (s, z)
    };
    let (r, _) = new_state();
    let original = listed_of(&r);

    for view in ["top"] {
        let (mut s, z) = new_state();
        let ctx = egui::Context::default();
        // 4 points per metre: 10 points are 2.5 m.
        let top = super::super::camera::TopView { centre: spot.truncate(), half_height: 960.0 / 2.0 / 4.0 };
        let publish = |ctx: &egui::Context| {
            super::super::viewport::publish_top(ctx, Some((top, rect)));
        };
        let at = |p: Vec3| Pos2::new(800.0 + (p.x - spot.x) * 4.0, 480.0 - (p.y - spot.y) * 4.0);
        let mut o = CollisionOverlay::default();
        let click_at = |o: &mut CollisionOverlay, s: &mut EditorState, p: Pos2, alt: bool| {
            let m = if alt { egui::Modifiers::ALT } else { egui::Modifiers::NONE };
            let b = |pressed| egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: m,
            };
            publish(&ctx);
            frame(o, s, &ctx, vec![egui::Event::ModifiersChanged(m), egui::Event::PointerMoved(p)]);
            let took = frame(o, s, &ctx, vec![b(true)]);
            frame(o, s, &ctx, vec![b(false)]);
            frame(o, s, &ctx, vec![egui::Event::ModifiersChanged(Default::default())]);
            took
        };
        publish(&ctx);
        frame(&mut o, &mut s, &ctx, vec![]);
        s.draw = Some(Draw::Wall { first: None });
        assert!(click_at(&mut o, &mut s, at(a), false), "{view}: first end");
        assert!(click_at(&mut o, &mut s, at(b), false), "{view}: second end");
        let [CollisionEdit::Wall { from, to, .. }] = s.session.map.collision.as_slice() else {
            panic!("{view}: {:?}", s.session.map.collision)
        };
        assert!(
            from.truncate().distance(a.truncate()) < 0.5 && to.truncate().distance(b.truncate()) < 0.5,
            "{view}: {from} {to}"
        );
        assert!((from.z - z).abs() < 0.2, "{view}: height {} vs the floor's {z}", from.z);
        let (from, to) = (*from, *to);
        let with_wall = listed_of(&s);
        // The same wall through the same op: the same collision, face for face.
        let (mut r2, _) = new_state();
        let surface = surface_under(&r2, from);
        super::super::undo::run(&mut r2, Op::DrawWall { from, to, height: 2.0, surface, id: None }).unwrap();
        assert_eq!(listed_of(&r2), with_wall, "{view}: as drawn in 3D");

        // Snap: a start 3 points from the wall's end takes its place; Alt keeps the mouse's.
        let near = to + Vec3::new(0.0, 0.75, 0.0);
        click_at(&mut o, &mut s, at(near), false);
        click_at(&mut o, &mut s, at(near + Vec3::new(0.0, 10.0, 0.0)), false);
        let walls: Vec<(Vec3, Vec3)> = s
            .session
            .map
            .collision
            .iter()
            .filter_map(|e| match e {
                CollisionEdit::Wall { from, to, .. } => Some((*from, *to)),
                _ => None,
            })
            .collect();
        assert_eq!(walls.len(), 2, "{view}");
        assert!(walls[1].0.truncate().distance(to.truncate()) < 1e-3, "{view}: snapped {}", walls[1].0);
        s.snap_mode = super::super::state::SnapMode::Free;
        click_at(&mut o, &mut s, at(near), false);
        click_at(&mut o, &mut s, at(near + Vec3::new(10.0, 10.0, 0.0)), false);
        s.snap_mode = super::super::state::SnapMode::default();
        let c = s.session.map.collision.last().cloned();
        let Some(CollisionEdit::Wall { from: f3, .. }) = c else { panic!("{view}: {c:?}") };
        assert!(f3.truncate().distance(near.truncate()) < 0.3, "{view}: Free: {f3}");

        // Pick the first wall (on its foot), Del, undo, redo.
        s.draw = None;
        let ground_mid = (from + to) * 0.5;
        assert!(click_at(&mut o, &mut s, at(ground_mid), false), "{view}: a click on the wall");
        assert_eq!(s.wall.clone().map(|p| p.key), Some(Target::Drawn("wall-1".into())), "{view}");
        crate::editor::props::delete_selection(&mut s);
        assert!(
            s.session.map.collision.len() == 2
                && matches!(&s.session.map.collision[0], CollisionEdit::Wall { id, .. } if id == "wall-2"),
            "{view}: Del"
        );
        let removed = listed_of(&s);
        s.session.undo();
        assert_eq!(s.session.map.collision.len(), 3, "{view}");
        s.session.redo();
        assert_eq!(listed_of(&s), removed, "{view}: redo");
        s.session.undo();
        for _ in 0..3 {
            s.session.undo();
        }
        assert_eq!(listed_of(&s), original, "{view}: undo all");
    }
}

#[test]
fn the_key_steps_round_and_floors_are_coloured_by_kind() {
    assert_eq!(Show::Off.next(), Show::Invisible);
    assert_eq!(Show::Invisible.next(), Show::All);
    assert_eq!(Show::All.next(), Show::Off);
    let f = |not_ground| collision::Floor { corners: [Vec3::ZERO; 4], n: 3, not_ground, surface: 0, mine: collision::Mine::Original };
    assert_eq!(floor_colour(&f(false)), key::FLOOR);
    assert_eq!(floor_colour(&f(true)), key::FLOOR_OFF);
    assert_ne!(key::FLOOR, key::FLOOR_OFF);
}

#[test]
fn collision_layers_follow_the_workspace() {
    use crate::editor::state::Focus;
    let names = ["NONE", "BARRIERS_4000", "BARRIERS_4126", "PLAYER_BARRIERS_4126", "BARRIERS_CAREER1"];
    let groups = names.map(|n| BarrierGroup { hash: 0, name: n.to_string() });
    let wall_at = |g: u8, x: f32| {
        let v = [Vec3::new(x, 0.0, 0.0), Vec3::new(x, 10.0, 0.0), Vec3::new(x, 10.0, 4.0), Vec3::new(x, 0.0, 4.0)];
        face(FLAG_WALL | FLAG_QUAD, g, v)
    };
    let faces: Vec<_> = (0..5u8).map(|g| wall_at(g, g as f32 * 20.0)).collect();
    let layer = collision::build(&faces, &groups, &[]);
    let drawn = |scope: Scope| -> Vec<(String, Weight)> {
        layer.walls.iter().map(|w| (layer.group_name(w.group).to_string(), scope.weight(&layer, w))).collect()
    };
    let w = |scope: Scope, name: &str| drawn(scope).into_iter().find(|(n, _)| n == name).map_or(Weight::Hidden, |x| x.1);
    assert_eq!(group_track("PLAYER_BARRIERS_4126"), Some(4126));
    assert_eq!(group_track("BARRIERS_CAREER1"), None);
    // World: permanent walls, free roam's own and the career stages'; a race's barriers only on request.
    let world = Scope { focus: Focus::World, track: None, race_barriers: false, colour: Colour::Kind, look: Look::DEFAULT };
    assert_eq!(w(world, "NONE"), Weight::Full);
    assert_eq!(w(world, "BARRIERS_4000"), Weight::Full);
    assert_eq!(w(world, "BARRIERS_CAREER1"), Weight::Full);
    assert_eq!(w(world, "BARRIERS_4126"), Weight::Hidden);
    assert_eq!(w(Scope { race_barriers: true, ..world }, "BARRIERS_4126"), Weight::Full);
    // Races: the selected race's barriers, the permanent walls dimmed, nothing else.
    let races = Scope { focus: Focus::Races, track: Some(4126), race_barriers: false, colour: Colour::Kind, look: Look::DEFAULT };
    assert_eq!(w(races, "NONE"), Weight::Dim);
    assert_eq!(w(races, "BARRIERS_4126"), Weight::Full);
    assert_eq!(w(races, "PLAYER_BARRIERS_4126"), Weight::Full);
    assert_eq!(w(races, "BARRIERS_4000"), Weight::Hidden);
    assert_eq!(w(races, "BARRIERS_CAREER1"), Weight::Hidden);
    assert_eq!(w(Scope { track: None, ..races }, "BARRIERS_4126"), Weight::Hidden);
    // The editor's own window draws everything.
    assert_eq!(w(Scope::ALL, "BARRIERS_4126"), Weight::Full);
}

/// The made-up region with a surface id on every face (the walls 1..; the floor 7).
fn surfaced() -> Layer {
    let mut l = region();
    for (i, w) in l.walls.iter_mut().enumerate() {
        w.surface = 1 + (i % 2) as u8;
    }
    l.floors[0].surface = 7;
    l
}

#[test]
fn surfaces_have_stable_far_apart_colours_and_are_counted() {
    assert_eq!(key::surface(3), key::surface(3));
    assert_ne!(key::surface(1), key::surface(2));
    let l = surfaced();
    let s = l.surfaces();
    assert_eq!(s.iter().map(|x| x.1).sum::<usize>(), l.walls.len() + l.floors.len());
    assert!(s.iter().any(|&(id, n)| id == 7 && n == 1));
}

#[test]
fn colouring_by_surface_paints_each_part_in_its_surface_colour() {
    let l = surfaced();
    let by = |colour| Scope { colour, ..Scope::ALL };
    let bare = l.walls.iter().find(|w| w.group == 0 && !w.bare.is_empty()).unwrap();
    let kind = parts(&l, bare, Show::All, &by(Colour::Kind));
    assert!(kind.iter().any(|p| p.2 == key::INVISIBLE) && kind.iter().all(|p| p.2 != key::surface(bare.surface)));
    let surf = parts(&l, bare, Show::All, &by(Colour::Surface));
    assert!(surf.iter().any(|p| p.2 == key::surface(bare.surface)));
    // A barrier takes its surface colour too, not the amber.
    let barrier = l.walls.iter().find(|w| w.group != 0).unwrap();
    assert_eq!(parts(&l, barrier, Show::Invisible, &by(Colour::Kind))[0].2, key::BARRIER);
    assert_eq!(parts(&l, barrier, Show::Invisible, &by(Colour::Surface))[0].2, key::surface(barrier.surface));
    // Floors likewise.
    assert_eq!(floor_shown(&l.floors[0], &by(Colour::Surface)), key::surface(7));
    assert_eq!(floor_shown(&l.floors[0], &by(Colour::Kind)), key::FLOOR);
}

#[test]
fn the_mods_own_collision_is_set_apart_in_every_mode() {
    use collision::Mine;
    let mut l = surfaced();
    assert_eq!(l.mine(), (0, 0, 0));
    // Mark by the corners: the south wall added, the floor drawn, the east wall moved.
    let south = l.walls.iter().find(|w| w.a.y == 0.0 && w.b.y == 0.0 && w.group == 0).unwrap().corners.clone();
    let east = l.walls.iter().find(|w| w.a.x == 60.0 && w.b.x == 60.0).unwrap().corners.clone();
    let floor = l.floors[0].points().to_vec();
    l.mark(&|c| if c == south.as_slice() { Mine::Added } else if c == east.as_slice() { Mine::Moved } else if c == floor.as_slice() { Mine::Drawn } else { Mine::Original });
    assert_eq!(l.mine(), (1, 1, 1));
    let (added, moved, drawn) = (key::mine(Mine::Added).unwrap(), key::mine(Mine::Moved).unwrap(), key::mine(Mine::Drawn).unwrap());
    assert!(added != moved && moved != drawn && added != drawn);
    assert_eq!(key::mine(Mine::Original), None);
    for colour in Colour::ALL {
        let scope = Scope { colour, ..Scope::ALL };
        for show in [Show::Invisible, Show::All] {
            let w = l.walls.iter().find(|w| w.mine == Mine::Added).unwrap();
            assert_eq!(parts(&l, w, show, &scope), vec![(0.0, 1.0, added)], "{colour:?} {show:?}");
            let w = l.walls.iter().find(|w| w.mine == Mine::Moved).unwrap();
            assert_eq!(parts(&l, w, show, &scope), vec![(0.0, 1.0, moved)]);
        }
        assert_eq!(floor_shown(&l.floors[0], &scope), drawn);
    }
}

#[test]
fn the_colouring_is_a_view_setting_kept_out_of_the_mod() {
    let names: Vec<&str> = Colour::ALL.iter().map(|c| c.label()).collect();
    assert_eq!(names, ["By kind", "By surface"]);
    assert_eq!(Colour::default(), Colour::Kind);
}

#[test]
fn classes_switch_off_in_the_key_and_in_the_drawing() {
    let l = surfaced();
    let none = |c: Class| {
        let mut look = Look::default();
        look.toggle(c);
        Scope { look, ..Scope::ALL }
    };
    let bare = l.walls.iter().find(|w| w.group == 0 && !w.bare.is_empty()).unwrap();
    let barrier = l.walls.iter().find(|w| w.group != 0).unwrap();
    assert!(!parts(&l, bare, Show::All, &Scope::ALL).is_empty());
    assert!(parts(&l, bare, Show::All, &none(Class::Invisible)).iter().all(|p| p.2 != key::INVISIBLE));
    assert!(parts(&l, barrier, Show::All, &none(Class::Barrier)).is_empty());
    assert!(parts(&l, barrier, Show::All, &none(Class::Invisible)).len() == 1);
    // Behind scenery: the covered parts go, the bare stay.
    let covered = l.walls.iter().find(|w| w.group == 0 && !w.covered().is_empty()).unwrap();
    assert!(parts(&l, covered, Show::All, &none(Class::Behind)).iter().all(|p| p.2 != key::VISIBLE));
    assert!(!floor_shown_in(&l.floors[0], &none(Class::Road)));
    assert!(floor_shown_in(&l.floors[0], &none(Class::NotGround)));
    // By surface a surface switches off on its own.
    let mut look = Look::default();
    look.toggle_surface(bare.surface);
    let scope = Scope { look, colour: Colour::Surface, ..Scope::ALL };
    assert!(parts(&l, bare, Show::All, &scope).is_empty());
    assert!(!parts(&l, bare, Show::All, &Scope { colour: Colour::Kind, ..scope }).is_empty());
    // Every kind comes back at once.
    let mut look = look;
    look.toggle(Class::Barrier);
    look.show_every_kind();
    assert_eq!(look, Look::default());
}

#[test]
fn a_click_on_a_key_row_names_its_toggle_and_flips_it() {
    let l = surfaced();
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 500.0));
    let _ = crate::editor::run_headless(&ctx, egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
        let key = legend_layout(&l, Show::All, &Scope::ALL, true, ui.painter(), rect);
        assert!(key.panel.max.x <= rect.max.x && key.panel.max.y <= rect.max.y && key.panel.min.x >= 0.0);
        let first = key.rows[0].rect.center();
        assert_eq!(key.hit(first), Some(Toggle::Class(Class::Invisible)));
        assert_eq!(key.hit(Pos2::new(1.0, 1.0)), None);
        let mut look = Look::default();
        toggle(&mut look, Toggle::Class(Class::Invisible));
        assert!(!look.shows(Class::Invisible));
        toggle(&mut look, Toggle::Class(Class::Invisible));
        assert_eq!(look, Look::default());
    });
}

#[test]
fn full_height_draws_the_tall_walls_to_their_real_height_and_opacity_scales_alpha() {
    let l = region();
    let tall = l.walls.iter().find(|w| w.tall).unwrap();
    let low = Look::default();
    let mut full = Look::default();
    full.full_height = true;
    assert!(wall_quad(tall, 0.0, 1.0, &low)[2].z < 100.0);
    let q = wall_quad(tall, 0.0, 1.0, &full);
    assert_eq!((q[0].z, q[2].z), (-2048.0, 2048.0));
    // A wall that is not tall is unchanged.
    let plain = l.walls.iter().find(|w| !w.tall).unwrap();
    assert_eq!(wall_quad(plain, 0.0, 1.0, &full), plain.quad(0.0, 1.0));
    let mut look = Look::default();
    look.set_opacity(50);
    assert_eq!(look.alpha(70), 35);
    look.set_opacity(0);
    assert_eq!(look.opacity, 10);
    assert_eq!(opacity_label(25), "25 %");
}

#[test]
fn picking_words_name_the_surface_and_the_owner() {
    assert_eq!(pick_words(Some(16), "Barrier group BARRIERS_4126"), "Surface 16 · Barrier group BARRIERS_4126");
    assert_eq!(pick_words(None, "Drawn by this mod"), "Drawn by this mod");
}

/// The layer's look is the window's own: a mod saved before and after switching classes, opacity, wireframe and
/// full height (through the overlay, a click on the key included) is byte-identical, with no undo step.
#[test]
fn switching_the_look_leaves_the_saved_mod_byte_identical() {
    use ob_map::tools::map::format::MapMod;
    use ob_map::tools::map::store;
    let cam = Camera::looking_at(Vec3::new(0.0, -30.0, 20.0), Vec3::ZERO);
    let dir = std::env::temp_dir().join(format!("ob-look-{}", std::process::id()));
    let mut s = EditorState::new(dir.clone(), "L4RA", dir.clone(), "fixture", MapMod::default(), ob_assets::world::World::default(), cam);
    s.collision = Show::All;
    let read = |s: &EditorState, tag: &str| {
        let p = store::save(&dir, tag, &s.session.map).unwrap();
        std::fs::read(p).unwrap()
    };
    let before = read(&s, "before");
    let ctx = egui::Context::default();
    let mut o = CollisionOverlay::default();
    frame(&mut o, &mut s, &ctx, vec![]);
    for c in Class::ALL {
        s.collision_look.toggle(c);
    }
    s.collision_look.toggle_surface(3);
    s.collision_look.set_opacity(25);
    s.collision_look.wireframe = true;
    s.collision_look.full_height = true;
    click(&mut o, &mut s, &ctx, Pos2::new(1500.0, 900.0));
    frame(&mut o, &mut s, &ctx, vec![]);
    assert_ne!(s.collision_look, Look::default());
    assert_eq!(read(&s, "after"), before);
    assert_eq!(s.session.undo.undo_label(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- collision from a mesh (#93) ----

/// A world with a 128 m floor in one collision pack and a closed 4 x 4 x 3 m box model.
fn mesh_state() -> EditorState {
    use ob_assets::collision::BarrierSwitches;
    use ob_assets::ground::TrackGround;
    use ob_formats::formats::collision::CollisionGrid;
    use ob_formats::formats::solid::{Solid, Vertex};
    let v = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 4.0, 3.0], [0.0, 4.0, 3.0]];
    let t: Vec<u16> = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]].concat();
    let solid = Solid {
        name: "XC_BOX_01".into(),
        hash: ob_formats::formats::hash::bin_hash("XC_BOX_01"),
        bbox_min: [0.0; 3],
        bbox_max: [4.0, 4.0, 3.0],
        textures: Vec::new(),
        vertices: v.iter().map(|p| Vertex { position: *p, color: [255; 4], uv: [0.0; 2] }).collect(),
        normals: Vec::new(),
        light_materials: Vec::new(),
        indices: t,
        materials: Vec::new(),
        mesh_flags: 0,
        markers: Vec::new(),
        light_markers: Vec::new(),
    };
    let mut w = ob_assets::world::World::default();
    w.solids = vec![solid];
    let c = [Vec3::new(-64.0, -64.0, 0.0), Vec3::new(64.0, -64.0, 0.0), Vec3::new(64.0, 64.0, 0.0), Vec3::new(-64.0, 64.0, 0.0)];
    let floor = face(FLAG_QUAD, 0, c);
    let grid = CollisionGrid { section: 101, width: 4, height: 4, origin: [-64.0, -64.0], cells: vec![(0, 1); 16], refs: vec![(0, 0xFFFF)] };
    w.ground = TrackGround::new(vec![(grid, vec![floor])], 50, std::sync::Arc::new(BarrierSwitches::new(1)));
    let camera = Camera::looking_at(Vec3::new(-20.0, -20.0, 20.0), Vec3::new(12.0, 12.0, 0.0));
    EditorState::new("root".into(), "L4RA", "maps".into(), "my-map", Default::default(), w, camera)
}

/// Properties and the Map after Build collision from mesh: the walls and floors from the added box are in the
/// collision layer, the panel says so, and the status bar names the step; a reference image like the layer's.
#[test]
fn a_built_mesh_collision_shows_in_the_layer_and_the_panel() {
    use super::super::state::Panel;
    let mut s = mesh_state();
    let c = super::super::undo::run(
        &mut s,
        ob_map::tools::map::ops::Op::Add {
            solid: "XC_BOX_01".into(),
            position: Vec3::new(10.0, 10.0, 0.0),
            rotation: glam::Mat3::IDENTITY,
            id: None,
            ground: false,
        },
    )
    .unwrap();
    s.selection = vec![s.session.placement_of(&c.added[0]).unwrap()];
    let before = layer_of(&s).counts();
    assert_eq!(s.collision, Show::Off);
    super::super::props::build_collision_selection(&mut s);
    assert_eq!(s.collision, Show::All, "the layer is turned on to show the result");
    assert_eq!(s.status, "Build collision XC_BOX_01");
    let layer = layer_of(&s);
    let after = layer.counts();
    assert_eq!(after.floors, before.floors + 2, "the box's top and its underside-free floors");
    assert_eq!(after.invisible + after.barriers + after.visible, before.invisible + before.barriers + before.visible + 8, "{after:?}");

    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(W as f32, H as f32));
    let mut props = super::super::props::Props::default();
    let (mut deltas, mut shapes) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        let frame = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            let left = Rect::from_min_max(Pos2::ZERO, Pos2::new(W as f32 / 2.0, H as f32));
            let right = Rect::from_min_max(Pos2::new(W as f32 / 2.0, 0.0), Pos2::new(W as f32, H as f32));
            let painter = ui.painter_at(left);
            painter.rect_filled(left, 0.0, colour::PAGE);
            paint_map(&layer, Show::All, &Scope::ALL, &painter, Vec2::new(12.0, 12.0), 12.0, left);
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(right));
            panel.set_clip_rect(right);
            // Scrolled to the Collision section at the foot of the panel.
            egui::ScrollArea::vertical().vertical_scroll_offset(380.0).show(&mut panel, |ui| props.ui(&mut s, ui));
        });
        deltas.push(frame.textures_delta);
        shapes = frame.shapes;
    }
    let got = rasterize(&ctx, &deltas, shapes);
    deltas.iter_mut().for_each(egui::TexturesDelta::clear);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference/mesh-collision.png");
    if std::env::var_os("OB_BLESS").is_some() {
        got.save(&path).unwrap();
        return;
    }
    let want = image::open(&path).unwrap_or_else(|e| panic!("{}: {e} (OB_BLESS=1 writes it)", path.display())).to_rgba8();
    assert_eq!(want.dimensions(), got.dimensions());
    let off = want.pixels().zip(got.pixels()).filter(|(a, b)| (0..3).any(|i| a.0[i].abs_diff(b.0[i]) > 8)).count();
    if off * 500 > (W * H) as usize {
        let _ = got.save(path.with_file_name("mesh-collision.got.png"));
        panic!("{off} pixels differ from {}", path.display());
    }
}

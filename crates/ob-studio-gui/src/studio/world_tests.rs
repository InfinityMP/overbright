//! The map editor hosted as World and Races: drawn at the review sizes with the shell's clip and overlap check
//! and the editor's own toolbar check, the editor's keys reaching it, and going into and out of World by keyboard
//! and pad.

use glam::Vec2;
use ob_look::legends::InputKind;

use super::Studio;
use super::address::Address;
use super::matrix;
use super::nav::{Area, Pad};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use crate::editor::app::App;
use crate::editor::{menu, state::Mode};
use crate::testkit::Scratch;
use ob_map::tools::map::format::{CustomRace, RaceKind};
use ob_assets::world::World;

pub(super) fn editor(s: &Studio, sc: &Scratch) -> App {
    App::new_in(s.ctx.clone(), sc.path().join("game"), sc.path().join("maps"), Box::new(|_, _| Ok(World::default())))
}

/// A mods folder with "Harbour edits" holding one race, and Studio on it with the editor attached.
pub(super) fn studio(sc: &Scratch) -> Studio {
    let maps = sc.path().join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    {
        let mut a = App::new(sc.path().join("game"), maps.clone(), Box::new(|_, _| Ok(World::default())));
        a.new_mod("harbour-edits", "Harbour edits", "L4RA").unwrap();
        let st = a.state.as_mut().unwrap();
        let mut r = CustomRace::new("sprint", 1, RaceKind::Sprint);
        r.name = "Casino sprint".into();
        r.checkpoints = vec![Vec2::ZERO, Vec2::X * 100.0];
        st.session.map.races.push(r);
        crate::editor::commit(st, "New race");
        assert!(a.close_requested());
    }
    let mut s = Studio::new(maps, Some("harbour-edits"));
    let e = editor(&s, sc);
    s.attach_editor(e);
    s
}

fn key(k: egui::Key, ctrl: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if ctrl { egui::Modifiers::COMMAND } else { egui::Modifiers::NONE },
    }
}

fn press(s: &mut Studio, size: (u32, u32), events: Vec<egui::Event>) {
    s.frame(raw_input(size, 1.0, 0, events));
}

/// World and Races drawn through the screenshot-matrix kit: six sizes, the mouse, the keys and the pad.
#[test]
fn world_hosts_the_map_editor_at_every_review_size() {
    for ws in [Workspace::World, Workspace::Races] {
        let mut scratches = Vec::new();
        let mut n = 0;
        let drawn = matrix::page(
            &format!("{ws:?}"),
            3,
            |size, input| {
                n += 1;
                let sc = Scratch::new(&format!("studio-world-{}-{ws:?}-{input:?}-{n}", size.label()));
                let mut s = studio(&sc);
                scratches.push(sc);
                s.nav.workspace = ws;
                s
            },
            |s, l, size, _| {
                let mut bad = vec![];
                if !s.editing() {
                    bad.push("the editor did not open the mod".to_string());
                    return bad;
                }
                bad.extend(l.problems());
                let app = &s.editor.as_ref().unwrap().app;
                if !app.untaken.is_empty() {
                    bad.push(format!("untaken: {:?}", app.untaken));
                }
                // The editor's toolbar fits the toolbar row; its view lies in Studio's view.
                let fit = menu::toolbar_fit(&s.ctx).expect("the editor's toolbar was laid out");
                bad.extend(fit.problems());
                if !l.toolbar.unwrap().expand(1.0).contains_rect(fit.bar) {
                    bad.push(format!("toolbar {:?} outside its row", fit.bar));
                }
                if !l.view.expand(1.0).contains_rect(app.view_rect) {
                    bad.push(format!("{:?} outside {:?}", app.view_rect, l.view));
                }
                if app.view_rect.width() < 400.0 || app.view_rect.height() < 200.0 {
                    bad.push(format!("the view is only {:?}", app.view_rect));
                }
                let mode = app.state.as_ref().unwrap().mode;
                if mode != if ws == Workspace::Races { Mode::Races } else { Mode::Props } {
                    bad.push(format!("mode {mode:?}"));
                }
                // The address bar names where the window is.
                let c = s.crumbs();
                if c[..3] != ["Harbour edits".to_string(), ws.name().to_string(), "L4RA".to_string()] {
                    bad.push(format!("crumbs {c:?} at {}", size.label()));
                }
                if ws == Workspace::Races
                    && (c.get(3).map(String::as_str) != Some("Casino sprint")
                        || s.address().to_string() != "ob://harbour-edits/race/harbour-edits:sprint")
                {
                    bad.push(format!("the race is not named: {c:?}"));
                }
                if !s.close_requested() {
                    bad.push("close is not offered".into());
                }
                bad
            },
        );
        assert!(drawn >= 12, "{ws:?}: {drawn}");
    }
}

#[test]
fn into_and_out_of_world_by_keyboard_and_pad() {
    let sc = Scratch::new("studio-world-nav");
    let size = (1280, 800);
    let mut s = studio(&sc);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.nav.workspace, Workspace::Home);
    assert!(!s.editing());
    // Ctrl+2: World, the editor on the open mod.
    press(&mut s, size, vec![key(egui::Key::Num2, true)]);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.nav.workspace, Workspace::World);
    assert!(s.editing());
    // Ctrl+Z is the editor's undo (the race made before).
    assert_eq!(s.editor.as_ref().unwrap().app.state.as_ref().unwrap().session.map.races.len(), 1);
    press(&mut s, size, vec![key(egui::Key::Z, true)]);
    assert!(s.editor.as_ref().unwrap().app.state.as_ref().unwrap().session.map.races.is_empty(), "undone");
    // The pad's Undo / Redo (Deck grips) too.
    s.pad(Pad::R4, InputKind::Deck);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.editor.as_ref().unwrap().app.state.as_ref().unwrap().session.map.races.len(), 1, "redone");
    // A single letter is the editor's tool key (W: Move), not the shell's.
    s.nav.mouse();
    press(&mut s, size, vec![key(egui::Key::W, false)]);
    frames(&mut s, size, 1.0, 1);
    let app = &s.editor.as_ref().unwrap().app;
    let tool = menu::current_tool(app.state.as_ref().unwrap(), &app.panels.props.borrow(), &app.panels.races.borrow());
    assert_eq!(tool, menu::Tool::Move);
    // RB: Races, the race tools forward; areas step through the editor's docks.
    s.pad(Pad::RB, InputKind::Xbox);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.nav.workspace, Workspace::Races);
    assert_eq!(s.editor.as_ref().unwrap().app.state.as_ref().unwrap().mode, Mode::Races);
    s.pad(Pad::RT, InputKind::Xbox);
    assert_ne!(s.nav.area, Area::View);
    // B never leaves the workspace; View goes back to World, Ctrl+1 out to Home.
    s.pad(Pad::B, InputKind::Xbox);
    s.pad(Pad::B, InputKind::Xbox);
    assert_eq!(s.nav.workspace, Workspace::Races);
    s.pad(Pad::View, InputKind::Xbox);
    assert_eq!(s.nav.workspace, Workspace::World);
    press(&mut s, size, vec![key(egui::Key::Num1, true)]);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.nav.workspace, Workspace::Home);
    assert!(!s.editing());
    // An item's address goes into the workspace that shows it.
    s.go(&Address::parse("ob://harbour-edits/race/harbour-edits:sprint").unwrap()).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Races);
    assert_eq!(s.editor.as_ref().unwrap().app.state.as_ref().unwrap().race, Some(0));
    assert!(s.go(&Address::parse("ob://harbour-edits/race/harbour-edits:nope").unwrap()).is_err());
    assert!(s.close_requested());
}

#[test]
fn ctrl_d_is_changes_inside_studio_and_duplicate_shows_no_key() {
    let sc = Scratch::new("studio-world-ctrl-d");
    // The editor in its own window: Duplicate is Ctrl+D.
    let own = App::new(sc.path().join("game"), sc.path().join("maps"), Box::new(|_, _| Ok(World::default())));
    assert_eq!(menu::duplicate_key(&own.ctx), "Ctrl+D");
    assert!(!menu::hosted(&own.ctx));
    // Hosted: one key, one meaning. Ctrl+D opens Changes; Duplicate (Edit, the prop menu) shows no key.
    let mut s = studio(&sc);
    assert!(menu::hosted(&s.ctx));
    assert_eq!(menu::duplicate_key(&s.ctx), "");
    let size = (1280, 800);
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    frames(&mut s, size, 1.0, 2);
    assert!(s.editing());
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap().mode = Mode::Props;
    frames(&mut s, size, 1.0, 1);
    press(&mut s, size, vec![key(egui::Key::D, true)]);
    assert_eq!(s.nav.workspace, Workspace::Changes);
}

fn names(s: &Studio) -> Vec<String> {
    menu::toolbar_fit(&s.ctx).expect("toolbar laid out").items.into_iter().map(|i| i.0).collect()
}

fn ed(s: &mut Studio) -> &mut crate::editor::state::EditorState {
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap()
}

#[test]
fn world_and_races_show_their_own_tools_layers_and_state() {
    use ob_studio::collision_view::Show;
    use crate::editor::state::Focus;
    let sc = Scratch::new("studio-world-races-distinct");
    let size = (1280, 800);
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    frames(&mut s, size, 1.0, 3);
    // World: the props' side; no race tools, Test race or Simulate in the toolbar.
    assert_eq!(ed(&mut s).focus, Focus::World);
    assert_eq!(ed(&mut s).mode, Mode::Props);
    let world = names(&s);
    assert!(world.contains(&"Move".to_string()) && world.contains(&"Drive here".to_string()), "{world:?}");
    for gone in ["Checkpoint", "Start", "Finish", "Grid", "Test race", "Simulate"] {
        assert!(!world.contains(&gone.to_string()), "World shows {gone}: {world:?}");
    }
    assert_eq!(super::world::focus_of(Workspace::World), Focus::World);
    assert_eq!(s.editor_tabs().iter().map(|t| t.0).collect::<Vec<_>>().contains(&"browser"), true);
    assert!(!s.editor_tabs().iter().any(|t| t.0 == crate::editor::sim::TAB));
    assert!(!s.editor_tabs().iter().any(|t| t.0 == crate::editor::race_strip::TAB), "the Race tab is Races'");
    // World: a selection, the collision layer, the camera.
    ed(&mut s).selection = vec![];
    ed(&mut s).collision = Show::All;
    ed(&mut s).camera.position.x += 123.0;
    let world_cam = ed(&mut s).camera;
    // Races: the race side; race tools, Test race and Simulate; the props' tab out; its own layers.
    s.workspace(Workspace::Races);
    frames(&mut s, size, 1.0, 3);
    assert_eq!(ed(&mut s).focus, Focus::Races);
    assert_eq!(ed(&mut s).mode, Mode::Races);
    assert_eq!(ed(&mut s).race, Some(0));
    assert_eq!(ed(&mut s).collision, Show::Off, "the collision layer belongs to World");
    let races = names(&s);
    for shown in ["Checkpoint", "Start", "Finish", "Grid", "Test race", "Simulate"] {
        assert!(races.contains(&shown.to_string()), "Races lacks {shown}: {races:?}");
    }
    assert_ne!(world, races);
    assert!(!s.editor_tabs().iter().any(|t| t.0 == "browser"));
    assert!(s.editor_tabs().iter().any(|t| t.0 == crate::editor::sim::TAB));
    assert!(s.editor_tabs().iter().any(|t| t.0 == crate::editor::race_strip::TAB), "Races has the Race tab");
    assert!(!world.is_empty());
    // The race branch alone in the left panel's rail labels.
    let labels = crate::editor::tree::rail_labels(Some(ed(&mut s)));
    assert_eq!(labels, ["Mod".to_string(), "Races 1".to_string()]);
    ed(&mut s).point =
        Some(ob_map::tools::map::ops::RacePoint { part: ob_map::tools::map::ops::RacePart::Checkpoint, index: 1 });
    ed(&mut s).camera.position.x -= 77.0;
    let races_cam = ed(&mut s).camera;
    // Back in World: its own camera and layer come back, the race's point is not there.
    s.workspace(Workspace::World);
    frames(&mut s, size, 1.0, 3);
    assert_eq!(ed(&mut s).collision, Show::All);
    assert_eq!(ed(&mut s).camera.position, world_cam.position);
    assert_eq!(ed(&mut s).point, None);
    assert_eq!(crate::editor::tree::rail_labels(Some(ed(&mut s))), ["Mod".to_string(), "Props 0".to_string()]);
    s.workspace(Workspace::Races);
    frames(&mut s, size, 1.0, 3);
    assert_eq!(ed(&mut s).camera.position, races_cam.position);
    assert_eq!(
        ed(&mut s).point,
        Some(ob_map::tools::map::ops::RacePoint { part: ob_map::tools::map::ops::RacePart::Checkpoint, index: 1 })
    );
    assert!(s.close_requested());
}

/// The game's neighbourhoods: the one under the camera in the address bar and the status bar, and Find ▸ Places
/// goes to each.
#[test]
fn the_neighbourhood_under_the_camera_is_named_and_find_goes_to_each() {
    use super::inside::FindItem;
    use ob_menus::tools::map::assets::{GivenAssets, Place};
    let sc = Scratch::new("studio-world-places");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    frames(&mut s, (1920, 1080), 1.0, 2);
    let place = |name: &str, x: f32| Place { name: name.into(), lo: Vec2::new(x, -50.0), hi: Vec2::new(x + 100.0, 50.0) };
    {
        let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
        st.assets = Box::new(GivenAssets { places: vec![place("Beacon Hill", 0.0), place("City Core", 500.0)], ..Default::default() });
        st.camera.position = glam::Vec3::new(50.0, 0.0, 30.0);
    }
    assert_eq!(s.editor_crumbs(), ["L4RA", "Beacon Hill"]);
    let st = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    assert_eq!(st.place_name().as_deref(), Some("Beacon Hill"));
    // Find lists them under PLACES; picking one sends the view there.
    s.find_text = "core".into();
    assert_eq!(s.find_items(), [FindItem::Hood(1)]);
    s.find_run(FindItem::Hood(1));
    let st = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    assert_eq!(st.goal, Some(crate::editor::views::Goal::At(Vec2::new(550.0, 0.0))));
    // Outside every place: no name.
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.camera.position = glam::Vec3::new(5000.0, 0.0, 30.0);
    assert_eq!(st.place_name(), None);
}

/// Findings in the open mod's issues: one with a spot (Show goes there), one without.
fn with_findings(s: &mut Studio) {
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.session.issues = vec![
        ob_studio::session::Issue::at(
            ob_studio::session::Level::Warning,
            "The added prop XO_Cone (cone-1) floats 4.0 m above the ground, a long line that goes on for the whole dock".into(),
            None,
            Some(glam::Vec3::new(300.0, 0.0, 0.0)),
        ),
        ob_studio::session::Issue::at(ob_studio::session::Level::Info, "Nothing to show here".into(), None, None),
    ];
}

/// Where the text `word` was drawn: its centre.
fn drawn_at(out: &egui::FullOutput, word: &str) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, word: &str) -> Option<egui::Pos2> {
        match s {
            egui::Shape::Text(t) if t.galley.text() == word => Some(t.pos + t.galley.rect.center().to_vec2()),
            egui::Shape::Vec(list) => list.iter().find_map(|s| walk(s, word)),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|c| walk(&c.shape, word))
}

/// The Problems dock lists the findings with Show, as the Validation tab does; clicking it takes the camera there.
#[test]
fn the_problems_dock_shows_a_finding_like_validation_does() {
    let sc = Scratch::new("studio-problems-show");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    s.bottom_tab = super::shell::BottomTab::Problems;
    let size = (1280, 800);
    frames(&mut s, size, 1.0, 2);
    with_findings(&mut s);
    let (out, _) = frames(&mut s, size, 1.0, 2);
    let at = drawn_at(&out, super::words::SHOW).expect("Show is drawn");
    let before = s.editor.as_ref().unwrap().app.state.as_ref().unwrap().camera.position;
    let ev = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::PointerMoved(at)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(true)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(false)]));
    let after = s.editor.as_ref().unwrap().app.state.as_ref().unwrap().camera.position;
    assert_ne!(before, after, "Show moved the camera to the finding");
    // Only the finding with a spot has Show.
    let (out, _) = frames(&mut s, size, 1.0, 1);
    fn count(s: &egui::Shape) -> usize {
        match s {
            egui::Shape::Text(t) => usize::from(t.galley.text() == super::words::SHOW),
            egui::Shape::Vec(l) => l.iter().map(count).sum(),
            _ => 0,
        }
    }
    let n: usize = out.shapes.iter().map(|c| count(&c.shape)).sum();
    assert_eq!(n, 1);
}

/// The Problems dock with findings at the six review sizes, mouse, keys and pad: nothing leaves the dock.
#[test]
fn the_problems_dock_with_findings_fits_every_review_size() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "Problems with findings",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-problems-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s.bottom_tab = super::shell::BottomTab::Problems;
            s
        },
        |s, l, size, _| {
            with_findings(s);
            let (out, l2) = frames(s, (size.w, size.h), matrix::scale_of(size), 2);
            let mut bad = l2.problems();
            let (Some(dock), Some(at)) = (l.bottom, drawn_at(&out, super::words::SHOW)) else { return bad };
            if !dock.expand(1.0).contains(at) {
                bad.push(format!("Show at {at:?} is outside the dock {dock:?} at {}", size.label()));
            }
            bad
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

/// The Validation tab (the editor's tab in the bottom dock) with the race's own findings at the six review sizes:
/// its rows and Show buttons stay in the dock.
#[test]
fn the_validation_tab_with_findings_fits_every_review_size() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "Validation with findings",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-validation-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s
        },
        |s, l, size, _| {
            s.bottom_tab = super::shell::BottomTab::Editor;
            s.editor_pick_tab("validation");
            // Two rails with a gap between their ends on a flat world: a finding with a place for Show.
            let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
            st.session.world = ob_assets::world::World::flat(600.0);
            let rail = |id: &str, a: f32, b: f32| ob_map::tools::map::format::CollisionEdit::Wall {
                id: id.into(),
                region: "L4RA".into(),
                from: glam::Vec3::new(a, 30.0, 0.0),
                to: glam::Vec3::new(b, 30.0, 0.0),
                height: 2.0,
                surface: 0,
            };
            st.session.map.collision = vec![rail("rail-a", 100.0, 110.0), rail("rail-b", 111.0, 120.0)];
            let (out, l2) = frames(s, (size.w, size.h), matrix::scale_of(size), 2);
            let mut bad = l2.problems();
            // A dock too short for a row (the smallest window folds it down to its tabs) draws no body.
            let Some(dock) = l.bottom.filter(|d| d.height() >= 90.0) else { return bad };
            match drawn_at(&out, super::words::SHOW) {
                None => {
                    fn t(s: &egui::Shape, v: &mut Vec<String>) {
                        match s {
                            egui::Shape::Text(x) => v.push(x.galley.text().to_string()),
                            egui::Shape::Vec(l) => l.iter().for_each(|s| t(s, v)),
                            _ => {}
                        }
                    }
                    let mut v = vec![];
                    out.shapes.iter().for_each(|c| t(&c.shape, &mut v));
                    bad.push(format!("no Show in the Validation tab at {}: {v:?}", size.label()))
                }
                Some(at) if !dock.expand(1.0).contains(at) => bad.push(format!("Show at {at:?} outside {dock:?}")),
                Some(_) => {}
            }
            bad
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

/// The places layer over World (View ▸ Places): the layer is on, the camera looks at the places, and every place
/// shows (its marker inside the view); the selected one carries its name.
fn show_places(s: &mut Studio, size: (u32, u32), scale: f32) -> (egui::FullOutput, super::layout::Layout) {
    show_places_of(s, size, scale, crate::editor::places_tests::sample())
}

fn show_places_of(
    s: &mut Studio,
    size: (u32, u32),
    scale: f32,
    places: Vec<ob_studio::places::Place>,
) -> (egui::FullOutput, super::layout::Layout) {
    // The mod opens in the editor on the first frames.
    frames(s, size, scale, 3);
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.places.feed(places);
    st.places.on = true;
    st.places.selected = Some(2);
    st.camera = ob_core::draw::camera::Camera::looking_at(glam::Vec3::new(2.0, 0.0, 6.0), glam::Vec3::new(2.0, 38.0, 0.0));
    frames(s, size, scale, 3)
}

#[test]
fn the_places_layer_shows_every_place_at_every_review_size() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "World places",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-places-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s
        },
        |s, l, size, _| {
            let mut bad = vec![];
            let (out, _) = show_places(s, (size.w, size.h), matrix::scale_of(size));
            let app = &s.editor.as_ref().unwrap().app;
            let st = app.state.as_ref().unwrap();
            let proj = crate::editor::collision::Proj::Camera(st.camera, app.view_rect);
            let at = crate::editor::places::screen(&st.places, &proj, app.view_rect);
            for (p, a) in st.places.places().iter().zip(&at) {
                match a {
                    Some(a) if l.view.contains(*a) => {}
                    other => bad.push(format!("{} is not in the view: {other:?}", p.name)),
                }
            }
            if drawn_at(&out, "S1_SPRINT_1 +1").is_none() {
                bad.push("the selected place's name is not drawn".into());
            }
            bad
        },
    );
    assert!(drawn >= 6, "{drawn}");
}

/// A click on a place with no Data kind says why (the note under the view) and stays in World; a click on an event
/// start leaves World for the Data page. The tree's Places branch lists each place by name.
#[test]
fn a_click_on_a_place_opens_its_data_row_or_says_why() {
    let sc = Scratch::new("studio-places-click");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (1600, 900);
    let (_, _) = show_places(&mut s, size, 1.0);
    let at = |s: &Studio, i: usize| {
        let app = &s.editor.as_ref().unwrap().app;
        let st = app.state.as_ref().unwrap();
        let proj = crate::editor::collision::Proj::Camera(st.camera, app.view_rect);
        crate::editor::places::screen(&st.places, &proj, app.view_rect)[i].expect("on screen")
    };
    let click = |s: &mut Studio, p: egui::Pos2| {
        let b = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        press(s, size, vec![egui::Event::PointerMoved(p)]);
        press(s, size, vec![b(true)]);
        press(s, size, vec![b(false)]);
        // The editor's ask is taken by the shell on the frame after the click.
        frames(s, size, 1.0, 1);
    };
    let garage = at(&s, 0);
    click(&mut s, garage);
    let note = s.editor.as_ref().unwrap().app.state.as_ref().unwrap().places.note.clone();
    assert!(note.is_some_and(|n| n.contains("CRIB_1") && n.contains("no Data row")));
    assert_eq!(s.nav.workspace, Workspace::World);
    let start = at(&s, 2);
    click(&mut s, start);
    assert_eq!(s.nav.workspace, Workspace::Data, "the event start opens its Data row");
    assert_eq!(s.data.kind, "event");
}

fn editor_state(s: &mut Studio) -> &mut crate::editor::state::EditorState {
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap()
}

fn every_text(out: &egui::FullOutput) -> Vec<String> {
    fn walk(s: &egui::Shape, into: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => into.push(t.galley.text().to_string()),
            egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, into)),
            _ => {}
        }
    }
    let mut v = vec![];
    out.shapes.iter().for_each(|c| walk(&c.shape, &mut v));
    v
}

/// #183, moving places: a drag of a movable place is one step of the mod's history that writes `records/place.toml`; Esc puts
/// it back with no step; Ctrl+Z takes the step back and Ctrl+Y makes it again.
#[test]
fn dragging_a_place_is_one_undoable_step_written_as_the_places_overlay() {
    use ob_studio::places::{FILE, read_overlay};
    let sc = Scratch::new("studio-places-drag");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (1600, 900);
    show_places_of(&mut s, size, 1.0, crate::editor::places_tests::sample_movable());
    let icon = |s: &mut Studio, i: usize| {
        let app = &s.editor.as_ref().unwrap().app;
        let st = app.state.as_ref().unwrap();
        let proj = crate::editor::collision::Proj::Camera(st.camera, app.view_rect);
        crate::editor::places::screen(&st.places, &proj, app.view_rect)[i].expect("on screen")
    };
    let button = |p: egui::Pos2, pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let steps = |s: &mut Studio| editor_state(s).session.history.as_ref().unwrap().steps().len();
    let overlay = |s: &mut Studio| {
        let st = editor_state(s);
        read_overlay(st.session.history.as_ref().unwrap().doc(FILE).unwrap_or_default()).unwrap()
    };
    let before = steps(&mut s);
    let from = icon(&mut s, 0);
    let to = from + egui::vec2(70.0, 12.0);
    // Esc in the middle of a drag: everything is back, no step.
    press(&mut s, size, vec![egui::Event::PointerMoved(from)]);
    press(&mut s, size, vec![button(from, true)]);
    press(&mut s, size, vec![egui::Event::PointerMoved(from + egui::vec2(30.0, 5.0))]);
    press(&mut s, size, vec![egui::Event::PointerMoved(to)]);
    assert!(editor_state(&mut s).places.drag.is_some(), "the press became a drag");
    press(&mut s, size, vec![key(egui::Key::Escape, false)]);
    press(&mut s, size, vec![button(to, false)]);
    assert!(editor_state(&mut s).places.drag.is_none());
    assert_eq!(steps(&mut s), before, "Esc made no step");
    assert!(overlay(&mut s).entries.is_empty());
    // The drag itself.
    press(&mut s, size, vec![egui::Event::PointerMoved(from)]);
    press(&mut s, size, vec![button(from, true)]);
    press(&mut s, size, vec![egui::Event::PointerMoved(from + egui::vec2(30.0, 5.0))]);
    press(&mut s, size, vec![egui::Event::PointerMoved(to)]);
    press(&mut s, size, vec![button(to, false)]);
    press(&mut s, size, vec![]);
    assert_eq!(steps(&mut s), before + 1, "one step for the whole drag");
    let st = editor_state(&mut s);
    let h = st.session.history.as_ref().unwrap();
    assert_eq!(h.steps().last().unwrap().label, "Move CRIB_1 by dragging");
    let moved = overlay(&mut s);
    let keys: Vec<&str> = moved.entries.iter().map(|e| e.field.as_str()).collect();
    assert_eq!(keys, ["x", "y"], "only the position changes: {moved:?}");
    let at = icon(&mut s, 0);
    assert!(at.distance(to) < 2.0, "the icon stands where the pointer let go: {at:?} vs {to:?}");
    let by = editor_state(&mut s).places.places()[0].shift(&moved);
    assert!(by.x > 1.0 && by.length() < 400.0, "{by:?}");
    // Undo takes the move back, redo makes it again.
    assert!(crate::editor::undo::undo(editor_state(&mut s)));
    press(&mut s, size, vec![]);
    assert!(overlay(&mut s).entries.is_empty(), "undone");
    assert!(icon(&mut s, 0).distance(from) < 0.5, "the icon is back");
    assert!(crate::editor::undo::redo(editor_state(&mut s)));
    press(&mut s, size, vec![]);
    assert_eq!(overlay(&mut s), moved, "redone");
}

/// The selected place's panel: its fields with the risky ones labelled Experimental, and for an event start why
/// each event is open or locked, naming the rule. A seeded move shows as moved and the way back is offered.
#[test]
fn the_places_panel_labels_risky_fields_and_names_the_rule_of_a_lock() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "World places panel",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-places-panel-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s
        },
        |s, l, size, _| {
            let mut bad = vec![];
            let scale = matrix::scale_of(size);
            frames(s, (size.w, size.h), scale, 3);
            // Narrow windows fold the Inspector into a drawer: it is opened.
            s.nav.drawer_open = true;
            let st = editor_state(s);
            st.places.feed(crate::editor::places_tests::sample_movable());
            st.places.on = true;
            // A seeded move of the garage, as one step.
            let file = st.places.places()[0].plan_move(&st.places.overlay.0, glam::Vec2::new(-6.0 + 12.0, 30.0 - 8.0)).unwrap();
            crate::editor::places::write(st, "Move CRIB_1 by dragging", &file).unwrap();
            st.places.selected = Some(0);
            let (out, _) = frames(s, (size.w, size.h), scale, 3);
            let texts = every_text(&out);
            if l.right.is_some() || l.drawer.is_some() {
                for want in ["Place: CRIB_1", "Experimental", "Back to where the game puts it"] {
                    if !texts.iter().any(|t| t.contains(want)) {
                        bad.push(format!("{want:?} is not drawn for the moved garage"));
                    }
                }
                if !texts.iter().any(|t| t.starts_with("Moved by 12.00 m east, 8.00 m south")) {
                    bad.push(format!("the move is not stated: {texts:?}"));
                }
            }
            editor_state(s).places.selected = Some(2);
            let (out, _) = frames(s, (size.w, size.h), scale, 3);
            let texts = every_text(&out);
            if l.right.is_some() || l.drawer.is_some() {
                for want in ["Why is this locked", "S1_SPRINT_2 · locked", "S1_SPRINT_1 · opens"] {
                    if !texts.iter().any(|t| t.contains(want)) {
                        bad.push(format!("{want:?} is not drawn for the event start: {:?}", texts.iter().filter(|t| t.contains("lace") || t.contains("elected")).collect::<Vec<_>>()));
                    }
                }
                if !texts.iter().any(|t| t.contains("rule: A plain event needs a slot limit")) {
                    bad.push("the lock does not name its rule".into());
                }
            }
            bad
        },
    );
    assert!(drawn >= 6, "{drawn}");
}

/// Two districts a little ahead of the camera: an L-shaped one and a boxed one.
pub(crate) fn sample_districts() -> Vec<ob_studio::districts::District> {
    use ob_assets::frontend::career::triggers::{TRIGGER_POINTS, Trigger};
    use ob_formats::formats::hash::bin_hash;
    let zone = |name: &str, pts: &[(f32, f32)], min: (f32, f32), max: (f32, f32)| {
        let mut polygon = [glam::Vec2::ZERO; TRIGGER_POINTS];
        for (i, p) in pts.iter().enumerate() {
            polygon[i] = glam::Vec2::new(p.0, p.1);
        }
        Trigger {
            name: bin_hash(name),
            position: glam::Vec3::ZERO,
            gps: glam::Vec3::ZERO,
            min: glam::Vec2::new(min.0, min.1),
            max: glam::Vec2::new(max.0, max.1),
            polygon,
            points: pts.len() as u8,
        }
    };
    ob_studio::districts::from(&[
        zone("EL_NORTE", &[(-12.0, 30.0), (-1.0, 30.0), (-1.0, 38.0), (-6.0, 38.0), (-6.0, 50.0), (-12.0, 50.0)], (-12.0, 30.0), (-1.0, 50.0)),
        zone("AIRPORT", &[], (4.0, 34.0), (14.0, 48.0)),
    ])
}

/// The districts layer over World (View ▸ Districts): both outlines' names show inside the view, the panel of the
/// selected one gives its facts, its name, its corners, what is worth saying about a seeded edit and the way back, at
/// every review size.
#[test]
fn the_districts_layer_names_every_district_and_its_panel_edits_the_chosen_one() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "World districts",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-districts-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s
        },
        |s, l, size, _| {
            let mut bad = vec![];
            let scale = matrix::scale_of(size);
            frames(s, (size.w, size.h), scale, 3);
            s.nav.drawer_open = true;
            let st = editor_state(s);
            st.districts.feed(sample_districts());
            st.districts.on = true;
            st.districts.selected = Some(0);
            // A seeded step: the first corner over the airport.
            crate::editor::districts::sync(st);
            let own = st.districts.originals()[0].clone();
            let file = own.plan_move(&st.districts.file(), 1, glam::Vec2::new(60.0, 30.0)).unwrap();
            crate::editor::districts::write(st, "District EL_NORTE: corner 2", &file).unwrap();
            st.camera = ob_core::draw::camera::Camera::looking_at(glam::Vec3::new(2.0, 0.0, 6.0), glam::Vec3::new(2.0, 38.0, 0.0));
            let (out, _) = frames(s, (size.w, size.h), scale, 3);
            // The name may also be a row of the tree (outside the view): one drawn inside the view is the layer's.
            let named_in_view = |name: &str| {
                fn walk(s: &egui::Shape, name: &str, view: egui::Rect, hit: &mut bool) {
                    match s {
                        egui::Shape::Text(t) if t.galley.text() == name => *hit |= view.contains(t.pos + t.galley.rect.center().to_vec2()),
                        egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, name, view, hit)),
                        _ => {}
                    }
                }
                let mut hit = false;
                out.shapes.iter().for_each(|c| walk(&c.shape, name, l.view, &mut hit));
                hit
            };
            for name in ["EL NORTE", "AIRPORT"] {
                if !named_in_view(name) {
                    bad.push(format!("{name} is not named inside the view"));
                }
            }
            let texts = every_text(&out);
            if l.right.is_some() || l.drawer.is_some() {
                for want in ["District: EL_NORTE", "6 corners", "Driving in shows this name", "Back to the game's own", "Open its row in Data", "cannot lock the career"] {
                    if !texts.iter().any(|t| t.contains(want)) {
                        bad.push(format!("{want:?} is not drawn in the panel"));
                    }
                }
            }
            bad
        },
    );
    assert!(drawn >= 6, "{drawn}");
}

/// A click on a district's name selects it; the layer off draws and takes nothing.
#[test]
fn a_click_on_a_districts_name_selects_it_and_the_layer_off_takes_nothing() {
    let sc = Scratch::new("studio-districts-click");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (1600, 900);
    frames(&mut s, size, 1.0, 3);
    let st = editor_state(&mut s);
    st.districts.feed(sample_districts());
    st.camera = ob_core::draw::camera::Camera::looking_at(glam::Vec3::new(2.0, 0.0, 6.0), glam::Vec3::new(2.0, 38.0, 0.0));
    let (out, _) = frames(&mut s, size, 1.0, 3);
    assert!(drawn_at(&out, "AIRPORT").is_none() && editor_state(&mut s).districts.selected.is_none(), "off: nothing drawn");
    editor_state(&mut s).districts.on = true;
    let (out, _) = frames(&mut s, size, 1.0, 3);
    let (view, at) = {
        let l = &s.editor.as_ref().unwrap().app.view_rect;
        (*l, drawn_at(&out, "AIRPORT").expect("the name is drawn"))
    };
    assert!(view.contains(at), "{at:?} in {view:?}");
    let click = |down: bool| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [vec![egui::Event::PointerMoved(at)], vec![click(true)], vec![click(false)]] {
        press(&mut s, size, events);
    }
    assert_eq!(editor_state(&mut s).districts.selected, Some(1));
}

/// #183, editing districts: a drag of a corner is one step of the mod's history that writes `records/district.toml`, Esc puts it
/// back with no step, a drag of an edge's middle makes a corner there, and Ctrl+Z takes each step back. The findings
/// reach the Problems list.
#[test]
fn dragging_a_districts_corner_is_one_undoable_step_and_an_edges_middle_adds_one() {
    use crate::editor::districts::{Handle, handles_at};
    use ob_studio::districts::{FILE, read_overlay};
    let sc = Scratch::new("studio-districts-drag");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (1600, 900);
    frames(&mut s, size, 1.0, 3);
    let st = editor_state(&mut s);
    st.districts.feed(sample_districts());
    st.districts.on = true;
    st.districts.selected = Some(0);
    st.camera = ob_core::draw::camera::Camera::looking_at(glam::Vec3::new(2.0, 0.0, 6.0), glam::Vec3::new(2.0, 38.0, 0.0));
    frames(&mut s, size, 1.0, 3);
    let handle = |s: &Studio, corner: usize, middle: bool| {
        let app = &s.editor.as_ref().unwrap().app;
        let st = app.state.as_ref().unwrap();
        let proj = crate::editor::collision::Proj::Camera(st.camera, app.view_rect);
        let list = handles_at(&st.districts, &proj);
        list.iter().find(|h| h.0 == Handle { corner, middle }).expect("on screen").1
    };
    let button = |p: egui::Pos2, pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let steps = |s: &mut Studio| editor_state(s).session.history.as_ref().unwrap().steps().len();
    let overlay = |s: &mut Studio| {
        read_overlay(editor_state(s).session.history.as_ref().unwrap().doc(FILE).unwrap_or_default()).unwrap()
    };
    let start = |s: &mut Studio, from: egui::Pos2, to: egui::Pos2| {
        press(s, size, vec![egui::Event::PointerMoved(from)]);
        press(s, size, vec![button(from, true)]);
        press(s, size, vec![egui::Event::PointerMoved(from + (to - from) * 0.5)]);
        press(s, size, vec![egui::Event::PointerMoved(to)]);
    };
    let before = steps(&mut s);
    let from = handle(&s, 2, false);
    let to = from + egui::vec2(40.0, 10.0);
    start(&mut s, from, to);
    assert!(editor_state(&mut s).districts.drag.is_some(), "the press became a drag");
    press(&mut s, size, vec![key(egui::Key::Escape, false)]);
    press(&mut s, size, vec![button(to, false)]);
    assert_eq!(steps(&mut s), before, "Esc made no step");
    assert!(overlay(&mut s).entries.is_empty() && handle(&s, 2, false).distance(from) < 0.5);
    // The corner.
    start(&mut s, from, to);
    press(&mut s, size, vec![button(to, false)]);
    press(&mut s, size, vec![]);
    assert_eq!(steps(&mut s), before + 1, "one step for the whole drag");
    let label = editor_state(&mut s).session.history.as_ref().unwrap().steps().last().unwrap().label.clone();
    assert_eq!(label, "District EL_NORTE: corner 3 by dragging");
    let moved = overlay(&mut s);
    assert_eq!(moved.entries.iter().map(|e| e.field.as_str()).collect::<Vec<_>>(), ["p.2.x", "p.2.y"]);
    assert!(handle(&s, 2, false).distance(to) < 2.0);
    // The middle of the edge after corner 1: a new corner there.
    let from = handle(&s, 0, true);
    let to = from + egui::vec2(5.0, 25.0);
    start(&mut s, from, to);
    press(&mut s, size, vec![button(to, false)]);
    press(&mut s, size, vec![]);
    assert_eq!(editor_state(&mut s).districts.districts()[0].outline.len(), 7);
    assert!(handle(&s, 1, false).distance(to) < 2.0);
    assert!(
        editor_state(&mut s).session.issues.iter().any(|i| i.text == ob_studio::districts::CANNOT_LOCK),
        "the Problems list has the districts' findings"
    );
    // Back, step by step.
    assert!(crate::editor::undo::undo(editor_state(&mut s)));
    press(&mut s, size, vec![]);
    assert_eq!(overlay(&mut s), moved);
    assert!(crate::editor::undo::undo(editor_state(&mut s)));
    press(&mut s, size, vec![]);
    assert!(overlay(&mut s).entries.is_empty());
    assert_eq!(editor_state(&mut s).districts.districts(), sample_districts());
    assert!(!editor_state(&mut s).session.issues.iter().any(|i| i.text == ob_studio::districts::CANNOT_LOCK));
}

/// The way from a place's and a district's panel into their Data rows.
#[test]
fn a_place_and_a_district_open_their_own_data_rows() {
    let sc = Scratch::new("studio-world-data-rows");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (1600, 900);
    frames(&mut s, size, 1.0, 3);
    for (kind, row) in [("district", "AIRPORT"), ("place", "CRIB_1")] {
        s.nav.workspace = Workspace::World;
        frames(&mut s, size, 1.0, 2);
        editor_state(&mut s).districts.ask =
            Some(crate::editor::places::Ask::Data(ob_studio::places::DataRow { kind, row: row.into() }));
        frames(&mut s, size, 1.0, 2);
        assert_eq!((s.nav.workspace, s.data.kind), (Workspace::Data, kind));
    }
}

/// The look buttons stay off the inspector's drawer, so its tabs can be read and pressed (a narrow window).
#[test]
fn the_look_bar_keeps_off_the_drawer() {
    let sc = Scratch::new("studio-look-bar-drawer");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    for size in [(960, 600), (1024, 768), (1280, 720)] {
        for open in [true, false] {
            s.nav.drawer_open = open;
            let (out, _) = frames(&mut s, size, 1.0, 3);
            let drawer = s.last.as_ref().unwrap().drawer;
            let app = &s.editor.as_ref().unwrap().app;
            let bar =
                s.ctx.data(|d| d.get_temp::<Option<egui::Rect>>(crate::editor::viewport::look_bar_id())).flatten();
            let bar = bar.unwrap_or_else(|| panic!("{size:?}, drawer {open}: no look bar"));
            assert!(app.view_rect.contains_rect(bar), "{size:?}, drawer {open}: {bar:?} in {:?}", app.view_rect);
            assert!(drawer.is_none_or(|d| !d.intersects(bar)), "{size:?}: {bar:?} over the drawer {drawer:?}");
            for chip in ["Auto", "Street", "Whole map", "Top", "Haze", "Work light", "Game look"] {
                let inside = out.shapes.iter().any(|c| match &c.shape {
                    egui::Shape::Text(t) => t.galley.text() == chip && bar.contains_rect(t.visual_bounding_rect()),
                    _ => false,
                });
                assert!(inside, "{size:?}, drawer {open}: {chip} is drawn outside the bar {bar:?}");
            }
            assert!(size.0 != 960 || drawer.is_some() == open, "the drawer is open at 960 wide");
        }
    }
}

/// The inspector's drawer over the view (a narrow window): a corner under it is neither drawn nor grabbed through it.
#[test]
fn a_corner_under_the_drawer_is_not_grabbed_through_it() {
    use crate::editor::districts::{Handle, handles_at};
    let sc = Scratch::new("studio-districts-drawer");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    let size = (960, 600);
    frames(&mut s, size, 1.0, 3);
    let st = editor_state(&mut s);
    st.districts.feed(sample_districts());
    st.districts.on = true;
    st.districts.selected = Some(0);
    let corner = |s: &Studio| {
        let app = &s.editor.as_ref().unwrap().app;
        let st = app.state.as_ref().unwrap();
        let proj = crate::editor::collision::Proj::Camera(st.camera, app.view_rect);
        let wanted = Handle { corner: 2, middle: false };
        handles_at(&st.districts, &proj).iter().find(|h| h.0 == wanted).map(|h| h.1)
    };
    // The camera moves sideways until the corner lies where the open drawer is.
    s.nav.drawer_open = true;
    frames(&mut s, size, 1.0, 2);
    let drawer = s.last.as_ref().unwrap().drawer.expect("a drawer at this size");
    let found = (-80..80).find_map(|x| {
        let x = x as f32;
        editor_state(&mut s).camera =
            ob_core::draw::camera::Camera::looking_at(glam::Vec3::new(x, 0.0, 6.0), glam::Vec3::new(x, 38.0, 0.0));
        corner(&s).filter(|p| drawer.shrink(40.0).contains(*p))
    });
    let at = found.expect("a view with the corner under the drawer");
    for (open, grabbed) in [(true, false), (false, true)] {
        s.nav.drawer_open = open;
        press(&mut s, size, vec![]);
        press(&mut s, size, vec![]);
        let button = |p: egui::Pos2, pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        press(&mut s, size, vec![egui::Event::PointerMoved(at)]);
        press(&mut s, size, vec![button(at, true)]);
        press(&mut s, size, vec![egui::Event::PointerMoved(at + egui::vec2(-12.0, 0.0))]);
        press(&mut s, size, vec![egui::Event::PointerMoved(at + egui::vec2(-20.0, 0.0))]);
        assert_eq!(editor_state(&mut s).districts.drag.is_some(), grabbed, "the drawer open: {open}");
        press(&mut s, size, vec![key(egui::Key::Escape, false)]);
        press(&mut s, size, vec![button(at, false)]);
    }
}

/// Something the editor refused stands over the view, where the drop was made, not only in the log.
#[test]
fn a_refused_drop_is_said_over_the_view() {
    let sc = Scratch::new("studio-refused");
    let mut s = studio(&sc);
    s.command(super::nav::Command::Workspace(Workspace::World), None);
    frames(&mut s, (1280, 800), 1.0, 2);
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.refuse(super::words::NO_GROUND_FOR_DROP);
    frames(&mut s, (1280, 800), 1.0, 1);
    assert_eq!(s.verdict.as_deref(), Some(super::words::NO_GROUND_FOR_DROP));
}

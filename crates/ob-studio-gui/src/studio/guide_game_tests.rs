//! Both tutorials walked from Home to the exported pack on the player's own city, every step by its button. A flat test
//! city has a road under every point and one base track where the test puts it; the real one has car parks, its own
//! prop names and dozens of tracks. Only the game itself is not started: a counted start stands for it.

use glam::{Vec2, Vec3};
use ob_assets::tools::map::edit::ray_ground;
use ob_assets::world::World;
use ob_map::tools::map::format::PropEdit;
use ob_studio::session::Level;

use super::Studio;
use super::guide::{self, Step, Tutorial};
use super::shell::HomeAct;
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use crate::editor::app::App;
use crate::testkit::Scratch;

const SIZE: (u32, u32) = (1600, 900);

fn studio(sc: &Scratch) -> Studio {
    let maps = sc.path().join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    let mut s = Studio::new(maps.clone(), None);
    let root = crate::testkit::game_root();
    let app = App::new_in(s.ctx.clone(), root.clone(), maps, Box::new(|root, region| Ok(World::load(root, region)?)));
    s.attach_editor(app);
    s.mod_page.set_game(Some(root));
    s
}

/// F1, the step's button, then two frames with nothing clipped or overlapping.
fn f1(s: &mut Studio) {
    let key = egui::Event::Key {
        key: egui::Key::F1,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    s.frame(raw_input(SIZE, 1.0, 0, vec![key]));
    let (_, l) = frames(s, SIZE, 1.0, 2);
    assert!(l.problems().is_empty(), "{:?}: {:?}", s.nav.workspace, l.problems());
}

fn step(s: &Studio) -> Step {
    s.guide.as_ref().expect("the tutorial runs").step
}

/// The New mod dialog's Create, with the tutorial's name in it.
fn make_the_mod(s: &mut Studio, t: Tutorial) {
    frames(s, SIZE, 1.0, 2);
    s.home_act(HomeAct::StartTutorial(t));
    f1(s);
    assert_eq!(s.new_mod.as_ref().unwrap().name, t.mod_name());
    let enter = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    s.frame(raw_input(SIZE, 1.0, 0, vec![enter]));
    frames(s, SIZE, 1.0, 1);
    assert!(s.new_mod.is_none());
}

/// The top view open when a step moves the camera: leaving it must not put the old camera back.
fn from_the_top_view(s: &mut Studio, w: Workspace) {
    s.workspace(w);
    frames(s, SIZE, 1.0, 1);
    let app = &mut s.editor.as_mut().unwrap().app;
    let st = app.state.as_mut().expect("the mod is open on the real city");
    app.panels.viewport.set_look(st, "top");
    frames(s, SIZE, 1.0, 1);
}

/// A run was started and the mod exported: the last two steps.
fn drive_and_share(s: &mut Studio, sc: &Scratch) {
    crate::editor::testplay::count_start(&s.ctx);
    frames(s, SIZE, 1.0, 1);
    assert_eq!(step(s), Step::ShareIt);
    f1(s);
    assert_eq!(s.nav.workspace, Workspace::Mod);
    let zip = sc.path().join("out.zip");
    s.mod_page.export_to = zip.display().to_string();
    f1(s);
    assert!(zip.is_file(), "{:?}", s.mod_page.note);
    assert_eq!(step(s), Step::Done);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn your_first_mod_can_be_finished_on_the_real_city() {
    let sc = Scratch::new("guide-game-mod");
    let mut s = studio(&sc);
    make_the_mod(&mut s, Tutorial::FirstMod);
    from_the_top_view(&mut s, Workspace::World);
    assert_eq!(step(&s), Step::GoToStreet);
    f1(&mut s);
    assert_eq!(step(&s), Step::PlaceProp, "a road floor is in the view");
    let st = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    let at = ray_ground(&st.session.world, st.camera.position, st.camera.forward(), 300.0).expect("the street");
    assert!(at.distance(Vec3::from(guide::SPOT)) < 3.0, "the spot itself is in the middle, nothing before it: {at}");
    f1(&mut s);
    assert_eq!(step(&s), Step::DriveIt, "{:?}", s.verdict);
    let st = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    let [PropEdit::Add { position, .. }] = st.session.map.props.as_slice() else {
        panic!("{:?}", st.session.map.props)
    };
    assert!(Vec3::from(*position).distance(Vec3::from(guide::SPOT)) < 3.0, "{position:?}");
    // The tutorial's own prop is no problem of the mod.
    let (counts, lines) = (s.counts().unwrap(), s.problem_lines());
    assert_eq!((counts.problems, counts.warnings), (0, 0), "{lines:?}");
    drive_and_share(&mut s, &sc);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn your_first_race_can_be_finished_on_the_real_city() {
    let sc = Scratch::new("guide-game-race");
    let mut s = studio(&sc);
    make_the_mod(&mut s, Tutorial::FirstRace);
    from_the_top_view(&mut s, Workspace::Races);
    assert_eq!(step(&s), Step::BaseTrack);
    f1(&mut s);
    assert_eq!(step(&s), Step::PlaceStart, "{:?}", s.verdict);
    let spot = Vec3::from(guide::RACE_SPOT);
    let camera = |s: &Studio| s.editor.as_ref().unwrap().app.state.as_ref().unwrap().camera;
    let in_view = |s: &Studio, p: Vec3| {
        let c = camera(s);
        crate::editor::camera::project(&c, egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(937.0, 585.0)), p)
            .is_some_and(|q| (0.0..937.0).contains(&q.x) && (0.0..585.0).contains(&q.y))
    };
    assert!(in_view(&s, spot), "the camera looks at the place the start goes: {:?}", camera(&s));
    f1(&mut s);
    assert_eq!(step(&s), Step::RacePoints, "{:?}", s.verdict);
    f1(&mut s);
    assert_eq!(step(&s), Step::TestRace, "{:?}", s.verdict);
    let st = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    let r = &st.session.map.races[0];
    assert!(r.start.unwrap().position.distance(spot) < 5.0, "{:?}", r.start);
    assert_eq!(r.checkpoints.len(), guide::CHECKPOINTS_AT.len());
    // Studio's own points give no error and no warning.
    let bad: Vec<_> = st.session.issues.iter().filter(|i| i.level != Level::Info).map(|i| i.text.clone()).collect();
    assert!(bad.is_empty(), "{bad:?}");
    let finish = r.finish.unwrap().position;
    let cps: Vec<Vec2> = r.checkpoints.clone();
    for p in cps.iter().take(3) {
        assert!(in_view(&s, p.extend(spot.z)), "checkpoint {p} is in the view");
    }
    assert!((250.0..420.0).contains(&spot.distance(finish)), "{finish}");
    drive_and_share(&mut s, &sc);
}

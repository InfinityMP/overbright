//! Pop-out docks and shading modes: the saved state, a missing monitor, the keys and the pad, and each mode's code.

use std::path::PathBuf;

use ob_look::legends::InputKind;

use super::Studio;
use super::nav::{Area, Command, KEYS, Pad, key_command};
use super::shot::{frames, raw_input};
use super::windows::{Dock, Monitor, Placement, Shade, Windows, fit};
use super::workspace::Workspace;
use ob_map::tools::map::store;

fn maps(name: &str) -> PathBuf {
    let d = ob_testkit::temp_dir(format!("ob-studio-win-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("harbour-edits")).unwrap();
    std::fs::write(d.join("harbour-edits").join(store::FILE), "overbright-map 1\nname = Harbour edits\n").unwrap();
    d
}

fn mon(name: &str, x: i32, y: i32, w: u32, h: u32) -> Monitor {
    Monitor { name: name.into(), x, y, w, h }
}

fn place(x: i32, y: i32, w: u32, h: u32, m: &str) -> Placement {
    Placement { x, y, w, h, monitor: m.into() }
}

fn key(k: egui::Key, ctrl: bool, shift: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, shift, ..Default::default() },
    }
}

#[test]
fn pop_out_state_round_trips_through_the_file() {
    let mut w = Windows::default();
    assert!(w.pop_out(Dock::Runs) && w.pop_out(Dock::View));
    assert!(!w.pop_out(Dock::Runs), "already out");
    w.place(Dock::Runs, place(-1200, 40, 640, 480, "DP-2"));
    w.place(Dock::Log, place(10, 20, 900, 300, "eDP-1"));
    w.set_shade(Workspace::World, Shade::Wire);
    w.set_shade(Workspace::Races, Shade::Textured);
    let back = Windows::read(&w.write());
    assert_eq!(back, w);
    assert_eq!(back.open, vec![Dock::Runs, Dock::View]);
    // Docked back: no longer open, the place is kept for the next time.
    let mut w2 = back.clone();
    assert!(w2.dock_back(Dock::Runs) && !w2.dock_back(Dock::Runs));
    let again = Windows::read(&w2.write());
    assert!(!again.is_open(Dock::Runs));
    assert_eq!(again.placed.get(&Dock::Runs), back.placed.get(&Dock::Runs));
    // The game's look is the default and is not written.
    w2.set_shade(Workspace::World, Shade::Game);
    assert!(!w2.write().contains("world ="));
}

#[test]
fn a_file_that_is_wrong_gives_the_defaults() {
    assert_eq!(Windows::read("not toml ["), Windows::default());
    assert_eq!(Windows::read("version = 9\n[shading]\nworld = \"wire\"\n"), Windows::default());
    let w = Windows::read("version = 1\n[shading]\nworld = \"nonsense\"\n[popout.log]\nopen = true\nx = 1\n");
    assert_eq!(w.shade(Workspace::World), Shade::Game);
    assert!(w.is_open(Dock::Log), "open without a place still opens");
    assert!(w.placed.is_empty(), "a place missing a part is dropped");
}

#[test]
fn a_window_on_a_present_monitor_stays_where_it_is() {
    let ms = [mon("A", 0, 0, 1920, 1080), mon("B", 1920, 0, 2560, 1440)];
    let p = place(2000, 100, 800, 600, "B");
    assert_eq!(fit(&p, &ms), p);
    // Half off the edge but reachable: unchanged; the name follows the monitor it is mostly on.
    let p = place(1700, 100, 800, 600, "A");
    let f = fit(&p, &ms);
    assert_eq!((f.x, f.y, f.w, f.h), (1700, 100, 800, 600));
    assert_eq!(f.monitor, "B");
}

#[test]
fn a_window_on_an_unplugged_monitor_comes_back_onto_a_present_one() {
    // It was on a second monitor to the right; now only the laptop's is there.
    let only = [mon("eDP-1", 0, 0, 1920, 1080)];
    let f = fit(&place(3000, 200, 800, 600, "DP-2"), &only);
    assert_eq!(f.monitor, "eDP-1");
    assert!(f.x >= 0 && f.x + f.w as i32 <= 1920 && f.y >= 0 && f.y + f.h as i32 <= 1080, "{f:?}");
    assert_eq!((f.w, f.h), (800, 600));
    // One to the left (negative x) is gone too.
    let f = fit(&place(-1500, 50, 700, 500, "DP-1"), &only);
    assert!(f.x >= 0 && f.x + 700 <= 1920, "{f:?}");
    // A window larger than the monitor is made to fit it.
    let small = [mon("S", 0, 0, 1024, 600)];
    let f = fit(&place(5000, 5000, 2000, 1400, "Big"), &small);
    assert_eq!((f.w, f.h), (1024, 600));
    assert_eq!((f.x, f.y), (0, 0));
    // The monitor it had is still there but moved: back on that one, not the first.
    let moved = [mon("A", 0, 0, 1920, 1080), mon("B", 4000, 0, 1920, 1080)];
    let f = fit(&place(2100, 0, 800, 600, "B"), &moved);
    assert_eq!(f.monitor, "B");
    assert!(f.x >= 4000, "{f:?}");
    // No monitor listed: unchanged.
    let p = place(-9000, 5, 800, 600, "gone");
    assert_eq!(fit(&p, &[]), p);
}

#[test]
fn every_shading_mode_has_its_own_code_and_the_game_look_is_the_games() {
    let codes: Vec<u8> = Shade::ALL.iter().map(|s| s.code()).collect();
    assert_eq!(codes, vec![0, ob_render::render::SHADE_TEXTURED, ob_render::render::SHADE_UNLIT, ob_render::render::SHADE_VERTEX, ob_render::render::SHADE_WIRE]);
    assert_eq!(Shade::default(), Shade::Game);
    assert_eq!(Shade::default().code(), 0, "the default draws with the game's own shaders");
    // The key steps through them and round to the game's.
    let mut s = Shade::Game;
    for want in [Shade::Textured, Shade::Unlit, Shade::Vertex, Shade::Wire, Shade::Game] {
        s = s.next();
        assert_eq!(s, want);
    }
    for m in Shade::ALL {
        assert_eq!(Shade::from_key(m.key()), Some(m));
    }
}

#[test]
fn the_shading_key_is_kept_per_view() {
    let dir = maps("shade");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    frames(&mut s, size, 1.0, 1);
    s.workspace(Workspace::World);
    frames(&mut s, size, 1.0, 1);
    assert_eq!(key_command(super::nav::Key { key: egui::Key::F8, ctrl: false, shift: false, alt: false }), Some(Command::Shading));
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::F8, false, false)]));
    assert_eq!(s.shade(), Shade::Textured);
    s.workspace(Workspace::Races);
    assert_eq!(s.shade(), Shade::Game, "Races has its own");
    s.set_shade(Shade::Unlit);
    s.workspace(Workspace::World);
    assert_eq!(s.shade(), Shade::Textured);
    assert!(s.windows_dirty);
    // A workspace with no 3D view keeps none.
    s.workspace(Workspace::Home);
    s.set_shade(Shade::Wire);
    assert_eq!(s.windows.shading.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dock_pops_out_and_back_by_key_button_and_pad() {
    let dir = maps("pop");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    frames(&mut s, size, 1.0, 1);
    s.workspace(Workspace::World);
    s.bottom_tab = super::shell::BottomTab::Log;
    frames(&mut s, size, 1.0, 1);
    s.nav.area = Area::Bottom;
    assert_eq!(s.focused_dock(), Some(Dock::Log));
    // Ctrl+Shift+P.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::P, true, true)]));
    assert!(s.popped(Dock::Log) && s.windows_dirty);
    // The window it left draws on; the pop-out draws its own body.
    frames(&mut s, size, 1.0, 2);
    let (full, back) = s.popout_frame(Dock::Log, raw_input((900, 320), 1.0, 0, vec![]));
    assert!(!back && !full.shapes.is_empty());
    // Esc in the pop-out docks it back.
    let (_, back) = s.popout_frame(Dock::Log, raw_input((900, 320), 1.0, 0, vec![key(egui::Key::Escape, false, false)]));
    assert!(back && !s.popped(Dock::Log));
    // The pad: out again, B docks it back.
    s.pop_out(Dock::Browser);
    assert!(s.popout_pad(Dock::Browser, Pad::Down, InputKind::Xbox));
    let (_, back) = s.popout_frame(Dock::Browser, raw_input((560, 720), 1.0, 0, vec![]));
    assert!(!back, "a pad's arrow is a key in the pop-out, not a dock back");
    assert!(s.nav.legend(), "the pad was used: the legend shows");
    s.popout_pad(Dock::Browser, Pad::B, InputKind::Xbox);
    assert!(!s.popped(Dock::Browser));
    // Where a pop-out stands is news once.
    assert!(s.popout_placed(Dock::Runs, place(1, 2, 640, 480, "A")));
    assert!(!s.popout_placed(Dock::Runs, place(1, 2, 640, 480, "A")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_new_keys_are_in_the_table_without_a_clash() {
    for c in [Command::Shading, Command::PopOut] {
        let rows: Vec<_> = KEYS.iter().filter(|k| k.command == c).collect();
        assert_eq!(rows.len(), 1, "{c:?}");
        assert!(rows[0].pad.is_none());
    }
    let mut keys: Vec<&str> = KEYS.iter().map(|k| k.keys).collect();
    keys.sort();
    let n = keys.len();
    keys.dedup();
    // The two rows that share "Move" and the workspace row are the table's own repeats; ours are not among them.
    assert!(n - keys.len() <= 1, "a key listed twice");
}

//! The accessibility pass, headless: the six sizes at every UI size and in high contrast, the focus walk over every
//! page, every control's label, the settings on disk and through the page's keys.

use std::path::PathBuf;

use ob_look::legends::InputKind;
use ob_testkit::matrix::{self as kit, STANDARD};

use super::Studio;
use super::access::{self, Access, UiSize};
use super::layout;
use super::matrix;
use super::nav::{self, Area, Pad};
use super::settings::{self, ROWS, Row};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use crate::editor::theme::TEST_LOCK;
use ob_map::tools::map::store;

fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-access-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("harbour-edits")).unwrap();
    std::fs::write(d.join("harbour-edits").join(store::FILE), "overbright-map 1\nname = Harbour edits\n").unwrap();
    d
}

fn key(k: egui::Key, shift: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { shift, ..Default::default() },
    }
}

fn press(s: &mut Studio, size: (u32, u32), events: Vec<egui::Event>) {
    s.frame(raw_input(size, 1.0, 0, events));
}

/// The settings in force are put back when a test ends (even by a panic).
struct Restore(Access);
impl Drop for Restore {
    fn drop(&mut self) {
        access::set(self.0);
    }
}

/// Every page draws without a clip or an overlap at the six sizes, with the mouse, the keys and the pad, at each
/// UI size; the Settings page's rows stay inside its view.
#[test]
fn the_six_sizes_draw_at_every_ui_size() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    let dir = maps("sizes");
    let mut drawn = 0;
    for ui in UiSize::ALL {
        for ws in [Workspace::Settings, Workspace::Home, Workspace::Mod] {
            let name = format!("{ws:?} at UI size {}", ui.label());
            let report = kit::run(&name, &STANDARD, &matrix::INPUTS, |size, input| {
                let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                s.nav.workspace = ws;
                s.nav.input = input;
                let (_, l) = frames(&mut s, (size.w, size.h), matrix::scale_with(size, ui), 2);
                let mut problems = l.problems();
                let sc = matrix::scale_with(size, ui);
                let small = (size.w as f32 / sc) < layout::WINDOW_MIN.0 || (size.h as f32 / sc) < layout::WINDOW_MIN.1;
                assert_eq!(l.too_small, small);
                if !small && ws == Workspace::Settings {
                    assert_eq!(s.settings.drawn.len(), ROWS.len());
                    problems.extend(matrix::inside_view(&l, &s.settings.drawn));
                }
                problems
            });
            drawn += report.finish(&name);
        }
    }
    assert!(drawn >= 5 * 3 * 6 * 3, "{drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_six_sizes_draw_in_high_contrast() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    access::set_high_contrast(true);
    let dir = maps("hc");
    for ws in [Workspace::Settings, Workspace::Home, Workspace::World] {
        let name = format!("{ws:?} in high contrast");
        kit::run(&name, &STANDARD, &matrix::INPUTS, |size, input| {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.nav.workspace = ws;
            s.nav.input = input;
            let (out, l) = frames(&mut s, (size.w, size.h), matrix::scale_of(size), 2);
            let mut problems = l.problems();
            if !l.too_small {
                // The page really is black: the first filled shape is the page's own fill.
                let black = out.shapes.iter().any(|c| {
                    matches!(&c.shape, egui::Shape::Rect(r) if r.fill == egui::Color32::BLACK)
                });
                if !black {
                    problems.push("no black page fill".into());
                }
            }
            problems
        })
        .finish(&name);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The view's position beyond the area's own controls: a page's focused row.
fn view_row(s: &Studio) -> usize {
    match s.nav.workspace {
        _ if s.nav.area != Area::View => 0,
        Workspace::Home => s.home_focus,
        Workspace::Settings => s.settings.focus,
        Workspace::Mod => s.mod_page.focus,
        Workspace::Browser => s.browser.focus,
        Workspace::Agents => s.agents.focus,
        Workspace::Looks => s.looks.focus,
        Workspace::Hud => s.hud.focus,
        Workspace::Bench => s.bench.focus,
        Workspace::Cars => s.cars.focus,
        Workspace::Live => s.live.focus,
        Workspace::Career => s.career.col * 1000 + s.career.row,
        Workspace::Changes => s.changes.focus,
        Workspace::Data => s.data.row.unwrap_or(0),
        _ => 0,
    }
}

/// Tab from the rail's first control: on every page the focus moves on at every press, reaches every control the
/// areas drew, wears a ring that is on screen, and comes back to where it began.
#[test]
fn the_focus_walk_reaches_every_control_of_every_page() {
    let dir = maps("walk");
    for size in [(1920u32, 1080u32), (1280, 800)] {
        for ws in Workspace::ALL {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.workspace(ws);
            frames(&mut s, size, 1.0, 2);
            press(&mut s, size, vec![key(egui::Key::F6, false)]);
            s.nav.area = Area::Rail;
            s.spots.set(Area::Rail, 0);
            frames(&mut s, size, 1.0, 1);
            let l = s.last.clone().unwrap();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32, size.1 as f32));
            let start = (s.nav.area, s.spots.index(s.nav.area), view_row(&s));
            let mut seen = vec![start];
            let mut back = false;
            for _ in 0..600 {
                press(&mut s, size, vec![key(egui::Key::Tab, false)]);
                assert_eq!(s.nav.workspace, ws, "Tab never takes a control");
                let at = (s.nav.area, s.spots.index(s.nav.area), view_row(&s));
                if at == start {
                    back = true;
                    break;
                }
                assert!(!seen.contains(&at), "{ws:?} {size:?}: the walk met {at:?} twice before coming round");
                // The focused control of a shell area is drawn on screen.
                if let Some(r) = s.spots.focused_rect(s.nav.area).filter(|_| s.spots.count(s.nav.area) > 0) {
                    assert!(screen.contains_rect(r) || screen.intersects(r), "{ws:?} {size:?}: {at:?} at {r:?}");
                }
                seen.push(at);
            }
            assert!(back, "{ws:?} {size:?}: the walk did not come round");
            for a in nav::shown(&l).into_iter().filter(|a| *a != Area::View) {
                for i in 0..s.spots.count(a) {
                    assert!(seen.iter().any(|x| x.0 == a && x.1 == i), "{ws:?} {size:?}: {a:?} control {i} not reached");
                }
            }
            assert!(seen.len() >= 4, "{ws:?} {size:?}: {seen:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// ← → and Enter, and the pad's D-pad and A, change a setting; each choice lands in the file.
#[test]
fn the_settings_page_is_driven_by_keys_and_the_pad_and_kept() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    let before_pref = crate::editor::weak::pref();
    let dir = maps("page");
    crate::editor::weak::set_test_path(Some(dir.join("studio-settings.toml")));
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), None);
    s.workspace(Workspace::Settings);
    frames(&mut s, size, 1.0, 2);
    press(&mut s, size, vec![key(egui::Key::F6, false)]);
    // The view has the keys: ↓ to UI size, → one choice on.
    s.nav.area = Area::View;
    frames(&mut s, size, 1.0, 1);
    press(&mut s, size, vec![key(egui::Key::ArrowDown, false)]);
    assert_eq!(ROWS[s.settings.focus], Row::UiSize);
    press(&mut s, size, vec![key(egui::Key::ArrowRight, false)]);
    assert_eq!(access::current().ui_size, UiSize::P100);
    press(&mut s, size, vec![key(egui::Key::ArrowRight, false)]);
    assert_eq!(access::current().ui_size, UiSize::P125);
    press(&mut s, size, vec![key(egui::Key::ArrowLeft, false)]);
    assert_eq!(access::current().ui_size, UiSize::P100);
    // Enter on High contrast turns it on, and the look follows.
    press(&mut s, size, vec![key(egui::Key::ArrowDown, false)]);
    assert_eq!(ROWS[s.settings.focus], Row::HighContrast);
    press(&mut s, size, vec![key(egui::Key::Enter, false)]);
    assert!(access::current().high_contrast && crate::editor::theme::high_contrast());
    // The pad: D-pad down, A on Reduced motion.
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(ROWS[s.settings.focus], Row::ReducedMotion);
    s.pad(Pad::A, InputKind::Xbox);
    assert!(access::current().reduced_motion);
    // Every change was written: the file says what is in force.
    let text = std::fs::read_to_string(crate::editor::weak::path()).expect("the settings file");
    assert_eq!(access::from_text(&text), access::current());
    assert_eq!(crate::editor::weak::from_text(&text), crate::editor::weak::pref());
    // A click on a choice does the same as its key.
    s.settings_act(settings::Act(Row::UiSize, 0));
    assert_eq!(access::from_text(&std::fs::read_to_string(crate::editor::weak::path()).unwrap()).ui_size, UiSize::Auto);
    crate::editor::weak::set_pref(before_pref);
    crate::editor::weak::set_test_path(None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under Reduced motion a busy mark stands still: the same shapes at every time.
#[test]
fn reduced_motion_stops_the_busy_mark() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    let shapes = |time: f32| {
        let ctx = egui::Context::default();
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::draw::lamp(ui.painter(), egui::pos2(20.0, 20.0), 11.0, ob_look::lamp::Mark::Busy, time);
        });
        full.textures_delta.clear();
        format!("{:?}", full.shapes.iter().map(|c| format!("{:?}", c.shape)).collect::<Vec<_>>())
    };
    access::set_reduced_motion(false);
    assert_ne!(shapes(0.0), shapes(0.3), "the mark turns");
    access::set_reduced_motion(true);
    assert_eq!(shapes(0.0), shapes(0.3), "the mark stands still");
}

/// The accessibility tree of a frame: (role, label) of every node a person can act on.
fn actionable(out: &egui::FullOutput) -> Vec<(String, String)> {
    let Some(update) = &out.platform_output.accesskit_update else { return vec![] };
    update
        .nodes
        .iter()
        .filter(|(_, n)| {
            n.supports_action(egui::accesskit::Action::Click) || n.supports_action(egui::accesskit::Action::Focus)
        })
        .map(|(_, n)| (format!("{:?}", n.role()), n.label().unwrap_or_default().to_string()))
        .collect()
}

/// Every control a person can act on has a label in the accessibility tree, on every page, with each page's own
/// dialogs and menus open where there are some.
#[test]
fn every_control_has_a_label() {
    let dir = maps("labels");
    let mut checked = 0;
    for size in [(1920u32, 1080u32), (1280, 800)] {
        for ws in Workspace::ALL {
            for mod_open in [true, false] {
                let mut s = Studio::new(dir.clone(), mod_open.then_some("harbour-edits"));
                s.ctx.enable_accesskit();
                s.workspace(ws);
                let (out, _) = frames(&mut s, size, 1.0, 3);
                let nodes = actionable(&out);
                checked += nodes.len();
                let bad: Vec<_> = nodes.iter().filter(|n| n.1.trim().is_empty()).collect();
                assert!(bad.is_empty(), "{ws:?} {size:?} mod open {mod_open}: {} unlabeled: {bad:?}", bad.len());
            }
        }
    }
    assert!(checked > 200, "{checked} controls checked");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The HUD page once the game's HUD has been read (it reads it in the background): every control of it is
/// labelled too. (The page-wide check above may catch it still reading; this one waits.)
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_control_of_the_read_hud_page_has_a_label() {
    let dir = maps("hud-labels");
    for size in [(1920u32, 1080u32), (1280, 800)] {
        let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
        s.game = Some(Some(crate::testkit::game_root()));
        s.ctx.enable_accesskit();
        s.workspace(Workspace::Hud);
        for _ in 0..240 {
            frames(&mut s, size, 1.0, 1);
            if !s.hud.parts().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        assert!(!s.hud.parts().is_empty(), "the game's HUD was read");
        // A row chosen, so the element's fields are drawn too.
        s.hud.focus_row(3);
        let (out, _) = frames(&mut s, size, 1.0, 3);
        let nodes = actionable(&out);
        let bad: Vec<_> = nodes.iter().filter(|n| n.1.trim().is_empty()).collect();
        assert!(nodes.len() > 10 && bad.is_empty(), "{size:?}: {} of {} unlabeled: {bad:?}", bad.len(), nodes.len());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// --- Contrast of what is drawn ----------------------------------------------------------------------------

fn lin(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn lum(c: [f64; 3]) -> f64 {
    0.2126 * lin(c[0].round() as u8) + 0.7152 * lin(c[1].round() as u8) + 0.0722 * lin(c[2].round() as u8)
}

/// WCAG 2 contrast ratio of two opaque colours.
fn ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn flatten<'a>(s: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| flatten(x, out)),
        other => out.push(other),
    }
}

/// Every text of a frame against what it was drawn on: the filled rectangles under its middle, composited in paint
/// order from black. A text over a picture, a mesh or a callback (the 3D views) has no flat colour under it and is
/// left out. (what, ratio, colour of the text) of the texts that fall short of `min`.
fn weak_text(out: &egui::FullOutput, min: f64) -> (usize, Vec<String>) {
    let mut shapes = vec![];
    for c in &out.shapes {
        flatten(&c.shape, &mut shapes);
    }
    let (mut judged, mut bad) = (0, vec![]);
    for (i, sh) in shapes.iter().enumerate() {
        let egui::Shape::Text(t) = sh else { continue };
        let Some(sec) = t.galley.job.sections.first() else { continue };
        let mut fg = t.override_text_color.unwrap_or(sec.format.color);
        if fg == egui::Color32::PLACEHOLDER {
            fg = t.fallback_color;
        }
        let at = t.pos + t.galley.rect.center().to_vec2();
        let mut bg = [0.0f64; 3];
        let mut unknown = false;
        for under in &shapes[..i] {
            match under {
                egui::Shape::Rect(r) if r.rect.contains(at) && r.fill.a() > 0 => {
                    let a = f64::from(r.fill.a()) / 255.0;
                    for (k, v) in [r.fill.r(), r.fill.g(), r.fill.b()].into_iter().enumerate() {
                        bg[k] = bg[k] * (1.0 - a) + f64::from(v) * a;
                    }
                    unknown = false;
                }
                egui::Shape::Circle(c) if c.center.distance(at) <= c.radius && c.fill.a() > 0 => {
                    let a = f64::from(c.fill.a()) / 255.0;
                    for (k, v) in [c.fill.r(), c.fill.g(), c.fill.b()].into_iter().enumerate() {
                        bg[k] = bg[k] * (1.0 - a) + f64::from(v) * a;
                    }
                    unknown = false;
                }
                egui::Shape::Mesh(m) if m.calc_bounds().contains(at) => unknown = true,
                egui::Shape::Callback(c) if c.rect.contains(at) => unknown = true,
                _ => {}
            }
        }
        if unknown || fg.a() < 255 {
            continue;
        }
        judged += 1;
        let r = ratio([f64::from(fg.r()), f64::from(fg.g()), f64::from(fg.b())], bg);
        if r < min {
            bad.push(format!("{:?} {r:.2}:1 (text {fg:?}) on {:?}", t.galley.text(), bg.map(|c| c.round() as u8)));
        }
    }
    (judged, bad)
}

/// In high contrast every text of every workspace reads against what is under it at 7:1 (the AAA level the
/// colour tokens were chosen for), at the smallest and the largest standard window, with a mod open and without.
#[test]
fn every_text_reads_in_high_contrast() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    access::set_high_contrast(true);
    let dir = maps("contrast");
    let mut judged = 0;
    let mut bad = vec![];
    for size in [(960u32, 600u32), (1920, 1080)] {
        for ws in Workspace::ALL {
            for mod_open in [true, false] {
                let mut s = Studio::new(dir.clone(), mod_open.then_some("harbour-edits"));
                s.workspace(ws);
                let (out, _) = frames(&mut s, size, 1.0, 3);
                let (n, b) = weak_text(&out, 7.0);
                judged += n;
                bad.extend(b.into_iter().map(|t| format!("{ws:?} {size:?} mod {mod_open}: {t}")));
            }
        }
    }
    assert!(judged > 400, "{judged} texts judged");
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} texts under 7:1 in high contrast:\n{}", bad.len(), bad.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every workspace draws at the six sizes with the mouse, the keys and the pad, in the normal look and in high
/// contrast, with the shell's own clip and overlap check.
#[test]
fn every_workspace_draws_at_the_six_sizes_in_both_looks() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    let dir = maps("all");
    for hc in [false, true] {
        access::set_high_contrast(hc);
        for ws in Workspace::ALL {
            let name = format!("{ws:?}, high contrast {hc}");
            let drawn = matrix::page(
                &name,
                2,
                |_, input| {
                    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                    s.workspace(ws);
                    s.nav.input = input;
                    s
                },
                |_, _, _, _| vec![],
            );
            assert!(drawn > 0, "{name}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The performance overlay is off until chosen (nothing is measured), and on it shows its panel and fills its figures.
#[test]
fn the_performance_overlay_is_off_until_chosen() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    access::set_perf_overlay(false);
    let dir = maps("perf");
    // The page's choices are kept in a file: this test's own, never the player's.
    crate::editor::weak::set_test_path(Some(dir.join("studio-settings.toml")));
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    let (out, _) = frames(&mut s, size, 1.0, 4);
    assert_eq!(s.perf.figures().frames, 0, "off: nothing measured");
    assert!(!shown_text(&out, "Frame build"), "off: no panel");
    // On, by the page's row: the panel is in the next frames and the meter fills.
    s.settings_act(settings::Act(Row::PerfOverlay, 1));
    assert!(access::current().perf_overlay);
    let (out, _) = frames(&mut s, size, 1.0, 4);
    assert!(s.perf.figures().frames >= 3);
    assert!(shown_text(&out, "Frame build"), "on: the panel");
    // Off again: the meter is cleared and the panel gone.
    s.settings_act(settings::Act(Row::PerfOverlay, 0));
    let (out, _) = frames(&mut s, size, 1.0, 2);
    assert_eq!(s.perf.figures().frames, 0);
    assert!(!shown_text(&out, "Frame build"));
    crate::editor::weak::set_test_path(None);
    let _ = std::fs::remove_dir_all(&dir);
}

fn shown_text(out: &egui::FullOutput, word: &str) -> bool {
    let mut shapes = vec![];
    for c in &out.shapes {
        flatten(&c.shape, &mut shapes);
    }
    shapes.iter().any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text().contains(word)))
}

/// The system clipboard's seam: a paste event reaches a text field of the window (the New mod dialog's name), and
/// what a frame copies is what `clip` hands to the system.
#[test]
fn copy_and_paste_reach_the_text_fields() {
    let dir = maps("clip");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), None);
    frames(&mut s, size, 1.0, 2);
    let ctrl = |k: egui::Key| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    press(&mut s, size, vec![ctrl(egui::Key::N)]);
    assert!(s.new_mod.is_some(), "Ctrl+N opens the dialog");
    frames(&mut s, size, 1.0, 2);
    let out = s.frame(raw_input(size, 1.0, 0, vec![egui::Event::Paste("From the system".into())]));
    assert_eq!(s.new_mod.as_ref().unwrap().name, "From the system");
    assert!(crate::clip::copied(&out.platform_output).is_none());
    // Select all and copy: the frame's output carries the text for the system.
    s.frame(raw_input(size, 1.0, 0, vec![ctrl(egui::Key::A)]));
    let out = s.frame(raw_input(size, 1.0, 0, vec![egui::Event::Copy]));
    assert_eq!(crate::clip::copied(&out.platform_output).as_deref(), Some("From the system"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every rail entry at every standard size, in both looks: the entries stay inside the rail, none touches another,
/// the MAKE and SHARE headings are clear of them, and each entry's icon, name and key lines are inside its slot.
#[test]
fn the_rail_entries_never_overlap() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _r = Restore(access::current());
    let dir = maps("rail");
    let mut checked = 0;
    for hc in [false, true] {
        access::set_high_contrast(hc);
        for size in STANDARD.iter() {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            let (_, l) = frames(&mut s, (size.w, size.h), matrix::scale_of(*size), 2);
            if l.too_small {
                continue;
            }
            let (slots, heads) = layout::rail_slots(l.rail, l.rail_names);
            let what = format!("{}x{} high contrast {hc}", size.w, size.h);
            assert_eq!(slots.len(), Workspace::ALL.len(), "{what}: every rail entry has a slot");
            for (i, (w, r)) in slots.iter().enumerate() {
                assert!(l.rail.contains_rect(*r), "{what}: {w:?} {r:?} leaves the rail {:?}", l.rail);
                for (v, o) in &slots[i + 1..] {
                    assert!(!r.intersects(*o), "{what}: {w:?} {r:?} meets {v:?} {o:?}");
                }
                if l.rail_names {
                    assert!(r.height() >= layout::RAIL_ITEM_MIN, "{what}: {w:?} is {} high", r.height());
                    // The key line is the lowest and ends inside the slot, below the name line (`layout::rail_lines`).
                    let (ys, sizes) = layout::rail_lines(r.height());
                    assert!(ys[2] + sizes[1] / 2.0 <= r.height(), "{what}: {w:?}'s lines do not fit its slot");
                    assert!(ys[1] + sizes[0] / 2.0 <= ys[2] - sizes[1] / 2.0 + 1.5, "{what}: {w:?}'s name meets its key");
                    assert!(ys[0] + 9.0 <= ys[1] - sizes[0] / 2.0 + 1.0, "{what}: {w:?}'s icon meets its name");
                }
            }
            for (word, at) in &heads {
                let band = egui::Rect::from_center_size(*at, egui::vec2(60.0, 14.0));
                for (w, r) in &slots {
                    assert!(!band.intersects(*r), "{what}: {word} meets {w:?}");
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 8, "{checked} windows checked");
    let _ = std::fs::remove_dir_all(&dir);
}

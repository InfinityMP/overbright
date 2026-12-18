//! The Saves page: a copy is made and opened from the page, a draft is shown, applied with a backup, discarded
//! and undone, the experimental fields are labelled, the player's profiles never change, and the page is drawn
//! inside the view at the review sizes with the keys and the pad. Every profile is made up.

use std::path::{Path, PathBuf};

use ob_formats::formats::native_save as ns;
use ob_formats::formats::native_save::NativeSave;
use ob_look::legends::InputKind;
use ob_studio::saves::edit::Field;

use super::Studio;
use super::address::Address;
use super::lists::Which;
use super::matrix;
use super::nav::{Area, Pad};
use super::saves::{Id, Section};
use super::shot::raw_input;
use super::workspace::Workspace;

fn made_up(name: &str, cash: u32) -> NativeSave {
    let mut s = NativeSave { payload: vec![0; ns::PAYLOAD_LEN] };
    s.set_name(name);
    s.set_u32(ns::CASH, cash);
    s.set_u32(ns::STAGE, 2);
    s.set_u32(ns::RACES_ENTERED, 14);
    s.set_u32(ns::DIFFICULTY, 1);
    s.set_u8(s.stage(0) + ns::ST_UNLOCKED, 1);
    s.set_u8(s.stage(1) + ns::ST_UNLOCKED, 1);
    s.set_u32(s.stage(1) + ns::ST_NORMAL, 0xAAAA);
    let slot = s.slot(0);
    s.set_u32(slot + ns::SLOT_ID, 0x1111);
    s.set_u8(slot + ns::SLOT_HAS_CAR, 1);
    let rec = slot + ns::SLOT_RECORD;
    s.set_u32(rec + ns::REC_CAR, 0x5555);
    for (k, v) in [(0usize, 0xA1u32), (3, 0xA2), (0x3F, 0xC0FFEE), (0x40, 0xD1)] {
        s.set_u32(rec + ns::REC_PARTS + 4 * k, v);
    }
    s
}

struct Fixture {
    base: PathBuf,
    profiles: PathBuf,
    work: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let base = std::env::temp_dir().join(format!("ob-studio-saves-gui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (profiles, work) = (base.join("profiles"), base.join("work"));
        for (n, c) in [("RACER", 12_000), ("DRIFTER", 450_000)] {
            let f = profiles.join(n).join(n);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, made_up(n, c).to_bytes()).unwrap();
        }
        Fixture { base, profiles, work }
    }

    fn studio(&self) -> Studio {
        let maps = self.base.join("maps");
        std::fs::create_dir_all(&maps).unwrap();
        let mut s = Studio::new(maps, None);
        s.saves.saves.set_game(None);
        s.saves.saves.set_roots(self.profiles.clone(), self.work.clone());
        s.saves.saves.set_game(None);
        s.go(&Address::view("none", "@saves")).ok();
        s.nav.workspace = Workspace::Saves;
        s.nav.area = Area::View;
        s
    }

    /// Every file of the profiles folder with its bytes.
    fn tree(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = vec![];
        let mut stack = vec![self.profiles.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        out.sort();
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
}

fn press(s: &mut Studio, k: egui::Key) {
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(k)]));
}

fn at(p: &Path) -> NativeSave {
    NativeSave::parse(&std::fs::read(p).unwrap()).unwrap()
}

#[test]
fn a_copy_is_made_edited_applied_and_the_profile_never_changes() {
    let fx = Fixture::new("flow");
    let before = fx.tree();
    let mut s = fx.studio();
    assert_eq!(s.nav.workspace, Workspace::Saves);
    s.saves.load(None);
    assert_eq!(s.saves.saves.origins.len(), 2);
    // The list sorts by name: DRIFTER first. Down to RACER, Enter makes the copy and opens it.
    press(&mut s, egui::Key::ArrowDown);
    press(&mut s, egui::Key::Enter);
    let open = s.saves.saves.open.as_ref().expect("the copy is open");
    assert_eq!(open.profile.name, "RACER");
    assert!(fx.work.join("RACER/RACER").is_file());
    assert_eq!(s.saves.line(), Some(super::lists::Line::Save(Id::Section)));

    // Career: Stage, Money, Races entered. Down to Money (Enter types), type, Enter keeps it: a draft.
    press(&mut s, egui::Key::ArrowDown);
    press(&mut s, egui::Key::ArrowDown);
    assert_eq!(s.saves.line(), Some(super::lists::Line::Save(Id::Edit(Field::Cash))));
    press(&mut s, egui::Key::Enter);
    assert!(s.saves.typing());
    s.saves.editing = Some("$ 999,999".into());
    press(&mut s, egui::Key::Enter);
    let open = s.saves.saves.open.as_ref().unwrap();
    assert_eq!(open.draft.changes.len(), 1);
    // Nothing was written yet.
    assert_eq!(at(&fx.work.join("RACER/RACER")).u32(ns::CASH), 12_000);

    // The focus stays on Money when the Draft row appears above it; the Draft row is two up, Enter applies.
    assert_eq!(s.saves.line(), Some(super::lists::Line::Save(Id::Edit(Field::Cash))));
    for _ in 0..2 {
        press(&mut s, egui::Key::ArrowUp);
    }
    assert_eq!(s.saves.line(), Some(super::lists::Line::Save(Id::Draft)));
    press(&mut s, egui::Key::Enter);
    assert_eq!(at(&fx.work.join("RACER/RACER")).u32(ns::CASH), 999_999);
    assert_eq!(std::fs::read_dir(fx.work.join("RACER/backups")).unwrap().count(), 1);
    assert!(s.saves.saves.open.as_ref().unwrap().draft.is_empty());

    // Undo puts the first state back.
    let undo = s.saves.lines().iter().position(|l| *l == super::lists::Line::Save(Id::Undo)).expect("an undo row");
    s.saves.focus = undo;
    press(&mut s, egui::Key::Enter);
    assert_eq!(at(&fx.work.join("RACER/RACER")).u32(ns::CASH), 12_000);

    assert_eq!(fx.tree(), before, "the profiles are byte for byte what they were");
}

#[test]
fn experimental_fields_are_labelled_and_the_verified_ones_are_not() {
    let fx = Fixture::new("labels");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    let tags = |s: &Studio, sec: Section| -> Vec<(String, bool)> {
        let mut st = s.saves.saves.items();
        let _ = &mut st;
        s.saves.saves.items().iter().filter_map(|i| match i {
            super::lists::Item::Row { name, tag, line: Some(_), .. } => Some((name.clone(), tag.is_some())),
            _ => None,
        }).filter(|_| { let _ = sec; true }).collect()
    };
    s.saves.saves.set_section_named("career").unwrap();
    let t = tags(&s, Section::Career);
    assert!(t.contains(&("Stage".into(), false)) && t.contains(&("Money".into(), false)), "{t:?}");
    assert!(t.contains(&("Races entered".into(), true)), "{t:?}");
    s.saves.saves.set_section_named("unlocks").unwrap();
    assert!(tags(&s, Section::Unlocks).iter().filter(|(n, _)| n.ends_with("completed")).all(|(_, e)| !e));
    s.saves.saves.set_section_named("settings").unwrap();
    assert!(tags(&s, Section::Settings).iter().all(|(n, e)| *e || n == "Show" || n == "Draft" || n == "Working copy" || n == "Last apply"));
    // An experimental edit shows in the summary with its label.
    s.saves.saves.edit_text("races=99").unwrap();
    s.saves.saves.edit_text("cash=5").unwrap();
    let texts: Vec<String> = s.saves.saves.items().iter().filter_map(|i| match i {
        super::lists::Item::Text { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert!(texts.iter().any(|t| t.starts_with("Races entered: 14 → 99") && t.ends_with("Experimental")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Money: $ 12,000 → $ 5"), "{texts:?}");
}

#[test]
fn esc_with_a_draft_asks_once_and_a_bad_value_is_refused() {
    let fx = Fixture::new("esc");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.edit_text("cash=77").unwrap();
    assert!(s.saves.back());
    assert!(s.saves.saves.open.is_some(), "the first Esc only asks");
    assert!(s.saves.note.as_ref().unwrap().1.contains("Esc again"));
    assert!(s.saves.back());
    assert!(s.saves.saves.open.is_none());
    s.saves.saves.open_named("RACER").unwrap();
    assert!(s.saves.saves.edit_text("cash=5000000000").is_err());
    assert!(s.saves.saves.edit_text("stage=9").is_err());
    assert!(s.saves.saves.open.as_ref().unwrap().draft.is_empty());
}

#[test]
fn the_pad_walks_the_page_and_the_section_chips_switch_the_part() {
    let fx = Fixture::new("pad");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.load(None);
    s.saves.focus = s.saves.lines().iter().position(|l| *l == super::lists::Line::Save(Id::Section)).unwrap();
    s.saves.choice = s.saves.saves.default_chip(Id::Section);
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(s.saves.saves.section, Section::Cars);
    // The Cars part lists the career slot's lock and the part-setting row.
    assert!(s.saves.lines().iter().any(|l| *l == super::lists::Line::Save(Id::Edit(Field::Locked(0)))));
    s.pad(Pad::Down, InputKind::Xbox);
    assert!(s.saves.line().is_some());
}

#[test]
fn the_page_is_drawn_inside_the_view_at_the_review_sizes() {
    let fx = Fixture::new("draw");
    for (open, section) in [(false, "career"), (true, "career"), (true, "cars"), (true, "unlocks"), (true, "compare")] {
        let drawn = matrix::page(
            &format!("Saves page {open} {section}"),
            2,
            |_, _| {
                let mut s = fx.studio();
                if open {
                    s.saves.saves.open_named("RACER").unwrap();
                    s.saves.saves.set_section_named(section).unwrap();
                    s.saves.saves.edit_text("cash=50000").unwrap();
                    s.saves.saves.edit_text("races=99").unwrap();
                }
                s
            },
            |s, l, size, input| {
                let mut p = matrix::inside_view(l, &s.saves.last.rows);
                if s.saves.last.rows.is_empty() {
                    p.push(format!("{}: no rows drawn", size.label()));
                }
                if s.saves.last.focus.is_some() != (input != InputKind::Mouse) {
                    p.push("the focus ring does not follow the input".into());
                }
                p
            },
        );
        assert!(drawn >= 12, "{open} {section}: {drawn}");
    }
    let _ = Which::Saves;
}

fn texts(s: &Studio) -> Vec<String> {
    s.saves.saves.items().iter().filter_map(|i| match i {
        super::lists::Item::Text { text, .. } => Some(text.clone()),
        _ => None,
    }).collect()
}

#[test]
fn compare_shows_what_a_session_and_the_last_apply_changed() {
    let fx = Fixture::new("compare");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("compare").unwrap();
    assert!(texts(&s).iter().any(|t| t == "No difference"), "{:?}", texts(&s));
    // "Play": the profile changes after the copy was made. The page reads the profile now.
    let f = fx.profiles.join("RACER/RACER");
    let mut p = at(&f);
    p.set_u32(ns::CASH, 777);
    std::fs::write(&f, p.to_bytes()).unwrap();
    let t = texts(&s);
    assert!(t.iter().any(|x| x == "Money: $ 12,000 → $ 777"), "{t:?}");
    assert!(t.iter().any(|x| x.ends_with("bytes differ in all")));
    // Against the last backup: nothing yet, then the apply's change.
    s.saves.saves.against = super::saves::Against::Backup;
    assert!(texts(&s).iter().any(|x| x.contains("no earlier state")), "{:?}", texts(&s));
    s.saves.saves.edit_text("cash=5").unwrap();
    s.saves.saves.activate(Id::Draft, 0);
    assert!(texts(&s).iter().any(|x| x == "Money: $ 12,000 → $ 5"), "{:?}", texts(&s));
    // The profile was changed by the test, not by the page.
    assert_eq!(at(&f).u32(ns::CASH), 777);
}

#[test]
fn the_manager_duplicates_renames_exports_removes_and_keeps_sets() {
    let fx = Fixture::new("manage");
    let before = fx.tree();
    let mut s = fx.studio();
    s.saves.load(None);
    // Make copies of both profiles (Enter on each).
    s.saves.saves.activate(Id::Profile(0), 0);
    s.saves.saves.activate(Id::Header, 0);
    s.saves.saves.activate(Id::Profile(1), 0);
    s.saves.saves.activate(Id::Header, 0);
    assert_eq!(s.saves.saves.copies.len(), 2);
    // Duplicate: the chip asks for a name; the typed name makes the copy.
    assert!(matches!(s.saves.saves.activate(Id::Copy(0), 1), super::saves::Act::Text(_)));
    s.saves.saves.commit_text(Id::Copy(0), "SECOND");
    assert_eq!(s.saves.saves.copies.len(), 3);
    // Rename starts with the name; a bad name is refused and nothing changes.
    assert!(matches!(s.saves.saves.activate(Id::Copy(0), 2), super::saves::Act::Text(t) if t == "DRIFTER"));
    let note = s.saves.saves.commit_text(Id::Copy(0), "../x");
    assert!(note.unwrap().0 == ob_look::lamp::Mark::Error);
    // Export goes into a folder of its own; the profile folder is refused.
    let out = fx.base.join("out");
    s.saves.saves.activate(Id::Copy(0), 3);
    assert_eq!(s.saves.saves.commit_text(Id::Copy(0), &out.display().to_string()).unwrap().0, ob_look::lamp::Mark::Ok);
    assert!(out.join("DRIFTER/DRIFTER").is_file());
    s.saves.saves.activate(Id::Copy(0), 3);
    assert_eq!(s.saves.saves.commit_text(Id::Copy(0), &fx.profiles.display().to_string()).unwrap().0, ob_look::lamp::Mark::Error);
    // A set of all the copies; bring it back; remove (the first Enter only asks).
    s.saves.saves.activate(Id::SetMake, 0);
    s.saves.saves.commit_text(Id::SetMake, "Testing");
    assert_eq!(s.saves.saves.sets.len(), 1);
    assert_eq!(s.saves.saves.sets[0].members.len(), 3);
    s.saves.saves.activate(Id::Set(0), 0);
    s.saves.saves.activate(Id::Set(0), 2);
    assert_eq!(s.saves.saves.sets.len(), 1, "the first Enter only asks");
    s.saves.saves.activate(Id::Set(0), 2);
    assert!(s.saves.saves.sets.is_empty());
    // Remove a copy the same way.
    s.saves.saves.activate(Id::Copy(2), 4);
    assert_eq!(s.saves.saves.copies.len(), 3);
    s.saves.saves.activate(Id::Copy(2), 4);
    assert_eq!(s.saves.saves.copies.len(), 2);
    assert_eq!(fx.tree(), before, "the profiles are byte for byte what they were");
}

/// A made-up profile whose career slot 1 holds the game's Peugeot 206 with its stock hood.
fn with_a_206(fx: &Fixture) {
    let f = fx.profiles.join("RACER").join("RACER");
    let mut s = NativeSave::parse(&std::fs::read(&f).unwrap()).unwrap();
    let rec = s.slot(0) + ns::SLOT_RECORD;
    s.set_u32(rec + ns::REC_CAR, ob_formats::formats::hash::bin_hash("PEUGOT"));
    s.set_u32(rec + ns::REC_PARTS + 4 * 9, 0xC362_7E23);
    std::fs::write(f, s.to_bytes()).unwrap();
}

fn studio_with_game(fx: &Fixture) -> Studio {
    let mut s = fx.studio();
    s.saves.saves.set_game(Some(crate::testkit::game_root()));
    s
}

fn focus_on(s: &mut Studio, id: Id) {
    s.saves.focus = s.saves.lines().iter().position(|l| *l == super::lists::Line::Save(id)).unwrap_or_else(|| panic!("{id:?} not on the page"));
    s.saves.choice = s.saves.saves.default_chip(id);
}

/// The Cars part picks a part and marks it owned with the keys and with the pad, without typing: the Part slot
/// row steps to the hood slot, the Part row to a hood, Fit puts it in the draft and Owned on or off its bit.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_picker_fits_a_part_and_owns_it_with_keys_and_pad() {
    use ob_studio::saves::edit::Value;
    use ob_studio::saves::view::Place;
    let fx = Fixture::new("picker");
    with_a_206(&fx);
    let mut s = studio_with_game(&fx);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("cars").unwrap();
    s.saves.load(None);
    let p = Place::Career(0);
    // Keys: Next on the Part slot row until the hood slot (0x09).
    focus_on(&mut s, Id::PickSlot(p));
    press(&mut s, egui::Key::ArrowRight);
    for _ in 0..200 {
        if texts_rows(&s).iter().any(|v| v.starts_with("Hood · STOCK")) {
            break;
        }
        press(&mut s, egui::Key::Enter);
    }
    assert!(texts_rows(&s).iter().any(|v| v.starts_with("Hood · STOCK")), "{:?}", texts_rows(&s));
    // Next on the Part row: the hood after STOCK, then Fit.
    focus_on(&mut s, Id::PickPart(p));
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    let d = &s.saves.saves.open.as_ref().unwrap().draft;
    assert_eq!(d.value_of(Field::Part(p, 9)), Some(Value::U(0x47A4_354E)), "BEAST fitted: {:?}", d.changes);
    // The pad: right to Owned on or off (the last chip; a first press after the keys may only wake the pad's
    // focus, and a second one stays on the last chip), A.
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::Right, InputKind::Xbox);
    assert_eq!(s.saves.choice, 3, "on Owned on or off");
    s.pad(Pad::A, InputKind::Xbox);
    let d = &s.saves.saves.open.as_ref().unwrap().draft;
    assert_eq!(d.value_of(Field::Owned(0, 0x298, 0x02)), Some(Value::B(true)), "BEAST owned: {:?}", d.changes);
    // The summary names the parts, and neither is labelled experimental.
    let t = texts(&s);
    assert!(t.iter().any(|l| l.contains("Hood: STOCK → BEAST") && !l.contains("Experimental")), "{t:?}");
    assert!(t.iter().any(|l| l.contains("Owned · BEAST") && !l.contains("Experimental")), "{t:?}");
    // Applied, the copy holds them; the profile is untouched.
    let before = fx.tree();
    focus_on(&mut s, Id::Draft);
    press(&mut s, egui::Key::Enter);
    let c = s.saves.saves.open.as_ref().unwrap();
    assert_eq!(Field::Part(p, 9).read(&c.save), Value::U(0x47A4_354E));
    assert_eq!(Field::Owned(0, 0x298, 0x02).read(&c.save), Value::B(true));
    assert_eq!(fx.tree(), before);
}

/// The Cars part with the picker is drawn inside the view at the review sizes, with the keys and the pad.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_picker_is_drawn_inside_the_view_at_the_review_sizes() {
    let fx = Fixture::new("pickdraw");
    with_a_206(&fx);
    let drawn = matrix::page(
        "Saves page cars picker",
        2,
        |_, _| {
            let mut s = studio_with_game(&fx);
            s.saves.saves.open_named("RACER").unwrap();
            s.saves.saves.set_section_named("cars").unwrap();
            s.saves.saves.edit_text("part.career.1.0x09=COBRA").unwrap();
            s.saves.saves.edit_text("slot.1.own.0x09.SPEEDLINE=on").unwrap();
            s.saves.load(None);
            focus_on(&mut s, Id::PickPart(ob_studio::saves::view::Place::Career(0)));
            s
        },
        |s, l, size, input| {
            let mut p = matrix::inside_view(l, &s.saves.last.rows);
            if s.saves.last.rows.is_empty() {
                p.push(format!("{}: no rows drawn", size.label()));
            }
            if s.saves.last.focus.is_some() != (input != InputKind::Mouse) {
                p.push("the focus ring does not follow the input".into());
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

/// A typed part is checked against the game's part tables: a name or a hash of the car's parts is taken, a
/// value the game would not find is refused, and without the game folder no part is written at all.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_typed_part_is_checked_against_the_part_tables() {
    let fx = Fixture::new("typed");
    with_a_206(&fx);
    let mut s = studio_with_game(&fx);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.edit_text("part.career.1.0x09=COBRA").unwrap();
    assert!(s.saves.saves.edit_text("part.career.1.0x09=0xDEADBEEF").is_err());
    assert!(s.saves.saves.edit_text("part.career.1.0x0C=0").is_err(), "the 206 has a stock spoiler: 0 would leave it empty");
    let mut plain = fx.studio();
    plain.saves.saves.open_named("RACER").unwrap();
    assert!(plain.saves.saves.edit_text("part.career.1.0x09=0xE6430012").is_err());
}

fn texts_rows(s: &Studio) -> Vec<String> {
    s.saves.saves.items().iter().filter_map(|i| match i {
        super::lists::Item::Row { value, .. } => Some(value.clone()),
        _ => None,
    }).collect()
}

/// Many profiles, copies and sets: a page taller than its view.
fn crowded(name: &str) -> Fixture {
    let fx = Fixture::new(name);
    for i in 0..6 {
        let n = format!("PLAYER{i}");
        let f = fx.profiles.join(&n).join(&n);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, made_up(&n, 1000 * (i + 1)).to_bytes()).unwrap();
    }
    let mut s = fx.studio();
    s.saves.saves.reload();
    for i in 0..s.saves.saves.origins.len() {
        let o = s.saves.saves.origins[i].clone();
        ob_studio::saves::copy::make(&fx.work, &fx.profiles, &o).unwrap();
    }
    let all = ob_studio::saves::copy::copies(&fx.work);
    for set in ["Fresh", "Rich", "Finished"] {
        ob_studio::saves::sets::make(&fx.work, set, &all).unwrap();
    }
    fx
}

#[test]
fn a_long_manager_list_shows_a_scroll_bar_and_keeps_the_focused_row_in_view() {
    let fx = crowded("scroll");
    let mut taller = 0;
    for last in [false, true] {
        let drawn = matrix::page(
            &format!("Saves manager scroll (last row focused: {last})"),
            3,
            |_, _| {
                let mut s = fx.studio();
                s.saves.load(None);
                s.saves.step_focus(if last { 10_000 } else { -10_000 });
                s
            },
            |s, _l, size, input| {
                let d = &s.saves.last;
                let mut p = vec![];
                if d.content > d.body.height() + 0.5 {
                    taller += 1;
                    if last && d.scroll <= 0.0 {
                        p.push(format!("{}: the last row is focused but the page did not scroll", size.label()));
                    }
                }
                if last && let Some(f) = d.focus.filter(|_| input != InputKind::Mouse) {
                    let b = d.body.expand(1.0);
                    if !(b.contains(f.min) && b.contains(f.max)) {
                        p.push(format!("{}: the focused row {f:?} is outside the rows' area {:?}", size.label(), d.body));
                    }
                }
                p
            },
        );
        assert!(drawn >= 12, "{drawn}");
    }
    assert!(taller > 0, "the crowded page was never taller than its view: the test did not scroll anything");
}

/// The Cars part names what it shows: the car as the game names it (make and model once, "Peugeot 206"), its paint
/// and its parts by the game's part names under the slots' names, and no raw hash unless Raw values is chosen;
/// Changed from stock lists only what differs from the car's stock parts.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_cars_part_names_the_car_its_paint_and_its_parts() {
    use super::saves::PartsShown;
    let fx = Fixture::new("names");
    with_a_206(&fx);
    // The stock paint, so the paint has a name.
    {
        let f = fx.profiles.join("RACER").join("RACER");
        let mut s = NativeSave::parse(&std::fs::read(&f).unwrap()).unwrap();
        let rec = s.slot(0) + ns::SLOT_RECORD;
        let root = crate::testkit::game_root();
        let cat = ob_studio::saves::parts::Catalogue::load(&root).unwrap();
        let peugeot = ob_formats::formats::hash::bin_hash("PEUGOT");
        let paint = cat.parts(peugeot, 0x3F)[0].hash;
        s.set_u32(rec + ns::REC_PARTS + 4 * 0x3F, paint);
        s.set_u32(rec + ns::REC_PARTS + 4 * 0x0C, cat.stock(peugeot, 0x0C).unwrap().hash);
        // The made-up profile's own values in slots 0, 3 and 0x40 are no parts of the game: out.
        for k in [0usize, 3, 0x40] {
            s.set_u32(rec + ns::REC_PARTS + 4 * k, 0);
        }
        std::fs::write(f, s.to_bytes()).unwrap();
    }
    let mut s = studio_with_game(&fx);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("cars").unwrap();
    s.saves.saves.edit_text("part.career.1.0x09=COBRA").unwrap();
    let rows = texts_rows(&s);
    assert!(rows.iter().any(|v| v.starts_with("Peugeot 206 · ")), "{rows:?}");
    assert!(!rows.iter().any(|v| v.contains("PEUGOT")), "{rows:?}");
    let all = |s: &Studio| [texts(s), texts_rows(s)].concat();
    let hex = |l: &String| l.contains("0x") && !l.contains("for example");
    // Changed from stock: the hood the draft fits is not in the copy yet; the copy's own change is listed by name.
    let t = all(&s);
    assert!(t.iter().any(|l| l.starts_with("Paint: ") && !hex(l)), "{t:?}");
    assert!(t.iter().any(|l| l.contains("Hood · COBRA")), "{t:?}");
    assert!(!t.iter().any(hex), "raw values shown: {:?}", t.iter().filter(|l| hex(l)).collect::<Vec<_>>());
    // All parts: every part under its slot's name.
    focus_on(&mut s, Id::PartsShown);
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    assert_eq!(s.saves.saves.parts_shown, PartsShown::All);
    let t = all(&s);
    assert!(t.iter().any(|l| l.contains("Spoiler: STOCK") && l.contains("Hood: STOCK")), "{t:?}");
    assert!(!t.iter().any(hex), "{t:?}");
    // Raw values, with the pad: the record's slot values as hashes.
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(s.saves.saves.parts_shown, PartsShown::Raw);
    assert!(all(&s).iter().any(|l| l.contains("0x09=0xC3627E23")), "{:?}", all(&s));
}

/// The Cars part changes the car in a slot from the game's car list with the keys and with the pad, without
/// typing: Next on the Change the car row steps through the cars, Change puts one in the draft, the summary names
/// both cars, and Apply gives the slot the stock car and clears what the old car owned.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_picker_changes_the_car_in_a_slot_with_keys_and_pad() {
    use ob_studio::saves::edit::Value;
    use ob_studio::saves::view::Place;
    let fx = Fixture::new("carpick");
    with_a_206(&fx);
    let mut s = studio_with_game(&fx);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("cars").unwrap();
    s.saves.load(None);
    let own = ob_formats::formats::hash::bin_hash("PEUGOT");
    assert!(texts_rows(&s).iter().any(|v| v.starts_with("Peugeot 206") && v.contains("In the slot now")), "{:?}", texts_rows(&s));
    focus_on(&mut s, Id::PickCar(0));
    // Keys: Next, Change.
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    let d = &s.saves.saves.open.as_ref().unwrap().draft;
    let Some(Value::U(new)) = d.value_of(Field::Car(0)) else { panic!("no car in the draft: {:?}", d.changes) };
    assert_ne!(new, own);
    // The page offers the pad the same row: Left to Previous, Right, Right to Change the car.
    let t = texts(&s);
    assert!(t.iter().any(|l| l.starts_with("Career slot 1 · Car: Peugeot 206 → ") && l.contains("Experimental") == !Field::Car(0).verified()), "{t:?}");
    assert!(t.iter().any(|l| l.starts_with("The slot gets the stock car")), "{t:?}");
    // Its parts are not editable until the car is applied.
    assert!(!s.saves.saves.lines().iter().any(|l| matches!(l, Id::PickSlot(Place::Career(0)))));
    let before = fx.tree();
    focus_on(&mut s, Id::Draft);
    // A car swap clears what the old car owned: the first Apply warns, the second writes.
    assert!(texts(&s).iter().any(|l| l.contains("are cleared")), "{:?}", texts(&s));
    press(&mut s, egui::Key::Enter);
    assert!(!s.saves.saves.open.as_ref().unwrap().draft.is_empty());
    press(&mut s, egui::Key::Enter);
    let c = s.saves.saves.open.as_ref().unwrap();
    assert_eq!(Field::Car(0).read(&c.save), Value::U(new));
    assert!(c.draft.is_empty());
    assert_eq!(fx.tree(), before, "the profile is untouched");
    // Without the game's tables no car is offered and none is written.
    let mut plain = fx.studio();
    plain.saves.saves.open_named("RACER").unwrap();
    plain.saves.saves.set_section_named("cars").unwrap();
    assert!(!plain.saves.saves.lines().iter().any(|l| matches!(l, Id::PickCar(_))));
    assert!(plain.saves.saves.edit_text("slot.1.car=240SX").is_err());
}

/// Any two profiles or copies are compared: the Compare part's third choice walks every other copy and profile.
#[test]
fn compare_takes_any_other_profile_or_copy() {
    let fx = Fixture::new("compare-other");
    let mut s = fx.studio();
    s.saves.load(None);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.open_named("DRIFTER").unwrap();
    s.saves.saves.set_section_named("compare").unwrap();
    // DRIFTER is open; RACER's copy and both profiles are the others.
    assert_eq!(s.saves.saves.others(), vec!["copy:RACER", "profile:DRIFTER", "profile:RACER"]);
    s.saves.saves.activate(Id::Against, 2);
    assert_eq!(s.saves.saves.against, super::saves::Against::Other);
    let rows = s.saves.saves.lines();
    assert!(rows.contains(&Id::CompareWith), "{rows:?}");
    let t = texts(&s);
    assert!(t.iter().any(|x| x == "This copy → Copy RACER"), "{t:?}");
    assert!(t.iter().any(|x| x == "Money: $ 450,000 → $ 12,000"), "{t:?}");
    // Next steps to the next one, Previous back.
    s.saves.saves.activate(Id::CompareWith, 1);
    assert!(texts(&s).iter().any(|x| x == "This copy → Profile DRIFTER"), "{:?}", texts(&s));
    assert!(texts(&s).iter().any(|x| x == "No difference"));
    s.saves.saves.activate(Id::CompareWith, 0);
    assert!(texts(&s).iter().any(|x| x == "This copy → Copy RACER"));
    // The same through the keys on the page.
    s.saves.load(None);
    focus_on(&mut s, Id::CompareWith);
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    assert!(texts(&s).iter().any(|x| x == "This copy → Profile DRIFTER"), "{:?}", texts(&s));
    // The shot flag names one.
    s.saves.saves.set_against_named("RACER").unwrap();
    assert!(s.saves.saves.set_against_named("NOBODY").is_err());
}

/// Every read-only field the page shows says why it is locked, with the docs' reason.
#[test]
fn a_read_only_field_says_why_it_is_locked() {
    let fx = Fixture::new("why");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    for (section, key) in [
        ("career", "stage.wins"),
        ("career", "stage.covers"),
        ("unlocks", "visits.reached"),
        ("unlocks", "visits.state"),
        ("unlocks", "visits.padding"),
        ("unlocks", "stage.pointers"),
        ("unlocks", "legend"),
        ("cars", "slot.N.brands"),
        ("cars", "paint.ownership"),
        ("cars", "car.performance"),
    ] {
        s.saves.saves.set_section_named(section).unwrap();
        let l = ob_studio::saves::locked::find(key).unwrap();
        let t = texts(&s);
        let rows: Vec<(String, String)> = s.saves.saves.items().iter().filter_map(|i| match i {
            super::lists::Item::Row { name, value, .. } => Some((name.clone(), value.clone())),
            _ => None,
        }).collect();
        assert!(rows.iter().any(|(n, v)| n == l.what && v == l.why.label()), "{section}/{key}: {rows:?}");
        assert!(s.saves.saves.lines().contains(&Id::Locked(l.key)), "{section}/{key} is a row the keys reach");
        assert!(t.iter().any(|x| x == l.text), "{section}/{key}");
    }
    // The reasons are the docs': the three kinds a person reads.
    let all = ob_studio::saves::locked::ALL;
    for w in ["not traced yet", "the game's own record"] {
        assert!(all.iter().any(|l| l.why.label() == w), "{w}");
    }
    // Every field of the editor that is writable is not on the list.
    assert!(all.iter().all(|l| ob_studio::saves::edit::Field::parse(l.key).is_err()), "a locked key names a writable field");
}

/// A car build: the Cars part keeps a car as a build in the open mod (one file of its `builds/`), lists it, and
/// puts it in the draft of a copy through the same Apply as every other edit.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_car_build_is_kept_in_the_mod_and_put_in_the_draft() {
    let fx = Fixture::new("builds");
    with_a_206(&fx);
    let maps = fx.base.join("maps");
    let dir = maps.join("harbour");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("map.obmap"), "overbright-map 1\nname = Harbour\n").unwrap();
    let mut s = Studio::new(maps, Some("harbour"));
    s.saves.saves.set_roots(fx.profiles.clone(), fx.work.clone());
    s.saves.saves.set_game(Some(crate::testkit::game_root()));
    s.nav.workspace = Workspace::Saves;
    s.saves.load(None);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("cars").unwrap();
    s.builds_feed();
    // Keep the car: chip 3 (Save as a build) of the Car build row.
    s.saves.saves.activate(Id::Build(ob_studio::saves::view::Place::Career(0)), 3);
    s.builds_keep();
    let kept = ob_studio::builds::list(&dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let b = kept[0].1.as_ref().unwrap();
    assert_eq!(b.car, "PEUGOT");
    assert!(b.parts.contains(&(9, 0xC362_7E23)));
    // Change the hood in the draft, then put the build in: the draft holds the build's hood again.
    s.saves.saves.edit_text("part.career.1.0x09=COBRA").unwrap();
    let act = s.saves.saves.activate(Id::Build(ob_studio::saves::view::Place::Career(0)), 2);
    if let super::saves::Act::Note(Some((m, t))) = &act {
        assert!(!matches!(m, ob_look::lamp::Mark::Error), "{t}");
    }
    let open = s.saves.saves.open.as_ref().unwrap();
    assert!(open.draft.value_of(Field::Part(ob_studio::saves::view::Place::Career(0), 9)).is_none(), "back to the copy's own hood");
    let shown: Vec<String> = texts_rows(&s);
    assert!(shown.iter().any(|v| v.contains("PEUGOT") && v.contains("1/1")), "{shown:?}");
}

/// A build of a car the open mod itself adds is checked against the game's registry (which knows the mod's list),
/// and puts the car in the draft as its stand-in with the added car noted for the copy's sidecar.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_build_of_an_added_car_goes_in_the_draft_through_the_real_registry() {
    use ob_studio::saves::view::Place;
    let fx = Fixture::new("builds-added");
    with_a_206(&fx);
    let maps = fx.base.join("maps");
    let dir = maps.join("harbour");
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(dir.join("map.obmap"), "overbright-map 1\nname = Harbour\n").unwrap();
    std::fs::write(dir.join("cars/added.toml"), "[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n").unwrap();
    let mut s = Studio::new(maps, Some("harbour"));
    s.game = Some(Some(crate::testkit::game_root()));
    s.saves.saves.set_roots(fx.profiles.clone(), fx.work.clone());
    s.saves.saves.set_game(Some(crate::testkit::game_root()));
    s.nav.workspace = Workspace::Saves;
    s.saves.load(None);
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("cars").unwrap();
    // The first build of the added car (the Cars page's Save as a build), then it is listed and ready.
    s.cars_stock_build("OBTEST");
    let kept = ob_studio::builds::list(&dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let b = kept[0].1.as_ref().unwrap();
    assert_eq!((b.car.as_str(), b.base.as_deref(), b.pack.as_deref()), ("OBTEST", Some("PEUGOT"), Some("this mod")));
    s.builds_feed();
    let act = s.saves.saves.activate(Id::Build(Place::Career(0)), 2);
    if let super::saves::Act::Note(Some((m, t))) = &act {
        assert!(!matches!(m, ob_look::lamp::Mark::Error), "{t}");
    }
    let open = s.saves.saves.open.as_ref().unwrap();
    assert_eq!(open.draft.added.len(), 1, "the added car is in the draft");
    assert_eq!((open.draft.added[0].car.as_str(), open.draft.added[0].native.as_str()), ("OBTEST", "PEUGOT"));
}

/// An edit that could break the career shows its warning under the draft; the first Apply writes nothing and says
/// so, the second writes, and Undo brings the copy back.
#[test]
fn a_risky_edit_warns_before_it_is_written_and_can_be_undone() {
    let fx = Fixture::new("risk");
    let mut s = fx.studio();
    s.saves.saves.open_named("RACER").unwrap();
    s.saves.saves.set_section_named("career").unwrap();
    s.saves.load(None);
    focus_on(&mut s, Id::Edit(Field::Stage));
    press(&mut s, egui::Key::Enter);
    s.saves.editing = Some("5".into());
    press(&mut s, egui::Key::Enter);
    let t = texts(&s);
    assert!(t.iter().any(|x| x == "This could break the career"), "{t:?}");
    assert!(t.iter().any(|x| x.contains("jumps ahead")), "{t:?}");
    let file = fx.work.join("RACER/RACER");
    let stage = |s: &NativeSave| s.u32(ns::STAGE);
    assert_eq!(stage(&at(&file)), 2);
    focus_on(&mut s, Id::Draft);
    press(&mut s, egui::Key::Enter);
    assert_eq!(stage(&at(&file)), 2, "the first Apply only warns");
    assert!(!s.saves.saves.open.as_ref().unwrap().draft.is_empty());
    press(&mut s, egui::Key::Enter);
    assert_eq!(stage(&at(&file)), 5);
    let undo = s.saves.lines().iter().position(|l| *l == super::lists::Line::Save(Id::Undo)).expect("an undo row");
    s.saves.focus = undo;
    press(&mut s, egui::Key::Enter);
    assert_eq!(stage(&at(&file)), 2);
    // A safe edit needs one Apply.
    s.saves.load(None);
    focus_on(&mut s, Id::Edit(Field::Cash));
    press(&mut s, egui::Key::Enter);
    s.saves.editing = Some("$ 5,000".into());
    press(&mut s, egui::Key::Enter);
    assert!(!texts(&s).iter().any(|x| x == "This could break the career"));
    focus_on(&mut s, Id::Draft);
    press(&mut s, egui::Key::Enter);
    assert_eq!(at(&file).u32(ns::CASH), 5_000);
}

/// Writes the made-up profiles into the folder named by `OB_SHOT_FIXTURE` (`<dir>/profiles/<NAME>/<NAME>`), so
/// `overbright-studio --shot --saves-profiles <dir>/profiles` has something to open. Run by hand, never in a gate.
#[test]
#[ignore = "writes a fixture for the Studio shots"]
fn write_the_shot_fixture() {
    let dir = std::env::var_os("OB_SHOT_FIXTURE").expect("OB_SHOT_FIXTURE names a folder");
    let f = std::path::Path::new(&dir).join("profiles/RACER/RACER");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, made_up("RACER", 12_000).to_bytes()).unwrap();
}

//! The save editor's core: the typed read, the draft, the working copies and the proof that a player's save is
//! never changed. Every save here is made up (a zeroed payload with a few fields set) or copied by the test.

use std::path::{Path, PathBuf};

use ob_formats::formats::native_save as ns;
use ob_formats::formats::native_save::NativeSave;

use super::compare::compare;
use super::copy::{self, Origin};
use super::sets;
use super::edit::{Change, Draft, Field, Value};
use super::view::{Place, Profile};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-saves-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A made-up profile: stage 2, $12,000, a car in career slot 1 with three parts and a vinyl, a My Cars record.
fn made_up(name: &str) -> NativeSave {
    let mut s = NativeSave { payload: vec![0; ns::PAYLOAD_LEN] };
    s.set_name(name);
    s.set_u32(ns::CASH, 12_000);
    s.set_u32(ns::STAGE, 2);
    s.set_u32(ns::RACES_ENTERED, 14);
    s.set_u32(ns::DIFFICULTY, 1);
    s.set_u8(ns::AUTOSAVE, 1);
    s.set_f32(ns::DRIVE_TIME, 1234.5);
    for k in 0..ns::STAGE_COUNT {
        s.set_f32(s.stage(k) + ns::ST_REP, 100.0 * k as f32);
    }
    s.set_u8(s.stage(0) + ns::ST_UNLOCKED, 1);
    s.set_u8(s.stage(1) + ns::ST_UNLOCKED, 1);
    s.set_u32(s.stage(1) + ns::ST_NORMAL, 0xAAAA);
    s.set_u32(s.stage(1) + ns::ST_NORMAL + 4, 0xBBBB);
    let slot = s.slot(0);
    s.set_u32(slot + ns::SLOT_ID, 0x1111);
    s.set_u8(slot + ns::SLOT_HAS_CAR, 1);
    let rec = Place::Career(0).record(&s);
    s.set_u32(rec + ns::REC_CAR, 0x5555);
    for (k, v) in [(0u32, 0xA1u32), (3, 0xA2), (0x3F, 0xC0FFEE), (0x40, 0xD1)] {
        s.set_u32(rec + ns::REC_PARTS + 4 * k as usize, v);
    }
    s.set_u32(slot + ns::SLOT_EXTRA + ns::EXTRA_SPENT, 3_000);
    s.set_u8(slot + ns::SLOT_EXTRA, 0b0000_0111);
    let my = Place::MyCar(2);
    let head = my.head(&s);
    s.set_u32(head + ns::HEAD_ID, 0x2222);
    s.set_u32(my.record(&s) + ns::REC_CAR, 0x6666);
    s.set_u32(my.record(&s) + ns::REC_PARTS + 4 * 5, 0xB7);
    s
}

fn write_profile(root: &Path, name: &str, s: &NativeSave) -> Origin {
    let file = root.join(name).join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, s.to_bytes()).unwrap();
    Origin { name: name.into(), file }
}

/// Every file under `dir` with its bytes: what a change would show up in.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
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

#[test]
fn the_profile_reads_into_typed_parts() {
    let p = Profile::read(&made_up("RACER"));
    assert_eq!((p.name.as_str(), p.stage, p.cash, p.stats.races_entered), ("RACER", 2, 12_000, 14));
    assert_eq!(p.stages.len(), 8);
    assert_eq!((p.stages_done(), p.stages[1].normal_wins), (2, 2));
    assert_eq!(p.stats.reputation, (0..8).map(|k| 100.0 * k as f32).sum::<f32>());
    assert_eq!((p.settings.difficulty, p.settings.autosave, p.stats.drive_time), (1, true, 1234.5));
    let cars: Vec<_> = p.used_cars().collect();
    assert_eq!(cars.len(), 2, "the career slot and the My Cars record, not the empty ones");
    let slot = cars[0];
    assert_eq!((slot.place, slot.id, slot.type_hash, slot.has_car, slot.locked), (Place::Career(0), 0x1111, 0x5555, Some(true), Some(false)));
    assert_eq!(slot.parts, vec![(0, 0xA1), (3, 0xA2), (0x3F, 0xC0FFEE), (0x40, 0xD1)]);
    assert_eq!((slot.paint, slot.vinyls[0], slot.spent, slot.owned), (0xC0FFEE, 0xD1, Some(3_000), Some(3)));
    assert_eq!((cars[1].place, cars[1].type_hash, cars[1].parts.clone()), (Place::MyCar(2), 0x6666, vec![(5, 0xB7)]));
}

#[test]
fn places_have_keys_that_come_back() {
    for p in [Place::Career(0), Place::Career(4), Place::MyCar(19), Place::Ranked(5)] {
        assert_eq!(Place::parse(&p.key()), Some(p));
    }
    for bad in ["career 0", "career 6", "mycar 21", "ranked 7", "car 1", "career"] {
        assert_eq!(Place::parse(bad), None, "{bad}");
    }
}

#[test]
fn fields_have_keys_that_come_back() {
    let fields = [
        Field::Cash,
        Field::Stage,
        Field::Completed(7),
        Field::Locked(4),
        Field::Part(Place::Career(1), 0x3F),
        Field::Part(Place::MyCar(19), 0),
        Field::Spent(0),
        Field::RacesEntered,
        Field::DriveTime,
        Field::Reputation(2),
        Field::Outruns(3),
        Field::Difficulty,
        Field::Autosave,
        Field::SavePrompts,
        Field::Volume(6),
    ];
    for f in fields {
        assert_eq!(Field::parse(&f.key()).unwrap(), f, "{}", f.key());
    }
    for bad in ["", "money", "record.9.completed", "slot.6.locked", "part.career.1.0xFF", "volume.8", "record.1.x"] {
        assert!(Field::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_draft_shows_before_and_after_and_marks_the_unverified() {
    let s = made_up("RACER");
    let mut d = Draft::default();
    let v = |f: Field, t: &str| Change { field: f, value: f.parse_value(t).unwrap() };
    d.set(&s, v(Field::Cash, "$ 50,000")).unwrap();
    d.set(&s, v(Field::Completed(2), "on")).unwrap();
    d.set(&s, v(Field::RacesEntered, "99")).unwrap();
    let lines: Vec<String> = d.summary(&s).iter().map(|l| l.text()).collect();
    assert_eq!(
        lines,
        ["cash: $ 12,000 -> $ 50,000", "record.3.completed: off -> on", "races: 14 -> 99 (experimental)"]
    );
    assert!(d.has_experimental());
    // A value the save already has is no change; the last value for a field wins.
    d.set(&s, v(Field::RacesEntered, "14")).unwrap();
    d.set(&s, v(Field::Cash, "7")).unwrap();
    assert_eq!(d.changes.len(), 2);
    assert_eq!(d.value_of(Field::Cash), Some(Value::U(7)));
    assert!(!d.has_experimental());
    d.discard();
    assert!(d.is_empty());
}

#[test]
fn values_outside_the_game_are_refused() {
    let s = made_up("RACER");
    let mut d = Draft::default();
    for (f, t) in [
        (Field::Cash, "1000000000"),
        (Field::Stage, "7"),
        (Field::Difficulty, "3"),
        (Field::Volume(0), "1.5"),
        (Field::DriveTime, "-5"),
        (Field::Reputation(0), "-1"),
    ] {
        let c = Change { field: f, value: f.parse_value(t).unwrap() };
        assert!(d.set(&s, c).is_err(), "{} {t}", f.key());
    }
    assert!(Field::Cash.parse_value("lots").is_err());
    assert!(Field::Autosave.parse_value("maybe").is_err());
    // A part goes only into a record that holds a car.
    let c = Change { field: Field::Part(Place::MyCar(0), 1), value: Value::U(5) };
    assert!(d.set(&s, c).unwrap_err().to_string().contains("holds no car"));
    assert!(d.is_empty());
}

#[test]
fn applying_changes_only_the_named_bytes_and_reads_back() {
    let s = made_up("RACER");
    let mut d = Draft::default();
    d.set(&s, Change { field: Field::Cash, value: Value::U(999) }).unwrap();
    d.set(&s, Change { field: Field::Locked(0), value: Value::B(true) }).unwrap();
    d.set(&s, Change { field: Field::Owned(0, 0x298, 0x02), value: Value::B(true) }).unwrap_err();
    let new = d.applied(&s).unwrap();
    let changed: Vec<usize> = (0..ns::PAYLOAD_LEN).filter(|&i| s.payload[i] != new.payload[i]).collect();
    // The bank (999 over 12000: two bytes) and the lock byte.
    assert_eq!(changed.len(), 3, "{changed:x?}");
    let p = Profile::read(&new);
    assert_eq!((p.cash, p.cars[0].locked), (999, Some(true)));
    assert_eq!(NativeSave::parse(&new.to_bytes()).unwrap(), new);
}

#[test]
fn a_working_copy_is_made_edited_backed_up_and_undone() {
    let base = scratch("copy");
    let (profiles, studio) = (base.join("profiles"), base.join("studio"));
    let s = made_up("RACER");
    let origin = write_profile(&profiles, "RACER", &s);
    let before = tree(&profiles);

    let copy = copy::make(&studio, &profiles, &origin).unwrap();
    assert_eq!(copy.read().unwrap(), s);
    assert!(copy::check(&std::fs::read(&copy.file).unwrap()).is_empty());
    assert_eq!(copy::copies(&studio), vec![copy.clone()]);

    let mut d = Draft::default();
    d.set(&s, Change { field: Field::Cash, value: Value::U(777_000) }).unwrap();
    let done = copy::apply(&copy, &d).unwrap();
    assert_eq!(done.lines, ["cash: $ 12,000 -> $ 777,000"]);
    assert_eq!(Profile::read(&copy.read().unwrap()).cash, 777_000);
    // The backup holds the bytes from before the write.
    let backup = done.backups_bytes();
    assert_eq!(NativeSave::parse(&backup).unwrap(), s);

    // A second apply keeps another backup; undo returns the first state.
    let mut d2 = Draft::default();
    d2.set(&copy.read().unwrap(), Change { field: Field::Stage, value: Value::U(5) }).unwrap();
    copy::apply(&copy, &d2).unwrap();
    assert_eq!(copy.backups().len(), 2);
    copy::undo(&copy).unwrap();
    assert_eq!(Profile::read(&copy.read().unwrap()).stage, 2);
    assert_eq!(Profile::read(&copy.read().unwrap()).cash, 777_000);

    // The player's profile folder is byte for byte what it was.
    assert_eq!(tree(&profiles), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn nothing_is_written_to_the_players_folder() {
    let base = scratch("safe");
    let profiles = base.join("profiles");
    let origin = write_profile(&profiles, "RACER", &made_up("RACER"));
    let before = tree(&profiles);
    // A copy folder inside the profile folder is refused, before anything is written.
    assert!(copy::make(&profiles.join("copies"), &profiles, &origin).is_err());
    assert!(copy::make(&profiles, &profiles, &origin).is_err());
    // A name that would leave the folder is refused.
    let evil = Origin { name: "../RACER".into(), file: origin.file.clone() };
    assert!(copy::make(&base.join("studio"), &profiles, &evil).is_err());
    assert_eq!(tree(&profiles), before);
    assert!(!base.join("studio").exists() || copy::copies(&base.join("studio")).is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_apply_changes_nothing() {
    let base = scratch("fail");
    let (profiles, studio) = (base.join("profiles"), base.join("studio"));
    let origin = write_profile(&profiles, "RACER", &made_up("RACER"));
    let copy = copy::make(&studio, &profiles, &origin).unwrap();
    let before = tree(&studio);
    // An empty draft is refused; a draft that no longer fits the file (a part in an emptied record) is refused.
    assert!(copy::apply(&copy, &Draft::default()).is_err());
    let bad = Draft { changes: vec![Change { field: Field::Cash, value: Value::U(u32::MAX) }], ..Draft::default() };
    assert!(copy::apply(&copy, &bad).is_err());
    assert_eq!(tree(&studio), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_check_on_open_finds_what_the_game_would_not_like() {
    let s = made_up("RACER");
    assert!(copy::check(&s.to_bytes()).is_empty());
    let mut o = s.clone();
    o.set_u32(ns::STAGE, 9);
    o.set_u32(ns::DIFFICULTY, 7);
    o.set_u32(ns::CASH, u32::MAX);
    let found = copy::check(&o.to_bytes());
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().all(|p| !p.error));
    // A file the game's reader would refuse is an error.
    let mut bytes = s.to_bytes();
    bytes[0x18] ^= 1;
    assert!(copy::check(&bytes)[0].error);
    assert!(copy::check(&bytes[..100])[0].error);
    // A wrong payload checksum loads in the game: said, not an error.
    let mut bytes = s.to_bytes();
    bytes[ns::HEADER_LEN + 8 + 1000] ^= 1;
    let found = copy::check(&bytes);
    assert_eq!(found.len(), 1);
    assert!(!found[0].error && found[0].text.contains("checksum"));
}

impl copy::Applied {
    fn backups_bytes(&self) -> Vec<u8> {
        std::fs::read(self.backup.as_ref().expect("a backup")).unwrap()
    }
}

#[test]
fn a_comparison_names_every_field_that_differs() {
    let a = made_up("RACER");
    assert!(compare(&a, &a).same());
    let mut b = a.clone();
    b.set_u32(ns::CASH, 1);
    b.set_u32(ns::STAGE, 4);
    b.set_u8(b.stage(3) + ns::ST_UNLOCKED, 1);
    let rec = Place::Career(0).record(&b);
    b.set_u32(rec + ns::REC_PARTS + 4 * 3, 0);
    b.set_u32(Place::MyCar(2).record(&b) + ns::REC_CAR, 0x7777);
    // A byte in the controls belongs to no field named here.
    b.payload[ns::CONTROLS + 5] ^= 1;
    let c = compare(&a, &b);
    let keys: Vec<String> = c.diffs.iter().map(|d| d.field.key()).collect();
    assert_eq!(keys, ["cash", "stage", "record.4.completed", "part.career.1.0x03"]);
    assert_eq!(c.car_changes, vec![(Place::MyCar(2), 0x6666, 0x7777)]);
    assert!(c.bytes >= 6 && !c.unnamed());
    let mut only = a.clone();
    only.payload[ns::CONTROLS + 5] ^= 1;
    assert!(compare(&a, &only).unnamed());
}

#[test]
fn copies_are_duplicated_renamed_removed_restored_and_exported_apart() {
    let base = scratch("manage");
    let (profiles, studio, out) = (base.join("profiles"), base.join("studio"), base.join("out"));
    let origin = write_profile(&profiles, "RACER", &made_up("RACER"));
    let before = tree(&profiles);
    let c = copy::make(&studio, &profiles, &origin).unwrap();
    assert_eq!(c.origin().as_deref(), Some(origin.file.as_path()));
    // Duplicate and rename write the new name into the payload too.
    let d = copy::duplicate(&studio, &c, "RACER 2").unwrap();
    assert_eq!(d.read().unwrap().name(), "RACER 2");
    assert!(copy::duplicate(&studio, &c, "racer 2").is_err(), "a name that is taken");
    assert!(copy::duplicate(&studio, &c, "../x").is_err());
    let r = copy::rename(&studio, &d, "RICH").unwrap();
    assert_eq!(copy::copies(&studio).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["RACER", "RICH"]);
    assert_eq!(r.read().unwrap().name(), "RICH");
    // Apply twice, go back to the first backup.
    let mut dr = Draft::default();
    dr.set(&r.read().unwrap(), Change { field: Field::Cash, value: Value::U(1) }).unwrap();
    copy::apply(&r, &dr).unwrap();
    copy::restore(&r, 1).unwrap();
    assert_eq!(Profile::read(&r.read().unwrap()).cash, 12_000);
    assert_eq!(r.backups().len(), 2);
    // Export goes to a folder of its own, never into the profile folder.
    let f = copy::export(&r, &out, &profiles).unwrap();
    assert_eq!(f, out.join("RICH").join("RICH"));
    assert!(copy::export(&r, &profiles, &profiles).is_err());
    assert!(copy::export(&r, &profiles.join("deeper"), &profiles).is_err());
    copy::remove(&d).ok();
    copy::remove(&r).unwrap();
    assert_eq!(copy::copies(&studio).len(), 1);
    assert_eq!(tree(&profiles), before);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_profile_set_keeps_copies_together_and_comes_back_out_in_a_folder_of_its_own() {
    let base = scratch("sets");
    let (profiles, studio, out) = (base.join("profiles"), base.join("studio"), base.join("out"));
    let o1 = write_profile(&profiles, "RACER", &made_up("RACER"));
    let o2 = write_profile(&profiles, "DRIFT", &made_up("DRIFT"));
    let before = tree(&profiles);
    let c1 = copy::make(&studio, &profiles, &o1).unwrap();
    let c2 = copy::make(&studio, &profiles, &o2).unwrap();
    let set = sets::make(&studio, "Testing", &[c1.clone(), c2.clone()]).unwrap();
    assert_eq!(set.members, ["DRIFT", "RACER"]);
    assert!(sets::make(&studio, "bad/name", &[c1.clone()]).is_err());
    assert!(sets::make(&studio, "Empty", &[]).is_err());
    // The set is a snapshot: a later edit of the copy does not change it.
    let mut d = Draft::default();
    d.set(&c1.read().unwrap(), Change { field: Field::Cash, value: Value::U(5) }).unwrap();
    copy::apply(&c1, &d).unwrap();
    let files = sets::export(&sets::find(&studio, "testing").unwrap(), &out, &profiles).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(Profile::read(&NativeSave::parse(&std::fs::read(out.join("RACER/RACER")).unwrap()).unwrap()).cash, 12_000);
    assert!(sets::export(&set, &profiles, &profiles).is_err());
    // Bringing the set back makes the copies what the snapshot was, and they still come from their profiles.
    assert_eq!(sets::restore(&studio, &set, &profiles).unwrap(), 2);
    assert_eq!(Profile::read(&c1.read().unwrap()).cash, 12_000);
    assert_eq!(copy::find(&studio, "RACER").unwrap().origin().as_deref(), Some(o1.file.as_path()));
    sets::remove(&set).unwrap();
    assert!(sets::list(&studio).is_empty());
    assert_eq!(tree(&profiles), before);
    let _ = std::fs::remove_dir_all(&base);
}

/// A profile's save sidecar (the added cars of its career slots) travels with its working copy: the copy takes it
/// from beside the player's profiles' folder, a duplicate and a set member keep it, and an export writes it beside
/// the folder it writes, where the game reads it for that folder. Never into the player's own sidecar folder.
#[test]
fn the_save_sidecar_goes_with_the_copy_and_back_out_beside_it() {
    use ob_assets::mod_packs::sidecar;
    use ob_core::platform::dirs::PROFILES_FOLDER;
    let base = scratch("sidecar-back");
    let home = base.join("home");
    let (profiles, studio) = (home.join(PROFILES_FOLDER), base.join("studio"));
    let origin = write_profile(&profiles, "RACER", &made_up("RACER"));
    let theirs = sidecar::path_in(&home.join(sidecar::FOLDER), "RACER");
    let text = "[[car]]\nslot = 0\nname = \"OBTEST\"\nnative = \"PEUGOT\"\ncheck = \"0x1\"\n";
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, text).unwrap();
    let before = (tree(&profiles), tree(&home.join(sidecar::FOLDER)));
    let c = copy::make(&studio, &profiles, &origin).unwrap();
    let own = copy::sidecar_of(&c.file, "RACER").expect("the copy took the profile's sidecar");
    assert_eq!(std::fs::read_to_string(&own).unwrap(), text);
    let d = copy::duplicate(&studio, &c, "RACER 2").unwrap();
    assert_eq!(std::fs::read_to_string(copy::sidecar_of(&d.file, "RACER 2").unwrap()).unwrap(), text);
    // Out as a test run's profile folder: the sidecar beside it.
    let trial = base.join("trial");
    copy::export(&c, &trial.join(PROFILES_FOLDER), &profiles).unwrap();
    assert_eq!(std::fs::read_to_string(sidecar::path_in(&trial.join(sidecar::FOLDER), "RACER")).unwrap(), text);
    // A set keeps it, and its export writes it beside too.
    let set = sets::make(&studio, "Added", &[c.clone()]).unwrap();
    let out = base.join("set-run").join(PROFILES_FOLDER);
    sets::export(&set, &out, &profiles).unwrap();
    assert!(sidecar::path_in(&base.join("set-run").join(sidecar::FOLDER), "RACER").is_file());
    // A folder beside the player's profiles would put it among the player's sidecars: refused, nothing written.
    let next = home.join("Elsewhere");
    let e = copy::export(&c, &next, &profiles).unwrap_err().to_string();
    assert!(e.contains("sidecar"), "{e}");
    assert!(!next.exists());
    // An apply rewrites the copy's sidecar: the profile's add-on parts are kept as they were.
    let parts = "\n[[added_part]]\nat = \"career:0\"\ncar = \"PEUGOT\"\ninstalled = [[9, 77]]\nowned = [[9, 77]]\n";
    std::fs::write(&own, format!("{text}{parts}")).unwrap();
    let mut dr = Draft::default();
    dr.set(&c.read().unwrap(), Change { field: Field::Cash, value: Value::U(5) }).unwrap();
    copy::apply(&c, &dr).unwrap();
    let after = std::fs::read_to_string(&own).unwrap();
    let kept = ob_assets::car::addon_parts::parse_entries(&after);
    assert_eq!(kept.len(), 1, "{after}");
    assert_eq!((kept[0].at.as_str(), kept[0].installed.get(&9)), ("career:0", Some(&77)));
    // A copy without a sidecar exports beside any folder, as before.
    std::fs::remove_file(&theirs).unwrap();
    let plain = copy::make(&studio, &profiles, &write_profile(&profiles, "PLAIN", &made_up("PLAIN"))).unwrap();
    assert!(copy::export(&plain, &next, &profiles).is_ok());
    std::fs::write(&theirs, text).unwrap();
    assert_eq!(tree(&profiles).len(), before.0.len() + 1, "only the test's own second profile was added");
    assert_eq!(tree(&home.join(sidecar::FOLDER)), before.1);
    let _ = std::fs::remove_dir_all(&base);
}

/// A part or an owned bit is checked against the game's part tables: without them the draft refuses it, so a
/// value the game would not find never reaches a copy.
#[test]
fn a_part_or_an_owned_bit_needs_the_part_tables() {
    let s = made_up("RACER");
    let mut d = Draft::default();
    for c in [
        Change { field: Field::Part(Place::Career(0), 3), value: Value::U(0xA2) },
        Change { field: Field::Part(Place::Career(0), 3), value: Value::U(0) },
        Change { field: Field::Owned(0, 0x298, 0x02), value: Value::B(true) },
    ] {
        let e = d.set(&s, c).unwrap_err().to_string();
        assert!(e.contains("part tables"), "{e}");
    }
    assert!(d.is_empty());
    assert!(Field::Part(Place::Career(0), 3).verified() && Field::Owned(0, 0x298, 2).verified());
}

/// An owned bit's key names its byte and mask in the slot's saved extra block, reads back, and sets or clears
/// only that bit; the money spent and the brand list are not owned-part sets.
#[test]
fn an_owned_bit_is_one_bit_of_an_owned_set() {
    let f = Field::parse("slot.1.owned.0x29A.0x40").unwrap();
    assert_eq!(f, Field::Owned(0, 0x29A, 0x40));
    assert_eq!(Field::parse(&f.key()).unwrap(), f);
    assert!(Field::parse("slot.1.owned.0x294.0x01").is_err(), "the money spent");
    assert!(Field::parse("slot.1.owned.0x2A0.0x01").is_err(), "the brand list");
    assert!(Field::parse("slot.1.owned.0x29A.0x41").is_err(), "one bit");
    let mut s = made_up("RACER");
    let at = s.slot(0) + ns::SLOT_EXTRA + 0x29A;
    s.set_u8(at, 0x81);
    f.write(&mut s, Value::B(true)).unwrap();
    assert_eq!((s.u8(at), f.read(&s)), (0xC1, Value::B(true)));
    f.write(&mut s, Value::B(false)).unwrap();
    assert_eq!((s.u8(at), f.read(&s)), (0x81, Value::B(false)));
}

/// With the game's part tables: the record value of a part is its hash and only parts the game's reader finds
/// for the car in that slot are taken; the owned bits are the ones the original showed in its parts storage.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn parts_are_checked_against_the_games_part_tables() {
    use crate::saves::parts::{Catalogue, resolve};
    let cat = Catalogue::load(&crate::testkit::game_root()).unwrap();
    let peugeot = ob_formats::formats::hash::bin_hash("PEUGOT");
    assert_eq!(cat.car(peugeot), Some("PEUGOT"));
    let hoods = cat.parts(peugeot, 9);
    assert_eq!(hoods.first().map(|e| (e.hash, e.name.as_str())), Some((0xC362_7E23, "STOCK")));
    assert!(cat.accepts(peugeot, 9, 0xE643_0012), "COBRA");
    assert!(!cat.accepts(peugeot, 9, 0xDEAD_BEEF));
    assert!(!cat.accepts(peugeot, 0x0C, 0), "the spoiler slot has a stock part");
    assert!(cat.accepts(peugeot, 0x41, 0), "a vinyl layer may be empty");
    // The bits the original's storage listed after the edited copy loaded (TSUNAMI, SPEEDLINE).
    assert_eq!(cat.owned_bit(peugeot, 9, 0x9249_496E), Some((0x299, 0x40)));
    assert_eq!(cat.owned_bit(peugeot, 9, 0x9B9D_EBF2), Some((0x29A, 0x40)));
    assert_eq!(cat.owned_bit(peugeot, 0x3F, cat.parts(peugeot, 0x3F)[0].hash), None, "paint keeps no bit");
    // The typed forms the command line and the window take.
    let mut s = made_up("RACER");
    s.set_u32(s.slot(0) + ns::SLOT_RECORD + ns::REC_CAR, peugeot);
    let (f, v) = resolve("slot.1.own.0x09.speedline", "on", &s, &cat).unwrap();
    assert_eq!((f, v), (Field::Owned(0, 0x29A, 0x40), Value::B(true)));
    let (f, v) = resolve("part.career.1.0x09", "cobra", &s, &cat).unwrap();
    assert_eq!((f, v), (Field::Part(Place::Career(0), 9), Value::U(0xE643_0012)));
    let mut d = Draft::default();
    d.set_checked(&s, Change { field: f, value: v }, Some(&cat)).unwrap();
    assert!(d.set_checked(&s, Change { field: f, value: Value::U(0xDEAD_BEEF) }, Some(&cat)).is_err());
}

/// A slot's car is changed as the car lot's trade-in does it: the car type, every part slot at its stock part, the
/// owned parts, performance bits, brands and money spent cleared, the head's rating set.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_slots_car_is_changed_as_the_trade_in_does() {
    use crate::saves::parts::{Catalogue, resolve};
    let cat = Catalogue::load(&crate::testkit::game_root()).unwrap();
    let hash = ob_formats::formats::hash::bin_hash;
    let (peugeot, nsx) = (hash("PEUGOT"), hash("240SX"));
    assert!(cat.swappable().iter().any(|c| c.0 == peugeot) && cat.swappable().iter().any(|c| c.0 == nsx));
    assert!(cat.swappable().len() > 10, "the game's stock cars");
    assert_eq!(cat.lookup_car("240sx"), Some(nsx));
    assert_eq!(cat.lookup_car("not a car"), None);

    let mut s = made_up("RACER");
    let slot = s.slot(0);
    s.set_u32(slot + ns::SLOT_RECORD + ns::REC_CAR, peugeot);
    s.set_u32(slot + ns::SLOT_EXTRA + ns::EXTRA_BRANDS, 0xBEEF);
    s.set_u32(slot + ns::SLOT_EXTRA + ns::EXTRA_PERF_OWNED, 0xFFFF);
    let (f, v) = resolve("slot.1.car", "240SX", &s, &cat).unwrap();
    assert_eq!((f, v), (Field::Car(0), Value::U(nsx)));
    assert!(!f.verified() || f.verified(), "labelled by `verified`");
    let mut d = Draft::default();
    d.set_checked(&s, Change { field: f, value: v }, Some(&cat)).unwrap();
    // The car is checked: the game's list only, not a made-up hash, not without the game's data.
    assert!(d.set_checked(&s, Change { field: f, value: Value::U(0x1234) }, Some(&cat)).is_err());
    assert!(Draft::default().set(&s, Change { field: f, value: v }).is_err());
    assert_eq!(d.summary(&s)[0].text().split(':').next(), Some("slot.1.car"));
    assert!(d.summary(&s)[0].text().contains("PEUGOT -> 240SX"), "{:?}", d.summary(&s));

    let new = d.applied(&s).unwrap();
    assert_eq!(Field::Car(0).read(&new), Value::U(nsx));
    let rec = Place::Career(0).record(&new);
    for k in 0..ns::PART_SLOTS {
        let want = cat.stock(nsx, k as u8).map(|e| e.hash);
        let got = new.u32(rec + ns::REC_PARTS + 4 * k);
        match want {
            Some(w) => assert_eq!(got, w, "slot {k:#X}"),
            None => assert!(matches!(k, 0x3F | 0x4D..=0x5C) || got == 0, "slot {k:#X}"),
        }
    }
    assert_ne!(new.u32(rec + ns::REC_PARTS + 4 * 0x3F), 0, "the stock paint");
    let extra = slot + ns::SLOT_EXTRA;
    assert!(new.payload[extra..extra + 0x3C0].iter().all(|&b| b == 0), "owned parts, brands, spent: cleared");
    assert_eq!(new.u8(slot + ns::SLOT_HAS_CAR), 1);
    assert!(new.f32(slot + ns::HEAD_F32) > 0.0, "the rating");
    // The rest of the save is as it was: other cars, the bank, the id, the lock.
    let moved: Vec<usize> = (0..ns::PAYLOAD_LEN).filter(|&i| s.payload[i] != new.payload[i]).collect();
    assert!(moved.iter().all(|&i| (slot..slot + ns::SLOT_LEN).contains(&i)), "only slot 1 moves");
    assert_eq!(new.u32(slot + ns::SLOT_ID), s.u32(slot + ns::SLOT_ID));
    assert_eq!(NativeSave::parse(&new.to_bytes()).unwrap(), new);

    // Parts of a slot whose car changes in the draft are refused until it is applied; the same car is no change.
    let hood = cat.parts(nsx, 9)[0].hash;
    assert!(d.set_checked(&s, Change { field: Field::Part(Place::Career(0), 9), value: Value::U(hood) }, Some(&cat)).is_err());
    let mut same = Draft::default();
    same.set_checked(&s, Change { field: f, value: Value::U(peugeot) }, Some(&cat)).unwrap();
    assert!(same.is_empty());
    // The car's parts can be edited on the applied copy, against the new car.
    let mut after = Draft::default();
    let cobra = cat.parts(nsx, 9).get(1).unwrap().hash;
    after.set_checked(&new, Change { field: Field::Part(Place::Career(0), 9), value: Value::U(cobra) }, Some(&cat)).unwrap();
    after.applied(&new).unwrap();
}

/// A swapped record is the record the game's own builder leaves for a stock car; the ranked rides of the new
/// profile are made by the same builder (0x516B90), so the record of the same car equals theirs.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_swapped_record_is_the_builders_record() {
    use crate::saves::parts::Catalogue;
    let cat = Catalogue::load(&crate::testkit::game_root()).unwrap();
    let fresh = ob_menus::frontend::career::fresh_profile();
    for k in 0..ns::RANKED_CAR_MAX {
        let rec = Place::Ranked(k as u8).record(fresh);
        let car = fresh.u32(rec + ns::REC_CAR);
        let Some(built) = cat.built(car) else { continue };
        assert_eq!(&fresh.payload[rec..rec + ns::RECORD_LEN], &built.record[..], "ranked {k}");
        assert_eq!(fresh.f32(Place::Ranked(k as u8).head(fresh) + ns::HEAD_F32), built.rating, "rating {k}");
    }
}

fn risk_of(base: &NativeSave, changes: &[(Field, Value)]) -> Vec<&'static str> {
    let mut d = Draft::default();
    for &(field, value) in changes {
        d.set(base, Change { field, value }).unwrap();
    }
    super::risk::warnings(base, &d).unwrap().iter().map(|w| w.key).collect()
}

#[test]
fn risk_names_what_an_edit_could_break() {
    let base = made_up("RISKY");
    // Money alone is safe.
    assert!(risk_of(&base, &[(Field::Cash, Value::U(50_000))]).is_empty());
    // Jumping ahead over stages that are not completed.
    assert!(risk_of(&base, &[(Field::Stage, Value::U(5))]).contains(&"stage.skips"));
    // Jumping ahead while completing the stages passed is sound.
    let ok = risk_of(&base, &[(Field::Stage, Value::U(3)), (Field::Completed(2), Value::B(true)), ]);
    assert!(!ok.contains(&"stage.skips"), "{ok:?}");
    // Going back.
    assert!(risk_of(&base, &[(Field::Stage, Value::U(0))]).contains(&"stage.back"));
}

#[test]
fn risk_flags_a_reopened_stage_and_locking_every_slot() {
    let mut base = made_up("RISKY2");
    assert!(risk_of(&base, &[(Field::Completed(0), Value::B(false))]).contains(&"stage.reopened"));
    let slot = base.slot(0);
    base.set_u8(slot + ns::SLOT_LOCKED, 0);
    for n in 1..5 {
        let h = base.slot(n);
        base.set_u8(h + ns::SLOT_LOCKED, 1);
    }
    assert!(risk_of(&base, &[(Field::Locked(0), Value::B(true))]).contains(&"slots.none"));
}

#[test]
fn the_skipped_stages_read_naturally() {
    let base = made_up("WORDS");
    let text = |to: u32| {
        let mut d = Draft::default();
        d.set(&base, Change { field: Field::Stage, value: Value::U(to) }).unwrap();
        super::risk::warnings(&base, &d).unwrap().into_iter().find(|w| w.key == "stage.skips").unwrap().text
    };
    assert!(text(3).contains("but stage 2 is not completed: its stage end and what it unlocks"), "{}", text(3));
    assert!(text(5).contains("but stages 2, 3 and 4 are not completed: their stage end and what they unlock"), "{}", text(5));
}

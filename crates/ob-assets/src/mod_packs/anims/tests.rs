use super::*;

const CAR_CHANNELS: &str = "PARTS";

/// A pack's folder under the process's scratch folder, mounted as the test mod until dropped.
struct Pack(PathBuf, #[allow(dead_code)] super::super::TestLock);

impl Pack {
    fn new(tag: &str) -> Pack {
        let lock = super::super::test_lock();
        let d = std::env::temp_dir().join(format!("ob-anims-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        super::super::set_test_mod(Some((tag.into(), d.clone())));
        Pack(d, lock)
    }

    fn put(&self, rel: &str, text: &str) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        super::super::set_test_mod(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn root() -> PathBuf {
    crate::testkit::game_root().into()
}

/// The channel file with its first key moved `by` in its last value.
fn moved(o: &Original, name: &str, by: f32) -> String {
    let mut k = o.channels.iter().find(|c| c.0 == name).unwrap_or_else(|| panic!("{name}")).1.clone();
    let w = k.width;
    k.values.chunks_exact_mut(w).for_each(|r| r[w - 1] += by);
    keys::write(&[(name.to_string(), k)])
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_unit_lists_and_its_channels_write_back_as_they_are() {
    let pack = Pack::new("all");
    let root = root();
    let units = units(&root);
    assert!(units.contains(&"scenes/IntroNis08".to_string()) && units.contains(&"world/L4RA".to_string()), "{units:?}");
    let mut channels = 0;
    for u in &units {
        let o = original(&root, u).unwrap_or_else(|e| panic!("{u}: {e}"));
        if !o.channels.is_empty() {
            let (c, bad) = keys::parse_changes(&keys::write(&o.channels), &|_| None).unwrap();
            assert!(bad.is_empty(), "{u}: {bad:?}");
            for (c, (name, k)) in c.iter().zip(&o.channels) {
                assert!(c.name == *name && c.change == keys::Change::Replace(k.clone()), "{u}: {name}");
            }
            channels += c.len();
        }
    }
    eprintln!("{} units, {channels} channels", units.len());
    drop(pack);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn one_world_channel_changes_one_door_and_comes_back() {
    let root = root();
    let o = original(&root, "world/L4RA").unwrap();
    let load = || crate::tools::map::load_world(&root, "L4RA").unwrap();
    let places = |w: &World| w.placements.iter().map(|p| p.transform.to_cols_array().map(f32::to_bits)).collect::<Vec<_>>();
    let pack = Pack::new("world");
    let native = load();
    let door = native.doors.iter().find(|d| !d.pieces.is_empty()).expect("a door");
    let hash = door.pieces[0].1;
    let name = o.channels.iter().map(|c| c.0.clone()).find(|n| {
        n.ends_with("_t") && ob_formats::formats::hash::bin_hash(&n[..n.len() - 2]) == hash
    });
    let name = name.expect("the door's path");
    pack.put("world/l4ra/anim/mine.banks.toml", &moved(&o, &name, 2.0));
    let mut w = load();
    let (was, now) = (places(&native), places(&w));
    let differ: Vec<usize> = (0..was.len()).filter(|&i| was[i] != now[i]).collect();
    let pieces: Vec<usize> = native.doors.iter().flat_map(|d| &d.pieces).filter(|p| p.1 == hash).map(|p| p.0).collect();
    assert!(!differ.is_empty() && differ.iter().all(|i| pieces.contains(i)), "{differ:?} of {pieces:?}");
    let up = w.placements[differ[0]].transform.w_axis - native.placements[differ[0]].transform.w_axis;
    assert!((up.length() - 2.0).abs() < 1e-3, "{up}");
    // A race starting again keeps the pack's world.
    w.placements[differ[0]].transform = glam::Mat4::ZERO;
    assert!(w.reset_to_loaded(false));
    assert_eq!(places(&w), now);
    // The file gone, in a running world.
    std::fs::remove_file(pack.0.join("world/l4ra/anim/mine.banks.toml")).unwrap();
    reload_world(&mut w, &root, "L4RA").unwrap();
    assert_eq!(places(&w), was);
    // Switched off: the piece rests; an unknown one is left out.
    let off = |n: &str| format!("schema = \"ob.anim-banks/1.0\"\n[[object]]\nkind = \"bank\"\nencoding = \"keys\"\n[[object.channel]]\nname = \"{n}\"\ndisabled = true\n");
    pack.put("world/L4RA/anim/mine.banks.toml", &off("ANM_NOT_THERE_t"));
    assert_eq!(places(&load()), was);
    let c = check_mod(&root, &pack.0);
    assert!(c.len() == 1 || cfg!(windows), "{}", c.len());
    assert!(c.iter().all(|c| c.used == 0 && c.refused.len() == 1 && c.refused[0].contains("ANM_NOT_THERE_t")));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_cars_part_animation_and_rest_matrix_change_alone() {
    let root = root();
    let pack = Pack::new("car");
    let unit = units(&root).into_iter().find(|u| u.starts_with("cars/")).unwrap();
    let car = unit.strip_prefix("cars/").unwrap().to_string();
    let o = original(&root, &unit).unwrap();
    let native = part_animations(&root, &car).unwrap();
    let show = |p: &PartAnimations| {
        let mut v: Vec<String> = p.animations.iter().map(|(k, a)| format!("{k}: {a:?}")).collect();
        v.sort();
        v
    };
    let name = o.channels.iter().map(|c| c.0.clone()).find(|n| n.ends_with("_t")).expect(CAR_CHANNELS);
    pack.put(&format!("{unit}/anim/a.banks.toml"), &moved(&o, &name, 0.5));
    pack.put(
        &format!("{unit}/anim/a.pivots.toml"),
        "schema = \"ob.part-pivots/1.0\"\npivot = [{ index = 2, translation = [1.0, 2.0, 3.0] }]\n",
    );
    let changed = part_animations(&root, &car).unwrap();
    let differ = show(&native).iter().zip(show(&changed)).filter(|(a, b)| *a != b).count();
    assert_eq!(differ, 1, "one animation");
    let pivots: Vec<usize> = (0..native.pivots.len()).filter(|&i| native.pivots[i] != changed.pivots[i]).collect();
    assert_eq!((pivots, changed.pivots[2].w_axis.truncate().to_array()), (vec![2], [1.0, 2.0, 3.0]));
    let c = check_mod(&root, &pack.0);
    assert!(c.len() == 2 && c.iter().all(|c| c.used == 1 && c.refused.is_empty()));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_scene_takes_a_packs_events_header_and_channels() {
    let root = root();
    let pack = Pack::new("scene");
    let name = "IntroNis08";
    let native = SceneFiles::open(&root, name).unwrap();
    let (header, track, people) = (native.header().unwrap().clone(), native.track(), native.characters().to_vec());
    let cars = |s: &SceneFiles| s.channels(&|n| n.starts_with("ZPM_"));
    let before = cars(&native);
    let o = original(&root, &format!("scenes/{name}")).unwrap();
    assert_eq!(o.files.len(), 2);
    pack.put(
        &format!("scenes/{name}/events.toml"),
        "schema = \"ob.scene-events/1.0\"\nevent = [{ index = 0, disabled = true }, { op = \"add\", frame = 5, kind = \"TEST\", args = [1] }]\n",
    );
    pack.put(
        &format!("scenes/{name}/scene.toml"),
        "schema = \"ob.scene/1.0\"\nlength_frames = 77\ncharacter = [{ index = 0, translation = [1, 2, 3] }]\n",
    );
    let channel = o.channels.iter().find(|c| c.0.starts_with("ZPM_Car") && c.0.ends_with("_t")).unwrap().0.clone();
    pack.put(&format!("scenes/{name}/anim/mine.banks.toml"), &moved(&o, &channel, 4.0));
    let s = SceneFiles::open(&root, name).unwrap();
    let events = track.lines().filter(|l| l.trim_start().starts_with("EVENT:")).count();
    assert_eq!(s.track().lines().count(), events, "one off, one added");
    assert!(s.track().ends_with("EVENT: 5 TEST 1\n"), "{}", s.track());
    let h = s.header().unwrap();
    assert_eq!((h.length, h.hash, h.cars), (77, header.hash, header.cars));
    assert_eq!(s.characters()[1..], people[1..]);
    assert_eq!(s.characters()[0].matrix[12..15], [1.0, 2.0, 3.0]);
    let c = check_mod(&root, &pack.0);
    assert!(c.len() == 3 && c.iter().all(|c| c.used == 1), "{:?}", c.iter().map(|c| (&c.file, &c.refused)).collect::<Vec<_>>());
    let after = cars(&s);
    let differ: Vec<&str> = before.iter().zip(&after).filter(|(a, b)| a != b).map(|(a, _)| &a.0[..]).collect();
    assert_eq!(differ, [&channel[..]]);
    pack.put(&format!("scenes/{name}/scene.toml"), "schema = \"ob.scene/1.0\"\ndisabled = true\n");
    assert!(SceneFiles::open(&root, name).is_err(), "a scene switched off is as one that is missing");
    pack.put(&format!("scenes/{name}/scene.toml"), "schema = \"ob.scene/1.0\"\nlength_frames = \"long\"\n");
    assert_eq!(SceneFiles::open(&root, name).unwrap().header().unwrap().length, header.length, "a file that does not read");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn credits_and_save_texts_come_from_the_pack() {
    use super::super::text_files as t;
    let root = root();
    let pack = Pack::new("texts");
    let all = t::originals(&root);
    assert!(all.iter().any(|f| f.0 == "text/english/memcard.toml"), "{:?}", all.iter().map(|f| &f.0).collect::<Vec<_>>());
    let native = t::memcard(&root, "memcard/LOCALE_ENGLISH.loc");
    assert!(native.len() > 5);
    let text = &all.iter().find(|f| f.0 == "text/english/memcard.toml").unwrap().1;
    pack.put("text/english/memcard.toml", &text.replacen(&native[0], "OB", 1));
    let now = t::memcard(&root, "memcard/LOCALE_ENGLISH.loc");
    assert!(now[0].contains("OB") && now[1..] == native[1..], "{:?}", &now[0]);
    pack.put("text/english/memcard.toml", "no text [");
    assert_eq!(t::memcard(&root, "memcard/LOCALE_ENGLISH.loc"), native);
    assert!(t::check_mod(&pack.0)[0].1.is_err());
}

/// Two spellings of a unit's folder (possible on Linux): the pack's file is found in the same one whatever order
/// the file system lists them in (the smallest name, as `dir_order` says), not in whichever came first.
#[test]
fn two_spellings_of_a_units_folder_find_the_same_files_in_any_listing_order() {
    use ob_core::dir_order::{Order, set_order};
    let pack = Pack::new("spellings");
    std::fs::create_dir_all(pack.0.join("world/l4ra/anim")).unwrap();
    pack.put("world/L4RA/anim/mine.banks.toml", "");
    let mut seen = Vec::new();
    for order in [Order::Native, Order::Reverse, Order::Shuffle(1), Order::Shuffle(2), Order::Shuffle(3)] {
        set_order(order);
        // The unit's name in any case: a spelling that exists exactly wins; else the smallest.
        seen.push(files_of(&pack.0, &["world", "l4Ra", "anim"], ".banks.toml").len());
        seen.push(files_of(&pack.0, &["world", "L4RA", "anim"], ".banks.toml").len());
    }
    set_order(Order::Native);
    assert_eq!(seen, vec![1; 10], "{seen:?}");
}

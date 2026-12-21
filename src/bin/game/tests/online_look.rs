//! #791: your tuned car as the others see it. A look goes from one game through a server to another game's feed as
//! numbers; the receiver builds the car from its own files, and a part it does not know, an add-on part and a part in
//! the wrong place are the stock part.

use super::online_e2e::{Bot, SERIAL, run, start_server};
use ob_online::look::Fit;
use ob_online::net::Link;
use crate::*;
use ob_net_proto::{CarLook, LookPart};
use ob_presence::Look;
use std::collections::BTreeMap;
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// A look that has something in every kind of slot the shops fit: made of numbers only.
fn look(car: u16) -> CarLook {
    CarLook {
        car,
        parts: vec![
            LookPart { slot: 0x09, hash: 0x1111_2222 },
            LookPart { slot: 0x3F, hash: 0x0003_4567 },
            LookPart { slot: 0x40, hash: 0x7777_0001 },
        ],
        perf: [0x0000_0300, 1 << 3, 0],
    }
}

/// Ann says her car's look; Bob's feed has it for the same car, and only for it: a look of another car (a stale one
/// while she changes cars) never reaches the feed, and the look survives Bob's own later joins and leaves.
#[test]
fn a_look_reaches_the_other_players_feed_for_its_car_only() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    // Cars 0 and 1 are Ann's and Bob's (the bots' car table has three).
    let mut a = Bot::join("Ann", &code, 0);
    assert!(run(&mut [&mut a], 10, |b| b[0].net.link == Link::Online), "ann joined");
    let mut b = Bot::join("Bob", &code, 1);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].net.link == Link::Online && x[0].net.player_count() == 2));
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].players.drawn().count() == 1), "bob sees ann");
    assert!(b.players.drawn().all(|d| d.look.is_none()), "no look yet: the stock car");
    // Ann sends a look; her game's check is the tick's `look_check_due`, here the call is made as the tick makes it.
    a.net.set_look(look(0));
    let want = ob_online::look::to_feed(&look(0));
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].players.drawn().any(|d| d.look.as_ref() == Some(&want))), "bob has ann's look");
    assert_eq!(a.net.look_told(), Some(&look(0)));
    // A look of a car she does not drive is not sent.
    a.net.set_look(look(2));
    assert_eq!(a.net.look_told(), Some(&look(0)));
    // She changes cars: the room is told the car first, and her old look is gone for Bob until she says the new one.
    a.net.set_car(2);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].players.drawn().all(|d| d.look.is_none())), "the old look went with the car");
    drop((a, b));
    server.stop();
}

/// The receiver's fit of a look: the part table's own parts stay, and everything it does not know or must not show is
/// the stock part (here: the slot's own part list is the proof).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_unknown_or_add_on_part_falls_back_to_the_stock_part() {
    use ob_assets::car::addon_parts;
    let _serial = crate::tests::test_isolation::exclusive_with_packs();
    let home = std::env::temp_dir().join(format!("ob-look-fallback-{}", std::process::id()));
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let _c = ob_core::cache::override_dir(home.join("cache"));
    ob_assets::mod_packs::set_base(None);
    testkit::game();
    // A pack that adds a spoiler part for the 206 (slot 9).
    let root = testkit::game_root();
    let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
    let base = ob_formats::formats::part_data::PartDb::load(&globalb).unwrap();
    let source = *base.slot_parts("PEUGOT", 9).iter().find(|p| p.level >= 1).unwrap();
    let dir = ob_assets::mod_packs::mods_dir().join("oblook");
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(
        dir.join("pack.toml"),
        "format = 2\nkind = \"mod\"\nid = \"oblook\"\nname = \"Look test\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
         licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(addon_parts::FILE),
        format!("[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB LOOK SPOILER\"\ncopy_of = \"0x{:08X}\"\n", source.hash),
    )
    .unwrap();
    std::fs::write(ob_assets::mod_packs::mods_dir().join("order.txt"), "# Overbright mods v1\noblook\n").unwrap();
    ob_assets::mod_packs::mount(&[]);
    let added = addon_parts::part_hash("oblook", "OB LOOK SPOILER");
    assert!(addon_parts::is_added(added));
    let mut db = base.clone();
    addon_parts::extend_part_db(&mut db);
    assert!(db.find("PEUGOT", 9, Some(added), None).is_some(), "the pack's part is in this game's table");

    let real_paint = base.slot_parts("PEUGOT", 0x3F).last().map(|p| p.hash).expect("a paint");
    let real_vinyl = base.slot_parts("PEUGOT", 0x40).first().map(|p| p.hash).expect("a vinyl");
    let other_slot = base.slot_parts("PEUGOT", 0x0C).iter().find(|p| p.level >= 1).map(|p| p.hash).expect("a spoiler");
    let fit = |parts: &[(u8, u32)], perf: [u32; 3]| ob_online::look::fit_of(&db, "PEUGOT", &Look { parts: parts.to_vec(), perf });

    // What the table has for this car in that slot stays.
    let kept = fit(&[(9, source.hash), (0x3F, real_paint), (0x40, real_vinyl)], [0; 3]);
    assert_eq!(kept.installed.get(&9), Some(&source.hash));
    assert!(kept.installed.contains_key(&0x40), "the vinyl stays");
    // An unknown number, a real part of another slot, a slot past the table and an add-on part are the stock part.
    let stock = |f: &Fit, slot: u8| !f.installed.contains_key(&slot);
    let f = fit(&[(9, 0xDEAD_BEEF)], [0; 3]);
    assert!(stock(&f, 9), "an unknown part number");
    let f = fit(&[(0x0D, other_slot)], [0; 3]);
    assert!(stock(&f, 0x0D), "a part of another slot");
    let f = fit(&[(0xAA, source.hash), (0xFF, source.hash)], [0; 3]);
    assert!(f.installed.keys().all(|&s| usize::from(s) < 0xAA), "slots past the table");
    let f = fit(&[(9, added)], [0; 3]);
    assert!(stock(&f, 9), "an add-on part");
    let f = fit(&[(9, 0)], [0; 3]);
    assert!(stock(&f, 9), "hash 0");
    // The good parts around a bad one still apply.
    let mixed = fit(&[(9, added), (0x3F, real_paint), (0x40, real_vinyl)], [0; 3]);
    assert!(stock(&mixed, 9) && mixed.installed.contains_key(&0x40));
    // The sender leaves its own add-on part out of what it sends.
    let sent = ob_online::look::encode(0, &BTreeMap::from([(9, added), (0x3F, real_paint)]), &Default::default());
    assert_eq!(sent.parts.iter().map(|p| p.slot).collect::<Vec<_>>(), [0x3F]);
    // Performance numbers: only 0..=0x43 are read, the rest never become a part number.
    let f = fit(&[], [!0, !0, !0]);
    assert!(f.perf.iter().all(|&id| id <= 0x43) && f.perf.len() == 0x44);
    // The fit of the same look is the same key, a different look another.
    assert_eq!(kept.key("PEUGOT"), fit(&[(9, source.hash), (0x3F, real_paint), (0x40, real_vinyl)], [0; 3]).key("PEUGOT"));
    assert_ne!(kept.key("PEUGOT"), stock_fit().key("PEUGOT"));
    let _ = std::fs::remove_dir_all(&home);
}

fn stock_fit() -> Fit {
    Fit::default()
}

/// A car loaded from a look equals the one loaded locally from the same fit: the same cars, the same parts, the same
/// textures (the paint and vinyls are composed from the fit), so the two draw the same. Compared by what the renderer
/// reads of a [`Car`].
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_car_built_from_a_look_is_the_car_built_locally() {
    testkit::game();
    let game = Game::new().unwrap();
    let car = "PEUGOT";
    let db = &game.game_data.parts;
    // A tuned car: the first fitted part of a few visible slots, a vinyl and a vinyl colour.
    let mut installed = BTreeMap::new();
    for slot in [0x09u8, 0x0C, 0x0A, 0x40, 0x4D] {
        if let Some(p) = db.slot_parts(car, usize::from(slot)).into_iter().find(|p| p.level >= 1 || slot >= 0x40) {
            installed.insert(slot, p.hash);
        }
    }
    let perf: std::collections::BTreeSet<u8> = [0x1, 0x2, 0x3].into();
    let index = game.game_data.car_types.iter().position(|t| t.name == car).unwrap() as u16;
    let wire = ob_online::look::encode(index, &installed, &perf);
    // Over the wire and back: what a receiver gets.
    let bytes = ob_net_proto::codec::encode_control(&ob_net_proto::ServerMsg::Look { player: 1, look: wire }).unwrap();
    let ob_net_proto::ServerMsg::Look { look: got, .. } = ob_net_proto::codec::decode_control(&bytes[2..]).unwrap() else { panic!() };
    let fit = ob_online::look::fit_of(db, car, &ob_online::look::to_feed(&got));
    let load = |installed: &BTreeMap<u8, u32>, perf: &std::collections::BTreeSet<u8>| {
        Car::load_tuned(&game.game_data.root, car, installed, &game.game_data.career.packages, &|id| perf.contains(&id), None).unwrap()
    };
    let local = load(&ob_assets::car::with_derived_slots(&installed, db, car), &perf);
    let remote = load(&fit.installed, &fit.perf);
    assert_eq!(remote.look_parts, local.look_parts, "the same parts fitted");
    assert_eq!(remote.parts.len(), local.parts.len());
    assert_eq!(remote.texture_remap, local.texture_remap);
    assert_eq!(remote.camber, local.camber);
    let tex = |c: &Car| {
        use std::hash::{Hash, Hasher};
        c.textures
            .iter()
            .map(|(h, t)| {
                let mut s = std::collections::hash_map::DefaultHasher::new();
                t.data.hash(&mut s);
                (*h, (t.width, t.height, s.finish()))
            })
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(tex(&remote), tex(&local), "the same textures, the paint and vinyls composed alike");
    // And it is not the stock car (the look did something).
    let stock = load(&BTreeMap::new(), &Default::default());
    assert_ne!(remote.look_parts, stock.look_parts);
}

/// The overlay and online texts' font is one font in the game's own data, and the pick does not depend on map order.
#[test]
fn the_overlay_font_is_one_font_and_a_fixed_pick() {
    let game = Game::new().unwrap();
    let fonts = &game.game_data.assets.fonts;
    let mut hits: Vec<u32> = fonts.iter().filter(|(_, f)| f.name.contains("tt21i")).map(|(k, _)| *k).collect();
    hits.sort_unstable();
    eprintln!("tt21i fonts: {:?}", hits.iter().map(|k| (k, &fonts[k].name)).collect::<Vec<_>>());
    assert_eq!(hits.len(), 1, "the game's data has one tt21i font");
    assert_eq!(game.game_data.assets.tt21i_font().unwrap().name, fonts[&hits[0]].name);
}

use super::*;
use crate::graduate::{GradOptions, graduate};
use crate::import::tests::{make_tree, opts};
use crate::import::{Outcome, import, verify_with};
use crate::mount::BaseSet;
use ob_core::game_fs::Layer;

mod testkit {
    ob_testkit::bind!();
}

fn front_body() -> Vec<u8> {
    let mut f = Front::default();
    let mut c = [0u8; CAMERA];
    put(&mut c, 0, 0x1F00_A3C4);
    c[4] = 5;
    putf(&mut c, 8, 0.0);
    putf(&mut c, 12, 1.5);
    putf(&mut c, 0x10, 0.85);
    putf(&mut c, 0x14, 0.25);
    putf(&mut c, 0x20, 4.5);
    putf(&mut c, 0x24, -2.25);
    putf(&mut c, 0x28, 1.125);
    putf(&mut c, 0x34, -0.0);
    f.cameras.push(c);
    let mut e = [0u8; ENVMAP];
    put(&mut e, 0, 0xC208_2D5F);
    put(&mut e, 4, 0x3E7A_9C01);
    e[8..16].copy_from_slice(b"Showroom");
    f.envmaps.push(e);
    let mut s = [0u8; SETUP];
    put(&mut s, 0, 0x1234_5678);
    for (k, v) in [1, 1, 1, 0, 1, 1].into_iter().enumerate() {
        put(&mut s, 8 + k * 4, v);
    }
    put(&mut s, 0x20, 0x6A1B_2C3D);
    put(&mut s, 0x2C, 0x6A1B_2C3E);
    put(&mut s, 0x34 + 8, 0x6A1B_2C3F);
    put(&mut s, 0x54, 0x1F00_A3C4);
    put(&mut s, 0x60, 0xC208_2D5F);
    f.setups.push(s);
    f.encode()
}

fn show_body() -> Vec<u8> {
    let mut f = Show::default();
    let mut c = [0u8; S_CAMERA];
    put(&mut c, 0, 0xABCD_0001);
    for k in 0..9 {
        putf(&mut c, 8 + k * 4, k as f32 * 1.5 - 2.0);
    }
    f.cameras.push(c);
    let mut l = [0u8; S_LIGHT];
    put(&mut l, 0, 0xC208_2D5F);
    put(&mut l, 4, 7);
    f.lights.push(l);
    let mut s = [0u8; S_SETUP];
    put(&mut s, 0, 0x2222_3333);
    put(&mut s, 8, 1);
    put(&mut s, 0x24, 0xABCD_0001);
    put(&mut s, 0x30, 0xC208_2D5F);
    f.setups.push(s);
    f.encode()
}

#[test]
fn a_synthetic_front_file_round_trips_through_its_text() {
    let body = front_body();
    let f = Front::parse(&body).expect("the writer's own file is taken");
    let text = f.text();
    assert!(text.contains("[[camera]]") && text.contains("file = \"Showroom\""), "{text}");
    assert_eq!(Front::from_text(&text).unwrap(), f);
    assert_eq!(Front::from_text(&text).unwrap().encode(), body);
    // The lists drop their trailing zero slots and read them back.
    assert!(text.contains("models = [\"0x00000000\", \"0x00000000\", \"0x6A1B2C3F\"]"), "{text}");
    assert!(text.contains("cameras = [\"0x1F00A3C4\"]"), "{text}");
}

#[test]
fn a_synthetic_showcase_file_round_trips_through_its_text() {
    let body = show_body();
    let f = Show::parse(&body).expect("the writer's own file is taken");
    let text = f.text();
    assert!(text.contains("[[showcase.camera]]"), "{text}");
    assert_eq!(Show::from_text(&text).unwrap(), f);
    assert_eq!(Show::from_text(&text).unwrap().encode(), body);
    // The unused camera slots are the default camera.
    assert_eq!(&body[CAMERAS_AT + S_CAMERA..][..S_CAMERA], &default_camera()[..]);
}

#[test]
fn a_file_the_writer_does_not_reproduce_is_kept() {
    let mut body = front_body();
    body[CAMERAS_AT + 5] = 1; // a byte no field covers
    assert!(Front::parse(&body).is_none());
    let mut body = front_body();
    body[CAMERAS_AT + 5 * CAMERA] = 1; // an unused slot that is not zero
    assert!(Front::parse(&body).is_none());
    let mut body = show_body();
    body[CAMERAS_AT + 3 * S_CAMERA] ^= 1; // an unused camera that is not the default
    assert!(Show::parse(&body).is_none());
    assert!(take(FRONT_CHUNK, &body).is_none(), "a showcase body is no front body");
    assert!(Front::parse(&[0; 12]).is_none());
}

#[test]
fn an_edited_text_changes_only_its_field() {
    let body = front_body();
    let text = Front::parse(&body).unwrap().text().replace("flags = 5", "flags = 9");
    let edited = Front::from_text(&text).unwrap().encode();
    let diff: Vec<usize> = (0..body.len()).filter(|&i| body[i] != edited[i]).collect();
    assert_eq!(diff, [CAMERAS_AT + 4]);
    assert!(Front::from_text(&text.replace("lens =", "lenss =")).unwrap_err().starts_with("CRR.13"));
    let long = format!("schema = \"{SCHEMA}\"\n{}", "[[camera]]\n".repeat(65));
    assert!(Front::from_text(&long).unwrap_err().starts_with("CRR.10"));
}

#[test]
fn the_record_kinds_name_their_slots_and_fields() {
    let body = front_body();
    let cams = original_records(MAGAZINE_CAMERA, &body).unwrap();
    assert_eq!(cams.len(), 1);
    assert_eq!(record_name(MAGAZINE_CAMERA, &cams[0]), "1F00A3C4");
    assert_eq!(original_records(MAGAZINE_ENVMAP, &body).unwrap().len(), 1);
    assert_eq!(original_records(MAGAZINE_SETUP, &body).unwrap().len(), 1);
    let show = show_body();
    assert_eq!(original_records(SHOWCASE_CAMERA, &show).unwrap().len(), 1);
    assert_eq!(original_records(SHOWCASE_LIGHT, &show).unwrap().len(), 1);
    assert_eq!(original_records(SHOWCASE_SETUP, &show).unwrap().len(), 1);
    assert!(original_records(SHOWCASE_SETUP, &body).is_err());
    for k in RECORD_KINDS {
        let fields = catalog(k);
        assert!(!fields.is_empty(), "{k}");
        assert!(fields.iter().all(|f| f.offset + f.ty.size() <= record_size(k)), "{k}: a field outside its slot");
        assert!(crate::records::KINDS.contains(&k));
        assert_eq!(crate::records::catalog(k).len(), fields.len());
    }
}

/// The two real files are taken, written and read back exactly, and give the engine's parse.
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_real_magazine_files_round_trip() {
    let root = testkit::game_root();
    for (file, id, cams, others) in
        [("MAGAZINES_FRONTEND.BIN", FRONT_CHUNK, 37, 3 + 16), ("MAGAZINES_SHOWCASE.BIN", SHOW_CHUNK, 42, 1 + 14)]
    {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, &format!("FRONTEND/{file}"))).unwrap();
        let (item, text) = take(id, &bytes[8..]).unwrap_or_else(|| panic!("{file} is not taken"));
        let (back_id, body) = body_of(item, &text).unwrap();
        assert_eq!((back_id, &body[..]), (id, &bytes[8..]), "{file}");
        assert_eq!(text.matches("camera]]").count(), cams, "{file}");
        let slots = text.matches("[[").count();
        assert_eq!(slots, cams + others, "{file}");
        assert_eq!(engine_text(id, &body), engine_text(id, &bytes[8..]));
    }
}

/// Graduates the real files (with their unit's other kinds), verifies the set and reads them back from the mount.
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_real_magazine_files_graduate_verify_and_rebuild() {
    let root = testkit::game_root();
    let s = ob_testkit::Scratch::new("magazines-grad");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    for f in ["TRACKS/L4RA.BUN", "TRACKS/STREAML4RA.BUN"] {
        std::fs::remove_file(game.join(f)).unwrap();
    }
    let files = ["FRONTEND/MAGAZINES_FRONTEND.BIN", "FRONTEND/MAGAZINES_SHOWCASE.BIN"];
    let mut originals = Vec::new();
    for f in files {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, f)).unwrap();
        std::fs::write(game.join(f), &bytes).unwrap();
        originals.push((f, bytes));
    }
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let kinds = crate::graduate::builtin();
    let go = GradOptions { kinds: kinds.clone(), threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&dir, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    assert!(rep.graduated.iter().any(|u| u == "frontend"), "{:?}", rep.graduated);
    assert!(verify_with(&dir, 2, &kinds, &|_| {}).unwrap().is_empty());
    let b = crate::graduate::open_unit(&dir, "frontend").unwrap();
    let items: Vec<String> = b.entries().iter().map(|e| e.path.clone()).collect();
    assert!(items.iter().any(|p| p == FRONT_ITEM) && items.iter().any(|p| p == SHOW_ITEM), "{items:?}");
    let m = BaseSet::open_with(&dir, None, &kinds).unwrap();
    for (p, bytes) in &originals {
        assert_eq!(&*m.get(&p.to_ascii_uppercase()).unwrap(), &bytes[..], "{p} rebuilds");
    }
}

/// The covers' layers and the environment maps: the picked textures are what a parse of the whole file gives, the first
/// of each hash, in the file's order.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn layers_and_environment_maps_are_the_files_textures() {
    let root = ob_core::game_root();
    let front = engine::Magazines::load(&root).expect("the magazines");
    let show = engine::Showcase::load(&root).expect("the showcase");
    let hash = bin_hash("MAGAZINE_SETUP_SC");
    let sc = &show.setups[show.setup(hash).unwrap()];
    assert_eq!(load_layers_from(&root, "MAGAZINES_STREAMING_LOW.bin", &sc.mastheads).len(), 2);
    let whole = crate::textures::textures_of(&ob_core::game_fs::read(&root, "FRONTEND/MAGAZINES_STREAMING_HIGH.bin").unwrap()).unwrap();
    for s in &front.setups {
        let wanted = s.layers.concat();
        let mut want: Vec<&Texture> = Vec::new();
        for t in &whole {
            if t.hash != 0 && wanted.contains(&t.hash) && !want.iter().any(|w| w.hash == t.hash) {
                want.push(t);
            }
        }
        assert_eq!(format!("{:?}", load_layers(&root, &wanted).iter().collect::<Vec<_>>()), format!("{want:?}"));
    }
    for e in &front.envmaps {
        let faces = load_envmap(&root, &e.name).expect("six faces");
        assert!(faces.iter().all(|f| f.width == f.height && f.width == faces[0].width), "{}", e.name);
    }
}

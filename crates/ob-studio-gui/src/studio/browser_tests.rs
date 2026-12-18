//! The Browser page: its focus lines, chips, jumps and layout, on a small synthetic region (no game files).

use ob_formats::formats::solid::{Material, Solid};
use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};
use ob_studio::browser::media::{GivenMedia, Line, Sound};
use ob_studio::browser::{Hit, Kind, TexFilter};

use super::Studio;
use super::browser::{Act, FIRST_RESULT, Page, Source};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use ob_assets::world::{Placement, World};

fn region() -> World {
    let mut w = World::flat(100.0);
    let names = ["XC_CONE_01", "XB_BENCH_01", "XS_SIGN_BIG"];
    for (k, n) in names.iter().enumerate() {
        w.solids.push(Solid {
            name: (*n).into(),
            hash: k as u32 + 1,
            bbox_min: [-0.5; 3],
            bbox_max: [0.5; 3],
            textures: vec![10 + k as u32],
            vertices: vec![],
            normals: vec![],
            light_materials: vec![],
            indices: vec![0; 3],
            materials: vec![Material {
                texture_slot: 0,
                light_material: 0xFF,
                first_index: 0,
                index_count: 3,
                flags: 0,
            }],
            mesh_flags: 0,
            markers: vec![],
            light_markers: vec![],
        });
        w.textures.insert(
            10 + k as u32,
            Texture {
                name: format!("TEX_{k}"),
                hash: 10 + k as u32,
                width: 4,
                height: 4,
                format: PixelFormat::Rgba8,
                mip_count: 1,
                data: vec![200u8; 64].into(),
                palette: vec![],
                alpha_test: false,
                blend: Blend::None,
                rendering_order: 0,
                late_buckets: false,
                scroll: Scroll::default(),
            },
        );
    }
    for (solid, section) in [(0, 5), (0, 6), (1, 5)] {
        w.placements.push(Placement {
            solid,
            low_solid: None,
            mid_solid: None,
            transform: glam::Mat4::IDENTITY,
            section,
            flags: 0,
            cull_radius: 1.0,
        });
    }
    // One animation that plays by itself, moving the first model's placement.
    w.loops.push(ob_assets::world::WorldLoop {
        id: 0x77,
        pieces: vec![ob_assets::world::LoopPiece { placement: 0, length: 60.0, ..Default::default() }],
        active: true,
        ..Default::default()
    });
    w
}

fn page(w: &World) -> Page {
    let mut p = Page::new();
    p.ensure(&Source { region: "L4RA", world: w, mod_props: 0, thumbs: None, game: None });
    p
}

#[test]
fn the_focus_runs_over_the_chips_then_the_results() {
    let w = region();
    let mut p = page(&w);
    assert_eq!(p.hits().len(), 6);
    assert_eq!(p.focus, FIRST_RESULT);
    assert!(p.step_focus(-1) && p.step_focus(-1), "up to the kinds");
    assert!(!p.step_focus(-1));
    // ← → on the kinds line change the kind; Enter does too.
    p.step_chip(1);
    assert_eq!(p.query.kind, Kind::Models);
    assert!(p.activate().is_none());
    assert_eq!(p.query.kind, Kind::Textures);
    // On the filters line they change that kind's filter.
    p.step_focus(1);
    p.step_chip(1);
    assert_eq!(p.query.textures, TexFilter::InUse);
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.hits().len(), 2, "TEX_2 is drawn only by an unplaced model");
}

#[test]
fn a_result_takes_to_its_place() {
    let w = region();
    let mut p = page(&w);
    p.query.text = "bench".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    assert_eq!(p.activate(), Some(Act::ShowModel { solid: 1, name: "XB_BENCH_01".into(), placement: Some(2) }));
    p.query.text = "tex_1".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    assert_eq!(p.activate(), Some(Act::OpenTexture { hash: 11, name: "TEX_1".into() }));
    // A model nothing places says so: no placement to show.
    p.query.text = "sign".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    assert!(matches!(p.activate(), Some(Act::ShowModel { placement: None, .. })));
}

#[test]
fn a_used_by_link_shows_that_result() {
    let w = region();
    let mut p = page(&w);
    let tex = p.index().unwrap().texture_of_hash(10).unwrap();
    p.select(Hit::Texture(tex));
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.focused_name().as_deref(), Some("TEX_0"));
    assert_eq!(p.query.text, "TEX_0");
}

#[test]
fn the_index_follows_the_world() {
    let mut w = region();
    let mut p = page(&w);
    assert_eq!(p.index().unwrap().models[0].placed() + p.index().unwrap().models[1].placed(), 3);
    w.placements.pop();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    let placed: usize = p.index().unwrap().models.iter().map(|m| m.placed()).sum();
    assert_eq!(placed, 2, "made again when the placements change");
}

#[test]
fn ctrl_4_opens_it_and_it_draws_without_a_mod() {
    let dir = std::env::temp_dir().join(format!("ob-studio-browser-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("m")).unwrap();
    std::fs::write(dir.join("m").join(ob_map::tools::map::store::FILE), "overbright-map 1\nname = M\n").unwrap();
    let mut s = Studio::new(dir.clone(), Some("m"));
    frames(&mut s, (1280, 800), 1.0, 1);
    let key = egui::Event::Key {
        key: egui::Key::Num4,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl: true, command: true, ..Default::default() },
    };
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key]));
    assert_eq!(s.nav.workspace, Workspace::Browser);
    assert_eq!(s.address().to_string(), "ob://m/@browser");
    let (_, l) = frames(&mut s, (960, 600), 1.0, 2);
    assert!(l.problems().is_empty(), "{:?}", l.problems());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The browser page drawn into its slab at every standard size with the mouse, the keys and the pad (the kit);
/// `setup` makes the page, `check` returns what else is wrong with what was drawn.
fn slab_matrix(name: &str, mut setup: impl FnMut() -> Page, mut check: impl FnMut(&Page, egui::Rect) -> Vec<String>) -> usize {
    let w = region();
    let mut drawn = 0;
    let report = ob_testkit::matrix::run(name, &ob_testkit::matrix::STANDARD, &super::matrix::INPUTS, |size, input| {
        if super::matrix::too_small(size) {
            return vec![];
        }
        drawn += 1;
        let sc = super::matrix::scale_of(size);
        let (lw, lh) = (size.w as f32 / sc, size.h as f32 / sc);
        let ctx = egui::Context::default();
        crate::editor::theme::apply(&ctx);
        let mut p = setup();
        let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(lw - 100.0, lh - 150.0));
        let keys = input != ob_look::legends::InputKind::Mouse;
        for _ in 0..3 {
            let mut out = ctx.run_ui(raw_input((size.w, size.h), sc, 1, vec![]), |ui| {
                p.draw(ui, inner, keys, true, Some(Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None }));
            });
            out.textures_delta.clear();
        }
        let d = &p.last;
        let inside = inner.expand(1.0);
        let mut bad = vec![];
        for r in d.rows.iter().chain(&d.chips).chain(d.viewer.iter()).chain(&d.buttons).chain(d.search.iter()).chain(d.area_button.iter()) {
            if !inside.contains_rect(*r) {
                bad.push(format!("{r:?} outside {inner:?}"));
            }
        }
        if d.rows.is_empty() || d.viewer.is_none() {
            bad.push("no rows or no viewer drawn".into());
        }
        if let Some(v) = d.viewer
            && d.rows.iter().any(|r| r.intersects(v))
        {
            bad.push("a row overlaps the viewer".into());
        }
        bad.extend(check(&p, inner));
        bad
    });
    report.finish(name);
    drawn
}

#[test]
fn it_draws_inside_its_slab_at_each_size() {
    let w = region();
    let _ = &w;
    let drawn = slab_matrix("browser models", Page::new, |_, _| vec![]);
    assert!(drawn >= 12, "{drawn}");
}

#[test]
fn a_model_exports_and_a_texture_does_not() {
    let w = region();
    let mut p = page(&w);
    p.query.text = "bench".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    assert_eq!(p.export_act(), Some(Act::ExportModel { solid: 1, name: "XB_BENCH_01".into() }));
    // Bring back is for the same model; a texture has neither.
    assert_eq!(p.import_act(), Some(Act::ImportModel { solid: 1, name: "XB_BENCH_01".into() }));
    p.query.text = "tex_1".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.export_act(), None, "a texture has no glTF");
    assert_eq!(p.import_act(), None);
    // On a chip line nothing is focused to export.
    p.focus = 0;
    assert_eq!(p.export_act(), None);
}

fn media() -> GivenMedia {
    let sound = |bank: &str, name: &str, samples: &[u32], playable: bool| Sound {
        bank: bank.into(),
        name: name.into(),
        samples: samples.to_vec(),
        rate: 22050,
        frames: 11025,
        playable,
    };
    let lines = |t: &[(u32, &str)]| t.iter().map(|&(hash, text)| Line { hash, text: text.into() }).collect::<Vec<_>>();
    GivenMedia {
        sounds: vec![
            sound("SOUND/FE/FE_MB.abk", "FE_MENU_CLICK", &[3], true),
            sound("SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk", "FX_TURBO_01", &[7, 8], true),
            sound("SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk", "FX_BLOWOFF", &[2], false),
        ],
        pcm: vec![],
        languages: vec![
            ("English".into(), lines(&[(0x10, "Press START"), (0x20, "Race Again")])),
            ("German".into(), lines(&[(0x10, "START dr\u{fc}cken"), (0x20, "Nochmal")])),
        ],
        items: [Kind::Menus, Kind::Fonts, Kind::Magazines, Kind::Movies, Kind::Speech, Kind::Engines].into_iter().map(|k| (k, ob_studio::browser::views::sample(k))).collect(),
        pictures: ob_studio::browser::views::sample_pictures(),
        speech: vec![("UG2_Speech".into(), 0x1234, 1, ob_studio::browser::media::Pcm { rate: 22050, samples: vec![0.0; 22050 * 3] })],
        ..Default::default()
    }
}

fn media_page(w: &World) -> Page {
    let mut p = page(w);
    p.set_media(Box::new(media()));
    p
}

#[test]
fn the_sounds_chip_reads_the_sounds_once_and_the_results_are_searched() {
    let w = region();
    let mut p = media_page(&w);
    assert!(p.index().unwrap().sounds.is_none(), "nothing is read until the chip is chosen");
    p.query.kind = Kind::Sounds;
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.hits().len(), 3);
    p.query.text = "fx main".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.hits().len(), 2);
    p.query.text = "turbo".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    // Enter plays its first sample; Ctrl+E writes the WAV; neither is a model's.
    assert_eq!(
        p.activate(),
        Some(Act::PlaySound { bank: "SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk".into(), sample: 7, name: "FX_TURBO_01".into() })
    );
    assert_eq!(
        p.export_act(),
        Some(Act::ExportSound { bank: "SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk".into(), sample: 7, name: "FX_TURBO_01".into() })
    );
    assert_eq!(p.import_act(), None);
    assert_eq!(p.focused_name().as_deref(), Some("FX_TURBO_01"));
    // The world's index changing keeps what was read.
    let mut w2 = region();
    w2.placements.pop();
    p.ensure(&Source { region: "L4RA", world: &w2, mod_props: 0, thumbs: None, game: None });
    assert!(p.index().unwrap().sounds.is_some());
    assert_eq!(p.hits().len(), 1);
}

#[test]
fn the_strings_chip_shows_a_language_and_its_chips_change_it() {
    let w = region();
    let mut p = media_page(&w);
    p.query.kind = Kind::Strings;
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.index().unwrap().language, "English");
    assert_eq!(p.hits().len(), 2);
    p.query.text = "race".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    p.focus = FIRST_RESULT;
    assert_eq!(p.focused_name().as_deref(), Some("0x00000020"), "a line is named by its hash");
    // A line is read, not taken anywhere or exported.
    assert_eq!(p.activate(), None);
    assert_eq!(p.export_act(), None);
    // ← → on the filters line pick the language; the lines follow.
    p.query.text.clear();
    p.focus = 1;
    assert!(p.step_chip(1));
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.index().unwrap().language, "German");
    p.query.text = "nochmal".into();
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert_eq!(p.hits().len(), 1);
}

#[test]
fn without_a_game_folder_the_kinds_say_so() {
    let w = region();
    let mut p = page(&w);
    p.query.kind = Kind::Sounds;
    p.ensure(&Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None });
    assert!(p.hits().is_empty());
    assert!(p.index().unwrap().sounds.is_none());
    // The pad's X on a kind line exports the area; on a result it exports that result.
    p.focus = 0;
    assert_eq!(p.export_or_area_act(), Some(Act::ExportArea));
}

/// A game with thirteen languages: the Strings chips run on to more lines, every language has its chip inside the slab at
/// every size, and ← → reach each of them.
#[test]
fn thirteen_languages_all_show_and_are_reached() {
    const NAMES: [&str; 13] = [
        "Chinese", "Danish", "Dutch", "English", "French", "German", "Italian", "Japanese", "Korean", "Spanish",
        "Swedish", "Thailand", "Portuguese",
    ];
    let given = || {
        let mut m = media();
        m.languages = NAMES.iter().map(|n| (n.to_string(), vec![Line { hash: 0x10, text: format!("Text {n}") }])).collect();
        m
    };
    let w = region();
    let drawn = slab_matrix(
        "browser 13 languages",
        || {
            let mut p = page(&w);
            p.set_media(Box::new(given()));
            p.query.kind = Kind::Strings;
            p
        },
        |p, _| {
            if p.last.chips.len() == Kind::ALL.len() + NAMES.len() { vec![] } else { vec![format!("{} chips", p.last.chips.len())] }
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let mut p = page(&w);
    p.set_media(Box::new(given()));
    p.query.kind = Kind::Strings;
    let src = || Source { region: "L4RA", world: &w, mod_props: 0, thumbs: None, game: None };
    p.ensure(&src());
    p.focus = 1;
    let mut seen = vec![p.index().unwrap().language.clone()];
    for _ in 1..NAMES.len() {
        assert!(p.step_chip(1));
        p.ensure(&src());
        seen.push(p.index().unwrap().language.clone());
    }
    seen.sort();
    let mut want: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(seen, want);
}

#[test]
fn the_media_kinds_draw_inside_their_slab_at_each_size() {
    for kind in [Kind::Sounds, Kind::Strings] {
        let w = region();
        let drawn = slab_matrix(
            &format!("browser {kind:?}"),
            || {
                let mut p = media_page(&w);
                p.query.kind = kind;
                p
            },
            |p, _| {
                let d = &p.last;
                let mut bad = vec![];
                if d.chips.len() != Kind::ALL.len() + 2 * usize::from(kind == Kind::Strings) {
                    bad.push("the kinds, and the languages of Strings".to_string());
                }
                match (d.area_button, d.search) {
                    (Some(a), Some(s)) => {
                        if a.intersects(s) || d.chips.iter().any(|c| c.intersects(a)) {
                            bad.push("the area button meets the search field or a chip".into());
                        }
                    }
                    _ => bad.push("no area button or search field".into()),
                }
                bad
            },
        );
        assert!(drawn >= 12, "{drawn}");
    }
}

/// The other viewers: each chip reads its items when first chosen, searches by the same field, and the actions are
/// only the ones that make sense (a speech line plays, an animation plays in World, the rest are read).
#[test]
fn the_viewer_kinds_list_search_and_act() {
    use ob_studio::browser::views::AnimKind;
    let w = region();
    let mut p = media_page(&w);
    fn src(w: &World) -> Source<'_> {
        Source { region: "L4RA", world: w, mod_props: 0, thumbs: None, game: None }
    }
    assert!(p.index().unwrap().items.get(&Kind::Menus).is_none(), "nothing is read until the chip is chosen");
    for (kind, all, word, one) in [
        (Kind::Menus, 2, "drag", 1),
        (Kind::Fonts, 1, "conduit", 1),
        (Kind::Animations, 1, "cone", 1),
        (Kind::Magazines, 2, "zoom", 1),
        (Kind::Movies, 2, "scene", 1),
        (Kind::Speech, 3, "keys 01", 1),
        (Kind::Engines, 2, "hummer", 1),
    ] {
        p.query.kind = kind;
        p.query.text.clear();
        p.ensure(&src(&w));
        assert_eq!(p.hits().len(), all, "{kind:?}");
        p.query.text = word.into();
        p.ensure(&src(&w));
        assert_eq!(p.hits().len(), one, "{kind:?} {word}");
        p.focus = FIRST_RESULT;
        if kind == Kind::Engines {
            // The sound bench: the sweep is written as a WAV (Ctrl+E) and played on Enter.
            assert_eq!(p.export_act(), Some(Act::ExportEngine { name: "GIN_Hummer".into() }));
        } else {
            assert_eq!(p.export_act(), None, "{kind:?}: nothing to export");
        }
        assert!(p.focused_name().is_some());
        let act = p.activate();
        match kind {
            Kind::Speech => assert_eq!(
                act,
                Some(Act::PlaySpeech { bank: "UG2_Speech".into(), entry: 0x1234, record: 1, name: "UG2_Speech 1234 · line 2".into() })
            ),
            Kind::Animations => {
                assert_eq!(act, Some(Act::PlayAnimation { kind: AnimKind::Loop, index: 0, name: "XC_CONE_01".into() }))
            }
            Kind::Engines => assert_eq!(act, Some(Act::PlayEngine { name: "GIN_Hummer".into() })),
            _ => assert_eq!(act, None, "{kind:?} is read, not taken anywhere"),
        }
    }
    // Without a game folder the kinds that read the game's files say so, and animations (the world's) still list.
    let mut q = page(&w);
    q.query.kind = Kind::Menus;
    q.ensure(&src(&w));
    assert!(q.hits().is_empty() && q.index().unwrap().items.get(&Kind::Menus).is_none());
    q.query.kind = Kind::Animations;
    q.ensure(&src(&w));
    assert_eq!(q.hits().len(), 1);
}

#[test]
fn the_viewer_kinds_draw_inside_their_slab_at_each_size() {
    for kind in [Kind::Menus, Kind::Fonts, Kind::Animations, Kind::Magazines, Kind::Movies, Kind::Speech, Kind::Engines] {
        let drawn = slab_matrix(
            &format!("browser {kind:?}"),
            || {
                let mut p = media_page(&region());
                p.query.kind = kind;
                p
            },
            |p, _| {
                let d = &p.last;
                let mut bad = vec![];
                if d.chips.len() != Kind::ALL.len() {
                    bad.push("the kind chips".to_string());
                }
                // The chips run on to a second line, never off the slab or over the search field.
                if let Some(s) = d.search
                    && d.chips.iter().any(|c| c.intersects(s))
                {
                    bad.push("a chip meets the search field".into());
                }
                bad
            },
        );
        assert!(drawn >= 12, "{kind:?}: {drawn}");
    }
}

#[test]
fn a_models_viewer_has_the_mesh_numbers_the_command_prints() {
    let w = region();
    let m = ob_studio::browser::mesh::facts(&w.solids[0], &w.textures);
    assert_eq!(m.lines()[0], "0 vertices · 1 triangles · unlit");
}

#[test]
fn a_model_without_geometry_reads_as_a_helper_and_wears_the_no_picture_mark() {
    let mut w = region();
    w.solids[2].indices.clear();
    w.solids[2].materials.clear();
    let f = ob_studio::browser::mesh::facts(&w.solids[2], &w.textures);
    assert!(f.is_helper());
    assert_eq!(f.lines(), [super::words::NO_MESH_HELPER], "the command line and Studio say the same");
    assert!(!f.lines().iter().any(|l| l.contains("0.00")), "no zero sizes");
    // The mark: words in a picture-sized box, a stroke in a list row's thumbnail.
    let shapes = |side: f32| {
        let ctx = egui::Context::default();
        let out = crate::editor::run_headless(&ctx, egui::RawInput::default(), |ui| {
            let p = ui.painter().clone();
            let r = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(side, side));
            super::browser::no_picture_mark(&p, r, egui::Color32::GRAY);
        });
        out.shapes.into_iter().map(|s| s.shape).collect::<Vec<_>>()
    };
    let small = shapes(26.0);
    assert!(small.iter().any(|s| matches!(s, egui::Shape::LineSegment { .. })), "{small:?}");
    assert!(!small.iter().any(|s| matches!(s, egui::Shape::Text(_))));
    let big = shapes(176.0);
    assert!(big.iter().any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == super::words::NO_PICTURE)));
}

/// A mod folder with two sound files for the Mod media chip: one that plays, one that does not.
fn media_mod(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ob-media-chip-{tag}-{}", std::process::id()));
    let good = dir.join("audio/sounds/FE/FE_MB");
    std::fs::create_dir_all(&good).unwrap();
    let n = 2205u32;
    let mut v = b"RIFF".to_vec();
    v.extend((36 + n * 2).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend([1, 0, 1, 0]);
    v.extend(22050u32.to_le_bytes());
    v.extend(44100u32.to_le_bytes());
    v.extend([2, 0, 16, 0]);
    v.extend(b"data");
    v.extend((n * 2).to_le_bytes());
    v.extend((0..n).flat_map(|i| (((i as f32 * 0.1).sin() * 8000.0) as i16).to_le_bytes()));
    std::fs::write(good.join("3.wav"), v).unwrap();
    std::fs::write(good.join("4.ogg"), b"OggS not a sound").unwrap();
    dir
}

#[test]
fn the_mod_media_chip_lists_checks_removes_and_puts_back_the_mods_files() {
    let w = region();
    fn src(w: &World) -> Source<'_> {
        Source { region: "L4RA", world: w, mod_props: 0, thumbs: None, game: None }
    }
    // No mod open: the chip says so and lists nothing.
    let mut p = page(&w);
    p.query.kind = Kind::Media;
    p.ensure(&src(&w));
    assert!(p.hits().is_empty());
    // With the mod: both files are listed, the unreadable one with its problem, searched by place or file.
    let dir = media_mod("chip");
    p.mod_dir = Some(dir.clone());
    p.reload_media();
    p.ensure(&src(&w));
    assert_eq!(p.hits().len(), 2);
    p.query.text = "would not".into();
    p.ensure(&src(&w));
    assert_eq!(p.hits().len(), 1, "the one the game would not use");
    p.query.text = "22050".into();
    p.ensure(&src(&w));
    assert_eq!(p.hits().len(), 1);
    p.focus = FIRST_RESULT;
    assert_eq!(p.activate(), None, "a file is read, not taken anywhere");
    assert_eq!(p.export_act(), Some(Act::ExportMedia), "Ctrl+E writes them all");
    assert_eq!(p.media_remove_act(), Some(Act::RemoveMedia { rel: "audio/sounds/FE/FE_MB/3.wav".into() }));
    // Other chips have no such act.
    p.query.kind = Kind::Sounds;
    assert_eq!(p.media_remove_act(), None);
    // Taken out through the same code as `media remove`, the chip reads again.
    ob_studio::media_files::remove(&dir, "audio/sounds/FE/FE_MB/3.wav").unwrap();
    p.reload_media();
    p.query.kind = Kind::Media;
    p.query.text.clear();
    p.ensure(&src(&w));
    assert_eq!(p.hits().len(), 1);
    ob_studio::media_files::restore(&dir).unwrap();
    p.reload_media();
    p.ensure(&src(&w));
    assert_eq!(p.hits().len(), 2);
}

#[test]
fn the_mod_media_chip_draws_inside_its_slab_at_each_size_with_its_buttons() {
    let drawn = slab_matrix(
        "browser Media",
        || {
            let mut p = page(&region());
            p.query.kind = Kind::Media;
            p.mod_dir = Some(media_mod("slab"));
            p
        },
        |p, _| {
            let d = &p.last;
            let mut bad = vec![];
            if d.chips.len() != Kind::ALL.len() {
                bad.push("the kind chips".to_string());
            }
            // Add a file, Put back and Export all sit in the title line, clear of the search field and each other.
            if d.buttons.len() < 3 {
                bad.push("the title line's buttons".into());
            }
            for (i, a) in d.buttons.iter().enumerate() {
                if d.search.is_some_and(|s| s.intersects(*a)) || d.chips.iter().any(|c| c.intersects(*a)) {
                    bad.push("a button meets the search field or a chip".into());
                }
                if d.buttons[..i].iter().any(|b| b.intersects(*a)) {
                    bad.push("two buttons meet".into());
                }
            }
            bad
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

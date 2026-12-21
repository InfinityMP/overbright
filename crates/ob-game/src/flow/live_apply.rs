//! An edit from Studio applied to the running world in place (`--studio-link`,
//! `shell::studio_link`). The world of a linked run is made with the mod's
//! own first re-apply (`tools::map::load_world`), so it keeps the original
//! placements beside the modded state; an edit then re-derives the region's
//! placements from original and edited mod (`World::reapply_map_mod`) and the
//! drive takes the result: renderer instances, scenery collision (written by
//! the same collision writer a load uses), the knock-over props, the lamps'
//! emitters. No world is loaded again and the car stays where it is.
//!
//! Props and collision are applied this way, and a race edit that is not the run's own race. A new or removed added
//! placement needs instance slots the renderer was not built with: the world
//! renderer is made again then (as Studio's viewport does), which takes a
//! moment but no load. Anything else (the run's own race, the car or clock) starts the run over
//! as before, and the status says so. So does an edit of the roads: the traffic and the opponents are made from them.
use crate::*;
use ob_map::tools::map::format::MapMod;

/// What the renderer's slots were made from for the added placements
/// (everything after the originals): the solids and the section.
type Tail = Vec<(usize, Option<usize>, Option<usize>, u32, u16, u32)>;

fn tail(world: &World) -> Tail {
    let n = world.map_overlay.first_added.unwrap_or(world.placements.len());
    world.placements[n.min(world.placements.len())..]
        .iter()
        .map(|p| (p.solid, p.mid_solid, p.low_solid, p.section, p.flags & 0x0100, p.cull_radius.to_bits()))
        .collect()
}

/// The knock-over props as the physics sees them: placement, rest pose
/// and the unhit body's world box (where a car wakes it).
fn props_of(world: &World) -> Vec<(usize, [u32; 16], [u32; 6])> {
    let bits = |a: Vec3, b: Vec3| [a.x, a.y, a.z, b.x, b.y, b.z].map(f32::to_bits);
    world
        .smackables
        .iter()
        .map(|p| (p.placement, p.rest.to_cols_array().map(f32::to_bits), bits(p.world_min, p.world_max)))
        .collect()
}

/// Why an edit cannot be applied in place (None: it can). The run's own race (`race`, a race run's id) is
/// the start, route and grid of the run: a change there starts the run over. The other races are not part
/// of the world, so a free-roam run or another race's run takes their edit as it is.
pub(crate) fn needs_restart(old: &MapMod, new: &MapMod, race: Option<&str>) -> Option<&'static str> {
    // The traffic, the opponents and the GPS hold the network they were started with.
    if old.roads != new.roads {
        return Some("the roads changed");
    }
    let of = |m: &MapMod| race.and_then(|id| m.races.iter().find(|r| r.id == id)).cloned();
    (old.races != new.races && of(old) != of(new)).then_some("the race under test changed")
}

/// The test mod's files that hold record values, engine tables, menu packages, fonts and the HUD layout, by name, with
/// their bytes as they are now. A file that is not there is not listed, so a removed file differs from a present one.
pub(crate) fn record_files() -> Vec<(String, Vec<u8>)> {
    let Some((_, root)) = ob_assets::mod_packs::test_mod() else { return Vec::new() };
    let mut names: Vec<String> = ob_asset_format::records::KINDS
        .iter()
        .map(|k| format!("{}/{k}.toml", ob_asset_format::records::DIR))
        .collect();
    if let Ok(rd) = ob_core::dir_order::read_dir(root.join("tables")) {
        let mut tables: Vec<String> =
            rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".toml")).collect();
        tables.sort();
        names.extend(tables.into_iter().map(|n| format!("tables/{n}")));
    }
    let regions = ob_core::dir_order::read_dir(root.join("world")).into_iter().flatten().flatten();
    let mut regions: Vec<String> = regions.filter_map(|e| e.file_name().into_string().ok()).collect();
    regions.sort();
    let world = regions.iter().flat_map(|r| ob_assets::mod_packs::world_files::region_files(&root, r)).collect::<Vec<_>>();
    let values = names.into_iter().filter_map(|n| std::fs::read(root.join(&n)).ok().map(|b| (n, b)));
    let language = ob_assets::game_assets::text_language().to_ascii_lowercase();
    let mut texts = vec!["text/english/strings.toml".to_string()];
    if language != "english" {
        texts.push(format!("text/{language}/strings.toml"));
    }
    let texts = texts.into_iter().filter_map(|n| std::fs::read(root.join(&n)).ok().map(|b| (n, b)));
    values
        .chain(world)
        .chain(ob_assets::mod_packs::ui_art::ui_files(&root, ob_assets::game_assets::text_language()))
        .chain(texts)
        .chain(ob_assets::mod_packs::anims::world_files(&root))
        .collect()
}

/// What of the run a file of [`record_files`] belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The menus, the HUD and the strings.
    Ui,
    /// The world animations (`world/<REGION>/anim/`).
    World,
    /// The regions' other files: fog, emitters, effects, visible lists.
    WorldFiles,
    /// The cars' and engine tables' values.
    Values,
}

fn part_of(file: &(String, Vec<u8>)) -> Part {
    match file.0.split('/').next() {
        Some("frontend" | "text") => Part::Ui,
        Some("world") if file.0.split('/').nth(2) == Some("anim") => Part::World,
        Some("world") => Part::WorldFiles,
        _ => Part::Values,
    }
}

/// Why the record and table files `files` cannot be used (None: they read). A file that does not read would be
/// left out of the run as if the mod had no such values, so the run keeps what it has instead.
fn record_files_refused(files: &[(String, Vec<u8>)]) -> Option<String> {
    for file in files {
        let (name, bytes) = file;
        if part_of(file) == Part::WorldFiles
            && let Some(why) = ob_assets::mod_packs::world_files::refused(name, bytes)
        {
            return Some(why);
        }
        if let Some(kind) = name.strip_prefix("records/").and_then(|n| n.strip_suffix(".toml"))
            && let Err(r) = ob_asset_format::records::parse(kind, bytes)
        {
            return Some(format!("{name}: {r}"));
        }
        if name.ends_with(".toml") && name.contains("/ui/") | name.contains("/fonts/")
            && let Err(e) = ob_asset_format::ui::readable(name, &String::from_utf8_lossy(bytes))
        {
            return Some(e);
        }
        if name.ends_with("/strings.toml")
            && let Err(e) = ob_asset_format::strings::parse(&String::from_utf8_lossy(bytes))
        {
            return Some(format!("{name}: {e}"));
        }
    }
    let root = ob_assets::mod_packs::test_mod()?;
    for (name, _) in files.iter().filter(|f| part_of(f) == Part::World && f.0.ends_with(".toml")) {
        match ob_assets::mod_packs::anims::read_changes(&root.1.join(name)) {
            Err(e) => return Some(format!("{name}: {e}")),
            Ok((_, bad)) if !bad.is_empty() => return Some(format!("{name}: {}", bad[0])),
            Ok(_) => {}
        }
    }
    let (_, refused) = ob_asset_format::engine_tables::load(&[root]);
    refused.first().map(|r| r.to_string())
}

impl Game {
    /// The menu packages, the fonts, the strings and the HUD layout read again with the packs and the test mod over them. The
    /// screens look a package up by name every frame, so the next frame has them; nothing else of the run changes.
    fn reload_ui(&mut self) -> Result<(), String> {
        let fresh = Assets::load(&self.game_data.root).map_err(|e| format!("the menus: {e:#}"))?;
        ob_assets::mod_packs::remount_hud_layout();
        (self.game_data.assets.packages, self.game_data.assets.fonts) = (fresh.packages, fresh.fonts);
        self.game_data.assets.strings = fresh.strings;
        Ok(())
    }

    /// The running world's animations read again with the packs and the test mod over them. The doors stay as far open
    /// as they are; the pieces that play by themselves start again.
    fn reload_world_animations(&mut self) -> Result<(), String> {
        let Some(d) = self.sim.drive.as_mut() else { return Ok(()) };
        ob_assets::mod_packs::anims::reload_world(&mut d.world, &self.game_data.root, &d.region)?;
        if let (Some(r), Some(w)) = (self.render.world.as_mut(), self.platform.window.as_ref()) {
            for (p, t) in d.world.animation_poses() {
                let flags = d.world.placements[p].flags;
                r.update_placement(&w.gpu, p, t, flags);
            }
        }
        Ok(())
    }

    /// The region's world files (`mod_packs::world_files`) applied again over the region as it was loaded: the horizon
    /// fog, the placed emitters, the effects and the visible lists. The emitters start again in their stored state;
    /// the car and everything else of the run stay.
    fn reload_world_files(&mut self) {
        let Some(d) = self.sim.drive.as_mut() else { return };
        if !ob_assets::mod_packs::world_files::apply(&mut d.world, &d.region) {
            return;
        }
        if let Some(v) = self.sim.view.as_mut() {
            v.effects.restart_placed();
        }
        ob_render::render::modern_light_bold::load_emitters(&d.world);
    }

    /// The test mod's car, part, preset and engine table values (`records/*.toml`, `tables/*.toml`) and its menu
    /// files and strings ([`Game::reload_ui`]) and world animations ([`Game::reload_world_animations`]) taken into the running game when they differ from `seen` (what the run has): the
    /// overlays are read again, the game's car types, car records, preset rides and performance packages follow, the engine tables are put in use, and the
    /// drive's own car takes its new values at the tick after (its position, speed and state stay). Ok(true): the
    /// values changed and are in use; Ok(false): nothing differs; Err: a file does not read, and nothing changed.
    pub(crate) fn apply_records_live(&mut self, seen: &mut Vec<(String, Vec<u8>)>) -> Result<bool, String> {
        let now = record_files();
        if now == *seen {
            return Ok(false);
        }
        if let Some(why) = record_files_refused(&now) {
            return Err(why);
        }
        let differs = |part: Part| {
            let of = |f: &&(String, Vec<u8>)| part_of(f) == part;
            !now.iter().filter(of).eq(seen.iter().filter(of))
        };
        if differs(Part::Ui) {
            self.reload_ui()?;
        }
        if differs(Part::World) {
            self.reload_world_animations()?;
        }
        if differs(Part::WorldFiles) {
            self.reload_world_files();
        }
        if !differs(Part::Values) {
            *seen = now;
            return Ok(true);
        }
        ob_assets::car::reload_overlays();
        ob_assets::mod_packs::remount_tables();
        let root = self.game_data.root.clone();
        // The districts: the next look at the player's zone finds it by the new outlines and announces it again.
        if self.sim.route_triggers.reload_zones(&root) {
            self.sim.zone = Default::default();
        }
        let globalb = ob_assets::car::shared_file(&ob_core::game_fs::path(&root, "GLOBAL/GLOBALB.BUN"))
            .map_err(|e| format!("GLOBALB.BUN: {e}"))?;
        let (car_types, car_records) = (
            ob_assets::car::parse_car_types(&globalb).map_err(|e| format!("the car types: {e:#}"))?,
            ob_assets::car::car_type_records(&globalb).map_err(|e| format!("the car records: {e:#}"))?,
        );
        self.game_data.career.reload_packages(&root).map_err(|e| format!("the performance packages: {e:#}"))?;
        (self.game_data.car_types, self.game_data.car_records) = (car_types, car_records);
        self.game_data.presets = ob_assets::car::parse_presets(&globalb);
        // The drive's car: the record read again with the parts and tuning the drive was made with. What the
        // race set up on the handling since (the difficulty, the drag shift window) stays.
        let (_, _, perf) = self.player_car();
        let perf = self.with_uniques(&perf);
        let settings = self.profile.as_ref().map(|p| p.tuning[0]).unwrap_or_default();
        let name = self.sim.drive.as_ref().map(|d| d.car.name.clone());
        if let Some(name) = name {
            let data = &self.game_data.career;
            let mut ty = ob_assets::car::parse_car_type_tuned(
                &globalb,
                &name,
                &data.packages,
                &|id| perf.contains(&id),
                Some((&data.tuning, &settings)),
            )
            .map_err(|e| format!("the car {name}: {e:#}"))?;
            if let Some(d) = self.sim.drive.as_mut() {
                let old = &d.car.car_type.handling;
                (ty.handling.difficulty, ty.handling.shift_window_scale) = (old.difficulty, old.shift_window_scale);
                d.car.car_type = ty;
            }
        }
        *seen = now;
        Ok(true)
    }

    /// Apply `new` (the mod as Studio now has it; `old` the mod the world
    /// was last made with) to the running drive in place. Ok: what was done
    /// (a short phrase); Err: why it cannot be done in place, with nothing
    /// changed.
    pub(crate) fn apply_map_live(&mut self, old: &MapMod, new: &MapMod, folder: &str, race: Option<&str>) -> Result<&'static str, String> {
        if let Some(why) = needs_restart(old, new, race) {
            return Err(why.into());
        }
        let Some(d) = self.sim.drive.as_mut() else { return Err("no run".into()) };
        if !d.world.has_live_base() {
            return Err("this world does not keep its original placements".into());
        }
        let (tail_before, props_before, looks_before) = (tail(&d.world), props_of(&d.world), d.world.look_state());
        if !d.world.reapply_map_mod(&d.region, folder, new) {
            return Ok("nothing changed in the world");
        }
        // A prop's texture swap or tint is another model: the renderer's draws are made again, like for an add.
        let rebuilt = tail(&d.world) != tail_before || d.world.look_state() != looks_before;
        let changed = d.world.take_changed();
        if props_of(&d.world) != props_before {
            d.props = Props::new(&d.world);
        }
        if rebuilt {
            // The renderer's instance slots are made from the placements:
            // the frame makes it again (`render::frame`, "freshly loaded region").
            self.render.world = None;
        } else if let (Some(r), Some(w)) = (self.render.world.as_mut(), self.platform.window.as_ref()) {
            for p in changed {
                if let Some(p) = d.world.placements.get(p).map(|q| (p, q.transform, q.flags)) {
                    r.update_placement(&w.gpu, p.0, p.1, p.2);
                }
            }
        }
        ob_render::render::modern_light_bold::load_emitters(&d.world);
        Ok(if rebuilt { "applied live (scenery rebuilt)" } else { "applied live" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::race_setup::map_test_tests::sprint_mod;
    use ob_map::tools::map::ops::PropKey;
    use ob_menus::tools::map::{PropLook, TextureSwap};
    use ob_map::tools::map::format::{CollisionEdit, PropEdit};
    use ob_map::tools::map::store;
    use glam::{Mat3, Mat4};

    /// The races are the run's start, not its world: only a change of the run's own race starts it over.
    #[test]
    fn only_the_runs_own_race_starts_it_over() {
        let race = |id: &str, laps: u32| {
            let mut r = ob_map::tools::map::format::CustomRace::new(id, 1, ob_map::tools::map::format::RaceKind::Circuit);
            r.laps = laps;
            r
        };
        let m = |a: u32, b: u32| MapMod { races: vec![race("a", a), race("b", b)], ..Default::default() };
        assert!(needs_restart(&m(1, 1), &m(1, 1), Some("a")).is_none(), "nothing changed");
        assert!(needs_restart(&m(1, 1), &m(2, 1), Some("a")).is_some(), "the run's own race");
        assert!(needs_restart(&m(1, 1), &m(1, 2), Some("a")).is_none(), "another race");
        assert!(needs_restart(&m(1, 1), &m(2, 2), None).is_none(), "a free-roam run");
        let gone = MapMod { races: vec![race("b", 1)], ..Default::default() };
        assert!(needs_restart(&m(1, 1), &gone, Some("a")).is_some(), "the run's race removed");
        assert!(needs_restart(&gone, &m(1, 1), Some("a")).is_some(), "the run's race added");
        let edit = ob_formats::formats::route_edit::RoadEdit::Remove { road: ob_formats::formats::route_edit::RoadKey::Original(4), at: [0.0; 2] };
        let road = MapMod { roads: vec![ob_map::tools::map::roads::RoadChange { region: "L4RA".into(), edit }], ..m(1, 1) };
        assert!(needs_restart(&m(1, 1), &road, None).is_some(), "the roads");
    }

    const FOLDER: &str = "test-live";
    /// The link switch and the run's one mod are process-wide: these tests take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The nearest original placement to `at` that is plain scenery (no
    /// knock-over prop): its reference and position.
    fn scenery_near(world: &World, region: &str, at: Vec3) -> (ob_map::tools::map::format::PropRef, Mat4, String) {
        let n = world.map_overlay.first_added.unwrap_or(world.placements.len());
        let i = (0..n)
            .filter(|&i| {
                let p = &world.placements[i];
                p.flags & ob_assets::world::HIDDEN_FLAG == 0
                    && !world.smackables.iter().any(|s| s.placement == i)
                    && world.solids.get(p.solid).is_some_and(|s| !s.name.is_empty())
            })
            .min_by(|&a, &b| {
                let d = |i: usize| world.placements[i].transform.w_axis.truncate().distance(at);
                d(a).total_cmp(&d(b))
            })
            .expect("scenery");
        let p = &world.placements[i];
        (world.placement_ref(region, i).expect("a name"), p.transform, world.solids[p.solid].name.clone())
    }

    fn save(m: &MapMod) {
        store::save(&store::maps_dir(), FOLDER, m).unwrap();
        ob_assets::tools::map::reload_active();
    }

    /// What a frame would draw and the car would hit: every placement (but
    /// for the scenery a drive's set-up hides, which a plain load has not
    /// done), the
    /// knock-over props' rest poses and the static collision's size.
    fn world_of(w: &World) -> (Vec<(usize, [u32; 16], u16)>, Vec<(usize, [u32; 16], [u32; 6])>, usize) {
        (
            w.placements.iter().map(|p| (p.solid, p.transform.to_cols_array().map(f32::to_bits), p.flags & !ob_assets::world::HIDDEN_FLAG)).collect(),
            props_of(w),
            w.collision().triangle_count(),
        )
    }

    /// What the props with a look are drawn with: the placement, the textures and colours of the model it has.
    fn looks_of(w: &World) -> Vec<(usize, Vec<u32>, Vec<[u8; 4]>)> {
        (0..w.placements.len())
            .filter(|&i| w.has_look(i))
            .map(|i| {
                let s = &w.solids[w.placements[i].solid];
                (i, s.textures.clone(), s.vertices.iter().map(|v| v.color).collect())
            })
            .collect()
    }

    /// The world a load of `m` makes (the plain way, no link).
    fn fresh(game: &Game, region: &str, m: &MapMod) -> World {
        save(m);
        ob_assets::tools::map::set_live(false);
        let w = ob_assets::tools::map::load_world(&game.game_data.root, region).unwrap();
        assert!(!w.has_live_base(), "without the link a world keeps nothing for live edits");
        ob_assets::tools::map::set_live(true);
        assert_eq!(ob_assets::tools::map::active().len(), 1, "the edited mod is the run's mod (it passed its checks)");
        w
    }

    /// An edit from Studio moves, adds and takes back props in the running
    /// world without a load: the world is, at each step, the world a fresh
    /// load of the edited mod makes, and the car does not move.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn an_edit_applies_in_place_and_matches_a_fresh_load() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        ob_assets::tools::map::set_live(true);
        let mut game = Game::new().unwrap();
        let (race, route) = sprint_mod(&game, FOLDER);
        game.profile = None;
        let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
        let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let d = game.sim.drive.as_ref().unwrap();
        let region = d.region.clone();
        assert!(d.world.has_live_base(), "a linked run's world keeps its originals");
        let (target, was, solid) = scenery_near(&d.world, &region, at);
        let car = d.state.position;
        // A texture of the scenery's model and another of the region that keeps its edges.
        let (surface, other) = {
            let w = &d.world;
            let i = w.find_placement(&target).expect("the placement");
            w.look_surfaces(i)
                .into_iter()
                .find_map(|f| w.swap_choices(&f).into_iter().next().map(|t| (f, t)))
                .expect("a texture of the model with another to swap it for")
        };
        let base = MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() };
        let moved = |dx: f32| PropEdit::Move {
            target: target.clone(),
            position: was.w_axis.truncate() + Vec3::new(dx, 0.0, 0.0),
            rotation: Mat3::from_rotation_z(0.3),
        };
        let added = PropEdit::Add { section: None,
            id: "a1".into(),
            region: region.clone(),
            solid,
            position: at + Vec3::new(0.0, 8.0, 0.0),
            rotation: Mat3::IDENTITY,
        };
        let steps = [
            MapMod { props: vec![moved(4.0)], ..base.clone() },
            MapMod { props: vec![moved(-3.0)], ..base.clone() },
            MapMod { props: vec![moved(-3.0), added.clone()], ..base.clone() },
            MapMod { props: vec![PropEdit::Delete { target: target.clone() }, added], ..base.clone() },
            // A drawn wall in the road ahead of the car.
            MapMod {
                collision: vec![CollisionEdit::Wall {
                    id: "w1".into(),
                    region: region.clone(),
                    from: at + Vec3::new(5.0, 10.0, 0.0),
                    to: at + Vec3::new(12.0, 10.0, 0.0),
                    height: 3.0,
                    surface: 0,
                }],
                ..base.clone()
            },
            base.clone(),
            // A texture swapped and a tint on the original, then a tint on an added prop, then none.
            MapMod {
                looks: vec![PropLook {
                    region: region.clone(),
                    key: PropKey::Original(target.clone()),
                    swaps: vec![TextureSwap { from: surface.clone(), to: other.clone() }],
                    tint: Some([0.5, 0.75, 1.0]),
                }],
                ..base.clone()
            },
            MapMod { props: vec![moved(2.0)], looks: vec![PropLook { region: region.clone(), key: PropKey::Original(target.clone()), swaps: Vec::new(), tint: Some([0.25, 1.0, 1.0]) }], ..base.clone() },
            base.clone(),
        ];
        let mut old = base.clone();
        let mut tris = 0;
        for (k, m) in steps.iter().enumerate() {
            let hid_before = game.sim.drive.as_ref().unwrap().world.placements.iter().filter(|p| p.flags & ob_assets::world::HIDDEN_FLAG != 0).count();
            let looks_before = looks_of(&game.sim.drive.as_ref().unwrap().world);
            save(m);
            let how = game.apply_map_live(&old, m, FOLDER, Some(&race.id)).unwrap_or_else(|e| panic!("step {k}: {e}"));
            // A moved or added prop drawn with its neighbours' light is another model too (`World::neighbour_light`).
            let relit = looks_of(&game.sim.drive.as_ref().unwrap().world) != looks_before;
            let expect_rebuilt = matches!(k, 2 | 4 | 6 | 7 | 8) || relit;
            assert_eq!(how.contains("rebuilt"), expect_rebuilt, "step {k}: {how}");
            let mut wf = fresh(&game, &region, m);
            let want = world_of(&wf);
            let d = game.sim.drive.as_mut().unwrap();
            let got = world_of(&d.world);
            assert_eq!(got.0.len(), want.0.len(), "step {k}: placements");
            let diff: Vec<usize> = (0..got.0.len()).filter(|&i| got.0[i] != want.0[i]).collect();
            if let Some(&i) = diff.first() {
                let w = &d.world.placements[i].transform;
                eprintln!("target placement {:?} got {w:?} want {:?}", d.world.find_placement(&target), wf.placements[i].transform);
            }
            assert!(diff.is_empty(), "step {k}: placements differ at {diff:?} ({:?} vs {:?})", got.0.get(diff[0]), want.0.get(diff[0]));
            assert!(got.1 == want.1, "step {k}: knock-over props");
            assert_eq!(got.2, want.2, "step {k}: collision triangles");
            assert_eq!(looks_of(&d.world), looks_of(&wf), "step {k}: the looks");
            // The props with a look: the mod's own (steps 6 and 7) and the moved and added ones their
            // neighbours' light tints.
            let mut want_looked: Vec<usize> = (0..wf.placements.len())
                .filter(|&i| wf.neighbour_light(i).is_some_and(|l| l.tint != [1.0; 3]))
                .collect();
            if matches!(k, 6 | 7) {
                want_looked.push(wf.find_placement(&target).expect("the placement"));
            }
            want_looked.sort_unstable();
            want_looked.dedup();
            let looked: Vec<usize> = looks_of(&d.world).iter().map(|l| l.0).collect();
            assert_eq!(looked, want_looked, "step {k}: the looked props");
            if matches!(k, 4 | 5 | 8) {
                assert!(looked.is_empty(), "step {k}: no moved or added prop, no look");
            }
            if k == 4 {
                assert!(got.2 != tris, "the drawn wall is in the collision");
            }
            tris = got.2;
            assert_eq!(d.state.position, car, "step {k}: the car stays");
            let hidden = |w: &World| w.placements.iter().filter(|p| p.flags & ob_assets::world::HIDDEN_FLAG != 0).count();
            let deleted = m.props.iter().any(|e| matches!(e, PropEdit::Delete { .. }));
            if deleted {
                assert_eq!(hidden(&d.world), hid_before + 1, "step {k}: the deleted prop is hidden");
            }
            let _ = d.world.take_changed();
            old = m.clone();
        }
        // A changed race is not applied in place.
        let mut other = base.clone();
        other.races[0].checkpoints.pop();
        assert!(game.apply_map_live(&base, &other, FOLDER, Some(&race.id)).is_err(), "the run's own race");
        // A free-roam run, or another race's run, takes it as it is.
        assert!(game.apply_map_live(&base, &other, FOLDER, None).is_ok());
        assert!(game.apply_map_live(&other, &base, FOLDER, Some("another")).is_ok());
        ob_assets::tools::map::set_live(false);
    }

    /// The same drive over a second at each frame rate: an edit applied in
    /// place at the start, and a fresh start with the edit, end at the same
    /// car state.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn an_applied_edit_drives_as_a_fresh_start_at_any_frame_rate() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        ob_assets::tools::map::set_live(true);
        for fps in [30.0f32, 60.0, 120.0, 200.0] {
            let run = |in_place: bool| {
                let mut game = Game::new().unwrap();
                let (race, route) = sprint_mod(&game, FOLDER);
                game.profile = None;
                let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
                let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
                let base = MapMod { name: "Test".into(), races: vec![race], ..Default::default() };
                let probe = {
                    game.start_map_test(&t).unwrap();
                    let d = game.sim.drive.as_ref().unwrap();
                    scenery_near(&d.world, &d.region, at)
                };
                let edit = MapMod {
                    props: vec![PropEdit::Move {
                        target: probe.0.clone(),
                        position: probe.1.w_axis.truncate() + Vec3::new(2.0, 0.0, 0.0),
                        rotation: Mat3::from_rotation_z(0.3),
                    }],
                    ..base.clone()
                };
                save(&base);
                game.start_map_test(&t).unwrap();
                save(&edit);
                if in_place {
                    game.apply_map_live(&base, &edit, FOLDER, None).unwrap();
                } else {
                    game.restart_map_test(&t).unwrap();
                }
                for _ in 0..fps as usize {
                    game.advance(1.0 / fps).unwrap();
                }
                let d = game.sim.drive.as_ref().unwrap();
                (d.state.position.to_array().map(f32::to_bits), d.state.heading().to_bits(), world_of(&d.world))
            };
            assert!(run(true) == run(false), "{fps} fps: in place and fresh differ");
        }
        ob_assets::tools::map::set_live(false);
    }

    /// A knock-over prop added from Studio in the road ahead of the car is
    /// hit and knocked over there: applied live to the running test drive,
    /// and on a fresh start of the drive with the mod.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn an_added_knock_over_prop_is_knocked_over_live_and_on_a_fresh_start() {
        use winit::keyboard::KeyCode;
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        ob_assets::tools::map::set_live(true);
        let mut game = Game::new().unwrap();
        let (race, route) = sprint_mod(&game, FOLDER);
        game.profile = None;
        let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
        let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
        let base = MapMod { name: "Test".into(), races: vec![race], ..Default::default() };
        save(&base);
        game.start_map_test(&t).unwrap();
        let (region, solid, spot) = {
            let d = game.sim.drive.as_ref().unwrap();
            let k = d.world.smackables.iter().find(|p| p.info.break_impulse == 0.0 && p.info.mass < 0.3).expect("a light prop");
            let solid = d.world.solids[d.world.placements[k.placement].solid].name.clone();
            let f = d.state.forward();
            let spot = d.state.position + Vec3::new(f.x, f.y, 0.0).normalize() * 12.0;
            let z = d.world.road_height_below(spot + Vec3::Z * 2.0).unwrap_or(spot.z);
            (d.region.clone(), solid, Vec3::new(spot.x, spot.y, z))
        };
        let added = MapMod {
            props: vec![PropEdit::Add { section: None, id: "p1".into(), region, solid: solid.clone(), position: spot, rotation: Mat3::IDENTITY }],
            ..base.clone()
        };
        let knocked = |game: &mut Game| {
            game.platform.keys.insert(KeyCode::ArrowUp);
            game.advance_for(3.0).unwrap();
            game.platform.keys.clear();
            let d = game.sim.drive.as_ref().unwrap();
            let i = d.world.map_overlay.placement_of_add(FOLDER, "p1").expect("the add");
            let k = d.world.smackables.iter().position(|p| p.placement == i).expect("the add is a knock-over prop");
            d.props.knocked_poses(&d.world).iter().any(|(j, _)| *j == k)
        };
        save(&added);
        game.apply_map_live(&base, &added, FOLDER, None).unwrap();
        assert!(knocked(&mut game), "{solid} added live is knocked over");
        game.restart_map_test(&t).unwrap();
        assert!(knocked(&mut game), "{solid} on a fresh start is knocked over");
        ob_assets::tools::map::set_live(false);
    }

    /// What the game does with an edit of the races, or with a car or clock, over the link (`studio_link::apply`):
    /// another race's edit goes in place; the run's own race, the car and the clock start the run over and say
    /// why; and the run after a start over drives as a fresh start at every frame rate.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn races_apply_in_place_or_start_over_with_a_reason() {
        use crate::shell::studio_link::apply;
        use ob_map::tools::map::link::{Command, Focus, Op};
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        ob_assets::tools::map::set_live(true);
        let mut game = Game::new().unwrap();
        let (race, _) = sprint_mod(&game, FOLDER);
        game.profile = None;
        let known_now = || ob_assets::tools::map::active().first().map(|m| m.1.clone());
        let cmd = |focus: Option<Focus>| Command { seq: 1, op: Op::Apply, aim: None, focus };
        let mut other = race.clone();
        other.id = "second".into();
        let base = MapMod { name: "Test".into(), races: vec![race.clone(), other.clone()], ..Default::default() };
        // A race run: the run's own race starts it over, another race's edit does not.
        save(&base);
        let mut t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let (mut known, mut done) = (known_now(), String::new());
        let mut other2 = other.clone();
        other2.name = "Edited".into();
        save(&MapMod { races: vec![race.clone(), other2], ..base.clone() });
        assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(false), "another race: in place");
        assert!(done.starts_with("applied live") || done.starts_with("nothing changed"), "{done}");
        let mut own = race.clone();
        own.name = "Edited".into();
        let edited = MapMod { races: vec![own, other.clone()], ..base.clone() };
        save(&edited);
        assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(true), "the run's own race: start over");
        assert_eq!(done, "reloaded: the race under test changed");
        // A clock: start over, and say so.
        let clock = Some(Focus { car: None, clock: Some(600.0) });
        assert_eq!(apply(&mut game, &mut t, &cmd(clock), &mut known, &mut Vec::new(), &mut done), Ok(true));
        assert_eq!(done, "reloaded: the car or clock changed");
        // The run after the start over is the fresh start's, at every frame rate.
        for fps in [30.0f32, 60.0, 120.0, 200.0] {
            let drive = |over_link: bool| {
                let mut game = Game::new().unwrap();
                game.profile = None;
                save(&base);
                let mut t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
                game.start_map_test(&t).unwrap();
                save(&edited);
                if over_link {
                    let (mut known, mut done) = (Some(base.clone()), String::new());
                    assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(true));
                } else {
                    game.restart_map_test(&t).unwrap();
                }
                for _ in 0..fps as usize {
                    game.advance(1.0 / fps).unwrap();
                }
                let d = game.sim.drive.as_ref().unwrap();
                (d.state.position.to_array().map(f32::to_bits), d.state.heading().to_bits())
            };
            assert!(drive(true) == drive(false), "{fps} fps: after the start over the run differs");
        }
        ob_assets::tools::map::set_live(false);
    }

    /// A menu package edited in the test mod's folder is in the running game without a start over: the one object
    /// changes, the run goes on, and taking the file away brings the original back. A file that is not TOML is refused.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox"
    )]
    fn a_menu_edit_reaches_the_running_game() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let _packs = crate::tests::test_isolation::exclusive_with_packs();
        let mut game = Game::new().unwrap();
        let native = game.game_data.assets.packages["HUD_SingleRace"].clone();
        let mod_dir = std::env::temp_dir().join(format!("ob-live-menus-{}", std::process::id()));
        std::fs::create_dir_all(mod_dir.join("frontend/ui/packages")).unwrap();
        ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
        let file = mod_dir.join("frontend/ui/packages/HUD_SingleRace.toml");
        let mut seen = record_files();
        assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
        let id = native.objects[3].guid;
        std::fs::write(&file, format!("schema = \"ob.fe-package/1.1\"\nname = \"HUD_SingleRace.fng\"\n[[object]]\nid = {id}\ndisabled = true\n")).unwrap();
        assert!(game.apply_records_live(&mut seen).unwrap());
        let mut want = native.clone();
        want.objects[3].disabled = true;
        assert!(game.game_data.assets.packages["HUD_SingleRace"] == want, "the one object is left out");
        std::fs::write(&file, "not toml [").unwrap();
        assert!(game.apply_records_live(&mut seen).is_err());
        assert!(game.game_data.assets.packages["HUD_SingleRace"] == want, "the run keeps what it has");
        std::fs::remove_file(&file).unwrap();
        assert!(game.apply_records_live(&mut seen).unwrap());
        assert!(game.game_data.assets.packages["HUD_SingleRace"] == native);
        ob_assets::mod_packs::set_test_mod(None);
        let _ = std::fs::remove_dir_all(&mod_dir);
    }

    /// A text and a world animation edited in the test mod's folder are in the running game without a start over, and
    /// taking the files away brings the originals back. A file that does not read is refused and changes nothing.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn a_text_and_an_animation_edit_reach_the_running_game() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let _packs = crate::tests::test_isolation::exclusive_with_packs();
        ob_assets::tools::map::set_live(true);
        let mut game = Game::new().unwrap();
        let (_, route) = sprint_mod(&game, FOLDER);
        game.profile = None;
        let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
        let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let mod_dir = std::env::temp_dir().join(format!("ob-live-texts-{}", std::process::id()));
        ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
        let (region, door) = {
            let d = game.sim.drive.as_ref().unwrap();
            (d.region.clone(), d.world.doors.iter().find_map(|d| d.pieces.first().copied()).expect("a door"))
        };
        let put = |rel: &str, text: &str| {
            std::fs::create_dir_all(mod_dir.join(rel).parent().unwrap()).unwrap();
            std::fs::write(mod_dir.join(rel), text).unwrap();
        };
        let label = ob_formats::formats::hash::bin_hash("DEFAULT_STRING");
        let text = |g: &Game| g.game_data.assets.strings.get(label).map(str::to_string);
        let place = |g: &Game| g.sim.drive.as_ref().unwrap().world.placements[door.0].transform;
        let (was_text, was_place, car) = (text(&game), place(&game), game.sim.drive.as_ref().unwrap().state.position);
        let mut seen = record_files();
        assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");

        let o = ob_assets::mod_packs::anims::original(&game.game_data.root, &format!("world/{region}")).unwrap();
        let named = |n: &str| n.strip_suffix("_t").is_some_and(|b| ob_formats::formats::hash::bin_hash(b) == door.1);
        let (name, mut keys) = o.channels.into_iter().find(|c| named(&c.0)).expect("the door's path");
        keys.values.chunks_exact_mut(keys.width).for_each(|r| r[2] += 3.0);
        let bank = format!("world/{region}/anim/mine.banks.toml");
        let strings = "text/english/strings.toml";
        put(&bank, &ob_asset_format::anim::keys::write(&[(name, keys)]));
        put(strings, "schema = \"ob.strings/1.0\"\n[[string]]\nlabel = \"DEFAULT_STRING\"\ntext = \"Edited\"\n");
        assert!(game.apply_records_live(&mut seen).unwrap());
        assert_eq!(text(&game).as_deref(), Some("Edited"));
        let moved = (place(&game).w_axis - was_place.w_axis).length();
        assert!((moved - 3.0).abs() < 1e-2, "the door's slat moved {moved} m");
        assert_eq!(game.sim.drive.as_ref().unwrap().state.position, car, "the car stays where it is");
        for (file, bad) in [(&bank[..], "not toml ["), (strings, "not toml [")] {
            let good = std::fs::read_to_string(mod_dir.join(file)).unwrap();
            put(file, bad);
            assert!(game.apply_records_live(&mut seen).is_err(), "{file}");
            assert_eq!(text(&game).as_deref(), Some("Edited"));
            assert_ne!(place(&game), was_place);
            put(file, &good);
        }
        std::fs::remove_file(mod_dir.join(&bank)).unwrap();
        std::fs::remove_file(mod_dir.join(strings)).unwrap();
        assert!(game.apply_records_live(&mut seen).unwrap());
        assert_eq!((text(&game), place(&game)), (was_text, was_place));
        ob_assets::mod_packs::set_test_mod(None);
        ob_assets::tools::map::set_live(false);
        let _ = std::fs::remove_dir_all(&mod_dir);
    }

    /// A region's world file edited in the test mod's folder is in the running drive without a start over: the one fog
    /// source changes and the car stays; taking the file away brings the region's own back.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn a_fog_and_emitter_edit_reaches_the_running_drive() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let _packs = crate::tests::test_isolation::exclusive_with_packs();
        let mut game = Game::new().unwrap();
        let (race, _) = sprint_mod(&game, FOLDER);
        game.profile = None;
        save(&MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() });
        let t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let now = |g: &Game| {
            let d = g.sim.drive.as_ref().unwrap();
            (d.region.clone(), d.world.horizon_fog.clone(), d.world.placed_emitters.clone(), d.state.position)
        };
        let (region, fog, emitters, at) = now(&game);
        assert!(!fog.is_empty() && !emitters.is_empty(), "{region}");
        let mod_dir = std::env::temp_dir().join(format!("ob-live-world-{}", std::process::id()));
        let dir = mod_dir.join("world").join(&region);
        std::fs::create_dir_all(&dir).unwrap();
        ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
        let mut seen = record_files();
        assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
        let e = &emitters[0];
        let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
        write("horizon.toml", "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 0\ncolour = [255.0, 0.0, 0.0]\n".into());
        let (section, index) = (e.section, e.index);
        write("emitters.toml", format!("schema = \"ob.emitters/1.0\"\n[[pack]]\nsection = {section}\nemitter = [{{ index = {index}, disabled = true }}]\n"));
        assert!(game.apply_records_live(&mut seen).unwrap());
        let (_, f, p, a) = now(&game);
        assert_eq!((f[0].colour, &f[1..], a), ([255.0, 0.0, 0.0], &fog[1..], at));
        assert_eq!(p, emitters[1..]);
        write("horizon.toml", "not toml [".into());
        assert!(game.apply_records_live(&mut seen).is_err());
        assert_eq!(now(&game).1[0].colour, [255.0, 0.0, 0.0], "the run keeps what it has");
        for f in ["horizon.toml", "emitters.toml"] {
            std::fs::remove_file(dir.join(f)).unwrap();
        }
        assert!(game.apply_records_live(&mut seen).unwrap());
        assert_eq!((now(&game).1, now(&game).2), (fog, emitters));
        ob_assets::mod_packs::set_test_mod(None);
        let _ = std::fs::remove_dir_all(&mod_dir);
    }

    /// A car value edited in the test mod's `records/car.toml` reaches the running car without a start over: the
    /// car type is the one a fresh read makes, the car stays where it is, and taking the file away brings back the
    /// original's value. A file that does not read changes nothing.
    #[test]
    #[cfg_attr(
        any(not(ob_game), not(feature = "dev-harness")),
        ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
    )]
    fn a_car_value_edit_reaches_the_running_car() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        // The test mod's record overlays are process-wide: every car type read while it is set (any test's
        // `Game::new`, any car load) takes the edited mass. So this test runs alone: after the turn (the other
        // tests here take it before their game), before the packs' lock.
        let _packs = crate::tests::test_isolation::exclusive_with_packs();
        ob_assets::tools::map::set_live(true);
        let mut game = Game::new().unwrap();
        let (_, route) = sprint_mod(&game, FOLDER);
        game.profile = None;
        let mod_dir = std::env::temp_dir().join(format!("ob-live-values-{}", std::process::id()));
        std::fs::create_dir_all(mod_dir.join("records")).unwrap();
        ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
        let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
        let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let (name, position, stock) = {
            let d = game.sim.drive.as_ref().unwrap();
            (d.car.name.clone(), d.state.position, d.car.car_type.handling.mass)
        };
        let write = |text: &str| std::fs::write(mod_dir.join("records/car.toml"), text).unwrap();
        let overlay = |mass: f32| {
            format!("schema = \"ob.record-overlay/1.0\"\nkind = \"car\"\n[[set]]\nrecord = \"{name}\"\nfield = \"mass\"\nvalue = {mass}\n")
        };
        let mut seen = record_files();
        assert!(seen.is_empty() && !game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
        // Edited: the running car has it, and so has what a fresh read makes.
        write(&overlay(stock * 1.5));
        assert!(game.apply_records_live(&mut seen).unwrap());
        let d = game.sim.drive.as_ref().unwrap();
        assert_eq!(d.car.car_type.handling.mass, stock * 1.5);
        assert_eq!(d.state.position, position, "the car stays where it is");
        let fresh = ob_assets::car::parse_car_types(&ob_assets::car::shared_file(&ob_core::game_fs::path(&game.game_data.root, "GLOBAL/GLOBALB.BUN")).unwrap()).unwrap();
        let mass = |types: &[ob_assets::car::CarType]| types.iter().find(|c| c.name == name).unwrap().handling.mass;
        assert_eq!(mass(&game.game_data.car_types), mass(&fresh), "the game's car list is the fresh read");
        assert!(!game.apply_records_live(&mut seen).unwrap(), "the same file again does nothing");
        // A file that does not read leaves the run as it was.
        write("not toml [");
        assert!(game.apply_records_live(&mut seen).is_err());
        assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.handling.mass, stock * 1.5);
        // Taken away: the original's value.
        std::fs::remove_file(mod_dir.join("records/car.toml")).unwrap();
        assert!(game.apply_records_live(&mut seen).unwrap());
        assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.handling.mass, stock);
        ob_assets::mod_packs::set_test_mod(None);
        ob_assets::car::reload_overlays();
        let _ = std::fs::remove_dir_all(&mod_dir);
    }
}

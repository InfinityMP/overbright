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
pub fn props_of(world: &World) -> Vec<(usize, [u32; 16], [u32; 6])> {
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
pub fn needs_restart(old: &MapMod, new: &MapMod, race: Option<&str>) -> Option<&'static str> {
    // The traffic, the opponents and the GPS hold the network they were started with.
    if old.roads != new.roads {
        return Some("the roads changed");
    }
    let of = |m: &MapMod| race.and_then(|id| m.races.iter().find(|r| r.id == id)).cloned();
    (old.races != new.races && of(old) != of(new)).then_some("the race under test changed")
}

/// The test mod's files that hold record values, engine tables, menu packages, fonts and the HUD layout, by name, with
/// their bytes as they are now. A file that is not there is not listed, so a removed file differs from a present one.
pub fn record_files() -> Vec<(String, Vec<u8>)> {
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
    pub fn apply_records_live(&mut self, seen: &mut Vec<(String, Vec<u8>)>) -> Result<bool, String> {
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
    pub fn apply_map_live(&mut self, old: &MapMod, new: &MapMod, folder: &str, race: Option<&str>) -> Result<&'static str, String> {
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

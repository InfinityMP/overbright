//! The race's start scene (NIS_PickScene 0x436840 case 0 and the scene's load): picked on the shared generator, its
//! scene, camera track, origin and characters loaded, with no window or audio. The game's flow
//! (`Game::race_start_scene`) asks for it and starts the scene's line on the audio from the [`StartScene`]'s entry.
use crate::*;
use ob_core::game_rng::GameRng;
use ob_map::frontend::career::Track;
use std::path::Path;

/// A new scene's slots start at count 0 (0x4391B0 / 0x43B172): the player's and the rivals' NIS slots cleared as a
/// race's start scene is asked for.
pub fn clear_scene_slots(race: &mut Race, drive: Option<&mut Drive>) {
    if let Some(d) = drive {
        d.state.nis = None;
    }
    for r in &mut race.racers.rivals {
        r.state.nis = None;
    }
}

/// A race's start scene as picked and loaded: the scene's run, its characters, and the pick's scene number and camera
/// variant (what the audio's start line is chosen by, `ob_audio::audio::speech::nis::race_start`).
pub struct StartScene {
    pub run: ShopRun,
    pub crowd: Option<SceneCrowd>,
    /// The IntroNis scene's number.
    pub scene: u8,
    /// The entry's variant (+0x04; its camera track "Track %d").
    pub variant: u8,
}

/// The race's start scene (see `Game::race_start_scene` for the native behaviour): the candidates of the race's
/// track, one drawn on the shared generator (`Rand_Int(count)` after the load), the scene loaded at the start line.
/// `forced`: a developer's forced scene number (the draw is still taken). `carry`: the tick clock's carry the scene's
/// audio run starts from. None when the track has no scene, a file fails or there is no drive (the draw is taken all
/// the same once the table loaded). The racers' NIS slots are cleared before, scene or none ([`clear_scene_slots`]).
pub fn start_scene(
    root: &Path,
    track: &Track,
    race: &Race,
    drive: Option<&Drive>,
    rng: &mut GameRng,
    forced: Option<u8>,
    carry: f32,
) -> Option<StartScene> {
    use ob_sim::shop_scene::{IntroTable, Scene, SceneKind, origin};
    let table = IntroTable::load(root).map_err(|e| eprintln!("NIS table: {e:#}")).ok()?;
    let racers = race.racers.rivals.len() as u32 + 1;
    let picks =
        table.race_candidates(track.number, !race.reversed, racers, race.grid_slot as u8 + 1, track.start_kind as u8);
    // NIS_PickScene 0x436840 case 0 (0x436A26): Rand_Int(count) on the
    // shared generator once, after the load (the clone drew on a
    // copy xored with the track before, which never moved the stream).
    // A forced scene (a developer aid) still takes the draw, so the
    // stream after it is the same as unforced.
    let drawn = picks.get(rng.below(picks.len().max(1) as u32) as usize).copied();
    let pick = match forced {
        Some(n) => picks
            .iter()
            .copied()
            .find(|&k| IntroTable::scene_number(table.race_list[k].hash) == Some(n))
            .or_else(|| table.race_list.iter().position(|e| IntroTable::scene_number(e.hash) == Some(n)))?,
        None => drawn?,
    };
    let entry = table.race_list[pick];
    let n = IntroTable::scene_number(entry.hash)?;
    let scene =
        Scene::load(root, SceneKind::Intro(n)).map_err(|e| eprintln!("race scene IntroNis{n:02}: {e:#}")).ok()?;
    let d = drive?;
    let (at, heading) = (race.route.start_line?, race.route.start_heading?);
    let ground = Vec3::new(at.x, at.y, d.world.grid_height(at));
    // The camera track: the entry's variant (+0x04, handed out with the
    // hash by case 0; "Track %d" of the scene's group).
    let name = format!("Track {}", entry.variant);
    let camera = ob_sim::shop_scene::load_cameras(root)
        .into_iter()
        .find(|g| g.key == scene.hash)?
        .tracks
        .into_iter()
        .find(|t| t.name == name);
    camera.as_ref()?;
    let origin = origin(ground, heading);
    // The scene's characters (0x4377F0's 0x37040 records, set up by
    // 0x437BE0): the starter and the crowd.
    let bundle = format!("NIS/Scene_{}_BundleB.bun", scene.kind.name());
    let crowd = ob_core::game_fs::read(root, &bundle)
        .ok()
        .and_then(|b| {
            let at = ob_core::game_fs::path(root, &bundle);
            ob_assets::character::SceneCharacters::parse_at(Some(&at), &b)
                .map_err(|e| eprintln!("scene characters: {e:#}"))
                .ok()
        })
        .filter(|c| !c.instances.is_empty())
        .map(|set| SceneCrowd::new(std::sync::Arc::new(set), origin, scene.length, &d.world));
    let run = ShopRun {
        audio: ob_sim::shop_scene::audio::Run::with_carry(carry),
        companion: None,
        car_slot: 1,
        scene,
        shop: None,
        origin,
        frame: 0.0,
        events: 0,
        key: 0,
        camera,
    };
    Some(StartScene { run, crowd, scene: n, variant: entry.variant })
}

use crate::*;
use ob_assets::car::{CarType, Preset};
use ob_assets::frontend::career::events::Event;
use ob_assets::performance::Package;
use ob_core::game_rng::GameRng;
use ob_formats::formats::part_data::PartDb;
use ob_sim::ai::route::HumanPerf;
use ob_sim::opponents::{Entrant, StageSkill};
use std::path::Path;

/// What the line-up reads about the player and the race that is not game data (the game works these out from its
/// profile, its Quick Race and its settings, then lends the data and these as a [`Roster`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct LineupExtras {
    /// The best human racer's performance as a match is made to it (`human_perf_in` for the race's mode).
    pub human: Option<HumanPerf>,
    /// The player's nitrous level / 3 (0x5A6890's argument, the upgrade state float of category 2 over three).
    pub player_nitrous: f32,
    /// The career stage's skill range and the wins so far (a skill source of 3), None outside the career.
    pub stage: Option<StageSkill>,
    /// A career race (game mode 1): the drag racers' clutch factor is the career's.
    pub career: bool,
    /// The race difficulty 0x89E7F4.
    pub difficulty: usize,
    /// The AI racers' throttle level 0x89E804.
    pub throttle: usize,
    /// The player's Stability Control option, which every AI racer takes (0x403C20).
    pub stability_off: bool,
}

/// The game data the line-up and the racers' set-up read, and what the player's car and the race's globals add
/// ([`LineupExtras`]).
pub struct Roster<'a> {
    pub root: &'a Path,
    pub car_types: &'a [CarType],
    pub car_records: &'a [(String, Vec<u8>)],
    pub parts: &'a PartDb,
    pub presets: &'a [Preset],
    pub packages: &'a [Package],
    pub tricks: &'a [ob_sim::drift::TrickDef],
    pub ai: &'a AiData,
    pub x: LineupExtras,
}

impl Roster<'_> {
    /// The player's car as the line-up reads it: its car type's index and its handling's performance rating.
    pub fn lineup_player(&self, car: &Car) -> (usize, f32) {
        let index = self.car_types.iter().position(|t| t.name.eq_ignore_ascii_case(&car.car_type.name)).unwrap_or(0);
        (index, car.car_type.handling.performance_rating)
    }

    /// The event's line-up (0x5260C0's first part, [`ob_sim::opponents::line_up`]) for the player's car
    /// ([`Self::lineup_player`]), drawn from `rng`.
    pub fn new_lineup(&self, event: &Event, (player_car, rating): (usize, f32), rng: &mut GameRng) -> Vec<Entrant> {
        let ai = self.ai;
        let ratings: Vec<f32> = self.car_types.iter().map(|t| ai.bounds.scale(t.handling.performance_rating)).collect();
        let player_rating = ai.bounds.scale(rating);
        // A named car is a preset (0x637280 by its name's hash), of the preset's car type.
        let preset_car = |h: u32| {
            let p = self.presets.iter().find(|p| ob_formats::formats::hash::bin_hash(&p.name) == h)?;
            self.car_types.iter().position(|t| t.name.eq_ignore_ascii_case(&p.car))
        };
        ob_sim::opponents::line_up(event, rng, self.x.stage, player_car, player_rating, &ratings, &preset_car)
    }

    /// The event's line-up drawn and dressed as the race set-up 0x5260C0 does it, racer by racer: each entrant's car
    /// pick (0x4FEC15, or a preset's car) and then its looks (0x6399E0(1, 1) → 0x6374C0 and 0x632ED0), before the
    /// next entrant's pick (**measured**, the sequence log: a circuit's, a sprint's and a drag's set-up). Only the
    /// first `limit` entrants are dressed (the grid's room). A Quick Race (`quick`) picks every racer first and then
    /// dresses them (0x53EEA0, then 0x532020 for every AI racer, as free roam's encounter set-up, which the log shows
    /// picking all before dressing; **inferred** for Quick Race, not logged).
    #[allow(clippy::too_many_arguments)]
    pub fn lineup_dressed(
        &self,
        event: &Event,
        player: (usize, f32),
        quick: bool,
        mode: RaceMode,
        limit: usize,
        rng: &mut GameRng,
    ) -> (Vec<Entrant>, Vec<RivalKey>) {
        let (mut lineup, mut fits) = (Vec::new(), Vec::new());
        let bench = debug_env().bench_rival_cars.clone();
        for o in &event.opponents {
            let mut one = event.clone();
            one.opponents = vec![o.clone()];
            for mut e in self.new_lineup(&one, player, rng) {
                // Bench aid (not native): NFSU2_BENCH_RIVAL_CARS=NAME,NAME forces the rivals' car types (for
                // side-by-side runs with the original).
                if let Some(name) = bench.as_deref().and_then(|v| v.split(',').nth(lineup.len()))
                    && let Some(i) = name
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|&i| i < self.car_types.len())
                        .or_else(|| self.car_types.iter().position(|t| t.name.eq_ignore_ascii_case(name.trim())))
                {
                    e.car = i;
                }
                if !quick && lineup.len() < limit {
                    fits.push(self.rival_fit(&e, quick, mode, player.0, rng));
                }
                lineup.push(e);
            }
        }
        if quick {
            let n = lineup.len().min(limit);
            fits = self.rival_fits(&lineup[..n], quick, mode, player.0, rng);
        }
        (lineup, fits)
    }

    /// The entries' cars as the set-up loads them: their looks and performance (the dressing draws from `rng`, in
    /// entry order).
    pub fn rival_fits(
        &self,
        lineup: &[Entrant],
        quick: bool,
        mode: RaceMode,
        player_car: usize,
        rng: &mut GameRng,
    ) -> Vec<RivalKey> {
        lineup.iter().map(|e| self.rival_fit(e, quick, mode, player_car, rng)).collect()
    }

    /// One entrant's car: its performance and its looks (a preset's parts, else dressed by that performance,
    /// drawing from `rng`).
    pub fn rival_fit(
        &self,
        e: &Entrant,
        quick: bool,
        mode: RaceMode,
        player_car: usize,
        rng: &mut GameRng,
    ) -> RivalKey {
        let ai = self.ai;
        let human = self.x.human;
        let player_nitrous = self.x.player_nitrous;
        let preset =
            e.preset.and_then(|h| self.presets.iter().find(|p| ob_formats::formats::hash::bin_hash(&p.name) == h));
        let record = &self.car_records[e.car].1;
        let packages = self.packages;
        // A preset's own performance (+0x48 / +0x2F4) first; **inferred** that the skill source's fit follows it.
        let mut fitted = preset.map(|p| p.perf(packages)).unwrap_or_default();
        match (quick, e.source, human.as_ref()) {
            (true, _, Some(h)) | (false, 1, Some(h)) => {
                fitted = ob_sim::ai::route::match_to_human(&ai.presets, &ai.bounds, e.car, h, record, packages, mode)
            }
            (false, 0 | 3, _) => {
                fitted = ob_sim::ai::route::fit_performance(
                    &ai.presets,
                    &ai.bounds,
                    e.car,
                    player_car,
                    e.skill,
                    record,
                    packages,
                    mode,
                );
                ob_assets::performance::refit(&mut fitted, packages, player_nitrous, &[2]);
                ob_assets::performance::ai_refit(&mut fitted, packages);
            }
            _ => ob_assets::performance::ai_refit(&mut fitted, packages),
        }
        let ty = &self.car_types[e.car];
        let installed = match preset {
            Some(p) => p.installed(),
            None => {
                let mut ride = ob_sim::ai_looks::Ride::stock(self.parts, ty);
                ride.dress(rng, ob_assets::performance::state_levels(packages, &|id| fitted.contains(&id)));
                ride.installed
            }
        };
        (ty.name.clone(), installed, fitted)
    }
}

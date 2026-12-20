//! The generated test set's proofs (issue #92, slice 5): `--shot testset` (the grid and the race at a race clock, a
//! picture) and `--shot testset_lap` (the whole race on the autopilot at `NFSU2_TESTSET_HZ` frames a second, the
//! result as one `testset lap:` line). Both need a folder made by `ob-testcity` as NFSU2_ROOT
//! (`scripts/checks/test_set.sh`); neither is a native feature.
#![deny(clippy::disallowed_methods)] // order audit (docs/developing/determinism.md)
use super::shot::targets::{ShotCtx, finish_scene};
use crate::*;
use ob_world::ai::autopilot::Autopilot;

/// What a finished race leaves, as numbers that must not depend on the drawn frame rate.
#[derive(Debug, PartialEq)]
pub(crate) struct LapResult {
    /// World ticks from the green light to the finish.
    pub(crate) ticks: u64,
    /// The race clock at the finish, f32 bits.
    pub(crate) clock_bits: u32,
    /// The player's car at the finish: position bits.
    pub(crate) position_bits: [u32; 3],
    /// The state hashes of the player, the race, the rivals and the traffic at the finish.
    pub(crate) hashes: [u64; 4],
    /// Laps the race holds.
    pub(crate) laps: u32,
    /// Rivals on the grid, and how many of them finished by the player's finish.
    pub(crate) rivals: (usize, usize),
}

impl LapResult {
    pub(crate) fn line(&self, hz: f32) -> String {
        format!(
            "testset lap: laps {} rivals {}/{} finished ticks {} clock {:08x} position {:08x}/{:08x}/{:08x} state {:016x}/{:016x}/{:016x}/{:016x} (at {hz} fps)",
            self.laps,
            self.rivals.0,
            self.rivals.1,
            self.ticks,
            self.clock_bits,
            self.position_bits[0],
            self.position_bits[1],
            self.position_bits[2],
            self.hashes[0],
            self.hashes[1],
            self.hashes[2],
            self.hashes[3]
        )
    }
}

/// Puts the player on the AI controller from the green light (the AI is the driver the lap needs: the keys of a
/// player would be a second thing to keep identical across rates).
fn seat_autopilot(game: &mut Game) {
    if let (Mode::Race(r), Some(d)) = (&mut game.mode, game.sim.drive.as_ref())
        && r.timing.clock >= 0.0
        && r.autopilot.is_none()
        && let Some(routes) = r.racers.ai_routes.as_ref()
    {
        r.autopilot = Some(Autopilot::new(d, routes, d.car.car_type.handling.race.drift()));
    }
}

/// The set's race from the start scene to the player's finish at `hz` drawn frames a second, one tick at a time.
pub(crate) fn lap(game: &mut Game, hz: f32) -> Result<LapResult> {
    game.start_test_set()?;
    let mut frames = super::ticks::Frames::new(hz);
    let mark = super::rate::ticks();
    let mut skipped = false;
    let mut green: Option<u64> = None;
    for _ in 0..(20 * 60 * 60) {
        if !skipped && game.sim.scene.is_some() && super::rate::keyed(mark) > 2 {
            game.tap_next(KeyCode::Enter);
            skipped = true;
        }
        seat_autopilot(game);
        let Mode::Race(r) = &game.mode else { anyhow::bail!("left the race before the finish") };
        if green.is_none() && r.timing.clock >= 0.0 {
            green = Some(super::rate::ticks());
        }
        if let Some(clock) = r.racers.me.finished {
            let d = game.sim.drive.as_ref().context("the car")?;
            let p = d.state.position;
            let h = super::state_hash::components(game);
            return Ok(LapResult {
                ticks: super::rate::ticks() - green.context("no green light")?,
                clock_bits: clock.to_bits(),
                position_bits: [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
                hashes: [h[1], h[2], h[3], h[4]],
                laps: r.laps,
                rivals: (
                    r.racers.rivals.len(),
                    r.racers.rivals.iter().filter(|v| v.progress.finished.is_some()).count(),
                ),
            });
        }
        anyhow::ensure!(r.timing.clock < 600.0, "no finish in 10 minutes of race time");
        frames.tick(game)?;
    }
    anyhow::bail!("no finish")
}

/// `--shot testset`: the set's race on the autopilot to the race clock `NFSU2_TESTSET_CLOCK` (default 8 s; negative: the
/// grid before the green light), the picture of the game's own frame.
pub(crate) fn shot(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { gpu, format, .. } = cx;
    let want = std::env::var("NFSU2_TESTSET_CLOCK").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(8.0);
    game.start_test_set()?;
    let mut skipped = false;
    for i in 0..(30 * 600) {
        if !skipped && game.sim.scene.is_some() && i > 2 {
            game.tap_next(KeyCode::Enter);
            skipped = true;
        }
        seat_autopilot(game);
        let Mode::Race(r) = &game.mode else { anyhow::bail!("left the race") };
        if game.sim.scene.is_none() && r.timing.clock >= want {
            break;
        }
        game.advance_for(1.0 / 30.0)?;
        let now = game.now();
        game.hud(now);
    }
    finish_scene(game, gpu, format);
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

/// `--shot testset_lap`: [`lap`] at `NFSU2_TESTSET_HZ` (default 60); the line goes to the output, the picture is the
/// finish.
pub(crate) fn shot_lap(game: &mut Game, cx: &ShotCtx) -> Result<Mode> {
    let &ShotCtx { gpu, format, .. } = cx;
    let hz = std::env::var("NFSU2_TESTSET_HZ").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(60.0);
    let result = lap(game, hz)?;
    println!("{}", result.line(hz));
    finish_scene(game, gpu, format);
    Ok(std::mem::replace(&mut game.mode, Mode::Explore))
}

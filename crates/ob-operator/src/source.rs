//! The world a recorded time trial starts in, built from the operator's copy for the re-simulation library.
use crate::data::OperatorData;
use ob_verify::{RunFile, Start, WorldSource};
use ob_map::tools::map::sim::format::SimMode;
use ob_world::setup::{Trial, time_trial};

/// A time trial's race id in a run's header (`race=`): `tt-<track number>-<f or b>` (forward or backward).
/// The trial's route is the game's own track, so nothing a player or a mod made can name another.
pub fn trial_id(track: u16, backward: bool) -> String {
    format!("tt-{track}-{}", if backward { 'b' } else { 'f' })
}

/// The track number and direction of a [`trial_id`]; None for any other id.
pub fn parse_trial_id(id: &str) -> Option<(u16, bool)> {
    let rest = id.strip_prefix("tt-")?;
    let (track, dir) = rest.split_once('-')?;
    let backward = match dir {
        "f" => false,
        "b" => true,
        _ => return None,
    };
    let track = track.parse::<u16>().ok().filter(|n| trial_id(*n, backward) == id)?;
    Some((track, backward))
}

/// Builds the world of a time-trial run from the operator's data. A run that is not a time trial of the game's own
/// tracks, or names a car or direction the game does not have, is refused with a plain message
/// ([`ob_verify::Refusal::CannotHere`]).
pub struct OperatorSource<'a> {
    pub data: &'a OperatorData,
}

impl WorldSource for OperatorSource<'_> {
    fn start(&mut self, run: &RunFile) -> Result<Start, String> {
        let h = &run.header;
        if h.mode != SimMode::Race {
            return Err("only time trials re-simulate on a server: this run is not a race".into());
        }
        let Some((number, backward)) = parse_trial_id(&h.race) else {
            return Err(format!("not a time trial of the game's tracks (race `{}`)", h.race.chars().take(40).collect::<String>()));
        };
        if h.track != number {
            return Err(format!("the run says track {} but its race is on track {number}", h.track));
        }
        let Some(track) = self.data.track(number) else {
            return Err(format!("this server's game data has no track {number}"));
        };
        if h.car.is_empty() {
            return Err("the run does not name its car (recorded with the garage's car)".into());
        }
        if h.at.is_some() {
            return Err("a time trial starts on the grid, not at a spot".into());
        }
        let trial = Trial { track, backward, laps: h.laps, car: &h.car, clock: h.clock, seed: h.seed };
        let world = time_trial(&self.data.trial_data(), &trial).map_err(|e| format!("{e:#}"))?;
        Ok(Start { world, kb_steer: None, hydraulics: 0 })
    }
}

/// [`OperatorSource`] that owns its data, for a process that loads the operator's copy and verifies with it (the
/// verify worker's `--data DIR`): no borrow to keep alive beside the world source it hands to the verifier.
pub struct OwnedOperatorSource {
    pub data: OperatorData,
}

impl WorldSource for OwnedOperatorSource {
    fn start(&mut self, run: &RunFile) -> Result<Start, String> {
        OperatorSource { data: &self.data }.start(run)
    }
}

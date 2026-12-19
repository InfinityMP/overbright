//! What the records server is told (`ob_infinity::records`): each race this player ends, with its laps, and each stay in
//! a lobby. An online race waits here for the room's results, so that every racer's game tells the same whole result.
use crate::online_net::ResultLine;
use crate::online_race::Stage;
use crate::*;
use ob_infinity::records::{Drift, Ended, Lap, Own, Source, Standing, Visit, What};
use ob_net_proto::{FinishStatus, RaceSetup, RaceValue, race_options};
use ob_world::race::{Race, RaceOutcome};
use std::time::Instant;

/// The lobby this game is in, as the server will be told of it.
#[derive(Clone, Debug)]
pub(super) struct Stay {
    lobby: String,
    public: bool,
    hosted: bool,
    since: Instant,
    most: usize,
}

fn ms(s: f32) -> u32 {
    (f64::from(s) * 1000.0).round().max(0.0) as u32
}

fn online_mode(m: ob_net_proto::RaceMode) -> &'static str {
    use ob_net_proto::RaceMode as M;
    match m {
        M::Sprint => "sprint",
        M::Circuit => "circuit",
        M::Url => "url",
        M::StreetX => "streetx",
        M::Drag => "drag",
        M::Drift => "drift",
    }
}

fn offline_mode(m: RaceMode, loops: bool) -> &'static str {
    match m {
        RaceMode::Drag => "drag",
        RaceMode::Drift => "drift",
        RaceMode::StreetX => "streetx",
        RaceMode::Url => "url",
        RaceMode::FreeRoam if loops => "circuit",
        RaceMode::FreeRoam => "sprint",
    }
}

/// The player's own part of `race`. `time`: the finish, when there was one.
fn own(race: &Race, car: String, place: usize, time: Option<f32>) -> Own {
    let me = &race.racers.me;
    let time = time.filter(|_| me.dropped.is_none());
    let drove = me.finished.unwrap_or(race.timing.clock);
    let drift =
        race.scoring.style.as_ref().filter(|_| race.score().is_some()).and_then(|s| s.trick(ob_sim::drift::DRIFT));
    Own {
        place: place.max(1) as u32,
        ended: if time.is_some() { Ended::Finished } else { Ended::Dnf },
        time_ms: time.map(ms),
        score: race.score().map(|s| s.max(0) as u32),
        car,
        top_speed: me.top_speed,
        average_speed: if drove > 0.0 { me.distance / drove } else { 0.0 },
        distance: me.distance,
        shifts: me.shifts,
        perfect_shifts: me.perfect_shifts,
        drift: drift.map(|t| Drift { total: t.banked, best: t.best, longest: t.longest }),
    }
}

/// The laps of `race`, with the place at each one's end among the racers this game ran.
fn laps(race: &Race) -> Vec<Lap> {
    let runs: Vec<_> = std::iter::once(&race.racers.me).chain(race.racers.rivals.iter().map(|r| &r.progress)).collect();
    let alone = runs.len() == 1;
    let places = ob_world::progress::lap_places(&runs, race.laps);
    let places = places.into_iter().next().unwrap_or_default();
    let place = |i: usize| if alone { 0 } else { places.get(i).copied().unwrap_or(0) };
    race.racers.me.lap_times.iter().enumerate().map(|(i, t)| Lap { ms: ms(*t), place: place(i) }).collect()
}

fn standing(l: &ResultLine) -> Standing {
    Standing {
        name: l.name.clone(),
        place: u32::from(l.place),
        ended: match l.status {
            FinishStatus::Finished => Ended::Finished,
            FinishStatus::TimedOut | FinishStatus::DidNotFinish => Ended::Dnf,
            FinishStatus::Left => Ended::Left,
        },
        time_ms: l.time_ms,
        score: match l.value {
            Some(RaceValue::Score(s)) => Some(s),
            _ => None,
        },
        flagged: l.flagged,
    }
}

impl Game {
    fn infinity_records(&self) -> bool {
        self.infinity.as_ref().is_some_and(|i| i.cfg.records.is_some() && i.service.is_some())
    }

    /// An online race as every racer's game names it.
    fn infinity_online_race(
        &self,
        setup: RaceSetup,
        own: Own,
        lap_times: Vec<Lap>,
    ) -> Option<ob_infinity::records::Race> {
        let lobby = self.online_play.net.as_ref()?.room_part()?;
        Some(ob_infinity::records::Race {
            key: format!("{}-{}", lobby.to_lowercase(), self.online_play.go_at_us?),
            source: Source::Online,
            lobby: Some(lobby),
            mode: online_mode(setup.mode).into(),
            track: setup.track,
            reverse: setup.options & race_options::REVERSE != 0,
            laps: u32::from(setup.laps),
            racers: 1,
            own,
            lap_times,
            standings: Vec::new(),
        })
    }

    /// A race is over for this player (`None`: without a finish), before anything of it is put away.
    pub(crate) fn infinity_race(&mut self, outcome: Option<&RaceOutcome>) {
        if !self.infinity_records() {
            return;
        }
        let Mode::Race(race) = &self.mode else { return };
        // Not the dyno's runs, a replay, or a saved race of the player's own making (its track is none of the game's).
        if race.test.is_some() || race.replay.playback.is_some() || self.sim.map_race.is_some() {
            return;
        }
        let car = self.sim.drive.as_ref().map_or_else(String::new, |d| d.car.car_type.name.clone());
        let own = own(race, car, outcome.map_or(1, RaceOutcome::place), outcome.map(|o| o.time));
        let lap_times = laps(race);
        if let (Stage::Running, Some(setup)) = (self.online_play.stage, self.online_play.setup) {
            let waiting = self.infinity_online_race(setup, own, lap_times);
            if let Some(i) = self.infinity.as_mut() {
                i.race = waiting;
            }
            return;
        }
        let Some(event) = self.game_data.career.events.get(race.event) else { return };
        let told = ob_infinity::records::Race {
            key: String::new(),
            source: if race.quick { Source::Quick } else { Source::Career },
            lobby: None,
            mode: offline_mode(event.race_mode(), race.route.loops).into(),
            track: u32::from(event.round_track(race.round)),
            reverse: race.reversed,
            laps: if race.route.loops { race.laps.max(1) } else { 1 },
            racers: 1 + race.racers.rivals.len() as u32,
            own,
            lap_times,
            standings: Vec::new(),
        };
        if let Some(s) = self.infinity.as_ref().and_then(|i| i.service.as_ref()) {
            s.record(|id| What::Race(ob_infinity::records::Race { key: id.into(), ..told }));
        }
    }

    /// The room's results: the race that waited for them goes out.
    pub(crate) fn infinity_results(&mut self, lines: &[ResultLine]) {
        let Some(i) = self.infinity.as_mut() else { return };
        let (Some(mut race), Some(name)) = (i.race.take(), i.seen.name.clone()) else { return };
        race.standings = lines.iter().map(standing).collect();
        race.racers = lines.len().max(1) as u32;
        let Some(me) = race.standings.iter().find(|s| s.name.eq_ignore_ascii_case(&name)) else { return };
        (race.own.place, race.own.ended, race.own.time_ms, race.own.score) = (me.place, me.ended, me.time_ms, me.score);
        if let Some(s) = &i.service {
            s.record(|_| What::Race(race));
        }
    }

    /// The lobby is being left: the race under way was left with it, and the stay is over.
    pub(super) fn infinity_left(&mut self) {
        if !self.infinity_records() {
            return;
        }
        let running = matches!(self.online_play.stage, Stage::Running);
        let left = self.online_play.setup.or(self.online_play.last_setup).filter(|_| running).and_then(|setup| {
            let car = self.sim.drive.as_ref().map_or_else(String::new, |d| d.car.car_type.name.clone());
            let nothing = Own {
                place: 1,
                ended: Ended::Left,
                time_ms: None,
                score: None,
                car,
                top_speed: 0.0,
                average_speed: 0.0,
                distance: 0.0,
                shifts: 0,
                perfect_shifts: 0,
                drift: None,
            };
            self.infinity_online_race(setup, nothing, Vec::new())
        });
        let Some(i) = self.infinity.as_mut() else { return };
        i.race = None;
        let stay = i.stay.take();
        let Some(s) = &i.service else { return };
        if let Some(r) = left {
            s.record(|_| What::Race(r));
        }
        if let Some(v) = stay {
            s.record(|_| {
                What::Visit(Visit {
                    lobby: v.lobby,
                    public: v.public,
                    hosted: v.hosted,
                    seconds: v.since.elapsed().as_secs().min(7 * 86400) as u32,
                    most_players: v.most.clamp(1, 8) as u32,
                })
            });
        }
    }

    /// The stay so far.
    pub(super) fn infinity_staying(&mut self) {
        let (Some(i), Some(net)) = (self.infinity.as_mut(), self.online_play.net.as_ref()) else { return };
        let Some(l) = i.lobby.filter(|l| !l.joining) else { return };
        if i.stay.is_none() {
            let Some(lobby) = net.room_part() else { return };
            i.stay = Some(Stay { lobby, public: l.public, hosted: false, since: Instant::now(), most: 1 });
        }
        let Some(v) = i.stay.as_mut() else { return };
        v.hosted |= net.room_code().is_some();
        v.most = v.most.max(net.player_count());
    }
}

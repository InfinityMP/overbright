//! Career events in the Online Race picker (#787): which of a career's events the host can offer to the room, what
//! race each one asks for, and what the race means for another player's own career.
//!
//! **Traced** (the game's own rules, in `rules.rs` and `data.rs`): the open list (`Profile::open`, career +0x71C8, kept
//! until won), the World Map's list of a stage (`CareerData::stage_events`, 0x4B1360: the D-Day intro pair left out), "won"
//! (0x500B80), the stage's final event (stage record +0x28) and the last race (0x04CCE3E1), which the game ends with
//! scenes, a tournament's several races, and a shop goal that is no race.
//!
//! **Inferred** (a choice of this clone, for online play only; offline is untouched): which events stay solo, and that a
//! won event of a stage the World Map shows counts again like a World Map replay does offline. An online race never
//! changes what the career does offline; this module only answers questions.

use ob_assets::frontend::career::events::{Category, Event, EventKind};

use super::{CareerData, Profile};

/// The hash of the stage-5 last race: the game closes it with its own scenes (0x513A50), so it stays solo.
pub const LAST_RACE: u32 = 0x04CC_E3E1;

/// The online race modes a career event can be raced as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineKind {
    Sprint,
    Circuit,
    Url,
    StreetX,
    /// A drag race: one run, a time, no laps.
    Drag,
    /// A drift race: ranked by score (highest first), on a laps track the event's laps.
    Drift,
}

impl OnlineKind {
    /// Whether the mode ranks by score (highest wins) and not by time.
    pub fn by_score(self) -> bool {
        matches!(self, OnlineKind::Drift)
    }
}

/// What an online race asks of a career event: everything the room's race setup carries besides the event's hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnlineRace {
    pub kind: OnlineKind,
    pub track: u16,
    /// 1 for a sprint; the event's laps (1 to 10) for the lapped modes.
    pub laps: u8,
    /// The event runs its track the other way (event +0x1A bit 0).
    pub reversed: bool,
}

impl OnlineRace {
    /// The race an event asks for, or `None` for an event that stays solo: a scripted one (the D-Day intro), a special
    /// or another kind, a tournament (more than one race), and an event that is a place to reach.
    pub fn of_event(e: &Event) -> Option<OnlineRace> {
        if !matches!(e.category, Category::Normal | Category::Sponsor | Category::Url) || e.races.len() > 1 || !e.goals.is_empty() {
            return None;
        }
        let kind = match (e.category, e.kind) {
            // A URL race is its own mode online whatever its route type is.
            (Category::Url, EventKind::Circuit | EventKind::Sprint | EventKind::StreetX) => OnlineKind::Url,
            (Category::Url, _) => return None,
            (_, EventKind::Sprint) => OnlineKind::Sprint,
            (_, EventKind::Circuit) => OnlineKind::Circuit,
            (_, EventKind::StreetX) => OnlineKind::StreetX,
            (_, EventKind::Drag) => OnlineKind::Drag,
            (_, EventKind::Drift) => OnlineKind::Drift,
            _ => return None,
        };
        let lapped = !matches!(kind, OnlineKind::Sprint | OnlineKind::Drag);
        Some(OnlineRace { kind, track: e.track, laps: if lapped { e.laps.clamp(1, 10) } else { 1 }, reversed: e.variant & 1 != 0 })
    }
}

/// Whether the event stays out of every online pick: the stage's final event (its story rivals and scenes), the last race,
/// and everything [`OnlineRace::of_event`] has no race for.
pub fn solo_only(data: &CareerData, e: &Event) -> bool {
    e.unlock == LAST_RACE
        || data.stages.iter().any(|d| d.final_event != 0 && d.final_event == e.unlock)
        || OnlineRace::of_event(e).is_none()
}

impl CareerData {
    /// The career events the host's online pick lists: the World Map's list of the host's stage (record order,
    /// `route_ok` as in [`CareerData::stage_events`]: only tracks the game has a route for), the ones that are open in
    /// the host's save, without the kinds that stay solo. `can_run` is the room's own test of the race (the track is
    /// there and runs the mode).
    pub fn online_events<'a>(
        &'a self,
        profile: &Profile,
        mut route_ok: impl FnMut(&Event) -> bool,
        mut can_run: impl FnMut(&OnlineRace) -> bool,
    ) -> Vec<&'a Event> {
        let stage = profile.stage.max(1);
        self.events
            .iter()
            .filter(|e| e.stage == stage || (stage == 1 && e.stage == 0))
            .filter(|e| e.unlock != 0xDD60_E402 && e.unlock != 0xDD60_E403)
            .filter(|e| route_ok(e))
            .filter(|e| profile.open.contains(&e.unlock))
            .filter(|e| !solo_only(self, e))
            .filter(|e| OnlineRace::of_event(e).is_some_and(|r| can_run(&r)))
            .collect()
    }
}

/// What a player's loading line says about a race the host picked as a career event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CareerLine {
    /// The event is open (or replayable) in this player's own save, and the player chose to count online races.
    Counts,
    /// Anything else: the setting is off, there is no career, the event is locked or not the same here.
    Plain,
}

impl CareerLine {
    /// The words of the loading line.
    pub fn words(self) -> &'static str {
        match self {
            CareerLine::Counts => "Counts for your career",
            CareerLine::Plain => "Plain online race",
        }
    }
}

/// Works out what the race the host picked (`event`: its hash, `race`: the setup everybody loads) is for this player's
/// own career.
///
/// `Counts` needs all of: the player's setting "Online races count for my career" is on; a career is loaded; the player's
/// own career data has an event with this hash that is no solo-only kind and whose record asks for the same race (the
/// same mode, track, laps and direction: a modded career can differ, and then the race is plain); and the event is open
/// in the player's save, or it is won and its stage is one the World Map lists (the World Map replays it).
///
/// `reversible` says whether a track runs both ways: the direction counts only where the track has two (the room's setup
/// carries the reverse option only then).
pub fn career_line(
    data: &CareerData,
    profile: Option<&Profile>,
    setting: bool,
    event: u32,
    race: &OnlineRace,
    reversible: impl Fn(u16) -> bool,
) -> CareerLine {
    let (true, Some(p)) = (setting, profile) else { return CareerLine::Plain };
    let Some(e) = data.events.iter().find(|e| e.unlock == event) else { return CareerLine::Plain };
    let local = OnlineRace::of_event(e).map(|r| OnlineRace { reversed: r.reversed && reversible(r.track), ..r });
    if solo_only(data, e) || local.as_ref() != Some(race) {
        return CareerLine::Plain;
    }
    let open = p.open.contains(&e.unlock);
    let replayable = p.won(data, e.unlock) && p.stage_done.contains(&e.stage.max(1));
    if open || replayable { CareerLine::Counts } else { CareerLine::Plain }
}

/// One line of the room's results as the career reads it (#788): whether it is this player's, whether the racer
/// finished (a time), whether the server flagged it (#724's plausibility checks), its place in the room's results and
/// its time in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HumanLine {
    pub me: bool,
    pub finished: bool,
    pub flagged: bool,
    pub place: u8,
    pub time: Option<f32>,
    /// The drift score, for the lines of a score race.
    pub score: Option<f32>,
}

/// What a counted race is for this player's career: the place among the counted human finishers (1 a win), the
/// winning margin of the race (0x513FE0 on the counted finishers' times, as the offline race takes it from its first
/// two) and the player's time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CountedResult {
    pub place: usize,
    pub won: bool,
    pub margin: f32,
    pub time: f32,
}

/// Works out the result a race that counts for the career applies, from the room's results, or `None` when nothing is
/// applied.
///
/// The place is this player's among the human finishers that are not flagged (a flagged finisher ahead does not push
/// the player back). Nothing is applied when this player has no line, its own line is flagged (a refused result changes
/// nothing), or it neither finished nor dropped out of the race in its own game (`dropped`: a blown or totaled car,
/// which offline is a loss); a timed-out, left or quit racer gets nothing, as an offline race quit has no outcome.
/// `my_time` is the time this game measured (the offline race's clock), else the line's.
///
/// `by_score`: a drift race. The room orders it by score (highest first) and the margin is the first score over the
/// second's − 1 (0x513FE0 for a drift event, `ob_sim::drift::score_margin`), not the times'.
pub fn counted_result(lines: &[HumanLine], my_time: Option<f32>, dropped: bool, by_score: bool) -> Option<CountedResult> {
    let mine = lines.iter().find(|l| l.me)?;
    if mine.flagged {
        return None;
    }
    let mut counted: Vec<&HumanLine> = lines.iter().filter(|l| l.finished && !l.flagged).collect();
    counted.sort_by_key(|l| l.place);
    let margin = if by_score {
        ob_sim::drift::score_margin(counted.first().and_then(|l| l.score), counted.get(1).and_then(|l| l.score))
    } else {
        counted
            .first()
            .and_then(|l| l.time)
            .map_or(100.0, |first| super::time_margin(first, counted.get(1).and_then(|l| l.time)))
    };
    if mine.finished {
        let place = counted.iter().position(|l| l.me)? + 1;
        let time = my_time.or(mine.time).unwrap_or(0.0);
        Some(CountedResult { place, won: place == 1, margin, time })
    } else if dropped {
        Some(CountedResult { place: counted.len() + 1, won: false, margin, time: my_time.or(mine.time).unwrap_or(0.0) })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::career::StageDef;
    use std::collections::HashMap;

    fn event(index: usize, stage: u8, kind: EventKind, category: Category) -> Event {
        Event {
            index,
            name: format!("S{stage}_EVENT_{index}"),
            movie: String::new(),
            won_movie: String::new(),
            kind,
            category,
            stage,
            track: 4000 + index as u16,
            variant: 0,
            laps: 3,
            reward: 1000,
            marker: 0x1000 + index as u32,
            unlock: 0x9000_0000 + index as u32,
            tier: 0,
            suv: false,
            requirement: 0,
            always: false,
            traffic: 0,
            throttle: 0,
            races: vec![],
            opponents: vec![],
            goals: vec![],
            sender: 0,
        }
    }

    fn data(events: Vec<Event>, final_event: u32) -> CareerData {
        let mut stages: Vec<StageDef> = (0..=5).map(|n| StageDef { stage: n, ..StageDef::default() }).collect();
        stages[1].final_event = final_event;
        CareerData {
            events,
            tracks: HashMap::new(),
            unlocks: vec![],
            makes: HashMap::new(),
            stages,
            sponsors: HashMap::new(),
            brands: vec![],
            milestones: vec![],
            suvs: Default::default(),
            costs: Default::default(),
            shops: vec![],
            packages: vec![],
            stat_ranges: [0.0; 30],
            tuning: vec![],
            messages: vec![],
            mag_triggers: vec![],
            banks: vec![],
        }
    }

    /// Stage 1: a circuit, a sprint, a Street X, a URL race, a drag, a drift, a tournament, a shop goal, the stage's final
    /// event and the D-Day intro pair; all of them open.
    fn career() -> CareerData {
        let mut events = vec![
            event(0, 1, EventKind::Circuit, Category::Normal),
            event(1, 1, EventKind::Sprint, Category::Normal),
            event(2, 1, EventKind::StreetX, Category::Sponsor),
            event(3, 1, EventKind::Circuit, Category::Url),
            event(4, 1, EventKind::Drag, Category::Normal),
            event(5, 1, EventKind::Drift, Category::Normal),
            event(6, 1, EventKind::Circuit, Category::Normal),
            event(7, 1, EventKind::Special, Category::Normal),
            event(8, 1, EventKind::Circuit, Category::Normal),
            event(9, 0, EventKind::Special, Category::Scripted),
            event(10, 1, EventKind::Circuit, Category::Normal),
        ];
        events[6].races = vec![(4006, 0, 2), (4006, 0, 2)];
        events[7].goals = vec![(4, 0x1234)];
        events[9].unlock = 0xDD60_E402;
        events[10].unlock = LAST_RACE;
        let last = events[8].unlock;
        data(events, last)
    }

    fn save(data: &CareerData, open: &[usize]) -> Profile {
        let mut p = Profile::new("T");
        p.stage = 1;
        p.open = open.iter().map(|&i| data.events[i].unlock).collect();
        p
    }

    fn line(me: bool, place: u8, time: Option<f32>, flagged: bool) -> HumanLine {
        HumanLine { me, finished: time.is_some(), flagged, place, time, score: None }
    }

    fn scored(me: bool, place: u8, score: Option<f32>, flagged: bool) -> HumanLine {
        HumanLine { me, finished: score.is_some(), flagged, place, time: Some(50.0), score }
    }

    #[test]
    fn the_place_is_among_the_counted_human_finishers() {
        // First of two: a win, the margin on the two times (1 - 60/62).
        let r = counted_result(&[line(true, 1, Some(60.0), false), line(false, 2, Some(62.0), false)], Some(60.0), false, false).unwrap();
        assert_eq!((r.place, r.won), (1, true));
        assert!((r.margin - (1.0 - 60.0 / 62.0) * 100.0).abs() < 1e-4);
        // Second and last.
        let lines = [line(false, 1, Some(58.0), false), line(true, 2, Some(60.0), false), line(false, 3, Some(61.0), false)];
        assert_eq!(counted_result(&lines, Some(60.0), false, false).unwrap().place, 2);
        let lines = [line(false, 1, Some(58.0), false), line(true, 2, Some(60.0), false)];
        let r = counted_result(&lines, Some(60.0), false, false).unwrap();
        assert_eq!((r.place, r.won), (2, false));
        // Alone at the line: a win by 100%.
        let r = counted_result(&[line(true, 1, Some(60.0), false), line(false, 2, None, false)], Some(60.0), false, false).unwrap();
        assert_eq!((r.won, r.margin), (true, 100.0));
    }

    /// A drift race is ordered by score and its margin is the scores' (0x513FE0), whatever the times are.
    #[test]
    fn a_drift_race_is_placed_and_measured_by_score() {
        let lines = [scored(false, 1, Some(9000.0), false), scored(true, 2, Some(6000.0), false), scored(false, 3, Some(3000.0), false)];
        let r = counted_result(&lines, Some(50.0), false, true).unwrap();
        assert_eq!((r.place, r.won), (2, false));
        let lines = [scored(true, 1, Some(9000.0), false), scored(false, 2, Some(6000.0), false)];
        let r = counted_result(&lines, Some(50.0), false, true).unwrap();
        assert_eq!((r.place, r.won), (1, true));
        assert!((r.margin - 50.0).abs() < 1e-4, "9000 over 6000 - 1");
        // A runner-up with no points: 100%, as the offline board.
        let lines = [scored(true, 1, Some(900.0), false), scored(false, 2, Some(0.0), false)];
        assert_eq!(counted_result(&lines, Some(50.0), false, true).unwrap().margin, 100.0);
        // A flagged score ahead does not count.
        let lines = [scored(false, 1, Some(99999.0), true), scored(true, 2, Some(900.0), false), scored(false, 3, Some(600.0), false)];
        let r = counted_result(&lines, Some(50.0), false, true).unwrap();
        assert_eq!((r.place, r.won), (1, true));
        assert!((r.margin - 50.0).abs() < 1e-4, "the margin on the counted scores");
    }

    #[test]
    fn a_flagged_finisher_ahead_does_not_push_you_back() {
        let lines = [line(false, 1, Some(40.0), true), line(true, 2, Some(60.0), false), line(false, 3, Some(61.0), false)];
        let r = counted_result(&lines, Some(60.0), false, false).unwrap();
        assert_eq!((r.place, r.won), (1, true));
        assert!((r.margin - (1.0 - 60.0 / 61.0) * 100.0).abs() < 1e-4, "the margin on the counted finishers");
    }

    #[test]
    fn a_refused_quit_or_timed_out_result_applies_nothing() {
        assert_eq!(counted_result(&[line(true, 1, Some(60.0), true)], Some(60.0), false, false), None, "own line flagged");
        assert_eq!(counted_result(&[line(false, 1, Some(60.0), false)], None, false, false), None, "no line of mine");
        let lines = [line(false, 1, Some(60.0), false), line(true, 2, None, false)];
        assert_eq!(counted_result(&lines, None, false, false), None, "quit, left or timed out");
        let r = counted_result(&lines, None, true, false).unwrap();
        assert_eq!((r.place, r.won), (2, false), "a blown or totaled car is a loss, as offline");
    }

    #[test]
    fn the_list_has_the_open_events_of_the_modes_that_race_online_and_no_solo_kind() {
        let d = career();
        let p = save(&d, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let listed: Vec<usize> = d.online_events(&p, |_| true, |_| true).iter().map(|e| e.index).collect();
        // Circuit, sprint, sponsor Street X, URL, drag, drift; not tournament, shop goal, stage final, D-Day, last race.
        assert_eq!(listed, vec![0, 1, 2, 3, 4, 5]);
        for i in [6, 7, 8, 9, 10] {
            assert!(solo_only(&d, &d.events[i]) || i == 9, "event {i} stays solo");
        }
    }

    #[test]
    fn a_closed_event_and_a_track_the_room_cannot_run_are_not_listed() {
        let d = career();
        let p = save(&d, &[0, 1]);
        let listed: Vec<usize> = d.online_events(&p, |_| true, |r| r.track != 4001).iter().map(|e| e.index).collect();
        assert_eq!(listed, vec![0]);
        let none: Vec<usize> = d.online_events(&p, |e| e.index != 0, |_| true).iter().map(|e| e.index).collect();
        assert_eq!(none, vec![1], "a track without a route is not listed");
    }

    #[test]
    fn the_race_comes_from_the_event() {
        let d = career();
        let mut e = d.events[0].clone();
        e.variant = 1;
        e.laps = 4;
        let r = OnlineRace::of_event(&e).unwrap();
        assert_eq!((r.kind, r.track, r.laps, r.reversed), (OnlineKind::Circuit, 4000, 4, true));
        let s = OnlineRace::of_event(&d.events[1]).unwrap();
        assert_eq!((s.kind, s.laps), (OnlineKind::Sprint, 1), "a sprint is one lap");
        assert_eq!(OnlineRace::of_event(&d.events[3]).unwrap().kind, OnlineKind::Url);
        let drag = OnlineRace::of_event(&d.events[4]).unwrap();
        assert_eq!((drag.kind, drag.laps), (OnlineKind::Drag, 1), "a drag is one run");
        let drift = OnlineRace::of_event(&d.events[5]).unwrap();
        assert_eq!((drift.kind, drift.laps), (OnlineKind::Drift, 3), "a drift takes the event's laps");
        assert!(OnlineKind::Drift.by_score() && !OnlineKind::Drag.by_score());
    }

    /// Three fixture saves for one event: open, won but replayable, locked.
    #[test]
    fn three_saves_get_the_right_line() {
        let d = career();
        let hash = d.events[0].unlock;
        let race = OnlineRace::of_event(&d.events[0]).unwrap();

        let open = save(&d, &[0]);
        assert_eq!(career_line(&d, Some(&open), true, hash, &race, |_| true), CareerLine::Counts, "open");

        let mut won = save(&d, &[]);
        won.completed.insert(0);
        won.stage_done.insert(1);
        assert_eq!(career_line(&d, Some(&won), true, hash, &race, |_| true), CareerLine::Counts, "won, the World Map replays it");
        let mut won_unfinished = save(&d, &[]);
        won_unfinished.completed.insert(0);
        assert_eq!(career_line(&d, Some(&won_unfinished), true, hash, &race, |_| true), CareerLine::Plain, "won, stage not on the map");

        let locked = save(&d, &[1]);
        assert_eq!(career_line(&d, Some(&locked), true, hash, &race, |_| true), CareerLine::Plain, "locked");
        assert_eq!(CareerLine::Counts.words(), "Counts for your career");
        assert_eq!(CareerLine::Plain.words(), "Plain online race");
    }

    #[test]
    fn the_setting_and_a_career_are_needed() {
        let d = career();
        let hash = d.events[0].unlock;
        let race = OnlineRace::of_event(&d.events[0]).unwrap();
        let open = save(&d, &[0]);
        assert_eq!(career_line(&d, Some(&open), false, hash, &race, |_| true), CareerLine::Plain, "the setting is off");
        assert_eq!(career_line(&d, None, true, hash, &race, |_| true), CareerLine::Plain, "no career loaded");
        assert_eq!(career_line(&d, Some(&open), true, 0x1234_5678, &race, |_| true), CareerLine::Plain, "an event this career lacks");
    }

    #[test]
    fn a_modded_event_that_differs_here_is_plain() {
        let host = career();
        let hash = host.events[0].unlock;
        let race = OnlineRace::of_event(&host.events[0]).unwrap();
        for change in [
            (|e: &mut Event| e.track += 1) as fn(&mut Event),
            |e| e.laps += 1,
            |e| e.variant ^= 1,
            |e| e.kind = EventKind::Sprint,
            |e| e.category = Category::Url,
        ] {
            let mut d = career();
            change(&mut d.events[0]);
            let p = save(&d, &[0]);
            assert_eq!(career_line(&d, Some(&p), true, hash, &race, |_| true), CareerLine::Plain);
        }
        // An event that is a stage final or the last race here is plain whatever the host's career says.
        for last in [LAST_RACE, 0x9000_0000] {
            let mut d = career();
            d.stages[1].final_event = last;
            let p = save(&d, &[0]);
            let line = career_line(&d, Some(&p), true, hash, &race, |_| true);
            assert_eq!(line, if last == 0x9000_0000 { CareerLine::Plain } else { CareerLine::Counts });
        }
    }
}

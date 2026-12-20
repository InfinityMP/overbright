//! #787: career events in the host's Online Race picker, on the game's own career data. The host's list holds only open
//! events of the modes that race online (Drag and Drift too, #789; never a stage final, the last race, a tournament or
//! the D-Day intro); a picked event's loading line is worked out by each game from its own save and setting.

use crate::*;
use career::online::{CareerLine, OnlineRace};
use ob_net::session::Settings;
use ob_net_proto::{RaceMode, RaceSetup, race_options};

/// A game is large: each test runs on a thread with a stack of its own.
fn big(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(256 << 20).spawn(f).expect("a thread").join().unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn settings(on: bool) -> Settings {
    Settings {
        name: "T".into(),
        rendezvous: String::new(),
        relay: true,
        portmap: false,
        address: String::new(),
        chat_log: false,
        chat_filter: false,
        lobby_server: String::new(),
        career_counts: on,
        identity: "i".into(),
        session: "s".into(),
        connection: "c".into(),
    }
}

/// A game with a career in `stage` in which the given events are open.
fn game_with(stage: u8, open: impl Fn(&career::Event) -> bool) -> Game {
    let mut game = Game::new().unwrap();
    let mut p = career::Profile::new("T");
    p.stage = stage;
    p.open = game.game_data.career.events.iter().filter(|e| open(e)).map(|e| e.unlock).collect();
    game.profile = Some(p);
    game
}

fn setup_of(game: &Game, e: &career::Event) -> RaceSetup {
    let r = OnlineRace::of_event(e).expect("a race");
    let mode = match r.kind {
        career::online::OnlineKind::Sprint => RaceMode::Sprint,
        career::online::OnlineKind::Circuit => RaceMode::Circuit,
        career::online::OnlineKind::Url => RaceMode::Url,
        career::online::OnlineKind::StreetX => RaceMode::StreetX,
        career::online::OnlineKind::Drag => RaceMode::Drag,
        career::online::OnlineKind::Drift => RaceMode::Drift,
    };
    let rev = r.reversed && game.game_data.career.tracks.get(&r.track).is_some_and(|t| t.reversible);
    RaceSetup { mode, track: u32::from(r.track), laps: if mode.lapped() { r.laps } else { 1 }, options: if rev { race_options::REVERSE } else { 0 } }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn excluded_kinds_are_never_listed_and_the_list_is_the_open_events() {
    big(|| {
        for stage in 1..=5u8 {
            let game = game_with(stage, |_| true);
            let career = &game.game_data.career;
            let list = game.online_career_list();
            eprintln!("stage {stage}: {} of {} events listed", list.len(), career.stage_events(&game.game_data.root, stage).len());
            for &i in &list {
                let e = &career.events[i];
                assert_eq!(e.stage.max(1), stage);
                assert!(e.races.len() <= 1 && e.goals.is_empty(), "no tournament or goal: {}", e.name);
                assert!(matches!(e.kind, career::EventKind::Circuit | career::EventKind::Sprint | career::EventKind::StreetX | career::EventKind::Drag | career::EventKind::Drift), "{}", e.name);
                assert!(!career.stages.iter().any(|d| d.final_event == e.unlock), "no stage final: {}", e.name);
                assert_ne!(e.unlock, career::online::LAST_RACE);
                assert!(e.unlock != 0xDD60_E402 && e.unlock != 0xDD60_E403);
            }
            // With nothing open nothing is listed.
            assert!(game_with(stage, |_| false).online_career_list().is_empty());
        }
        assert!(!game_with(1, |_| true).online_career_list().is_empty(), "stage 1 has events the room can race");
    });
}

/// Three saves for one event: open, won but replayable (its stage on the World Map), locked.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn three_fixture_saves_get_the_right_line() {
    big(|| {
        let host = game_with(1, |_| true);
        let &i = host.online_career_list().first().expect("an event");
        let e = host.game_data.career.events[i].clone();
        let (hash, setup) = (e.unlock, setup_of(&host, &e));
    
        let line = |game: &mut Game, on: bool| {
            game.online_play.settings = Some(settings(on));
            game.online_career_line(hash, setup).expect("a line")
        };
        let mut open = game_with(1, |x| x.unlock == hash);
        assert_eq!(line(&mut open, true), CareerLine::Counts);
        assert_eq!(line(&mut open, false), CareerLine::Plain, "the setting is off");
    
        let mut won = game_with(1, |_| false);
        {
            let p = won.profile.as_mut().unwrap();
            p.completed.insert(e.index);
            p.stage_done.insert(e.stage.max(1));
        }
        assert_eq!(line(&mut won, true), CareerLine::Counts);
    
        let mut locked = game_with(1, |x| x.unlock != hash);
        assert_eq!(line(&mut locked, true), CareerLine::Plain);
    
        let mut none = Game::new().unwrap();
        none.profile = None;
        assert_eq!(line(&mut none, true), CareerLine::Plain, "no career loaded");
        assert_eq!(CareerLine::Counts.words(), "Counts for your career");
    });
}

/// A modded career whose record of the event differs (here its laps, its track, its direction and its kind).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_modded_event_that_differs_shows_plain_online_race() {
    big(|| {
        let host = game_with(1, |_| true);
        let &i = host.online_career_list().iter().find(|&&i| host.game_data.career.events[i].kind == career::EventKind::Circuit).expect("a circuit");
        let e = host.game_data.career.events[i].clone();
        let (hash, setup) = (e.unlock, setup_of(&host, &e));
        let changes: [fn(&mut career::Event); 4] = [|e| e.laps += 1, |e| e.track += 1, |e| e.variant ^= 1, |e| e.kind = career::EventKind::Sprint];
        for (n, change) in changes.iter().enumerate() {
            let mut game = game_with(1, |x| x.unlock == hash);
            game.online_play.settings = Some(settings(true));
            assert_eq!(game.online_career_line(hash, setup), Some(CareerLine::Counts), "unmodded");
            change(&mut game.game_data.career.events[i]);
            let got = game.online_career_line(hash, setup);
            // A direction change only matters on a track that runs both ways.
            let reversible = host.game_data.career.tracks.get(&e.track).is_some_and(|t| t.reversible);
            if n == 2 && !reversible {
                assert_eq!(got, Some(CareerLine::Counts));
            } else {
                assert_eq!(got, Some(CareerLine::Plain), "change {n}");
            }
        }
        let _ = RaceMode::Sprint;
    });
}

/// The first event of `kind` that the host's list holds when every event is open.
fn listed_of(host: &Game, kind: career::EventKind) -> Option<career::Event> {
    host.online_career_list().iter().map(|&i| host.game_data.career.events[i].clone()).find(|e| e.kind == kind)
}

/// #789: a drag and a drift event are listed (open ones only), ask the room for their own mode (a drag one run, a drift
/// ranked by score), and get the right line from three fixture saves; a modded record that differs is plain.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn drag_and_drift_events_are_listed_and_get_the_right_line() {
    big(|| {
        let mut seen = 0;
        for (kind, mode) in [(career::EventKind::Drag, RaceMode::Drag), (career::EventKind::Drift, RaceMode::Drift)] {
            // Some stage has one of the kind open and routable.
            let found = (1..=5u8).find_map(|stage| {
                let host = game_with(stage, |_| true);
                listed_of(&host, kind).map(|e| (stage, e))
            });
            let Some((stage, e)) = found else {
                eprintln!("{kind:?}: no event of this kind can be raced online in this game's career");
                continue;
            };
            seen += 1;
            let host = game_with(stage, |_| true);
            let (hash, setup) = (e.unlock, setup_of(&host, &e));
            assert_eq!(setup.mode, mode);
            if mode == RaceMode::Drag {
                assert_eq!(setup.laps, 1, "a drag is one run");
            }
            assert_eq!(mode.scoring() == ob_net_proto::Scoring::Score, mode == RaceMode::Drift, "only a drift is ranked by score");
            eprintln!("{kind:?} {} (stage {stage}): {:?} track {} laps {}", e.name, setup.mode, setup.track, setup.laps);

            // Closed events are not listed.
            assert!(listed_of(&game_with(stage, |x| x.unlock != hash), kind).is_none_or(|x| x.unlock != hash));

            let line = |game: &mut Game, on: bool| {
                game.online_play.settings = Some(settings(on));
                game.online_career_line(hash, setup).expect("a line")
            };
            let mut open = game_with(stage, |x| x.unlock == hash);
            assert_eq!(line(&mut open, true), CareerLine::Counts, "{kind:?} open");
            assert_eq!(line(&mut open, false), CareerLine::Plain, "{kind:?}: the setting is off");
            let mut won = game_with(stage, |_| false);
            {
                let p = won.profile.as_mut().unwrap();
                p.completed.insert(e.index);
                p.stage_done.insert(e.stage.max(1));
            }
            assert_eq!(line(&mut won, true), CareerLine::Counts, "{kind:?} won but replayable");
            let mut locked = game_with(stage, |x| x.unlock != hash);
            assert_eq!(line(&mut locked, true), CareerLine::Plain, "{kind:?} locked");

            // A modded record that differs: its track or kind.
            let mut game = game_with(stage, |x| x.unlock == hash);
            game.online_play.settings = Some(settings(true));
            let i = e.index;
            game.game_data.career.events[i].track += 1;
            assert_eq!(game.online_career_line(hash, setup), Some(CareerLine::Plain), "{kind:?}: another track");
            game.game_data.career.events[i].track = e.track;
            game.game_data.career.events[i].kind = career::EventKind::Sprint;
            assert_eq!(game.online_career_line(hash, setup), Some(CareerLine::Plain), "{kind:?}: another kind");
        }
        assert!(seen > 0, "the game's career has a drag or a drift event the room can race");
    });
}

/// A challenge's race is a plain race (#779): while the pause menu's Challenge is picking its race the strip has no
/// Career entry (choosing it would tell the room, not the one player), and the host's own pick keeps it.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_challenge_strip_has_no_career_entry() {
    big(|| {
        let mut game = game_with(1, |_| true);
        assert!(!game.online_career_list().is_empty());
        let has_career = |game: &Game| {
            let Mode::Menu(Menu::Icons(m, _)) = game.icon_menu(MenuKind::QrMode) else { panic!("the mode strip") };
            m.options.iter().any(|o| o.action == Action::OnlineCareer)
        };
        game.online_play.picking = true;
        assert!(has_career(&game), "the host's own pick offers Career");
        game.online_play.challenges.picking_for = Some(7);
        assert!(!has_career(&game), "a challenge is a plain race: no Career entry");
    });
}

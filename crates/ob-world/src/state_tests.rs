//! The world state file (`replay::state_file`, docs/developing/state-file.md): worlds with every part filled (a race
//! with rivals, traffic and its recording, a drift race, a drag race, a finished race, free roam) go through the file
//! format and back with every field equal, restore into a new world of the same setup and run on as the
//! uninterrupted world does, at any display rate.
use crate::replay::state_file::StateFile;
use crate::setup_tests::{Data, data, event, race_world, world_hash};
use crate::tests::test_track;
use crate::{TickInputs, World, setup, testkit};
use glam::Vec2;
use ob_assets::frontend::career::events::EventKind;
use ob_core::frame_clock::TickClock;
use ob_core::race_mode::RaceMode;
use ob_sim::drive::Controls;
use std::collections::BTreeSet;

/// The worlds the tests fill.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    /// A sprint with three rivals, traffic and the player's car on the AI racer controller: past the green light, with
    /// the replay's recording and its first LAP_SNAPSHOT.
    Traffic,
    /// A drift race with three rivals: the style and drift managers, the drift board.
    Drift,
    /// A drag race: the player's DragCarController.
    Drag,
    /// A sprint on the test track run to its end: the race's outcome and the player's car past the line.
    Finished,
    /// Free roam.
    Roam,
    /// Career free roam with traffic and the encounter racers, an outrun running (the rate gate's `outrun` flow, the
    /// game's `outrun` shot): the traffic, the encounters and outrun, the style manager and the event cameras.
    Outrun,
    /// The traffic's sprint run on until a car has knocked a prop over: the props' bodies, their pairs and ground.
    /// Its own world because which tick that happens on follows the race (the 1500-tick traffic world keeps the
    /// rivals' contacts of that moment; a fixed tick would cover the props only by chance).
    KnockedProps,
}

/// The traffic's race: a city track (the L4RG test tracks' routes carry no traffic lanes).
const CITY: u16 = 4003;

const KINDS: [Kind; 7] =
    [Kind::Traffic, Kind::Drift, Kind::Drag, Kind::Finished, Kind::Roam, Kind::Outrun, Kind::KnockedProps];

/// The race's traffic at level 3 as the game's race set-up gives it (`flow::race_setup`): loaded, the fill planned,
/// the models drawn and the cars placed.
fn add_traffic(w: &mut World, d: &Data, number: u16) {
    let track = ob_map::frontend::career::Track { traffic: [6; 8], traffic_with: [0.5; 4], ..test_track(number) };
    let at = w.drive.state.position;
    let race = w.race.as_mut().unwrap();
    setup::load_traffic(race, &d.root, &d.car_types, &track, Some(&d.ai), at, 3);
    let t = race.racers.traffic.as_mut().expect("the race's traffic");
    let racers: Vec<(Vec2, Vec2)> =
        race.racers.rivals.iter().map(|r| (r.state.position.truncate(), r.state.velocity.truncate())).collect();
    let place = crate::traffic::place::DragPlace {
        coord: race.racers.me.along,
        lane: None,
        clock: race.timing.clock.min(-1e-3),
        start_line: race.route.start_at,
        start_gap: race.start_gap,
    };
    let plan = crate::traffic::place::traffic_fill_plan(
        t,
        t.pool_len(),
        at.truncate(),
        &racers,
        Some((&race.route.road, place)),
        race.drag,
        &mut race.racers.cars.rng,
    );
    t.populate(&d.root, &d.car_types, &mut w.rng).unwrap();
    crate::traffic::place::traffic_fill_apply(&w.drive.world, t, plan, true, Some(&race.route.road));
}

/// The player's car on the AI racer controller from the grid (the map editor's simulation).
fn autopilot(w: &mut World, drift: bool) {
    let race = w.race.as_mut().unwrap();
    let routes = race.racers.ai_routes.as_ref().expect("the race's routes");
    let mut a = crate::Autopilot::new(&w.drive, routes, drift);
    a.racing = true;
    race.autopilot = Some(a);
}

/// A new world of `kind`'s setup, at its start.
pub(crate) fn build(d: &Data, kind: Kind) -> World {
    let race = |ek, track, mode, rivals| race_world(d, &event(ek, track, rivals, false), mode, true, rivals, None).0;
    match kind {
        Kind::Traffic | Kind::KnockedProps => {
            let mut w = race(EventKind::Sprint, CITY, RaceMode::FreeRoam, 3);
            add_traffic(&mut w, d, CITY);
            autopilot(&mut w, false);
            w
        }
        Kind::Finished => {
            let mut w = race(EventKind::Sprint, 4705, RaceMode::FreeRoam, 3);
            autopilot(&mut w, false);
            w
        }
        Kind::Drift => {
            let mut w = race(EventKind::Drift, 4705, RaceMode::Drift, 3);
            // The standings at the start, as the game's set-up makes them.
            let names = |_: &mut ob_core::game_rng::GameRng, n: usize| (0..n).map(|i| format!("R{i}")).collect();
            let board = setup::drift_board(
                w.race.as_ref().unwrap(),
                4705,
                "Player".into(),
                &w.drive,
                1,
                &d.car_types,
                Some(&d.ai),
                &mut w.rng,
                &names,
            );
            w.race.as_mut().unwrap().scoring.board = board;
            autopilot(&mut w, true);
            w
        }
        Kind::Drag => race(EventKind::Drag, 4709, RaceMode::Drag, 0),
        Kind::Roam => crate::tests::world(7),
        Kind::Outrun => outrun(d),
    }
}

/// Career free roam ([`crate::roam_tests::roam_world`], the stage's outruns offered) with an outrun just started, as
/// the game's `outrun` shot sets one up: the player on the longest road of the free-roam routes, at its middle and
/// along it, until an encounter racer is out; that racer lined up 20 m ahead, both at 20 m/s, and challenged.
fn outrun(d: &Data) -> World {
    let view =
        crate::encounters::CareerView { stage: 1, intro_closed: false, owns_car: true, outrun_wins: 0, outrun_cap: -1 };
    let mut w = crate::roam_tests::roam_world(d, true, view, Default::default());
    fn enc(w: &World) -> &crate::Encounters {
        w.roam.as_ref().and_then(|r| r.encounters.as_ref()).expect("the encounters")
    }
    let (at, heading) = {
        let f = &enc(&w).routes.file;
        let (ri, r) = f.records.iter().enumerate().max_by_key(|(_, r)| r.points.len()).expect("a road");
        let c = r.points.len() / 2;
        let dir = f.direction(ri, c, false);
        (r.points[c].position, ob_core::detmath::atan2(dir.y, dir.x))
    };
    w.drive.place(at, heading);
    let tick = TickInputs { controls: Controls::default(), dt: 1.0 / 60.0 };
    for _ in 0..60 * 60 {
        w.step(&tick);
        if enc(&w).state == 3 && enc(&w).cars.iter().any(|c| c.active) {
            break;
        }
    }
    let i = enc(&w).cars.iter().position(|c| c.active).expect("an encounter racer out");
    let (at, heading) = (w.drive.state.position, w.drive.state.heading());
    let (s, c) = ob_core::detmath::sin_cos(heading);
    let fwd = glam::Vec3::new(c, s, 0.0);
    for frame in 0..12 {
        if frame == 0 {
            let line_up = |state: &mut ob_sim::drive::CarState, at: glam::Vec3| {
                *state = ob_sim::drive::CarState::new(at, heading);
                state.velocity = fwd * 20.0;
                state.publish_forward_speed();
            };
            line_up(&mut w.drive.state, at);
            let e = w.roam.as_mut().unwrap().encounters.as_mut().unwrap();
            line_up(&mut e.cars[i].state, at + fwd * 20.0);
        }
        if frame == 1 {
            w.roam.as_mut().unwrap().encounters.as_mut().unwrap().engage();
        }
        w.step(&TickInputs { controls: Controls { throttle: 1.0, ..Default::default() }, dt: 1.0 / 30.0 });
    }
    assert!(enc(&w).outrun.is_some(), "the outrun started: state {}, target {:?}", enc(&w).state, enc(&w).target);
    w
}

/// The tick's input: full throttle, a little steering.
fn drive() -> TickInputs {
    TickInputs { controls: Controls { throttle: 1.0, steer: 0.1, ..Default::default() }, dt: 1.0 / 60.0 }
}

/// `n` ticks; each tick's hash after it.
fn ticks(w: &mut World, n: u32) -> Vec<u64> {
    (0..n)
        .map(|_| {
            w.step(&drive());
            world_hash(w)
        })
        .collect()
}

/// A world of `kind` with its parts filled.
fn filled(d: &Data, kind: Kind) -> World {
    filled_seen(d, kind, &mut BTreeSet::new())
}

/// How often the filling worlds are written to a state file and read back on the way ([`seen_now`]).
const SEEN_EVERY: u32 = 120;

/// The world's state now through the state file and back: every field read back equal, and its field paths into
/// `seen`. A part that is empty at the end (a car's contacts, a traffic car's mover between plans) is covered at a
/// tick on the way where it was filled, so the list does not depend on the tick a world ends on.
fn seen_now(w: &World, seen: &mut BTreeSet<String>) {
    let file = StateFile::new(w.snapshot().expect("a snapshot"), None);
    let written = file.to_bytes().unwrap();
    let read = StateFile::from_bytes(&written).unwrap();
    assert_eq!(read.to_bytes().unwrap(), written, "every field read back equal (on the way)");
    paths(&serde_json::to_value(&file).unwrap(), "", seen);
}

/// One tick of the filling run; every [`SEEN_EVERY`] ticks the state goes through the state file ([`seen_now`]).
fn fill_step(w: &mut World, tick: &mut u32, seen: &mut BTreeSet<String>) {
    w.step(&drive());
    *tick += 1;
    if *tick % SEEN_EVERY == 0 {
        seen_now(w, seen);
    }
}

/// [`filled`], with the field paths of the states on the way into `seen`.
fn filled_seen(d: &Data, kind: Kind, seen: &mut BTreeSet<String>) -> World {
    let mut w = build(d, kind);
    let mut tick = 0;
    let n = match kind {
        Kind::Traffic | Kind::KnockedProps => 1500,
        Kind::Drift => 900,
        Kind::Drag => 600,
        Kind::Roam => 400,
        Kind::Outrun => 600,
        Kind::Finished => 0,
    };
    for _ in 0..n {
        fill_step(&mut w, &mut tick, seen);
    }
    match kind {
        Kind::KnockedProps => {
            let mut more = 0;
            while w.drive.props.knocked() == 0 && more < 60 * 300 {
                fill_step(&mut w, &mut tick, seen);
                more += 1;
            }
            assert!(w.drive.props.knocked() > 0, "a car knocked a prop over in the traffic race");
            // An instant replay snapshot holds the player's style hits only when it is taken on a tick with a hit
            // (they are taken every tick): one is put in the last instant, so that part is written and read back
            // whatever tick the race's hits fall on (the live ones are covered on the way).
            let rec = w.race.as_mut().unwrap().replay.recording.as_mut().expect("the replay's recording");
            let last = rec.instants.last_mut().expect("an instant replay snapshot");
            last.state.player.style_hits.push(ob_sim::style::Hit { strength: 1.5, car: true, traffic: true });
        }
        Kind::Finished => {
            for _ in 0..60 * 300 {
                fill_step(&mut w, &mut tick, seen);
                if w.outcome.is_some() {
                    break;
                }
            }
            assert!(w.outcome.is_some(), "the sprint ran to its end");
            for _ in 0..60 {
                fill_step(&mut w, &mut tick, seen);
            }
        }
        _ => {}
    }
    w
}

/// A world state's fields as the dump's JSON, for comparisons: every field as it is, the collision stamps too (each
/// world numbers its pairs and records from its own counters, whatever other tests run in the process).
fn state_of(snap: crate::WorldSnapshot) -> serde_json::Value {
    serde_json::to_value(snap).unwrap()
}

fn state(w: &World) -> serde_json::Value {
    state_of(w.snapshot().expect("a world with no scene has a snapshot"))
}

/// The fields two states differ in (their JSON leaves, at most 30), for a failing comparison's message.
pub(crate) fn differ(a: &serde_json::Value, b: &serde_json::Value) -> String {
    fn leaves(v: &serde_json::Value, at: String, out: &mut Vec<(String, String)>) {
        match v {
            serde_json::Value::Object(m) => m.iter().for_each(|(k, x)| leaves(x, format!("{at}.{k}"), out)),
            serde_json::Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| leaves(x, format!("{at}[{i}]"), out)),
            x => out.push((at, x.to_string())),
        }
    }
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    leaves(a, String::new(), &mut la);
    leaves(b, String::new(), &mut lb);
    let mut d: Vec<String> = la
        .iter()
        .zip(&lb)
        .filter(|(x, y)| x != y)
        .take(30)
        .map(|(x, y)| format!("{} = {} / {} = {}", x.0, x.1, y.0, y.1))
        .collect();
    if la.len() != lb.len() {
        d.push(format!("{} / {} fields", la.len(), lb.len()));
    }
    d.join("\n")
}

/// `a` and `b` hold the same state, or the message says where they differ.
fn same(a: &serde_json::Value, b: &serde_json::Value, what: String) {
    assert!(a == b, "{what}:\n{}", differ(a, b));
}

/// Every field path of a JSON value (array items as `[]`), into `out`.
fn paths(v: &serde_json::Value, at: &str, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                paths(x, &format!("{at}.{k}"), out);
            }
        }
        serde_json::Value::Array(a) => {
            for x in a {
                paths(x, &format!("{at}[]"), out);
            }
        }
        _ => {
            out.insert(at.trim_start_matches('.').to_string());
        }
    }
}

/// What a filled world of `kind` must hold, checked on its JSON (the dump's) form.
fn check_parts(kind: Kind, v: &serde_json::Value) {
    let w = &v["world"];
    let some = |p: &str| !w.pointer(p).is_none_or(|x| x.is_null());
    let len = |p: &str| w.pointer(p).and_then(|x| x.as_array()).map_or(0, |a| a.len());
    assert!(some("/drive/state") && some("/rng") && some("/drive/time_of_day"), "{kind:?}: the drive and the clocks");
    if let Kind::Roam = kind {
        assert!(!some("/race"), "free roam has no race");
        return;
    }
    if let Kind::Outrun = kind {
        assert!(!some("/race"), "free roam has no race");
        let placed = w["roam"]["traffic"][0]["cars"].as_array().unwrap().iter().filter(|c| !c[1].is_null()).count();
        assert!(placed > 0, "free roam's traffic on the road");
        assert!(some("/roam/traffic/1/field"), "the traffic's car field");
        assert_eq!(len("/roam/encounters/cars"), ob_sim::outrun::CARS, "the encounter racers");
        assert!(some("/roam/encounters/outrun") || some("/roam/encounters/result"), "an outrun running or its end");
        assert!(some("/setup/roam/encounters"), "the encounter racers' cars name the setup");
        return;
    }
    assert!(some("/race") && some("/race_extra"), "{kind:?}: the race");
    assert!(some("/race/cars/rng") && some("/race_extra/timing"), "{kind:?}: the random streams and the clocks");
    match kind {
        Kind::KnockedProps => {
            let bodies = w["drive"]["props"]["bodies"].as_array().map_or(0, |b| b.iter().filter(|x| !x.is_null()).count());
            assert!(bodies > 0, "a prop's body");
        }
        Kind::Traffic => {
            assert_eq!(len("/race/rivals"), 3, "the rivals");
            let placed = w["race"]["traffic"]["cars"].as_array().unwrap().iter().filter(|c| !c[1].is_null()).count();
            assert!(
                placed > 0,
                "traffic cars on the road ({} cars)",
                w["race"]["traffic"]["cars"].as_array().unwrap().len()
            );
            assert!(some("/race_extra/traffic/field"), "the traffic's car field");
            assert!(some("/race_extra/recording"), "the replay's recording");
            assert!(len("/race_extra/recording/laps") > 0, "a LAP_SNAPSHOT");
            assert!(some("/race/autopilot"), "the player's AI racer controller");
        }
        Kind::Drift => {
            assert!(some("/race/drift") && some("/race/style"), "the player's drift and style managers");
            assert!(len("/race/board") > 0, "the drift board");
            assert!(w["race"]["rivals"].as_array().unwrap().iter().all(|r| !r["scorer"].is_null()), "the rivals score");
        }
        Kind::Drag => assert!(some("/race/dragger"), "the DragCarController"),
        Kind::Finished => assert!(some("/outcome") && some("/race/me/finished"), "the race's end"),
        Kind::Roam | Kind::Outrun => unreachable!(),
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_part_of_the_world_round_trips_through_the_state_file_and_runs_on_identically() {
    testkit::game();
    let d = data();
    let mut fields = BTreeSet::new();
    for kind in KINDS {
        let mut a = filled_seen(&d, kind, &mut fields);
        let snap = a.snapshot().expect("a snapshot");
        let file = StateFile::new(snap, None);
        let written = file.to_bytes().unwrap();
        let json = serde_json::to_value(&file).unwrap();
        check_parts(kind, &json);
        paths(&json, "", &mut fields);
        // Read back: every field equal (the encoding writes every field's bits, so equal bytes are equal fields).
        let read = StateFile::from_bytes(&written).unwrap();
        assert_eq!(read.to_bytes().unwrap(), written, "{kind:?}: every field read back equal");
        assert_eq!(read.dump().unwrap(), file.dump().unwrap(), "{kind:?}: the same dump");
        // Into a new world of the same setup, run another way first: every field in place.
        let mut b = build(&d, kind);
        b.step(&TickInputs { controls: Controls { brake: 1.0, steer: -0.6, ..Default::default() }, dt: 1.0 / 60.0 });
        b.restore(&read.world).unwrap();
        same(
            &state(&b),
            &state_of(read.world.clone()),
            format!("{kind:?}: the restored world holds every field of the state"),
        );
        // And on from there as the uninterrupted world.
        let straight = ticks(&mut a, 300);
        assert_eq!(ticks(&mut b, 300), straight, "{kind:?}: the restored run is the uninterrupted one");
        same(&state(&a), &state(&b), format!("{kind:?}: every field equal 300 ticks on"));
    }
    // The fields the filled worlds hold are the documented list (docs/developing/state-file-fields.txt); a change to
    // a snapshot type changes it and must bump the format version (`state_file::VERSION`).
    let list = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/developing/state-file-fields.txt");
    let now: String = fields.iter().map(|f| format!("{f}\n")).collect();
    if std::env::var_os("OB_STATE_FIELDS_WRITE").is_some() {
        std::fs::write(list, &now).unwrap();
    }
    let documented = std::fs::read_to_string(list).unwrap_or_default();
    assert!(
        documented == now,
        "the state file's fields changed: bump state_file::VERSION, then OB_STATE_FIELDS_WRITE=1 rewrites {list}"
    );
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_state_file_continues_a_run_by_drawn_frames_at_any_display_rate() {
    testkit::game();
    let d = data();
    let input = crate::world_loop::LoopInput::default();
    for fps in [30u64, 60, 120, 200] {
        let ns = 1_000_000_000 / fps;
        let frames = |w: &mut World, clock: &mut TickClock, n: u64| -> Vec<u64> {
            (0..n)
                .map(|_| {
                    w.advance_frame(clock, ns, &input);
                    world_hash(w)
                })
                .collect()
        };
        let mut a = build(&d, Kind::Traffic);
        let mut clock = TickClock::default();
        frames(&mut a, &mut clock, 12 * fps);
        let written = StateFile::new(a.snapshot().unwrap(), Some(clock)).to_bytes().unwrap();
        let straight = frames(&mut a, &mut clock, 4 * fps);
        let read = StateFile::from_bytes(&written).unwrap();
        let mut b = build(&d, Kind::Traffic);
        b.restore(&read.world).unwrap();
        let mut b_clock = read.clock.expect("the run loop's clock");
        assert_eq!(frames(&mut b, &mut b_clock, 4 * fps), straight, "{fps} fps: every frame as the uninterrupted run");
        same(&state(&a), &state(&b), format!("{fps} fps: every field equal at the end"));
        assert_eq!(b_clock, clock, "{fps} fps: the run loop's clock");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_state_goes_only_into_a_world_of_its_setup() {
    testkit::game();
    let d = data();
    let roam = filled(&d, Kind::Roam).snapshot().unwrap();
    let mut race = build(&d, Kind::Drift);
    let why = race.restore(&roam).unwrap_err();
    assert!(why.contains("another setup") && why.contains("region"), "{why}");
}

/// A state file of `w` (its collision stamps are the world's own, so two snapshots of one world agree).
fn file_of(w: &World) -> StateFile {
    StateFile::new(w.snapshot().unwrap(), None)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn two_state_files_name_the_fields_where_their_worlds_part() {
    testkit::game();
    let d = data();
    let mut w = build(&d, Kind::Traffic);
    let first = file_of(&w);
    let again = file_of(&w);
    let none = first.differences(&again).unwrap();
    assert!(none.is_empty(), "the same state differs nowhere: {none:?}");
    ticks(&mut w, 1);
    let next = file_of(&w);
    let parts = first.differences(&next).unwrap();
    assert!(!parts.is_empty(), "a tick on changes fields");
    assert!(parts.iter().all(|f| f.path.starts_with("world.")), "{parts:?}");
    assert!(parts.iter().all(|f| f.a != f.b));
}

/// Two worlds stepped in turn in one process (a server's rooms, the cross-build gate, Studio's sample races) each
/// run as they do alone: their collision stamps, their whole state (its state file's bytes) and every tick's hash.
/// The stamp counters belong to each world; a process-wide counter let one world's collisions move the other's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn two_worlds_stepped_in_turn_run_as_each_does_alone() {
    testkit::game();
    let d = data();
    const TICKS: u32 = 900;
    let bytes = |w: &World| StateFile::new(w.snapshot().expect("a snapshot"), None).to_bytes().unwrap();
    let alone: Vec<(Vec<u64>, Vec<u8>, serde_json::Value)> = [Kind::Traffic, Kind::Drift]
        .into_iter()
        .map(|kind| {
            let mut w = build(&d, kind);
            let hashes = ticks(&mut w, TICKS);
            assert!(w.stamps.pairs > 0 && w.stamps.records > 0, "{kind:?}: the run made pairs and records");
            (hashes, bytes(&w), state(&w))
        })
        .collect();
    let mut a = build(&d, Kind::Traffic);
    let mut b = build(&d, Kind::Drift);
    let (mut ha, mut hb) = (Vec::new(), Vec::new());
    for _ in 0..TICKS {
        ha.extend(ticks(&mut a, 1));
        hb.extend(ticks(&mut b, 1));
    }
    for (kind, w, hashes, (h, file, json)) in [(Kind::Traffic, &a, ha, &alone[0]), (Kind::Drift, &b, hb, &alone[1])] {
        assert_eq!(&hashes, h, "{kind:?}: every tick's hash as the world alone");
        same(&state(w), json, format!("{kind:?}: the state as the world alone"));
        assert!(bytes(w) == *file, "{kind:?}: the state file's bytes as the world alone");
    }
}

/// The placer's constructor (0x4179F0) starts its countdown at the pass interval, 0.3 s in a drag race and 1 s
/// otherwise, and 0x42F910 runs it down only from the green: the first pass comes one interval after the green, not
/// on the green's frame (observed in the Quick Race drag: the set-up's cars beyond 250 m stand placed past the green
/// and are parked between 0.2 and 0.5 s).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_race_placer_waits_one_interval_after_the_green() {
    testkit::game();
    let d = data();
    let race = |ek, track, mode| race_world(&d, &event(ek, track, 0, false), mode, true, 0, None).0;
    for (ek, mode, want) in [(EventKind::Drag, RaceMode::Drag, 0.3), (EventKind::Sprint, RaceMode::FreeRoam, 1.0)] {
        let mut w = race(ek, CITY, mode);
        add_traffic(&mut w, &d, CITY);
        let t = w.race.as_ref().unwrap().racers.traffic.as_ref().expect("the race's traffic");
        assert_eq!(t.timer, want, "{mode:?}");
    }
}

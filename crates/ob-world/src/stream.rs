//! The run file's writer (docs/modding/asset-format/runs.md): each tick's cars and the race's events in the editor's
//! stream format (`ob_map::tools::map::sim::format`), the state hash over every car, the problem marks and the
//! results. [`Streamer::step`] reads one finished tick of a world through a [`StreamIn`] (borrowed views of the
//! drive, the race, the traffic and the street racers) and writes its lines; it changes nothing in the world, so a
//! headless run, a window's recording and a test of the crate's own [`World`](crate::World) all write the same file.
use crate::*;

use ob_map::tools::map::sim::detect::{Tick, Watch, checkpoints_passed};
use ob_map::tools::map::sim::format::{
    AiSample, CarInfo, CarKind, CarLook, CarSample, Drive as DriveLine, Event, EventKind, Frame, Header, Input,
    LIGHT_BRAKE, LIGHT_HEAD, Line, ResultRow, SCHEMA, SCHEMA_AI, SCHEMA_DRIVE, SCHEMA_INPUTS, SCHEMA_ROOT, SimMode, StateHash,
    Wheels,
};
use ob_map::tools::map::sim::live;

/// What a tick's reading of the world sees (the game's `Mode` and its lists, or a [`World`](crate::World)).
pub enum WorldView<'a> {
    /// A race: the player's drive (None before it is loaded) and the race.
    Race { race: &'a Race, drive: Option<&'a Drive> },
    /// Free roam: the player's drive, the traffic and the street racers (a car and its state each).
    Roam { drive: Option<&'a Drive>, traffic: Option<&'a Traffic>, street: Vec<(&'a Car, &'a CarState)> },
    /// A menu stands: `results` when it is the post-race results; `race` the race as it ended, when kept.
    Menu { results: bool, race: Option<&'a Race> },
}

/// One tick's world for [`Streamer::step`].
pub struct StreamIn<'a> {
    pub world: WorldView<'a>,
    /// The run has sound (a mixer, with or without a device): the header says so.
    pub sound: bool,
    /// The root hash of the world after the tick ([`crate::state_hash`], `ob.run/1.5`) with the hash channel on:
    /// the game and a bare [`World`](crate::World) give the same value; None: the `H` record has no root column.
    pub root: Option<u64>,
}

/// The stream's ids: the player's slot 0, opponents from 1, traffic from
/// 100, street racers from 200 (by their place in the game's lists).
const TRAFFIC_ID: u32 = 100;
const ENCOUNTER_ID: u32 = 200;
/// The opt-in channels of a run file beyond the poses (`--run-channels drive,hash,ai`, runs.md): all off writes the
/// file as before. Reading them changes nothing in the run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Channels {
    /// Each car's gear, rpm and pedals after its wheels (`ob.run/1.1`).
    pub drive: bool,
    /// The state hash every tick (the header's `hash=1`) instead of every 60.
    pub hash: bool,
    /// The player's inputs of each tick (`I`, `ob.run/1.2`), so the run can be replayed from them.
    pub inputs: bool,
    /// Each AI car's action, goal, target speed and aim (`ob.run/1.3`'s `A` records).
    pub ai: bool,
}

impl Channels {
    /// `drive`, `hash`, `inputs`, `ai` (a `,`-separated list); a usage error for anything else.
    pub fn parse(s: &str) -> std::result::Result<Channels, String> {
        let mut c = Channels::default();
        for w in s.split(',') {
            match w {
                "drive" => c.drive = true,
                "hash" => c.hash = true,
                "inputs" => c.inputs = true,
                "ai" => c.ai = true,
                _ => return Err(format!("--run-channels: `{w}` is not a channel (drive, hash, inputs, ai)")),
            }
        }
        Ok(c)
    }

    /// The ticks between two state hashes.
    fn hash_every(self) -> u64 {
        if self.hash { 1 } else { StateHash::EVERY }
    }

    /// The schema id of a file written with these channels (1.0 when none: the file is as it was).
    pub fn schema(self) -> &'static str {
        if self.hash {
            SCHEMA_ROOT
        } else if self.ai {
            SCHEMA_AI
        } else if self.inputs {
            SCHEMA_INPUTS
        } else if self.drive || self.hash {
            SCHEMA_DRIVE
        } else {
            SCHEMA
        }
    }
}

/// The ticks between two `A` records of a car that did not change its action or goal.
const AI_EVERY: u64 = 6;

/// What an AI racer was doing this tick, as the run file words it.
struct AiNow {
    action: &'static str,
    goal: &'static str,
    view: crate::ai::AiView,
}

/// The run file's word for a running action.
fn action_word(k: ob_sim::ai::actions::Kind) -> &'static str {
    use ob_sim::ai::actions::Kind;
    match k {
        Kind::JustDrive => "just-drive",
        Kind::Pass => "pass",
        Kind::Block => "block",
        Kind::GotHit => "got-hit",
        Kind::Avoid => "avoid",
        Kind::Recover => "recover",
        Kind::OffsetPursuit => "pursuit",
        Kind::DragLane => "drag-lane",
        Kind::DragWall => "drag-wall",
        Kind::DragHit => "drag-hit",
    }
}

/// The run file's word for a goal.
fn goal_word(g: &ob_sim::ai::actions::Goal) -> &'static str {
    match g {
        ob_sim::ai::actions::Goal::Race => "race",
        ob_sim::ai::actions::Goal::OffsetPursuit { .. } => "pursuit",
    }
}

/// One racer's run as last seen, for its events.
#[derive(Default)]
struct Seen {
    laps: usize,
    checkpoints: u32,
    finished: bool,
    watch: Watch,
}

/// The stream writer and what it remembers between ticks.
pub struct Streamer<W: std::io::Write> {
    pub out: W,
    tick: u64,
    named: std::collections::HashSet<u32>,
    /// Each car's look as last written.
    looks: HashMap<u32, CarLook>,
    seen: HashMap<u32, Seen>,
    /// The race's checkpoints on its road (m), its start, length, loops.
    road: Option<(Vec<f32>, f32, f32, bool)>,
    green: bool,
    /// The state hash over every tick so far, and the last tick it covers
    /// when that is not written yet.
    hash: StateHash,
    /// The root hash over every part of the world after the last tick (the hash channel only: it reads the
    /// whole game state every tick).
    root: Option<u64>,
    unwritten: Option<u64>,
    /// Each car's action and goal as last written (the `A` record is written when they change, and every sixth tick).
    ai_seen: HashMap<u32, (String, String)>,
    /// Events and frames written (the tests read them back).
    pub lines: u64,
    pub channels: Channels,
    /// A race tick was seen (a run that left for the results menu then ends as a finished race).
    raced: bool,
    /// Written by the window's test run: a pause menu is not the end of the run (only the results are).
    pub windowed: bool,
    /// Live telemetry (`--telemetry`): the player's car each tick as a JSON line to a local port.
    telemetry: Option<live::Sender>,
    /// The player's inputs of the tick under way (the inputs channel), written before its frame.
    pub input: Option<Input>,
    /// Problem marks dropped in the tick under way (the test game's mark key), written after its frame.
    pub marks: u32,
    /// Problem marks written so far.
    marked: u32,
    /// The header of a run with the inputs channel, written with the first frame (whether the run has sound is
    /// known then: the window opens its audio after the recording started).
    held_header: Option<Header>,
    /// Each input line as written (no newline), handed on as well: a verified trial streams them live (#732). None:
    /// nothing but the file.
    pub input_tap: Option<Box<dyn FnMut(&str) + Send>>,
}

impl<W: std::io::Write> Streamer<W> {
    pub fn new(out: W) -> Streamer<W> {
        Streamer {
            out,
            tick: 0,
            named: Default::default(),
            looks: HashMap::new(),
            seen: HashMap::new(),
            road: None,
            green: false,
            hash: StateHash::default(),
            root: None,
            unwritten: None,
            ai_seen: HashMap::new(),
            lines: 0,
            channels: Channels::default(),
            raced: false,
            windowed: false,
            telemetry: None,
            input: None,
            marks: 0,
            marked: 0,
            held_header: None,
            input_tap: None,
        }
    }

    pub fn with_channels(out: W, channels: Channels) -> Streamer<W> {
        Streamer { channels, ..Streamer::new(out) }
    }

    /// Send each tick's telemetry line to `to` as well (a local address; the run is read, never changed).
    pub fn with_telemetry(mut self, to: Option<std::net::SocketAddr>) -> Result<Streamer<W>> {
        self.telemetry = to.map(live::Sender::new).transpose().map_err(anyhow::Error::msg)?;
        Ok(self)
    }

    /// The problem marks so far, the one under way's included.
    pub fn marked_count(&self) -> u32 {
        self.marked + self.marks
    }

    /// The ticks written so far (the next frame's tick).
    pub fn tick(&self) -> u64 {
        self.tick
    }

    fn put(&mut self, l: &Line) -> Result<()> {
        writeln!(self.out, "{}", l.write())?;
        self.lines += 1;
        Ok(())
    }

    pub fn header(&mut self, h: Header) -> Result<()> {
        if self.channels.inputs {
            self.held_header = Some(h);
            return Ok(());
        }
        self.put(&Line::Header(h))
    }

    /// The state hash after the last tick, when not written yet.
    fn last_hash(&mut self) -> Result<()> {
        if let Some(tick) = self.unwritten.take() {
            let (hash, root) = (self.hash, self.root);
            self.put(&Line::Hash { tick, hash, root })?;
        }
        Ok(())
    }

    pub fn end(&mut self, why: &str) -> Result<()> {
        if let Some(h) = self.held_header.take() {
            self.put(&Line::Header(h))?;
        }
        self.last_hash()?;
        self.put(&Line::End(why.to_string()))?;
        self.out.flush()?;
        Ok(())
    }

    /// This tick's cars and events.
    pub fn frame(&mut self, v: &StreamIn, dt: f32) -> Result<()> {
        if let Some(mut h) = self.held_header.take() {
            h.sound = Some(v.sound);
            self.put(&Line::Header(h))?;
        }
        let mut cars: Vec<(CarSample, String, CarLook, Exact)> = Vec::new();
        let mut events = Vec::new();
        let mut ai_now: Vec<(u32, AiNow)> = Vec::new();
        let drive_on = self.channels.drive;
        // The drive channels are read for the telemetry too; the file gets them only when asked for.
        let drive_read = drive_on || self.telemetry.is_some();
        let sample = |id: u32, kind: CarKind, car: &Car, st: &CarState| {
            (
                CarSample {
                    id,
                    kind,
                    position: st.position,
                    rotation: st.orientation,
                    speed: st.velocity.length(),
                    lap: 0,
                    checkpoint: 0,
                    place: 0,
                    wheels: Some(wheels(kind, car, st)),
                    drive: drive_read.then(|| drive_line(st)),
                },
                look(id, car),
                (st.velocity, st.spin),
            )
        };
        let time;
        match &v.world {
            WorldView::Race { race: r, drive } => {
                time = r.timing.clock;
                let road = self.road.get_or_insert_with(|| {
                    let rd = &r.route.road;
                    let cps = r.route.checkpoints.iter().map(|&c| rd.locate_once(c)).collect();
                    (cps, r.route.start_at, rd.length, rd.loops)
                });
                let road = road.clone();
                if !self.green && time >= 0.0 {
                    self.green = true;
                    events.push(Event {
                        tick: self.tick,
                        time,
                        kind: EventKind::Start,
                        car: 0,
                        checkpoint: 0,
                        value: 0.0,
                    });
                }
                let place = |racer: usize| r.order.iter().position(|&k| k == racer).map_or(0, |p| p as u32 + 1);
                let mut racers: Vec<(u32, CarKind, &Car, &CarState, &Progress, String, Option<AiNow>)> = Vec::new();
                if let Some(d) = *drive {
                    let ai = r.autopilot.as_ref().filter(|a| a.racing).map(|a| AiNow {
                        action: "just-drive",
                        goal: "race",
                        view: a.view,
                    });
                    racers.push((0, CarKind::Player, &d.car, &d.state, &r.racers.me, d.car.car_type.name.clone(), ai));
                }
                for (i, rv) in r.racers.rivals.iter().enumerate() {
                    let ai = AiNow {
                        action: action_word(rv.actions.kind),
                        goal: goal_word(&rv.actions.goal),
                        view: rv.view,
                    };
                    racers.push((
                        i as u32 + 1,
                        CarKind::Racer,
                        &rv.car,
                        &rv.state,
                        &rv.progress,
                        rv.name.clone(),
                        Some(ai),
                    ));
                }
                for (id, kind, car, st, prog, name, ai) in racers {
                    if let Some(a) = ai {
                        ai_now.push((id, a));
                    }
                    let (mut s, look, exact) = sample(id, kind, car, st);
                    let (lap, _) = prog.lap();
                    s.lap = lap.max(0);
                    s.checkpoint = checkpoints_passed(&road.0, road.1, road.2, prog.along, road.3);
                    s.place = place(id as usize);
                    let seen = self.seen.entry(id).or_default();
                    let racing = time > 0.0 && prog.finished.is_none();
                    if racing && s.checkpoint > seen.checkpoints {
                        events.push(Event {
                            tick: self.tick,
                            time,
                            kind: EventKind::Checkpoint,
                            car: id,
                            checkpoint: s.checkpoint,
                            value: 0.0,
                        });
                    }
                    if racing || s.checkpoint < seen.checkpoints {
                        seen.checkpoints = s.checkpoint;
                    }
                    while seen.laps < prog.lap_times.len() {
                        events.push(Event {
                            tick: self.tick,
                            time,
                            kind: EventKind::Lap,
                            car: id,
                            checkpoint: seen.laps as u32 + 1,
                            value: prog.lap_times[seen.laps],
                        });
                        seen.laps += 1;
                    }
                    if let Some(t) = prog.finished
                        && !seen.finished
                    {
                        seen.finished = true;
                        events.push(Event {
                            tick: self.tick,
                            time,
                            kind: EventKind::Finish,
                            car: id,
                            checkpoint: 0,
                            value: t,
                        });
                    }
                    let forward = st.forward().truncate().normalize_or_zero();
                    let along_road = (!road.0.is_empty() || r.route.road.length > 0.0)
                        .then(|| r.route.road.direction(prog.along).dot(forward));
                    let next = (s.checkpoint + 1).min(road.0.len() as u32);
                    events.extend(seen.watch.step(Tick {
                        tick: self.tick,
                        time,
                        dt,
                        car: id,
                        speed: s.speed,
                        along_road,
                        racing,
                        next_checkpoint: next,
                    }));
                    cars.push((s, name, look, exact));
                }
                if let Some(t) = r.racers.traffic.as_ref() {
                    traffic_cars(t, &mut cars, sample);
                }
            }
            WorldView::Roam { drive, traffic, street } => {
                time = self.tick as f32 / 60.0;
                if let Some(d) = *drive {
                    let (s, look, exact) = sample(0, CarKind::Player, &d.car, &d.state);
                    cars.push((s, d.car.car_type.name.clone(), look, exact));
                }
                if let Some(t) = *traffic {
                    traffic_cars(t, &mut cars, sample);
                }
                for (i, (car, state)) in street.iter().enumerate() {
                    let (s, look, exact) = sample(ENCOUNTER_ID + i as u32, CarKind::Encounter, car, state);
                    cars.push((s, car.car_type.name.clone(), look, exact));
                }
            }
            WorldView::Menu { .. } => time = self.tick as f32 / 60.0,
        }
        for (s, name, look, (velocity, spin)) in &cars {
            self.hash.car(s.id, s.position, s.rotation, *velocity, *spin);
            if self.named.insert(s.id) {
                self.put(&Line::Car(CarInfo { id: s.id, kind: s.kind, name: name.clone() }))?;
            }
            // The look before the car's first tick and whenever it changes
            // (a traffic slot taking another model).
            if self.looks.get(&s.id).is_none_or(|l| !l.same_car(look)) {
                self.put(&Line::Look(look.clone()))?;
                self.looks.insert(s.id, look.clone());
            }
        }
        self.hash.tick(self.tick);
        if self.channels.hash {
            self.root = v.root;
        }
        self.unwritten = Some(self.tick);
        let mut frame = Frame { tick: self.tick, time, cars: cars.into_iter().map(|c| c.0).collect() };
        if let Some(t) = self.telemetry.as_mut() {
            if let Some(me) = frame.cars.iter().find(|c| c.id == 0) {
                t.send(&live::line(self.tick, time, me, self.hash));
            }
            if !drive_on {
                for c in &mut frame.cars {
                    c.drive = None;
                }
            }
        }
        let input = self.input.take();
        if self.channels.inputs {
            // A tick nothing was noted for (no driving input read) still has its line: the replay puts it back.
            let i = input.unwrap_or_default();
            let line = Line::Input(Input { tick: self.tick, dt, ..i }).write();
            writeln!(self.out, "{line}")?;
            self.lines += 1;
            if let Some(tap) = self.input_tap.as_mut() {
                tap(&line);
            }
        }
        // The player's problem marks: where the car is now, the checkpoint it heads for.
        let next = frame.cars.iter().find(|c| c.id == 0).map_or(0, |c| if c.place > 0 { c.checkpoint + 1 } else { 0 });
        for _ in 0..std::mem::take(&mut self.marks) {
            self.marked += 1;
            events.push(Event { tick: self.tick, time, kind: EventKind::Mark, car: 0, checkpoint: next, value: 0.0 });
        }
        self.put(&Line::Frame(frame))?;
        if self.channels.ai {
            for (car, a) in ai_now {
                let now = (a.action.to_string(), a.goal.to_string());
                let changed = self.ai_seen.get(&car) != Some(&now);
                if changed || self.tick % AI_EVERY == 0 {
                    self.put(&Line::Ai(AiSample {
                        tick: self.tick,
                        car,
                        action: now.0.clone(),
                        goal: now.1.clone(),
                        target_speed: a.view.target_speed,
                        aim: a.view.aim,
                    }))?;
                    self.ai_seen.insert(car, now);
                }
            }
        }
        for e in events {
            self.put(&Line::Event(e))?;
        }
        if (self.tick + 1).is_multiple_of(self.channels.hash_every()) {
            self.last_hash()?;
        }
        self.tick += 1;
        Ok(())
    }

    /// One finished update of `game`: its frame written, and `Some(why)` when the run is over (every racer
    /// through, or the race left for its results). The simulation's loop and the window's recorder both use it.
    pub fn step(&mut self, v: &StreamIn, mode: SimMode, dt: f32) -> Result<Option<&'static str>> {
        match &v.world {
            WorldView::Race { race: r, .. } => {
                self.raced = true;
                self.frame(v, dt)?;
                // Every racer through (or the race over): the results.
                let all =
                    r.racers.me.finished.is_some() && r.racers.rivals.iter().all(|x| x.progress.finished.is_some());
                if all && r.over > 1.0 {
                    self.results(r)?;
                    return Ok(Some("finish"));
                }
            }
            WorldView::Roam { .. } if mode == SimMode::World => self.frame(v, dt)?,
            WorldView::Roam { .. } => {}
            WorldView::Menu { results, race } if self.raced && (!self.windowed || *results) => {
                // The race left for its results before every rival was through: the race as the results took it.
                if let Some(r) = race {
                    self.results(r)?;
                }
                return Ok(Some("finish"));
            }
            WorldView::Menu { .. } => {}
        }
        Ok(None)
    }

    /// The racers' results from the race as it ended.
    pub fn results(&mut self, r: &Race) -> Result<()> {
        self.last_hash()?;
        let runs: Vec<(u32, &Progress)> = std::iter::once((0, &r.racers.me))
            .chain(r.racers.rivals.iter().enumerate().map(|(i, rv)| (i as u32 + 1, &rv.progress)))
            .collect();
        let mut finished: Vec<(u32, f32)> = runs.iter().filter_map(|(id, p)| p.finished.map(|t| (*id, t))).collect();
        finished.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        for (id, p) in runs {
            let place = finished.iter().position(|f| f.0 == id).map_or(0, |k| k as u32 + 1);
            self.put(&Line::Result(ResultRow {
                car: id,
                place,
                time: p.finished,
                best: p.best_lap,
                laps: p.lap_times.clone(),
            }))?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        Ok(self.out.flush()?)
    }
}

/// A car's velocity and spin, exact (the state hash's; the stream rounds
/// the pose).
type Exact = (Vec3, Vec3);

/// The traffic cars on the road (placed ones only).
fn traffic_cars(
    t: &Traffic,
    cars: &mut Vec<(CarSample, String, CarLook, Exact)>,
    sample: impl Fn(u32, CarKind, &Car, &CarState) -> (CarSample, CarLook, Exact),
) {
    for (i, c) in t.cars.iter().enumerate() {
        if c.lane.is_some() {
            let (s, look, exact) = sample(TRAFFIC_ID + i as u32, CarKind::Traffic, &c.car, &c.state);
            cars.push((s, c.car.car_type.name.clone(), look, exact));
        }
    }
}

/// What builds the car again: its model and fitted visual parts.
fn look(id: u32, car: &Car) -> CarLook {
    CarLook {
        id,
        model: car.name.clone(),
        camber_bits: car.camber.to_bits(),
        parts: car.look_parts.iter().map(|(&slot, &hash)| (slot, hash)).collect(),
    }
}

/// The car's wheels as drawn and its lights: every car's headlights are on
/// (+0x93D, `render::native::cars::headlight_pools`); the brake lights'
/// flag holds 0.5 s for the racers (owner kinds 2 and 4), not for the
/// player's slot or the traffic (`CarState::brake_lights`).
fn wheels(kind: CarKind, car: &Car, st: &CarState) -> Wheels {
    let p = st.wheel_poses(car);
    let holds = matches!(kind, CarKind::Racer | CarKind::Encounter);
    Wheels {
        steer: [p[0].steer, p[1].steer],
        roll: std::array::from_fn(|i| p[i].roll.rem_euclid(std::f32::consts::TAU)),
        lift: std::array::from_fn(|i| p[i].lift),
        lights: LIGHT_HEAD | if st.brake_lights(holds) { LIGHT_BRAKE } else { 0 },
    }
}

/// The car's gearbox, engine and pedals as its last update took them (`ob.run/1.1`'s drive channels; read only).
fn drive_line(st: &CarState) -> DriveLine {
    let c = st.last_controls();
    DriveLine {
        gear: st.gear_number(),
        rpm: st.shown_rpm(),
        throttle: c.throttle,
        brake: c.brake,
        handbrake: c.handbrake,
        steer: c.steer,
        nitrous: c.nitrous,
    }
}

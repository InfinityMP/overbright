//! A career event as the picked race (#787) on the Hub with a fake clock: the room loads the setup as for a plain pick and
//! every game hears the event's hash right after the load, before the sit-out notes; a plain pick and a lobby start tell
//! none; only the host may pick; a race the server cannot run is refused and tells nothing.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;
const S: u64 = 1_000_000;
const EVENT: u32 = 0xDD60_E402;

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new() -> Self {
        let cfg = ServerConfig { countdown_us: 3 * S, load_timeout_us: 10 * S, straggler_timeout_us: 8 * S, ..ServerConfig::default() };
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new() }
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn join(&mut self, c: u64, name: &str) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: Profile { name: name.into(), car: 1, color: 1 }, resume: None, features: 0 });
    }
    fn events(&mut self, c: u64) -> Vec<RaceEvent> {
        let mut out = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, ServerMsg::Race(e)) if *to == c => {
                out.push(e.clone());
                false
            }
            _ => true,
        });
        out
    }
    fn errors(&mut self, c: u64) -> Vec<ErrorCode> {
        let mut out = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, ServerMsg::Error(e)) if *to == c => {
                out.push(e.clone());
                false
            }
            _ => true,
        });
        out
    }
}

fn setup() -> RaceSetup {
    RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 2, options: 0 }
}

#[test]
fn the_room_hears_the_event_right_after_the_load() {
    let mut t = T::new();
    for (c, n) in [(1, "Ann"), (2, "Bo"), (3, "Cy")] {
        t.join(c, n);
    }
    t.ctl(3, ClientMsg::SetActivity(Activity::CareerRace));
    t.log.clear();
    t.ctl(1, ClientMsg::PickCareerRace { setup: setup(), event: EVENT });
    for c in [1, 2, 3] {
        let ev = t.events(c);
        assert!(matches!(ev[0], RaceEvent::Load { setup: s, .. } if s == setup()), "load first: {ev:?}");
        assert_eq!(ev[1], RaceEvent::CareerEvent { event: EVENT }, "the event right after: {ev:?}");
        if c != 3 {
            assert!(matches!(ev[2], RaceEvent::SatOut { .. }), "then the sit-out note: {ev:?}");
        }
    }
}

#[test]
fn a_plain_pick_tells_no_event_and_only_the_host_may_pick() {
    let mut t = T::new();
    for (c, n) in [(1, "Ann"), (2, "Bo")] {
        t.join(c, n);
    }
    t.log.clear();
    t.ctl(2, ClientMsg::PickCareerRace { setup: setup(), event: EVENT });
    assert_eq!(t.errors(2), vec![ErrorCode::NotHost]);
    assert!(t.events(1).is_empty() && t.events(2).is_empty(), "nothing loaded");
    t.ctl(1, ClientMsg::PickRace(setup()));
    let ev = t.events(2);
    assert!(matches!(ev[0], RaceEvent::Load { .. }));
    assert!(!ev.iter().any(|e| matches!(e, RaceEvent::CareerEvent { .. })), "a plain pick has no event: {ev:?}");
}

#[test]
fn a_busy_race_or_a_bad_setup_is_refused_and_tells_no_event() {
    let mut t = T::new();
    for (c, n) in [(1, "Ann"), (2, "Bo")] {
        t.join(c, n);
    }
    t.ctl(1, ClientMsg::PickCareerRace { setup: setup(), event: EVENT });
    t.log.clear();
    t.ctl(1, ClientMsg::PickCareerRace { setup: setup(), event: EVENT });
    assert_eq!(t.errors(1), vec![ErrorCode::RaceBusy]);
    assert!(t.events(2).is_empty(), "no second event note");
    // A sprint with laps is not a race of this server.
    let mut t = T::new();
    t.join(1, "Ann");
    t.log.clear();
    t.ctl(1, ClientMsg::PickCareerRace { setup: RaceSetup { mode: RaceMode::Sprint, track: 4021, laps: 3, options: 0 }, event: EVENT });
    assert_eq!(t.errors(1), vec![ErrorCode::BadRace]);
    assert!(t.events(1).is_empty());
}

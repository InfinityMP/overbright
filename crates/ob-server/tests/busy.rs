//! Busy players (#767) on the Hub with a fake clock: what each player is doing is kept and shown, a picked race loads
//! only the players in free roam or its pause and tells the room who sat out, the race does not wait for them, the
//! change's room states share the lobby allowance, and an older build is refused with words.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn cfg() -> ServerConfig {
    ServerConfig { countdown_us: 3 * S, load_timeout_us: 10 * S, straggler_timeout_us: 8 * S, ..ServerConfig::default() }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new() }
    }
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn join(&mut self, c: u64, name: &str) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume: None, features: 0 });
    }
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => {
                mine.push(m.clone());
                false
            }
            _ => true,
        });
        mine
    }
    fn rooms(msgs: &[ServerMsg]) -> Vec<RoomState> {
        msgs.iter().filter_map(|m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).collect()
    }
}

fn race_events(msgs: &[ServerMsg]) -> Vec<RaceEvent> {
    msgs.iter().filter_map(|m| if let ServerMsg::Race(e) = m { Some(e.clone()) } else { None }).collect()
}

/// Ann (host, free roam), Bo (paused over free roam), Cy (in a career race), Di (in a shop): Ann and Bo race, the
/// room hears that Cy and Di sit out, the countdown follows Ann's and Bo's loads at once and the results list the two.
#[test]
fn a_pick_loads_only_free_roam_and_the_room_hears_who_sat_out() {
    let mut t = T::new(cfg());
    for (c, n) in [(1, "Ann"), (2, "Bo"), (3, "Cy"), (4, "Di")] {
        t.join(c, n);
    }
    t.ctl(2, ClientMsg::SetActivity(Activity::Paused));
    t.ctl(3, ClientMsg::SetActivity(Activity::CareerRace));
    t.ctl(4, ClientMsg::SetActivity(Activity::Shop));
    assert_eq!(t.hub.activity_of(3), Some(Activity::CareerRace));
    // The room state shows what each one is doing.
    let r = T::rooms(&t.take(1)).pop().expect("a room state");
    let act: Vec<(u32, Activity)> = r.players.iter().map(|p| (p.id, p.activity)).collect();
    assert_eq!(act, [(1, Activity::FreeRoam), (2, Activity::Paused), (3, Activity::CareerRace), (4, Activity::Shop)]);
    t.log.clear();

    let setup = RaceSetup::sprint(7);
    t.ctl(1, ClientMsg::PickRace(setup));
    let sat_out = [
        RaceEvent::SatOut { player: 3, activity: Activity::CareerRace },
        RaceEvent::SatOut { player: 4, activity: Activity::Shop },
    ];
    for c in 1..=4 {
        let ev = race_events(&t.take(c));
        // Everybody: the load for Ann and Bo, then one note per busy player.
        assert_eq!(ev[0], RaceEvent::Load { setup, racers: vec![1, 2] }, "conn {c}");
        assert_eq!(&ev[1..], &sat_out, "conn {c}");
    }
    // The race counts down as soon as both racers loaded: nobody waits for the 10 s load time-out.
    t.ctl(1, ClientMsg::RaceReady);
    t.ctl(2, ClientMsg::RaceReady);
    let ev = race_events(&t.take(1));
    let go = ev.iter().find_map(|e| if let RaceEvent::Countdown { go_at_us } = e { Some(*go_at_us) } else { None });
    let go = go.expect("the countdown right after the two loads");
    assert!(go <= t.now + 3 * S, "the countdown is the configured one, not after a load time-out");
    // A busy player's late RaceReady changes nothing: it is not a racer.
    t.ctl(3, ClientMsg::RaceReady);
    t.advance(go - t.now + 20 * S);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(20_000)));
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(21_000)));
    let ev = race_events(&t.take(3));
    let entries = ev
        .iter()
        .find_map(|e| if let RaceEvent::Results { entries, .. } = e { Some(entries.clone()) } else { None })
        .expect("results");
    let listed: Vec<(u32, FinishStatus)> = entries.iter().map(|e| (e.player, e.status)).collect();
    assert_eq!(listed, [(1, FinishStatus::Finished), (2, FinishStatus::Finished)], "the busy players are not listed");
}

/// A lobby's countdown that runs out loads the ready players in free roam; a ready one that went into a shop sits out.
#[test]
fn a_lobby_start_leaves_a_ready_but_busy_player_out() {
    let mut t = T::new(ServerConfig { lobby_countdown_ticks: 60, ..cfg() });
    t.join(1, "Ann");
    t.join(2, "Bo");
    t.join(3, "Cy");
    let setup = RaceSetup::sprint(7);
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { name: "g".into(), race: setup, max_players: 4, access: Access::Open }));
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(3, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    t.ctl(3, ClientMsg::SetActivity(Activity::Scene));
    t.log.clear();
    t.advance(2 * S);
    let ev = race_events(&t.take(2));
    assert_eq!(
        ev,
        [RaceEvent::Load { setup, racers: vec![1, 2] }, RaceEvent::SatOut { player: 3, activity: Activity::Scene }]
    );
}

/// With every player busy there is no race: the room hears who sat out and stays idle.
#[test]
fn nobody_to_load_is_no_race() {
    let mut t = T::new(cfg());
    t.join(1, "Ann");
    t.join(2, "Bo");
    // A host that picks from a menu its game should not have offered: its own claim keeps it out too.
    t.ctl(1, ClientMsg::SetActivity(Activity::Menus));
    t.ctl(2, ClientMsg::SetActivity(Activity::CareerRace));
    t.log.clear();
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(7)));
    let m = t.take(2);
    assert_eq!(
        race_events(&m),
        [
            RaceEvent::SatOut { player: 1, activity: Activity::Menus },
            RaceEvent::SatOut { player: 2, activity: Activity::CareerRace }
        ]
    );
    assert_eq!(T::rooms(&m).pop().expect("a room state").race, RacePhase::Idle);
    // Back in free roam, the next pick races.
    t.ctl(1, ClientMsg::SetActivity(Activity::FreeRoam));
    t.ctl(2, ClientMsg::SetActivity(Activity::FreeRoam));
    t.log.clear();
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(7)));
    assert_eq!(race_events(&t.take(2)), [RaceEvent::Load { setup: RaceSetup::sprint(7), racers: vec![1, 2] }]);
}

/// The room states of activity changes share the lobby allowance (8 per 4 s): a flood is never refused or kicked,
/// the server always holds the newest value, and what waited goes out when the allowance has a message again. A
/// repeat makes nothing.
#[test]
fn activity_changes_share_the_lobby_allowance_and_the_newest_value_always_counts() {
    let mut t = T::new(cfg());
    t.join(1, "Ann");
    t.join(2, "Bo");
    t.advance(5 * S);
    t.log.clear();
    // Ten changes inside 10 ms (each `ctl` is 1 ms): the first eight make a room state each, the last two wait.
    let flip = [Activity::Shop, Activity::Menus];
    for i in 0..10 {
        t.ctl(2, ClientMsg::SetActivity(flip[i % 2]));
    }
    let m = t.take(1);
    assert_eq!(T::rooms(&m).len(), 8, "eight room states, then the allowance is spent");
    assert!(!m.iter().any(|m| matches!(m, ServerMsg::Error(_))), "no error for the others");
    let m2 = t.take(2);
    assert!(!m2.iter().any(|m| matches!(m, ServerMsg::Error(_) | ServerMsg::Kicked(_))), "none for the sender: {m2:?}");
    assert_eq!(t.hub.activity_of(2), Some(Activity::Menus), "the newest value is held");
    // A pick now uses it, though no room state showed it yet.
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(7)));
    let ev = race_events(&t.take(1));
    assert_eq!(ev[1], RaceEvent::SatOut { player: 2, activity: Activity::Menus });
    t.ctl(1, ClientMsg::AbortRace);
    t.log.clear();
    // Half a second later the allowance has a message again: the waiting value goes out with a tick.
    t.advance(S / 2);
    let r = T::rooms(&t.take(1)).pop().expect("the waiting change went out");
    assert_eq!(r.players.iter().find(|p| p.id == 2).map(|p| p.activity), Some(Activity::Menus));
    // A repeat of the value the server has makes nothing.
    t.advance(5 * S);
    t.log.clear();
    t.ctl(2, ClientMsg::SetActivity(Activity::Menus));
    assert!(T::rooms(&t.take(1)).is_empty());
    assert!(!t.log.iter().any(|o| matches!(o, Out::Close(_))));
}

/// An older build (version 3, 0.12) is refused at its hello with this server's version and never joins; its hello
/// and the refusal keep the layout of every version, and the words say which side is older.
#[test]
fn an_older_build_is_refused_and_told_to_update() {
    let mut t = T::new(cfg());
    t.join(1, "Ann");
    t.hub.connect(9, t.now);
    let hello = ClientMsg::Hello { version: PROTOCOL_VERSION - 1, build: "ob 0.12.0".into() };
    // The bytes a 0.12 game sends decode here, to be refused with words.
    let frame = codec::encode_control(&hello).unwrap();
    assert_eq!(codec::decode_control::<ClientMsg>(&frame[2..]).unwrap(), hello);
    t.ctl(9, hello);
    let m = t.take(9);
    assert_eq!(m, [ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })]);
    assert!(t.log.iter().any(|o| *o == Out::Close(9)), "the connection is closed");
    // Nobody in the room sees it.
    assert!(T::rooms(&t.take(1)).iter().all(|r| r.players.len() == 1));
    // The refusal's bytes are the ones every version reads: [Refused, VersionMismatch, server].
    let refusal = codec::encode_control(&m[0]).unwrap();
    assert_eq!(refusal, [3, 0, 2, 0, PROTOCOL_VERSION as u8], "a 3-byte frame");
    // The words: an older build learns that it is the older one (what a build one version newer says of the
    // server it reaches is what the older build says of this one), and this game tells of an older host.
    let older_view = version_words("the server", PROTOCOL_VERSION + 1);
    assert!(older_view.starts_with("This game is older than the server"), "{older_view}");
    assert!(older_view.contains("update Overbright"), "{older_view}");
    let ours = version_words("the host", PROTOCOL_VERSION - 1);
    assert!(ours.starts_with("The host is older than this game"), "{ours}");
    // A SetActivity from a connection that never joined is out of order and changes nothing.
    t.hub.connect(8, t.now);
    t.ctl(8, ClientMsg::SetActivity(Activity::Shop));
    assert!(t.hub.activity_of(8).is_none());
}

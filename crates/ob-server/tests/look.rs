//! Tuned cars' rules (#791) on the Hub with a fake clock: the server holds and relays numbers only, per player, under
//! an allowance of its own, for the car of the sender's profile, and only to players that took the feature. Hostile
//! bytes go through the decoder as the transport does: what does not decode is a strike, and never reaches anybody.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str, car: u16) -> Profile {
    Profile { name: n.into(), car, color: 0xFF0000 }
}

fn look(car: u16, paint: u32) -> CarLook {
    CarLook {
        car,
        parts: vec![LookPart { slot: 0x0C, hash: 0x1A2B_3C4D }, LookPart { slot: 0x3F, hash: paint }],
        perf: [1, 0, 0],
    }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new() -> Self {
        Self { hub: Hub::new(ServerConfig::default()), now: 0, log: Vec::new() }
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
    fn raw(&mut self, c: u64, bytes: &[u8]) {
        self.now += MS;
        match codec::decode_control::<ClientMsg>(bytes) {
            Ok(m) => self.hub.control(c, m, self.now),
            Err(_) => self.hub.malformed(c, false, self.now),
        }
        self.log.extend(self.hub.drain());
    }
    fn join(&mut self, c: u64, name: &str, car: u16, features: u32) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name, car), resume: None, features });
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
    fn looks(&mut self, c: u64) -> Vec<(u32, CarLook)> {
        self.take(c).into_iter().filter_map(|m| if let ServerMsg::Look { player, look } = m { Some((player, look)) } else { None }).collect()
    }
    fn kicked(&mut self, c: u64) -> bool {
        self.take(c).iter().any(|m| matches!(m, ServerMsg::Kicked(_)))
    }
}

fn wire(m: &ClientMsg) -> Vec<u8> {
    codec::encode_control(m).unwrap()[2..].to_vec()
}

const ALL: u32 = features::THIS_BUILD;

#[test]
fn a_look_goes_to_the_others_and_not_back_and_a_joiner_hears_every_look() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(1);
    t.take(2);
    t.ctl(1, ClientMsg::SetLook(look(1, 0x81)));
    assert_eq!(t.looks(1), vec![], "never back to its sender");
    assert_eq!(t.looks(2), vec![(1, look(1, 0x81))]);
    assert_eq!(t.hub.look_of(1), Some(&look(1, 0x81)));
    // A repeat makes nothing.
    t.ctl(1, ClientMsg::SetLook(look(1, 0x81)));
    assert!(t.looks(2).is_empty());
    // A third player hears the ones that have said theirs when it joins; one that has none is not mentioned.
    t.ctl(2, ClientMsg::SetLook(look(2, 0x99)));
    t.take(1);
    t.join(3, "cy", 3, ALL);
    let mut got = t.looks(3);
    got.sort_by_key(|g| g.0);
    assert_eq!(got, vec![(1, look(1, 0x81)), (2, look(2, 0x99))]);
}

#[test]
fn a_look_of_another_car_is_dropped_and_a_new_car_clears_the_look() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(2);
    t.ctl(1, ClientMsg::SetLook(look(5, 0x81)));
    assert!(t.looks(2).is_empty(), "a look for car 5 while the profile drives car 1");
    assert_eq!(t.hub.look_of(1), None);
    t.ctl(1, ClientMsg::SetLook(look(1, 0x81)));
    assert_eq!(t.looks(2).len(), 1);
    // The player changes cars: the held look is of the old car and goes.
    t.ctl(1, ClientMsg::SetProfile(profile("ann", 4)));
    assert_eq!(t.hub.look_of(1), None);
    t.join(3, "cy", 3, ALL);
    assert!(t.looks(3).is_empty(), "a joiner is not told the old car's look");
    t.ctl(1, ClientMsg::SetLook(look(4, 0x77)));
    assert_eq!(t.looks(3), vec![(1, look(4, 0x77))]);
}

#[test]
fn only_players_with_the_feature_send_or_hear_looks() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, features::CHAT);
    t.take(1);
    t.take(2);
    t.ctl(2, ClientMsg::SetLook(look(2, 1)));
    assert_eq!(t.hub.look_of(2), None, "a player without the feature has no look");
    assert!(t.looks(1).is_empty());
    t.ctl(1, ClientMsg::SetLook(look(1, 1)));
    assert!(t.looks(2).is_empty(), "and hears none");
}

#[test]
fn looks_are_rate_limited_and_the_newest_waits_for_the_allowance() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(2);
    let cfg = ServerConfig::default();
    let burst = cfg.look_burst as usize;
    for i in 0..burst + 6 {
        t.ctl(1, ClientMsg::SetLook(look(1, 100 + i as u32)));
    }
    let sent = t.looks(2);
    assert_eq!(sent.len(), burst, "a burst and no more");
    // The server holds the newest, and says it when the allowance has a message again; the ones between are not told.
    let newest = look(1, 100 + (burst + 5) as u32);
    assert_eq!(t.hub.look_of(1), Some(&newest));
    t.advance(cfg.look_window_us + S);
    let late = t.looks(2);
    assert_eq!(late, vec![(1, newest)], "only the newest, once");
    t.advance(cfg.look_window_us * 3);
    assert!(t.looks(2).is_empty(), "nothing more");
    // The sender got no error for it.
    assert!(t.take(1).iter().all(|m| !matches!(m, ServerMsg::Error(_) | ServerMsg::Kicked(_))));
}

#[test]
fn hostile_looks_are_strikes_and_reach_nobody() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(2);
    let good = wire(&ClientMsg::SetLook(look(1, 1)));
    // A slot twice, out of order, past the table; too many parts; a performance number past the last; trailing bytes;
    // cut bytes; a count that claims more than there is.
    let bad: Vec<ClientMsg> = vec![
        ClientMsg::SetLook(CarLook { car: 1, parts: vec![LookPart { slot: 3, hash: 1 }, LookPart { slot: 3, hash: 2 }], perf: [0; 3] }),
        ClientMsg::SetLook(CarLook { car: 1, parts: vec![LookPart { slot: 9, hash: 1 }, LookPart { slot: 3, hash: 2 }], perf: [0; 3] }),
        ClientMsg::SetLook(CarLook { car: 1, parts: vec![LookPart { slot: 0xAA, hash: 1 }], perf: [0; 3] }),
        ClientMsg::SetLook(CarLook {
            car: 1,
            parts: (0..=limits::MAX_LOOK_PARTS as u32 * 2).map(|i| LookPart { slot: i as u8, hash: i }).collect(),
            perf: [0; 3],
        }),
        ClientMsg::SetLook(CarLook { car: 1, parts: vec![], perf: [0, 0, u32::MAX] }),
    ];
    // Each is bytes the decoder refuses: a strike for the sender (a flood of them is a kick), never a look.
    for m in &bad {
        assert!(codec::decode_control::<ClientMsg>(&wire(m)).is_err(), "{m:?}");
    }
    let mut long = good.clone();
    long.push(0);
    let cut = good[..good.len() - 1].to_vec();
    let claims_more = vec![25, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
    for bytes in bad.iter().map(wire).chain([long, cut, claims_more]) {
        t.raw(1, &bytes);
    }
    assert_eq!(t.hub.look_of(1), None, "no hostile look is held");
    assert!(t.looks(2).is_empty(), "and none reached the other player");
    // The decoder is what refuses: none of those bytes is a message.
    assert!(codec::decode_control::<ClientMsg>(&wire(&ClientMsg::SetLook(CarLook { car: 1, parts: vec![], perf: [0, 0, u32::MAX] }))).is_err());
}

/// The documented refusal (docs/developing/room-protocol.md, "Tuned cars"): each hostile look is a strike for its
/// sender and reaches nobody; a flood of them is a kick at `max_strikes`, and the player next to it is untouched.
#[test]
fn a_flood_of_hostile_looks_kicks_the_sender_and_only_the_sender() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(1);
    t.take(2);
    let max = t.hub.config().max_strikes;
    let oversize = wire(&ClientMsg::SetLook(CarLook { car: 1, parts: (0..400u32).map(|i| LookPart { slot: i as u8, hash: i }).collect(), perf: [0; 3] }));
    let good = wire(&ClientMsg::SetLook(look(1, 5)));
    let truncated = good[..good.len() - 2].to_vec();
    let bad = [oversize, truncated];
    for i in 0..max as usize - 1 {
        t.raw(1, &bad[i % 2]);
        assert!(!t.kicked(1), "strike {} is not yet a kick", i + 1);
    }
    t.raw(1, &bad[0]);
    assert!(t.kicked(1), "the {max}th strike is a kick");
    assert!(t.looks(2).is_empty() && t.hub.look_of(1).is_none(), "no hostile look reached anyone");
    // Bob, who sent none of it, still says his look and is heard.
    t.join(3, "cy", 3, ALL);
    t.take(3);
    t.ctl(2, ClientMsg::SetLook(look(2, 9)));
    assert_eq!(t.looks(3), vec![(2, look(2, 9))]);
}

/// A part the sender's table or the receivers' game does not know is only a number to the server: it is passed on
/// as sent (the receiving game falls back to the stock part, tested in the game).
#[test]
fn unknown_parts_are_passed_on_unchanged() {
    let mut t = T::new();
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 2, ALL);
    t.take(2);
    let odd = CarLook { car: 1, parts: vec![LookPart { slot: 0, hash: 0xDEAD_BEEF }, LookPart { slot: 0xA9, hash: 0 }], perf: [u32::MAX, u32::MAX, 0xF] };
    t.ctl(1, ClientMsg::SetLook(odd.clone()));
    assert_eq!(t.looks(2), vec![(1, odd)]);
}

#[test]
fn a_look_from_a_stranger_is_not_a_look_and_everything_sent_decodes() {
    let mut t = T::new();
    // Before any join: nothing to hold.
    t.hub.connect(9, 0);
    t.ctl(9, ClientMsg::SetLook(look(1, 1)));
    t.join(1, "ann", 1, ALL);
    t.join(2, "bob", 1, ALL);
    t.ctl(1, ClientMsg::SetLook(look(1, 7)));
    for o in &t.log {
        if let Out::Control(_, m) = o {
            let f = codec::encode_control(m).unwrap();
            assert_eq!(&codec::decode_control::<ServerMsg>(&f[2..]).unwrap(), m);
        }
    }
}

#[test]
fn an_older_build_is_refused_with_words_before_any_look() {
    let mut t = T::new();
    t.hub.connect(1, 0);
    t.ctl(1, ClientMsg::Hello { version: PROTOCOL_VERSION - 1, build: "old".into() });
    let got = t.take(1);
    assert!(
        got.iter().any(|m| matches!(m, ServerMsg::Refused(RefuseReason::VersionMismatch { server }) if *server == PROTOCOL_VERSION)),
        "{got:?}"
    );
    // And a join without the version exchange is not a player.
    t.ctl(1, ClientMsg::SetLook(look(1, 1)));
    assert!(t.looks(1).is_empty());
}

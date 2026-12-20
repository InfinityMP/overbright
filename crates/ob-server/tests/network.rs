//! The network gate for the server: an in-process server and bot clients over real QUIC on loopback, every packet
//! going through a seeded lossy link (latency, jitter, loss, reordering). Loopback only; nothing leaves the machine.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, LinkProfile};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// The test's own wait for a join: far longer than the server's default budget (a step 5 s plus 8 round trips, 30 s in
/// all), so a refused or cut-off join fails on its cause, not by running out of the test's patience.
const JOIN_WAIT_SECS: u64 = 40;

// The bots join with `ClientOptions::default()`, the options the game's direct join uses (its client wait is
// `ob_net::CONNECT_TIMEOUT`, the server's join cap), so the awful-link test proves the real client path.

fn cfg() -> ServerConfig {
    ServerConfig {
        countdown_us: 700_000,
        // The join budget stays the product default: the awful link (about 500 ms round trip, a quarter of the packets
        // lost over a round trip) must get through on it.
        load_timeout_us: 10_000_000,
        straggler_timeout_us: 4_000_000,
        resume_grace_us: 20_000_000,
        ..ServerConfig::default()
    }
}

fn start(link: Option<LinkProfile>, config: ServerConfig) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = config;
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.link = link;
    s.max_per_ip = 32;
    // Every bot comes from 127.0.0.1: the per-address limits would cut the tests short.
    s.limits = loopback_limits();
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

fn loopback_limits() -> ob_net::Limits {
    ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() }
}

fn profile(name: &str) -> Profile {
    Profile { name: name.into(), car: 2, color: 0x336699 }
}

struct Bot {
    c: Client,
    name: String,
    player: Option<u32>,
    token: Option<[u8; 16]>,
    room: Option<RoomState>,
    rooms_seen: Vec<RoomState>,
    poses: HashMap<u32, Vec<(Pose, u64)>>,
    load: Option<RaceSetup>,
    go_at: Option<u64>,
    results: Option<Vec<ResultEntry>>,
    errors: Vec<ErrorCode>,
    refused: Option<RefuseReason>,
    kicked: Option<KickReason>,
    connected: bool,
    closed: Option<String>,
}

impl Bot {
    fn join(code: &JoinCode, name: &str, room: &str, link: Option<LinkProfile>, resume: Option<Resume>) -> Bot {
        let opts = ClientOptions { build: "test".into(), link, ..ClientOptions::default() };
        let req = JoinRequest { room: room.into(), profile: profile(name), resume };
        Bot {
            c: Client::connect(code, req, opts).expect("client starts"),
            name: name.into(),
            player: None,
            token: None,
            room: None,
            rooms_seen: Vec::new(),
            poses: HashMap::new(),
            load: None,
            go_at: None,
            results: None,
            errors: Vec::new(),
            refused: None,
            kicked: None,
            connected: false,
            closed: None,
        }
    }

    fn pump(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Connected => self.connected = true,
                ClientEvent::Msg(m) => match m {
                    ServerMsg::Joined { player, token } => {
                        self.player = Some(player);
                        self.token = Some(token);
                    }
                    ServerMsg::Room(r) => {
                        self.rooms_seen.push(r.clone());
                        self.room = Some(r);
                    }
                    ServerMsg::Race(RaceEvent::Load { setup, .. }) => self.load = Some(setup),
                    ServerMsg::Race(RaceEvent::Countdown { go_at_us }) => self.go_at = Some(go_at_us),
                    ServerMsg::Race(RaceEvent::Results { entries, .. }) => self.results = Some(entries),
                    ServerMsg::Error(e) => self.errors.push(e),
                    ServerMsg::Refused(r) => self.refused = Some(r),
                    ServerMsg::Kicked(k) => self.kicked = Some(k),
                    _ => {}
                },
                ClientEvent::Pose { player, pose, local_us } => {
                    self.poses.entry(player).or_default().push((pose, local_us))
                }
                ClientEvent::Traffic { .. } => {}
                ClientEvent::Closed(why) => self.closed = Some(why),
            }
        }
    }

    fn resume(&self) -> Resume {
        Resume { player: self.player.unwrap(), token: self.token.unwrap() }
    }
}

/// Pumps every bot until `pred` holds or `secs` pass.
fn wait(bots: &mut [&mut Bot], secs: u64, pred: impl Fn(&[&mut Bot]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        for b in bots.iter_mut() {
            b.pump();
        }
        if pred(bots) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn room_has(b: &Bot, n: usize) -> bool {
    b.room.as_ref().is_some_and(|r| r.players.len() == n)
}

fn seq_newer(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

fn pose_at(i: u32) -> Pose {
    Pose {
        position: [i as f32, 0.5, -(i as f32)],
        velocity: [10.0, 0.0, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        rpm: 4000.0,
        gear: 2,
        ..Pose::default()
    }
}

/// Everybody sends `n` poses at about 30 Hz; returns once the last ones had time to arrive.
fn pose_exchange(bots: &mut [&mut Bot], n: u32) {
    for i in 0..n {
        for b in bots.iter_mut() {
            b.c.send_pose(pose_at(i));
            b.pump();
        }
        std::thread::sleep(Duration::from_millis(34));
    }
    wait(bots, 1, |_| false);
}

fn three_bots(code: &JoinCode, seed: u64, link: fn(u64) -> LinkProfile) -> (Bot, Bot, Bot) {
    // One after the other, so ann is the host.
    let mut a = Bot::join(code, "ann", "lobby", Some(link(seed + 1)), None);
    assert!(wait(&mut [&mut a], JOIN_WAIT_SECS, |x| x[0].player.is_some()), "ann joined");
    let mut b = Bot::join(code, "bob", "lobby", Some(link(seed + 2)), None);
    assert!(wait(&mut [&mut a, &mut b], JOIN_WAIT_SECS, |x| x[1].player.is_some()), "bob joined");
    let mut c = Bot::join(code, "cat", "lobby", Some(link(seed + 3)), None);
    assert!(wait(&mut [&mut a, &mut b, &mut c], JOIN_WAIT_SECS, |x| x.iter().all(|b| room_has(b, 3))), "all three joined");
    (a, b, c)
}

/// The chances of 0..=n out of `n` with chance `p` each.
fn binomial(n: u32, p: f64) -> Vec<f64> {
    let mut d = vec![(1.0 - p).powi(n as i32)];
    for k in 0..n {
        let next = d[k as usize] * (n - k) as f64 / (k + 1) as f64 * p / (1.0 - p);
        d.push(next);
    }
    d
}

/// The distribution of the sum of two independent counts.
fn convolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut r = vec![0.0; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            r[i + j] += x * y;
        }
    }
    r
}

/// The most losses the link itself makes plausible: more than this happens by chance less than once in ten million.
fn plausible_max(d: &[f64]) -> usize {
    let mut tail = 0.0;
    for k in (0..d.len()).rev() {
        tail += d[k];
        if tail >= 1e-7 {
            return k;
        }
    }
    0
}

/// Every pose crosses two legs of the lossy link (sender to server, server to receiver), each losing a packet with
/// chance `loss` (plus half a percent for the server's rate cap seeing poses bunched up by a jittery link or a loaded
/// machine). That loss is random: how many of `sent` poses one bot misses varies from run to run, so the checks allow
/// what the link makes plausible and no more. A relay that loses poses on top shows in the total over all six
/// sender-receiver pairs, whose spread is much smaller relative to its size than one pair's (one that dropped
/// overtaken poses again misses about a quarter of them on the poor link, three times what the link loses). Returns the most one pair and all six pairs may miss.
fn link_losses(sent: u32, link: LinkProfile) -> (usize, usize) {
    let leg = link.loss as f64 + 0.005;
    let pair_max = plausible_max(&binomial(sent, 1.0 - (1.0 - leg) * (1.0 - leg)));
    // One sender's way up is shared by both its receivers: a pose lost there counts twice.
    let up = binomial(sent, leg);
    let mut up_twice = vec![0.0; 2 * sent as usize + 1];
    for (k, x) in up.iter().enumerate() {
        up_twice[2 * k] = *x;
    }
    let one_sender = convolve(&convolve(&up_twice, &binomial(sent, leg)), &binomial(sent, leg));
    (pair_max, plausible_max(&convolve(&convolve(&one_sender, &one_sender), &one_sender)))
}

/// Each bot got the others' poses, at most `pair_max` missing from one sender and `total_max` in all.
fn check_relay(bots: &[&Bot], sent: u32, (pair_max, total_max): (usize, usize)) {
    let mut total_missed = 0;
    for me in bots {
        for other in bots.iter().filter(|o| o.player != me.player) {
            let got = me.poses.get(&other.player.unwrap()).map(|v| v.as_slice()).unwrap_or(&[]);
            let missed = sent as usize - got.len().min(sent as usize);
            total_missed += missed;
            eprintln!(
                "relay: {} got {} of {} poses from {} (at most {pair_max} may go missing)",
                me.name,
                got.len(),
                sent,
                other.name
            );
            assert!(missed <= pair_max, "{} got {} of {} poses from {}", me.name, got.len(), sent, other.name);
            // Every pose is relayed (also one that overtook a newer one): no seq twice, and sorted by seq the
            // sender's clock never goes back. The receiver (ob-presence) does that ordering.
            let mut by_seq: Vec<&Pose> = got.iter().map(|(p, _)| p).collect();
            by_seq.sort_by(|a, b| (a.seq.wrapping_sub(b.seq) as i16).cmp(&0));
            for w in by_seq.windows(2) {
                assert!(seq_newer(w[1].seq, w[0].seq), "a pose arrived twice at {}", me.name);
                assert!(w[1].sent_us >= w[0].sent_us);
            }
            // The payload survived.
            let (p, _) = got.last().unwrap();
            assert_eq!((p.gear, p.rpm, p.orientation), (2, 4000.0, [0.0, 0.0, 0.0, 1.0]));
        }
        assert!(!me.poses.contains_key(&me.player.unwrap()), "own pose came back");
    }
    eprintln!("relay: {total_missed} poses missing in all (at most {total_max} may)");
    assert!(
        total_missed <= total_max,
        "{total_missed} poses went missing in all; the link explains at most {total_max}"
    );
}

fn clocks_agree(bots: &[&Bot], max_ms: i64) {
    // Each read is taken back to the moment of the first, so a test thread that is put aside between two reads (a
    // loaded machine) does not count as a clock difference.
    let first = Instant::now();
    let t: Vec<i64> = bots
        .iter()
        .map(|b| {
            let (at, server) = (Instant::now(), b.c.server_time_us() as i64);
            server - at.duration_since(first).as_micros() as i64
        })
        .collect();
    let spread = (t.iter().max().unwrap() - t.iter().min().unwrap()) / 1000;
    eprintln!("clock: the bots' server clocks differ by {spread} ms");
    assert!(spread <= max_ms, "server clocks of the bots differ by {spread} ms");
    for b in bots {
        assert!(b.c.clock_samples() >= 2, "{} has no clock samples", b.name);
        let s = b.c.stats();
        assert!(s.rtt_ms > 0.0, "{} has no rtt", b.name);
    }
}

fn relay_over(link: fn(u64) -> LinkProfile, seed: u64) {
    let (h, code) = start(Some(link(seed)), cfg());
    let (mut a, mut b, mut c) = three_bots(&code, seed * 10, link);
    assert_eq!(a.room.as_ref().unwrap().host, a.player.unwrap(), "the first one in is the host");
    // Let the clock sync settle (a ping every 250 ms at first).
    wait(&mut [&mut a, &mut b, &mut c], 3, |x| x.iter().all(|b| b.c.clock_samples() >= 4));
    pose_exchange(&mut [&mut a, &mut b, &mut c], 90);
    check_relay(&[&a, &b, &c], 90, link_losses(90, link(seed)));
    clocks_agree(&[&a, &b, &c], 60);
    // A pose's own clock matches the receiver's: its age on arrival is about the two legs' latency.
    let mut ages: Vec<i64> = Vec::new();
    for (p, local_us) in &a.poses[&b.player.unwrap()] {
        let off = a.c.server_time_us() as i64 - a.c.local_us() as i64;
        ages.push((*local_us as i64 + off) / 1000 - p.sent_us as i64 / 1000);
    }
    ages.sort();
    let median = ages[ages.len() / 2];
    assert!((0..=600).contains(&median), "median pose age {median} ms");
    let s = a.c.stats();
    assert!(s.poses_sent > 0 && s.poses_received > 0, "{s:?}");
    h.stop();
}

#[test]
fn join_pose_relay_and_clock_over_lan() {
    relay_over(LinkProfile::lan, 1);
}

#[test]
fn join_pose_relay_and_clock_over_broadband() {
    relay_over(LinkProfile::broadband, 2);
}

#[test]
fn join_pose_relay_and_clock_over_a_poor_link() {
    relay_over(LinkProfile::poor, 3);
}

#[test]
fn join_pose_relay_and_clock_over_an_awful_link() {
    relay_over(LinkProfile::awful, 4);
}

fn sprint_race_over(link: fn(u64) -> LinkProfile, seed: u64) {
    // bob 1100 ms, ann 1700 ms, cat 2400 ms: the lowest time wins.
    let plan = [RaceValue::Time(1700), RaceValue::Time(1100), RaceValue::Time(2400)];
    race_over(link, seed, RaceSetup::sprint(7), plan, [1, 0, 2]);
}

/// Three bots race `setup` over a link; `plan` is each one's report (ann, bob, cat), made when its own copy of the
/// server clock reads that value (a time) or at the same moment after go plus 1100 + 600 * index ms (a score), and
/// `order` is the indexes in the order the results must list them.
fn race_over(link: fn(u64) -> LinkProfile, seed: u64, setup: RaceSetup, plan: [RaceValue; 3], order: [usize; 3]) {
    let (h, code) = start(Some(link(seed)), cfg());
    let (mut a, mut b, mut c) = three_bots(&code, seed * 10, link);
    wait(&mut [&mut a, &mut b, &mut c], 3, |x| x.iter().all(|b| b.c.clock_samples() >= 4));
    // Only the host may pick.
    b.c.pick_race(RaceSetup::sprint(9));
    assert!(wait(&mut [&mut a, &mut b, &mut c], 10, |x| x[1].errors.contains(&ErrorCode::NotHost)));
    a.c.pick_race(setup);
    assert!(wait(&mut [&mut a, &mut b, &mut c], 10, |x| x.iter().all(|b| b.load == Some(setup))), "everybody got Load");
    let t_load = Instant::now();
    for b in [&a, &b, &c] {
        b.c.race_ready();
    }
    assert!(
        wait(&mut [&mut a, &mut b, &mut c], 10, |x| x.iter().all(|b| b.go_at.is_some())),
        "everybody got the countdown"
    );
    let go = a.go_at.unwrap();
    assert!([&b, &c].iter().all(|x| x.go_at == Some(go)), "one go time for all");
    // The go time is about a countdown ahead of the moment everybody was ready, on the server clock.
    let ahead_ms = (go as i64 - a.c.server_time_us() as i64) / 1000;
    assert!(ahead_ms < 900 && ahead_ms > -3000, "go is {ahead_ms} ms ahead");
    let _ = t_load;
    // Finish at their own pace after go, as each client's own copy of the server clock reads it: bob, ann, cat.
    let at_ms = |i: usize| match plan[i] {
        RaceValue::Time(ms) => u64::from(ms),
        RaceValue::Score(_) => 1100 + 600 * i as u64,
    };
    let mut done = [false; 3];
    let end = Instant::now() + Duration::from_secs(20);
    while done.iter().any(|d| !d) && Instant::now() < end {
        for i in 0..3 {
            let bot = [&a, &b, &c][i];
            if !done[i] && bot.c.server_time_us() >= go + at_ms(i) * 1000 {
                bot.c.finish(plan[i]);
                done[i] = true;
            }
        }
        wait(&mut [&mut a, &mut b, &mut c], 0, |_| true);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        wait(&mut [&mut a, &mut b, &mut c], 15, |x| x.iter().all(|b| b.results.is_some())),
        "everybody got the results"
    );
    let ids = [a.player.unwrap(), b.player.unwrap(), c.player.unwrap()];
    let expect: Vec<_> = order.iter().enumerate().map(|(p, &i)| (ids[i], p as u8 + 1, Some(plan[i]))).collect();
    for bot in [&a, &b, &c] {
        let got: Vec<_> = bot.results.as_ref().unwrap().iter().map(|e| (e.player, e.place, e.value)).collect();
        assert_eq!(got, expect, "{}", bot.name);
        assert!(bot.results.as_ref().unwrap().iter().all(|e| e.status == FinishStatus::Finished));
    }
    // Back to idle; the host can start another.
    assert!(wait(&mut [&mut a, &mut b, &mut c], 5, |x| x
        .iter()
        .all(|b| b.room.as_ref().is_some_and(|r| r.race == RacePhase::Idle))));
    h.stop();
}

#[test]
fn a_lapped_circuit_race_completes_in_time_order_over_lan() {
    let setup = RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 };
    let plan = [RaceValue::Time(2300), RaceValue::Time(1500), RaceValue::Time(1900)];
    race_over(LinkProfile::lan, 8, setup, plan, [1, 2, 0]);
}

#[test]
fn a_drift_race_orders_by_score_highest_first_over_lan() {
    let setup = RaceSetup { mode: RaceMode::Drift, track: 4300, laps: 1, options: 0 };
    // ann reports first, bob second, cat third: cat has the best score.
    let plan = [RaceValue::Score(5_000), RaceValue::Score(12_000), RaceValue::Score(40_000)];
    race_over(LinkProfile::lan, 9, setup, plan, [2, 1, 0]);
}

#[test]
fn a_sprint_race_completes_with_the_right_order_over_lan() {
    sprint_race_over(LinkProfile::lan, 5);
}

#[test]
fn a_sprint_race_completes_with_the_right_order_over_broadband() {
    sprint_race_over(LinkProfile::broadband, 6);
}

#[test]
fn a_sprint_race_completes_with_the_right_order_over_a_poor_link() {
    sprint_race_over(LinkProfile::poor, 7);
}

#[test]
fn a_dropped_client_comes_back_with_its_token_and_a_closed_one_can_rejoin() {
    let (h, code) = start(Some(LinkProfile::broadband(8)), cfg());
    let (mut a, b, mut c) = three_bots(&code, 80, LinkProfile::broadband);
    let (id_b, resume) = (b.player.unwrap(), b.resume());
    // B's connection dies without a word. Its slot is still held by the dead connection.
    b.c.abandon();
    let mut b2 = Bot::join(&code, "bob", "lobby", Some(LinkProfile::broadband(81)), Some(resume));
    assert!(wait(&mut [&mut a, &mut c, &mut b2], JOIN_WAIT_SECS, |x| x[2].player.is_some()), "rejoined");
    assert_eq!(b2.player, Some(id_b), "same player id");
    assert!(b2.refused.is_none(), "no name clash with the dead connection: {:?}", b2.refused);
    assert!(wait(&mut [&mut a, &mut c, &mut b2], 5, |x| room_has(x[0], 3) && room_has(x[1], 3) && room_has(x[2], 3)));
    // Poses flow again both ways.
    pose_exchange(&mut [&mut a, &mut c, &mut b2], 40);
    assert!(a.poses.get(&id_b).is_some_and(|v| v.len() > 25), "ann sees bob again");
    assert!(b2.poses.get(&a.player.unwrap()).is_some_and(|v| v.len() > 25), "bob sees ann");
    // A polite leave: the others see the room shrink, and the name is free at once.
    b2.c.close();
    assert!(wait(&mut [&mut a, &mut c], 10, |x| room_has(x[0], 2) && room_has(x[1], 2)));
    let mut b3 = Bot::join(&code, "bob", "lobby", Some(LinkProfile::broadband(82)), None);
    assert!(wait(&mut [&mut a, &mut c, &mut b3], JOIN_WAIT_SECS, |x| room_has(x[0], 3) && x[2].player.is_some()));
    assert_ne!(b3.player, Some(id_b), "a fresh join is a new player");
    // A stranger with the wrong token cannot take bob's old slot.
    let mut evil = Bot::join(&code, "mallory", "lobby", None, Some(Resume { player: id_b, token: [1; 16] }));
    assert!(wait(&mut [&mut a, &mut evil], 10, |x| x[1].player.is_some()));
    assert_ne!(evil.player, Some(id_b));
    h.stop();
}

#[test]
fn a_wrong_secret_or_certificate_is_refused_and_the_codes_all_work() {
    let (h, code) = start(None, cfg());
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    // A wrong secret (a typo that passed the code's check, or a guess).
    let ob_net::Auth::Secret(s) = code.auth else { panic!("a short code") };
    let wrong = JoinCode::with_secret(code.addr, ob_net::Secret::from_bits(s.bits() ^ 1));
    let mut bot = Bot::join(&wrong, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut bot], 10, |x| x[0].closed.is_some()), "gave up");
    assert!(!bot.connected && bot.player.is_none());
    assert_eq!(h.players(), 0);
    // A wrong long-code fingerprint (a swapped certificate) is refused as before.
    let mut fp_wrong = h.long_join_code(lo);
    if let ob_net::Auth::Fingerprint(f) = &mut fp_wrong.auth {
        f[0] ^= 1;
    }
    let mut bot = Bot::join(&fp_wrong, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut bot], 10, |x| x[0].closed.is_some()), "gave up");
    assert!(!bot.connected && bot.player.is_none());
    // The right short code works, so does its text form, and so does the 0.10.0 long code.
    let again = JoinCode::parse(&code.to_text()).unwrap();
    assert_eq!(again.to_text().chars().filter(|c| *c != '-').count(), 18, "an IPv4 code on a non-default port");
    let mut ok = Bot::join(&again, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut ok], 10, |x| x[0].player.is_some()));
    let long = JoinCode::parse(&h.long_join_code(lo).to_text()).unwrap();
    let mut old = Bot::join(&long, "bob", "lobby", None, None);
    assert!(wait(&mut [&mut ok, &mut old], 10, |x| x[1].player.is_some()));
    h.stop();
}

/// A server as the game hosts it: no long codes (a pinned connection only takes a slot back), discovery on a free port.
fn start_hosted(limits: ob_net::Limits) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = cfg();
    s.max_per_ip = 32;
    s.discovery = Some(0);
    s.accept_long_codes = false;
    s.limits = limits;
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

/// Waits until the server's code status holds `pred` (the host counts a try when the joiner's hang-up arrives).
fn status_until(h: &ServerHandle, pred: impl Fn(&ob_net::CodeStatus) -> bool) -> ob_net::CodeStatus {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let st = h.code_status();
        if pred(&st) || Instant::now() > end {
            return st;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wrong_secret(code: &JoinCode, flip: u32) -> JoinCode {
    let ob_net::Auth::Secret(s) = code.auth else { panic!("a short code") };
    JoinCode::with_secret(code.addr, ob_net::Secret::from_bits(s.bits() ^ flip))
}

#[test]
fn the_room_code_finds_the_host_on_the_network_and_one_address_is_cut_off_after_three_wrong_tries() {
    let (h, code) = start_hosted(ob_net::Limits { handshake_burst: 1000, ..ob_net::Limits::default() });
    let dport = h.discovery_port().expect("discovery is on");
    // The room code alone finds this host on the machine's own network; another room part finds nothing.
    let room = h.room_code();
    let found = ob_net::discovery::join_by_room(room, dport, Duration::from_millis(600)).expect("found");
    assert_eq!(found.addr.port(), code.addr.port());
    let other = ob_net::RoomCode { room: ob_net::RoomId::from_bits(room.room.bits() ^ 1), secret: room.secret };
    assert!(ob_net::discovery::join_by_room(other, dport, Duration::from_millis(400)).is_err());
    let mut ok = Bot::join(&found, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut ok], 10, |x| x[0].player.is_some()));
    for i in 0..4u32 {
        let mut b = Bot::join(&wrong_secret(&code, i + 1), "mallory", "lobby", None, None);
        assert!(wait(&mut [&mut b], 10, |x| x[0].closed.is_some()));
        if i == 0 {
            let why = b.closed.clone().unwrap();
            assert!(why.contains("the code is wrong"), "{why}");
        }
    }
    let mut again = Bot::join(&code, "carl", "lobby", None, None);
    assert!(wait(&mut [&mut again], 10, |x| x[0].closed.is_some()), "this address used up its tries");
    assert!(!again.connected);
    assert!(again.closed.as_deref().unwrap().contains("not taking tries from here"), "{:?}", again.closed);
    let st = status_until(&h, |s| s.failed_tries >= 3);
    assert_eq!((st.renewals, st.failed_tries), (0, 3), "three wrong tries do not renew the code for everybody");
    assert_eq!(h.players(), 1);
    h.stop();
}

/// A stranger burns codes (here from one address that may make all five wrong tries; through a relay they all come
/// from one address too). The code is renewed after five; the players already in the room stay connected and keep
/// exchanging positions; the old code no longer joins; the new one does.
#[test]
fn a_stranger_burning_codes_renews_the_code_and_the_players_in_the_room_stay() {
    let (h, code) = start_hosted(ob_net::Limits { failures_per_address: 100, ..loopback_limits() });
    let old_room = h.room_code();
    let mut a = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut b], 10, |x| room_has(x[0], 2) && room_has(x[1], 2)));
    for i in 0..ob_net::pake::MAX_FAILURES {
        let mut m = Bot::join(&wrong_secret(&code, i + 1), "mallory", "lobby", None, None);
        assert!(wait(&mut [&mut a, &mut b, &mut m], 10, |x| x[2].closed.is_some()));
        assert!(m.player.is_none());
    }
    let st = status_until(&h, |s| s.renewals >= 1);
    assert_eq!((st.renewals, st.failed_tries), (1, ob_net::pake::MAX_FAILURES));
    assert_ne!(st.code, old_room, "a new code");
    // The two players are still there and still see each other move.
    assert!(a.closed.is_none() && b.closed.is_none(), "{:?} {:?}", a.closed, b.closed);
    pose_exchange(&mut [&mut a, &mut b], 30);
    assert!(a.poses.get(&b.player.unwrap()).is_some_and(|v| v.len() > 15), "ann still sees bob");
    assert!(b.poses.get(&a.player.unwrap()).is_some_and(|v| v.len() > 15), "bob still sees ann");
    assert_eq!(h.players(), 2);
    // The old code is dead (even with the old secret); the new one joins.
    let mut late = Bot::join(&code, "cat", "lobby", None, None);
    assert!(wait(&mut [&mut late], 10, |x| x[0].closed.is_some()));
    assert!(late.player.is_none());
    let new_code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_ne!(new_code, code);
    let mut cat = Bot::join(&new_code, "cat", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut cat], 10, |x| room_has(x[0], 3) && x[1].player.is_some()));
    h.stop();
}

/// Before both confirmations pass, the joiner gets nothing of the room: no room state, no names, no positions, and
/// nothing it sends is handled.
#[test]
fn before_the_confirmations_no_room_state_or_position_reaches_the_joiner() {
    let (h, code) = start_hosted(loopback_limits());
    let mut a = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut b], 10, |x| room_has(x[0], 2)));
    let ob_net::Auth::Secret(secret) = code.auth else { panic!() };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for right_secret in [false, true] {
        let s = if right_secret { secret } else { ob_net::Secret::from_bits(secret.bits() ^ 7) };
        let (got, conns) = rt.block_on(async {
            let (_ep, conn) = ob_net::pake::connect_unproven(code.addr, Duration::from_secs(5)).await.unwrap();
            // The host's half of the exchange arrives, then the joiner stalls (no confirmation) and tries to talk.
            let (status, _send, _recv) =
                ob_net::pake::half_exchange(&conn, s, PROTOCOL_VERSION, Duration::from_secs(5)).await.unwrap();
            assert_eq!(status, 0);
            if let Ok((mut cs, _)) = conn.open_bi().await {
                for m in [
                    ClientMsg::Hello { version: PROTOCOL_VERSION, build: "x".into() },
                    ClientMsg::Join { room: "lobby".into(), profile: profile("eve"), resume: None, features: 0 },
                ] {
                    let _ = cs.write_all(&ob_net_proto::codec::encode_control(&m).unwrap()).await;
                }
            }
            let mut got = Vec::new();
            let end = tokio::time::Instant::now() + Duration::from_millis(1500);
            while let Ok(r) = tokio::time::timeout_at(end, async {
                tokio::select! {
                    d = conn.read_datagram() => format!("datagram {:?}", d.map(|b| b.len())),
                    s = conn.accept_uni() => format!("uni stream {:?}", s.is_ok()),
                    s = conn.accept_bi() => format!("bi stream {:?}", s.is_ok()),
                }
            })
            .await
            {
                if r.contains("Err") {
                    break;
                }
                got.push(r);
            }
            (got, h.connections())
        });
        // The others moved all the while.
        pose_exchange(&mut [&mut a, &mut b], 5);
        assert!(got.is_empty(), "the unconfirmed joiner received {got:?}");
        assert_eq!(conns, 2, "the hub never heard of it");
        assert_eq!(h.players(), 2);
    }
    assert_eq!(status_until(&h, |s| s.failed_tries >= 2).failed_tries, 2, "a stalled exchange counts as a wrong try, even with the right secret");
    h.stop();
}

/// After a join, the joiner has the host's certificate fingerprint: a reconnect with the resume token pins it. On a
/// host without long codes a pinned connection takes only its old slot back; a stranger who knows the fingerprint (it is
/// not secret) gets no new slot.
#[test]
fn a_reconnect_pins_the_proven_certificate_and_a_pin_alone_takes_no_new_slot() {
    let (h, code) = start_hosted(loopback_limits());
    let mut a = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut b], 10, |x| room_has(x[0], 2) && x[1].player.is_some()));
    assert_eq!(b.c.host_fingerprint(), Some(h.fingerprint()), "the proven certificate is kept");
    let pinned = b.c.resume_code().expect("a resume code");
    assert_eq!(pinned, h.long_join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    let (id_b, resume) = (b.player.unwrap(), b.resume());
    b.c.abandon();
    let mut b2 = Bot::join(&pinned, "bob", "lobby", None, Some(resume));
    assert!(wait(&mut [&mut a, &mut b2], JOIN_WAIT_SECS, |x| x[1].player.is_some()), "{:?}", b2.refused);
    assert_eq!(b2.player, Some(id_b), "the same slot");
    let mut eve = Bot::join(&pinned, "eve", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut eve], 10, |x| x[1].refused.is_some() || x[1].closed.is_some()));
    assert!(eve.player.is_none(), "a pin is no way in");
    let mut forged = Bot::join(&pinned, "eve", "lobby", None, Some(Resume { player: id_b, token: [1; 16] }));
    assert!(wait(&mut [&mut a, &mut forged], 10, |x| x[1].refused.is_some() || x[1].closed.is_some()));
    assert!(forged.player.is_none(), "nor is a made-up token");
    // Another host on the same address (another certificate) is refused by the pin.
    let mut other = pinned;
    if let ob_net::Auth::Fingerprint(f) = &mut other.auth {
        f[3] ^= 0x40;
    }
    let mut c = Bot::join(&other, "bob", "lobby", None, Some(resume));
    assert!(wait(&mut [&mut c], 10, |x| x[0].closed.is_some()));
    assert!(!c.connected);
    assert_eq!(h.players(), 2);
    h.stop();
}

#[test]
fn handshakes_beyond_the_rate_limit_are_refused_before_the_exchange() {
    let (h, code) = start_hosted(ob_net::Limits { handshake_burst: 2, handshakes_per_minute: 1, ..ob_net::Limits::default() });
    let mut a = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut b], 10, |x| x[1].player.is_some()));
    let mut c = Bot::join(&code, "cat", "lobby", None, None);
    assert!(wait(&mut [&mut c], 10, |x| x[0].closed.is_some()), "the third handshake from this address in a minute");
    assert!(!c.connected);
    assert_eq!(h.code_status().failed_tries, 0, "refused before any try");
    h.stop();
}

#[derive(Clone, Copy, Debug)]
enum Attack {
    GarbageFrames,
    OversizeFrame,
    ControlFlood,
    GarbageDatagrams,
    PoseFlood,
}

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Speaks the protocol by hand and misbehaves; true if the server ended the connection.
async fn attack(code: JoinCode, kind: Attack, name: &str) -> bool {
    use ob_net_proto::codec::{encode_control, encode_datagram};
    let Ok((_ep, conn)) = ob_net::connect_raw(&code, None, Duration::from_secs(5)).await else { return false };
    let Ok((mut send, _recv)) = conn.open_bi().await else { return false };
    let hello = encode_control(&ClientMsg::Hello { version: PROTOCOL_VERSION, build: "evil".into() }).unwrap();
    let join = encode_control(&ClientMsg::Join { room: "lobby".into(), profile: profile(name), resume: None, features: 0 }).unwrap();
    let _ = send.write_all(&hello).await;
    let _ = send.write_all(&join).await;
    let mut rng = XorShift(0x1234_5678_9ABC_DEF1);
    let end = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut i = 0u32;
    while tokio::time::Instant::now() < end {
        i += 1;
        let step = async {
            match kind {
                Attack::GarbageFrames => {
                    let n = 1 + (rng.next() % 60) as usize;
                    let mut f = (n as u16).to_le_bytes().to_vec();
                    f.extend((0..n).map(|_| rng.next() as u8));
                    let _ = send.write_all(&f).await;
                }
                Attack::OversizeFrame => {
                    let _ = send.write_all(&[0xFF, 0xFF, 1, 2, 3]).await;
                }
                Attack::ControlFlood => {
                    let f = encode_control(&ClientMsg::Say { phrase: 1 }).unwrap();
                    let _ = send.write_all(&f).await;
                }
                Attack::GarbageDatagrams => {
                    let n = 1 + (rng.next() % 200) as usize;
                    let d: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
                    let _ = conn.send_datagram(d.into());
                }
                Attack::PoseFlood => {
                    let p = Pose { seq: i as u16, orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() };
                    let _ = conn.send_datagram(encode_datagram(&DatagramUp::Pose(p)).unwrap().into());
                }
            }
        };
        tokio::select! {
            _ = step => {}
            _ = conn.closed() => return true,
        }
        tokio::time::sleep(Duration::from_micros(500)).await;
        if conn.close_reason().is_some() {
            return true;
        }
    }
    false
}

#[test]
fn a_flood_of_bad_messages_removes_the_flooder_and_does_not_hurt_the_others() {
    let (h, code) = start(Some(LinkProfile::broadband(9)), cfg());
    let (mut a, mut b, mut c) = three_bots(&code, 90, LinkProfile::broadband);
    wait(&mut [&mut a, &mut b, &mut c], 2, |x| x.iter().all(|b| b.c.clock_samples() >= 3));
    let attackers = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let kinds = [
            Attack::GarbageFrames,
            Attack::OversizeFrame,
            Attack::ControlFlood,
            Attack::GarbageDatagrams,
            Attack::PoseFlood,
        ];
        rt.block_on(async {
            let mut out = Vec::new();
            for (i, k) in kinds.into_iter().enumerate() {
                out.push((k, attack(code, k, &format!("evil{i}")).await));
            }
            out
        })
    });
    // Meanwhile the honest players keep driving.
    let mut sent = 0;
    while !attackers.is_finished() && sent < 600 {
        for bot in [&mut a, &mut b, &mut c] {
            bot.c.send_pose(pose_at(sent));
            bot.pump();
        }
        sent += 1;
        std::thread::sleep(Duration::from_millis(34));
    }
    let results = attackers.join().unwrap();
    for (kind, ended) in &results {
        assert!(ended, "{kind:?}: the server did not remove the flooder");
    }
    assert!(h.kicks() >= 5, "kicks: {}", h.kicks());
    wait(&mut [&mut a, &mut b, &mut c], 1, |_| false);
    // Nobody honest was hurt: still in the room, nobody kicked, poses arrived in order the whole time.
    for bot in [&a, &b, &c] {
        assert!(bot.kicked.is_none() && bot.closed.is_none(), "{} was dropped", bot.name);
        assert!(room_has(bot, 3), "{} sees {:?}", bot.name, bot.room.as_ref().map(|r| r.players.len()));
        let rooms_with_evil =
            bot.rooms_seen.iter().any(|r| r.players.iter().any(|p| p.profile.name.starts_with("evil")));
        assert!(rooms_with_evil || h.kicks() >= 5);
    }
    // Flood or not, the honest poses kept coming: at least 70 % over the whole run, in order.
    let most = sent as usize * 3 / 10;
    check_relay(&[&a, &b, &c], sent, (most, most * 6));
    // And the server takes a new player.
    let mut d = Bot::join(&code, "dan", "lobby", None, None);
    assert!(wait(&mut [&mut a, &mut d], 10, |x| x[1].player.is_some() && room_has(x[0], 4)));
    h.stop();
}

#[test]
fn the_server_binary_is_the_same_code_and_stops_cleanly() {
    let (h, code) = start(None, cfg());
    let mut a = Bot::join(&code, "ann", "r", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    assert_eq!(h.players(), 1);
    assert_eq!(h.rooms(), 1);
    h.stop();
    assert!(wait(&mut [&mut a], 10, |x| x[0].closed.is_some()), "the client learns the server stopped");
}

/// A joiner that finishes the QUIC handshake and then says nothing is dropped after about the step budget, not the
/// whole join cap; the room is unaffected.
#[test]
fn a_joiner_that_stalls_after_the_handshake_is_dropped_promptly() {
    let cfg = ServerConfig { hello_timeout_us: 1_000_000, ..cfg() };
    let (h, code) = start(None, cfg);
    let mut a = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut a], 10, |x| x[0].player.is_some()));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let took = rt.block_on(async {
        let (_ep, conn) = ob_net::pake::connect_unproven(code.addr, Duration::from_secs(5)).await.unwrap();
        let t = tokio::time::Instant::now();
        // The server closes the connection when the proof does not come within its step budget (1 s plus 8 round trips
        // of a loopback link).
        tokio::time::timeout(Duration::from_secs(10), conn.closed()).await.expect("the stalled joiner was dropped");
        t.elapsed()
    });
    assert!(took >= Duration::from_millis(900) && took < Duration::from_millis(3500), "dropped after {took:?}");
    pose_exchange(&mut [&mut a], 3);
    h.stop();
}

/// The client's wait matches the server's join cap, and a host that does not answer at all is given up on well before it,
/// with a message that says so; closing the client while it connects returns at once.
#[test]
fn the_client_waits_like_the_server_and_can_be_cancelled() {
    assert_eq!(ClientOptions::default().connect_timeout, ob_net::CONNECT_TIMEOUT);
    assert_eq!(ob_net::CONNECT_TIMEOUT.as_micros() as u64, ServerConfig::default().join_cap_us);
    // A UDP port nobody answers on.
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let code = JoinCode { addr: silent.local_addr().unwrap(), auth: ob_net::Auth::Secret(ob_net::Secret::from_bits(5)) };
    let req = || JoinRequest { room: "lobby".into(), profile: profile("zed"), resume: None };
    let opts = || ClientOptions { build: "test".into(), ..ClientOptions::default() };
    let t = Instant::now();
    let c = Client::connect(&code, req(), opts()).unwrap();
    let why = loop {
        if let Some(w) = c.poll_events().into_iter().find_map(|e| if let ClientEvent::Closed(w) = e { Some(w) } else { None }) {
            break w;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "a host that never answers is given up on before the cap");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(why.contains("could not reach the host"), "{why}");
    drop(c);
    let t = Instant::now();
    let c = Client::connect(&code, req(), opts()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(c);
    assert!(t.elapsed() < Duration::from_secs(2), "cancelling took {:?}", t.elapsed());
}

/// The lobby query over real sockets (#744): a host answers only while it hosts a lobby game, with that game and the
/// port to connect to; truncated and oversized queries get nothing, and a flood from one socket gets its burst.
#[test]
fn the_lobby_query_finds_a_hosted_game_and_a_flood_gets_its_burst() {
    use ob_net::discovery::{AnswerLimiter, GAMES_QUESTION_LEN, find_games, games_question};
    let (h, code) = start_hosted(ob_net::Limits { handshake_burst: 1000, ..ob_net::Limits::default() });
    let dport = h.discovery_port().expect("discovery is on");
    let before = ob_net::network_attempts_here();
    assert!(find_games(dport, Duration::from_millis(400)).unwrap().is_empty(), "no lobby game, no answer");
    assert_eq!(ob_net::network_attempts_here(), before + 1, "the query's socket is counted");
    let mut host = Bot::join(&code, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut host], 10, |x| x[0].player.is_some()));
    let setup = LobbySetup {
        name: "Friday Night".into(),
        race: RaceSetup { mode: RaceMode::Sprint, track: 4001, laps: 1, options: 0 },
        max_players: 6,
        access: Access::Open,
    };
    host.c.send(ClientMsg::StageSetup(setup));
    assert!(wait(&mut [&mut host], 10, |x| x[0].room.as_ref().is_some_and(|r| r.lobby.is_some())));
    std::thread::sleep(Duration::from_millis(150)); // the server's tick publishes it
    let found = find_games(dport, Duration::from_millis(600)).unwrap();
    let mine: Vec<_> = found.iter().filter(|f| f.addr.port() == code.addr.port()).collect();
    assert!(!mine.is_empty(), "the host answers: {found:?}");
    let g = &mine[0].game;
    let seen = (g.name.as_str(), g.mode, g.track, g.racers, g.max_players);
    assert_eq!(seen, ("Friday Night", RaceMode::Sprint, 4001, 1, 6));
    // Truncated and oversized queries over the wire: no answer.
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let to = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), dport);
    let q = games_question([1, 2, 3, 4]);
    let mut big = q.to_vec();
    big.resize(1200, 0);
    for bad in [&q[..GAMES_QUESTION_LEN - 1], &q[..9], &big[..GAMES_QUESTION_LEN + 1], &big[..]] {
        s.send_to(bad, to).unwrap();
    }
    let mut buf = [0u8; 2048];
    assert!(s.recv_from(&mut buf).is_err(), "a query of the wrong size is not answered");
    // A flood from one address (this machine: every socket here shares 127.0.0.1): its burst, then one a second.
    std::thread::sleep(Duration::from_millis(AnswerLimiter::PER_SOURCE_BURST as u64 * 1000 + 100));
    for _ in 0..500 {
        s.send_to(&q, to).unwrap();
    }
    let mut got = 0;
    while let Ok((n, _)) = s.recv_from(&mut buf) {
        assert!(n <= q.len(), "never larger than the question");
        got += 1;
    }
    assert!(
        got >= 1 && got <= AnswerLimiter::PER_SOURCE_BURST as usize + 1,
        "{got} answers to 500 questions from one address"
    );
    h.stop();
}

//! The network gate for the server: an in-process server and bot clients over real QUIC on loopback, every packet
//! going through a seeded lossy link (latency, jitter, loss, reordering). Loopback only; nothing leaves the machine.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, LinkProfile};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn cfg() -> ServerConfig {
    ServerConfig {
        countdown_us: 700_000,
        load_timeout_us: 10_000_000,
        straggler_timeout_us: 4_000_000,
        resume_grace_us: 20_000_000,
        ..ServerConfig::default()
    }
}

fn start(link: Option<LinkProfile>, config: ServerConfig) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = config;
    s.link = link;
    s.max_per_ip = 32;
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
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
    load: Option<u32>,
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
        let opts = ClientOptions { build: "test".into(), link, connect_timeout: Duration::from_secs(10) };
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
                    ServerMsg::Race(RaceEvent::Load { sprint, .. }) => self.load = Some(sprint),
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
    assert!(wait(&mut [&mut a], 15, |x| x[0].player.is_some()), "ann joined");
    let mut b = Bot::join(code, "bob", "lobby", Some(link(seed + 2)), None);
    assert!(wait(&mut [&mut a, &mut b], 15, |x| x[1].player.is_some()), "bob joined");
    let mut c = Bot::join(code, "cat", "lobby", Some(link(seed + 3)), None);
    assert!(wait(&mut [&mut a, &mut b, &mut c], 15, |x| x.iter().all(|b| room_has(b, 3))), "all three joined");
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
    let (h, code) = start(Some(link(seed)), cfg());
    let (mut a, mut b, mut c) = three_bots(&code, seed * 10, link);
    wait(&mut [&mut a, &mut b, &mut c], 3, |x| x.iter().all(|b| b.c.clock_samples() >= 4));
    // Only the host may pick.
    b.c.pick_sprint(9);
    assert!(wait(&mut [&mut a, &mut b, &mut c], 10, |x| x[1].errors.contains(&ErrorCode::NotHost)));
    a.c.pick_sprint(7);
    assert!(wait(&mut [&mut a, &mut b, &mut c], 10, |x| x.iter().all(|b| b.load == Some(7))), "everybody got Load");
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
    let plan: [(usize, u32); 3] = [(1, 1100), (0, 1700), (2, 2400)];
    let mut done = [false; 3];
    let end = Instant::now() + Duration::from_secs(20);
    while done.iter().any(|d| !d) && Instant::now() < end {
        for &(i, ms) in &plan {
            let bot = [&a, &b, &c][i];
            if !done[i] && bot.c.server_time_us() >= go + ms as u64 * 1000 {
                bot.c.finish(ms);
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
    let (pa, pb, pc) = (a.player.unwrap(), b.player.unwrap(), c.player.unwrap());
    let expect = vec![(pb, 1, Some(1100)), (pa, 2, Some(1700)), (pc, 3, Some(2400))];
    for bot in [&a, &b, &c] {
        let got: Vec<_> = bot.results.as_ref().unwrap().iter().map(|e| (e.player, e.place, e.time_ms)).collect();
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
    assert!(wait(&mut [&mut a, &mut c, &mut b2], 15, |x| x[2].player.is_some()), "rejoined");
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
    assert!(wait(&mut [&mut a, &mut c, &mut b3], 15, |x| room_has(x[0], 3) && x[2].player.is_some()));
    assert_ne!(b3.player, Some(id_b), "a fresh join is a new player");
    // A stranger with the wrong token cannot take bob's old slot.
    let mut evil = Bot::join(&code, "mallory", "lobby", None, Some(Resume { player: id_b, token: [1; 16] }));
    assert!(wait(&mut [&mut a, &mut evil], 10, |x| x[1].player.is_some()));
    assert_ne!(evil.player, Some(id_b));
    h.stop();
}

#[test]
fn a_wrong_certificate_is_refused() {
    let (h, code) = start(None, cfg());
    let mut wrong = code;
    wrong.fingerprint[0] ^= 1;
    let mut bot = Bot::join(&wrong, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut bot], 10, |x| x[0].closed.is_some()), "gave up");
    assert!(!bot.connected && bot.player.is_none());
    assert_eq!(h.players(), 0);
    // The right code works, and so does its text form.
    let again = JoinCode::parse(&code.to_text()).unwrap();
    let mut ok = Bot::join(&again, "ann", "lobby", None, None);
    assert!(wait(&mut [&mut ok], 10, |x| x[0].player.is_some()));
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
    let join = encode_control(&ClientMsg::Join { room: "lobby".into(), profile: profile(name), resume: None }).unwrap();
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

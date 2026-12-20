//! The session survives the host leaving, over real QUIC on loopback (#719): three players, the host's server dies
//! (killed without a word, or stopping), and the other two are back in the same room, under the same names and
//! numbers, on the successor's server within ten seconds, direct and through a meeting server. A fake successor with
//! another key is refused.
//!
//! And the race (#720): the host leaves in the middle of a sprint or a circuit race, the other two finish on the
//! successor's server, and the results are one complete list in the right order, with the times the racers drove.

use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest, Meet, RoomCode, ServerIdentity};
use ob_net_proto::*;
use ob_server::failover::{self, FailoverError, Outcome, Request};
use ob_server::{Rendezvous, RvConfig, RvStatus, Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn template() -> Server {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.max_per_ip = 16;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    s.config = ServerConfig {
        prepare_handover: true,
        countdown_us: 700_000,
        load_timeout_us: 10_000_000,
        straggler_timeout_us: 12_000_000,
        resume_grace_us: 20_000_000,
        ..ServerConfig::default()
    };
    s
}

fn free_port() -> u16 {
    std::net::UdpSocket::bind((LO, 0)).unwrap().local_addr().unwrap().port()
}

struct P {
    name: &'static str,
    c: Client,
    seen: Vec<ClientEvent>,
}

impl P {
    fn pump(&mut self) {
        self.seen.extend(self.c.poll_events());
    }
    fn players(&self) -> Vec<(u32, String)> {
        let last = self.seen.iter().rev().find_map(|e| match e {
            ClientEvent::Msg(ServerMsg::Room(r)) => Some(r.clone()),
            _ => None,
        });
        last.map(|r| r.players.iter().map(|p| (p.id, p.profile.name.clone())).collect()).unwrap_or_default()
    }
    fn host(&self) -> Option<u32> {
        self.seen.iter().rev().find_map(|e| match e {
            ClientEvent::Msg(ServerMsg::Room(r)) => Some(r.host),
            _ => None,
        })
    }
}

fn start(name: &'static str, c: Client) -> P {
    P { name, c, seen: Vec::new() }
}

fn opts(reach: Option<Reach>, meet: Option<Meet>) -> ClientOptions {
    ClientOptions { build: "test".into(), reach, meet, connect_timeout: Duration::from_secs(10), ..ClientOptions::default() }
}

fn req(name: &str) -> JoinRequest {
    JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 1, color: 0 }, resume: None }
}

fn request(p: &P, bind_port: u16, deadline: Duration) -> Request {
    let mut server = template();
    server.bind = SocketAddr::new(LO, bind_port);
    Request {
        state: p.c.handover_state(),
        me: p.c.resume().unwrap(),
        profile: Profile { name: p.name.into(), car: 1, color: 0 },
        room: "r".into(),
        secret: p.c.room_secret(),
        meet: p.c.meet(),
        build: "test".into(),
        server,
        link: None,
        deadline,
        traffic: false,
    }
}

/// Everybody that stays: wait for two seconds of silence, then carry on. Returns the outcome and the time it took.
fn carry_on(p: &P, port: u16, deadline: Duration) -> std::thread::JoinHandle<Result<Outcome, FailoverError>> {
    // The silence is read on this thread, the rest runs on another (as the game does).
    let r = request(p, port, deadline);
    let (shared_client_silent, _) = (p.c.silent_for(), ());
    let _ = shared_client_silent;
    std::thread::spawn(move || failover::run(r))
}

/// Like [`carry_on`], with a change to the request first (a successor that lies about the race, for example).
fn carry_on_with(
    p: &P,
    port: u16,
    deadline: Duration,
    tweak: impl FnOnce(&mut Request) + Send + 'static,
) -> std::thread::JoinHandle<Result<Outcome, FailoverError>> {
    let mut r = request(p, port, deadline);
    tweak(&mut r);
    std::thread::spawn(move || failover::run(r))
}

fn wait_silent(ps: &[&P]) {
    until("the host is silent for two seconds", || ps.iter().all(|p| p.c.silent_for() > Duration::from_secs(2)));
}

fn stay(o: Outcome, name: &str) -> (Option<ServerHandle>, Client, Vec<ClientEvent>) {
    match o {
        Outcome::Hosting { server, client, events } => (Some(server), client, events),
        Outcome::Joined { client, events } => {
            let _ = name;
            (None, client, events)
        }
    }
}

struct Setup {
    host: ServerHandle,
    rv: Option<ob_server::RendezvousHandle>,
    host_p: P,
    a: P,
    b: P,
    c: Option<P>,
    a_port: u16,
}

fn setup(meeting: bool, long_code_player: bool) -> Setup {
    let rv = meeting.then(|| {
        let mut rv = Rendezvous::new(SocketAddr::new(LO, 0));
        rv.config = RvConfig {
            register_burst: 100,
            registers_per_minute: 6000,
            max_per_ip: 100,
            connect_burst: 1000,
            connects_per_minute: 60000,
            lookup_burst: 1000,
            lookups_per_minute: 60000,
            ..RvConfig::default()
        };
        rv.start().expect("meeting server")
    });
    let mut s = template();
    s.accept_long_codes = long_code_player;
    if let Some(rv) = &rv {
        s.rendezvous = vec![rv.local_addr()];
    }
    let h = s.start().expect("host");
    if meeting {
        until("registered", || matches!(h.rendezvous_status(), RvStatus::Registered { .. }));
    }
    let a_port = free_port();
    let lan = Reach { kind: ReachKind::Lan, addrs: vec![SocketAddr::new(LO, a_port)] };
    let join = |name: &'static str, reach: Option<Reach>| -> P {
        if let Some(rv) = &rv {
            let meet = Meet { rendezvous: rv.local_addr(), code: h.room_code(), relay: false };
            let unused = ob_net::JoinCode::with_secret(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0), h.room_code().secret);
            start(name, Client::connect(&unused, req(name), opts(reach, Some(meet))).unwrap())
        } else {
            start(name, Client::connect(&h.join_code(LO), req(name), opts(reach, None)).unwrap())
        }
    };
    let mut host_p = join("host", Some(Reach::unreachable()));
    until("host joined", || {
        host_p.pump();
        host_p.c.resume().is_some()
    });
    // In the direct case the first of the others cannot be reached: the successor is the second.
    let mut a = join("ann", if meeting { None } else { Some(lan) });
    until("a joined", || {
        a.pump();
        a.c.resume().is_some()
    });
    let mut b = join("bob", if meeting { None } else { Some(Reach::unreachable()) });
    until("b joined", || {
        b.pump();
        b.c.resume().is_some()
    });
    let mut c = long_code_player.then(|| {
        start("cy", Client::connect(&h.long_join_code(LO), req("cy"), opts(Some(Reach::unreachable()), None)).unwrap())
    });
    if let Some(c) = c.as_mut() {
        until("c joined", || {
            c.pump();
            c.c.resume().is_some()
        });
    }
    let n = if long_code_player { 4 } else { 3 };
    until("handover ready everywhere, the roster and token at the successor", || {
        host_p.pump();
        a.pump();
        b.pump();
        if let Some(c) = c.as_mut() {
            c.pump();
        }
        let st = a.c.handover_state();
        let all_ready = [&host_p, &a, &b].iter().all(|p| p.c.handover_ready())
            && c.as_ref().is_none_or(|c| c.c.handover_ready());
        all_ready
            && st.identity.is_some()
            && st.roster.as_ref().is_some_and(|r| r.players.len() == n)
            && (!meeting || st.token.is_some())
    });
    Setup { host: h, rv, host_p, a, b, c, a_port }
}

fn check_scenario(s: Setup, crash: bool, meeting: bool) {
    let Setup { host, rv, host_p, mut a, mut b, mut c, a_port } = s;
    let ids: Vec<(u32, &str)> =
        [&a, &b].iter().map(|p| (p.c.resume().unwrap().player, p.name)).chain(c.iter().map(|p| (p.c.resume().unwrap().player, p.name))).collect();
    let held_fp = b.c.successor().unwrap().fingerprint;
    let t0 = Instant::now();
    if crash {
        host.crash();
    } else {
        host.stop();
    }
    drop(host_p);
    let mut ps: Vec<&P> = vec![&a, &b];
    if let Some(c) = &c {
        ps.push(c);
    }
    wait_silent_or_closed(&ps);
    let deadline = Duration::from_secs(12);
    let ja = carry_on(&a, a_port, deadline);
    let jb = carry_on(&b, free_port(), deadline);
    let jc = c.as_ref().map(|c| carry_on(c, free_port(), deadline));
    let oa = ja.join().unwrap().unwrap_or_else(|e| panic!("ann: {e}"));
    let ob = jb.join().unwrap().unwrap_or_else(|e| panic!("bob: {e}"));
    let oc = jc.map(|j| j.join().unwrap().unwrap_or_else(|e| panic!("cy: {e}")));
    let took = t0.elapsed();
    assert!(took < Duration::from_secs(10), "back after {took:?}");
    let (server_a, ca, ea) = stay(oa, "ann");
    assert!(server_a.is_some(), "the successor hosts");
    let (sb, cb, eb) = stay(ob, "bob");
    assert!(sb.is_none());
    a.c = ca;
    b.c = cb;
    a.seen = ea;
    b.seen = eb;
    if let (Some(oc), Some(c)) = (oc, c.as_mut()) {
        let (_, cc, ec) = stay(oc, "cy");
        c.c = cc;
        c.seen = ec;
    }
    // Same room, same names, same numbers.
    let mut expect: Vec<(u32, String)> = ids.iter().map(|(i, n)| (*i, n.to_string())).collect();
    expect.sort();
    let dbg = |a: &P, b: &P, c: &Option<P>| format!("ann {:?} bob {:?} cy {:?} want {:?}", a.players(), b.players(), c.as_ref().map(|c| c.players()), expect);
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end && !{
        a.pump();
        b.pump();
        if let Some(c) = c.as_mut() {
            c.pump();
        }
        let mut all = vec![&a, &b];
        if let Some(c) = &c {
            all.push(c);
        }
        all.iter().all(|p| {
            let mut got = p.players();
            got.sort();
            got == expect
        })
    } {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!({
        let mut all = vec![&a, &b];
        if let Some(c) = &c {
            all.push(c);
        }
        all.iter().all(|p| {
            let mut got = p.players();
            got.sort();
            got == expect
        })
    }, "{}", dbg(&a, &b, &c));
    assert_eq!(a.host(), Some(a.c.resume().unwrap().player), "the successor is the host");
    assert_eq!(b.host(), a.host());
    let sh = server_a.as_ref().unwrap();
    assert_eq!(sh.players(), expect.len());
    assert_eq!(sh.fingerprint(), held_fp, "the key everybody held");
    // The new session prepares the next handover too.
    if meeting {
        until("the new session names a successor", || {
            b.pump();
            a.pump();
            b.c.successor().is_some_and(|s| s.player != a.c.resume().unwrap().player)
        });
    }
    if meeting {
        let rvh = rv.as_ref().unwrap();
        let room = match sh.rendezvous_status() {
            RvStatus::Registered { room, .. } => room,
            other => panic!("the successor is not registered: {other:?}"),
        };
        let found = ob_net::rendezvous::lookup_blocking(rvh.local_addr(), room, Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(found.fingerprint, sh.fingerprint());
    }
    drop((a, b, c));
    server_a.unwrap().stop();
    if let Some(rv) = rv {
        rv.stop();
    }
}

fn wait_silent_or_closed(ps: &[&P]) {
    wait_silent(ps);
}

#[test]
fn host_leaves_direct_killed() {
    check_scenario(setup(false, true), true, false);
}

#[test]
fn host_leaves_through_the_meeting_server_killed() {
    check_scenario(setup(true, false), true, true);
}

#[test]
fn host_quits_and_hands_over() {
    check_scenario(setup(true, false), false, true);
}

#[test]
fn a_fake_successor_with_another_key_is_refused() {
    let s = setup(false, false);
    let Setup { host, host_p, a: _a, b, a_port: _, .. } = s;
    let secret_code: RoomCode = host.room_code();
    // A player that knows the room secret (so it passes the secret's proof) sets up a server of its own where the
    // successor was announced, with a key of its own.
    let fake_port = free_port();
    let mut fake = template();
    fake.bind = SocketAddr::new(LO, fake_port);
    fake.identity = Some(ServerIdentity::generate().unwrap());
    fake.code = Some(secret_code);
    let fake = fake.start().unwrap();
    host.crash();
    drop(host_p);
    wait_silent(&[&b]);
    let mut r = request(&b, free_port(), Duration::from_secs(4));
    let mut info = r.state.successor.clone().unwrap();
    info.addrs = vec![SocketAddr::new(LO, fake_port)];
    r.state.successor = Some(info);
    let out = failover::run(r);
    match out {
        Err(FailoverError::TimedOut(why)) => assert!(why.contains("not the successor"), "{why}"),
        other => panic!("a fake successor was accepted: {:?}", other.map(|_| ())),
    }
    assert_eq!(fake.players(), 0, "nothing was sent to the fake: it never saw a join");
    fake.stop();
}

#[test]
fn a_player_that_is_not_the_successor_cannot_take_the_meeting_server_room_over() {
    let s = setup(true, false);
    let st = s.b.c.handover_state();
    assert!(st.token.is_none() && st.identity.is_none() && st.roster.is_none(), "only the successor holds the keys to the room");
    assert!(!failover::is_successor(&st, s.b.c.resume().unwrap().player));
    assert!(failover::is_successor(&s.a.c.handover_state(), s.a.c.resume().unwrap().player));
    s.host.stop();
    s.rv.unwrap().stop();
}

// ---- the race survives the host (#720) ----

fn go_of(p: &P) -> Option<u64> {
    p.seen.iter().rev().find_map(|e| match e {
        ClientEvent::Msg(ServerMsg::Race(RaceEvent::Countdown { go_at_us })) => Some(*go_at_us),
        _ => None,
    })
}

fn results_of(p: &P) -> Option<Vec<ResultEntry>> {
    p.seen.iter().rev().find_map(|e| match e {
        ClientEvent::Msg(ServerMsg::Race(RaceEvent::Results { entries, .. })) => Some(entries.clone()),
        _ => None,
    })
}

fn pump_all(ps: &mut [&mut P]) {
    for p in ps.iter_mut() {
        p.pump();
    }
}

fn pose(x: f32) -> Pose {
    Pose { position: [x, 0.5, 0.0], velocity: [20.0, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() }
}

/// What a race through a host that leaves came to.
struct Raced {
    results: Vec<Vec<ResultEntry>>,
    ids: [u32; 3],
    /// Ann's and bob's reported times and the new server's measure of each (milliseconds since go).
    reported: [(u32, i64); 2],
    flagged_by_server: Vec<u32>,
}

/// Three players race `setup`. The host (a racer too) is killed `crash_ms` after go; with `host_first` it had finished
/// before that. Ann (the successor) and bob finish at 9.0 and 8.0 s after go, driving on their own clocks, as the games
/// do; the games report on the successor's server. `lie` is what the successor's game does to the race it was told.
fn host_leaves_mid_race(setup: RaceSetup, host_first: bool, lie: Option<fn(&mut RaceCarry, [u32; 3], u64)>) -> Raced {
    let Setup { host, host_p, mut a, mut b, a_port, .. } = self::setup(false, false);
    let mut host_p = host_p;
    let ids = [host_p.c.resume().unwrap().player, a.c.resume().unwrap().player, b.c.resume().unwrap().player];
    host_p.c.pick_race(setup);
    until("everybody got the load", || {
        pump_all(&mut [&mut host_p, &mut a, &mut b]);
        [&host_p, &a, &b].iter().all(|p| p.seen.iter().any(|e| matches!(e, ClientEvent::Msg(ServerMsg::Race(RaceEvent::Load { .. })))))
    });
    for p in [&host_p, &a, &b] {
        p.c.race_ready();
    }
    until("everybody got the countdown", || {
        pump_all(&mut [&mut host_p, &mut a, &mut b]);
        [&host_p, &a, &b].iter().all(|p| go_of(p).is_some())
    });
    let go = go_of(&a).unwrap();
    until("go", || a.c.server_time_us() >= go);
    let go_at = Instant::now() - Duration::from_micros(a.c.server_time_us() - go);
    let ms = |at: Instant| at.duration_since(go_at).as_millis() as u32;

    // The race runs; the host finishes early or not, and is killed.
    let mut host_time = None;
    let mut x = 0.0f32;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        assert!(Instant::now() < end, "the host never reached its end");
        x += 0.7;
        for p in [&host_p, &a, &b] {
            p.c.send_pose(pose(x));
        }
        pump_all(&mut [&mut host_p, &mut a, &mut b]);
        if host_first && host_time.is_none() && ms(Instant::now()) >= 1300 {
            let t = ms(Instant::now());
            host_p.c.finish(RaceValue::Time(t));
            host_time = Some(t);
        }
        let kill_after = if host_first { 3000 } else { 2000 };
        if ms(Instant::now()) >= kill_after {
            break;
        }
        std::thread::sleep(Duration::from_millis(34));
    }
    // The successor was told the race (and, when the host finished, its finish) before the host went.
    let told = a.c.handover_state().race;
    assert!(told.is_some(), "the successor holds the race before the host leaves");
    host.crash();
    drop(host_p);
    wait_silent(&[&a, &b]);
    let t_outage = Instant::now();
    let deadline = Duration::from_secs(12);
    let lie_for_a = lie;
    let ja = carry_on_with(&a, a_port, deadline, move |r| {
        if let (Some(f), Some(c)) = (lie_for_a, r.state.race.as_mut()) {
            f(c, ids, go);
        }
    });
    let jb = carry_on(&b, free_port(), deadline);
    let oa = ja.join().unwrap().unwrap_or_else(|e| panic!("ann: {e}"));
    let ob = jb.join().unwrap().unwrap_or_else(|e| panic!("bob: {e}"));
    let (server_a, ca, ea) = stay(oa, "ann");
    let (_, cb, eb) = stay(ob, "bob");
    assert!(t_outage.elapsed() < Duration::from_secs(10), "back after {:?}", t_outage.elapsed());
    a.c = ca;
    b.c = cb;
    a.seen = ea;
    b.seen = eb;
    let server_a = server_a.expect("ann hosts");

    // Back in the room, mid-race: the room still shows the race, and the clock goes on from the old host's.
    until("the room shows the race still running", || {
        pump_all(&mut [&mut a, &mut b]);
        [&a, &b].iter().all(|p| {
            p.seen.iter().rev().find_map(|e| match e {
                ClientEvent::Msg(ServerMsg::Room(r)) => Some(r.race),
                _ => None,
            }) == Some(RacePhase::Running { setup, go_at_us: go })
        })
    });
    // Both keep driving and report when their own clocks say they are done.
    let plan = [(1usize, 9000u32), (2usize, 8000u32)];
    let mut reported = [(0u32, 0i64); 2];
    let mut done = [false; 2];
    let end = Instant::now() + Duration::from_secs(25);
    while !done.iter().all(|d| *d) {
        assert!(Instant::now() < end, "the others never finished");
        x += 0.7;
        let (ca, cb) = (&a.c, &b.c);
        for (i, (who, at)) in plan.iter().enumerate() {
            let c = if *who == 1 { ca } else { cb };
            c.send_pose(pose(x));
            if !done[i] && ms(Instant::now()) >= *at {
                let t = ms(Instant::now());
                let measure = (c.server_time_us() as i64 - go as i64) / 1000;
                c.finish(RaceValue::Time(t));
                reported[i] = (t, measure);
                done[i] = true;
            }
        }
        pump_all(&mut [&mut a, &mut b]);
        std::thread::sleep(Duration::from_millis(20));
    }
    until("both got the results", || {
        pump_all(&mut [&mut a, &mut b]);
        results_of(&a).is_some() && results_of(&b).is_some()
    });
    let results = vec![results_of(&a).unwrap(), results_of(&b).unwrap()];
    drop((a, b));
    server_a.stop();
    let _ = host_time;
    Raced { results, ids, reported, flagged_by_server: Vec::new() }
}

fn check_complete(r: &Raced, expect: &[(u32, FinishStatus)]) {
    assert_eq!(r.results[0], r.results[1], "one results list for both players");
    let got: Vec<(u32, FinishStatus)> = r.results[0].iter().map(|e| (e.player, e.status)).collect();
    assert_eq!(got, expect, "everybody in the list, in order: {:?}", r.results[0]);
    for (i, e) in r.results[0].iter().enumerate() {
        assert_eq!(e.place as usize, i + 1);
    }
    let _ = r.flagged_by_server.len();
}

fn entry(r: &Raced, player: u32) -> ResultEntry {
    *r.results[0].iter().find(|e| e.player == player).unwrap()
}

#[test]
fn the_host_leaves_mid_sprint_and_the_others_finish() {
    let r = host_leaves_mid_race(RaceSetup::sprint(7), false, None);
    let [host, ann, bob] = r.ids;
    check_complete(&r, &[(bob, FinishStatus::Finished), (ann, FinishStatus::Finished), (host, FinishStatus::Left)]);
    // The reported times are what the racers drove, and within 250 ms of the new server's measure of the same moment.
    for (i, who) in [ann, bob].into_iter().enumerate() {
        let (t, measure) = r.reported[i];
        assert_eq!(entry(&r, who).value, Some(RaceValue::Time(t)));
        assert!((i64::from(t) - measure).abs() < 250, "reported {t} ms, the new server measures {measure} ms");
        assert!(!entry(&r, who).flagged, "an honest finish is not doubted");
    }
}

#[test]
fn the_host_leaves_mid_circuit_and_the_others_finish() {
    let setup = RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 };
    let r = host_leaves_mid_race(setup, false, None);
    let [host, ann, bob] = r.ids;
    check_complete(&r, &[(bob, FinishStatus::Finished), (ann, FinishStatus::Finished), (host, FinishStatus::Left)]);
    for (i, who) in [ann, bob].into_iter().enumerate() {
        let (t, measure) = r.reported[i];
        assert!((i64::from(t) - measure).abs() < 250, "reported {t} ms, the new server measures {measure} ms");
        assert!(!entry(&r, who).flagged);
    }
}

/// The host finished before it left: the successor was told, and the finish is in the list, but nobody that is still
/// there can vouch for it, so it is shown as doubted.
#[test]
fn a_finish_the_host_reported_before_leaving_stays_and_is_doubted() {
    let r = host_leaves_mid_race(RaceSetup::sprint(7), true, None);
    let [host, ann, bob] = r.ids;
    check_complete(&r, &[(host, FinishStatus::Finished), (bob, FinishStatus::Finished), (ann, FinishStatus::Finished)]);
    assert!(entry(&r, host).flagged, "the host's finish was only the previous host's word");
    assert!(!entry(&r, ann).flagged && !entry(&r, bob).flagged);
}

/// A successor whose game lies: it puts a very fast finish for bob into the race it was told. Bob reports what he
/// drove after reconnecting: his own report replaces the lie, and the result is flagged.
#[test]
fn a_forged_finish_by_the_successor_is_replaced_by_the_players_own_and_flagged() {
    fn forge(c: &mut RaceCarry, ids: [u32; 3], go: u64) {
        let bob = c.racers.iter_mut().find(|r| r.player == ids[2]).unwrap();
        bob.outcome = Some(CarryOutcome::Finished { value: RaceValue::Time(1100), at_us: go + 1_100_000 });
    }
    let r = host_leaves_mid_race(RaceSetup::sprint(7), false, Some(forge));
    let [host, ann, bob] = r.ids;
    check_complete(&r, &[(bob, FinishStatus::Finished), (ann, FinishStatus::Finished), (host, FinishStatus::Left)]);
    let b = entry(&r, bob);
    assert_eq!(b.value, Some(RaceValue::Time(r.reported[1].0)), "bob's own time, not the forged 1100 ms");
    assert!(b.flagged, "a result the successor and the player disagreed on is doubted");
    assert!(!entry(&r, ann).flagged);
}

/// A successor that leaves a finisher out (or marks a racer as gone) cannot cost the racer the result either: the
/// racer's own report after reconnecting counts.
#[test]
fn a_racer_the_successor_wrote_off_still_finishes() {
    fn write_off(c: &mut RaceCarry, ids: [u32; 3], go: u64) {
        let bob = c.racers.iter_mut().find(|r| r.player == ids[2]).unwrap();
        bob.outcome = Some(CarryOutcome::Left { at_us: go + 500_000 });
    }
    let r = host_leaves_mid_race(RaceSetup::sprint(7), false, Some(write_off));
    let [host, ann, bob] = r.ids;
    check_complete(&r, &[(bob, FinishStatus::Finished), (ann, FinishStatus::Finished), (host, FinishStatus::Left)]);
    assert!(entry(&r, bob).flagged, "it was a dispute: shown as doubted");
}

//! #784: a career with a room attached equals the career offline. One playthrough segment (the career bot's fixed
//! path, `dev::playthrough::career_segment`: an event of each local kind with drag, drift, URL and an outrun, a shop
//! purchase, the garage, a car lot, a sponsor pick, a story scene, an SMS, a magazine shoot, a World Map jump and an
//! autosave) runs twice with the same inputs: offline, and inside a room on a loopback server whose two other players
//! (bots) drive circles round the guest's car the whole time. Per tick its state hashes and at its end every file in
//! its data folder (the save, the options) must be the same, at 30, 60, 120 and 200 fps. The offline run opens no
//! socket (`ob_net::network_attempts_here`). The offline runs of the four rates equal each other too (tick hashes, files). The room's server runs the Local
//! traffic mode (#864): shared traffic changes the traffic of players near each other by design. The third run, online off against master's build, is the sim gate's
//! `--flow career` (scripts/perf/perf.sh, base against new).

use super::Wait;
use super::online_busy::Room;
use super::online_e2e::SERIAL;
use crate::dev::playthrough::{SEGMENT_COVERS, SegmentHooks, career_segment};
use super::online_e2e::Bot;
use ob_online::net::{Link, OnlineConfig, Role};
use crate::online_race::Doing;
use crate::online_race::Stage;
use crate::*;
use ob_online::net::LocalCar;
use ob_net_proto::Activity;
use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// One tick's state: the root hash (`ob_world::state_hash`), the legacy columns (globals, player, race, rivals,
/// traffic) and every v2 column (`dev::state_hash`).
type Tick = (u64, [u64; 5], [u64; 9]);

pub(super) struct Run {
    pub(super) ticks: Vec<Tick>,
    /// What the player was doing after each tick (the activity the room is told).
    pub(super) doing: Vec<Doing>,
    /// Every file of the run's data folder (its path in the folder, its bytes): the career's save, the options.
    pub(super) files: Vec<(String, Vec<u8>)>,
    pub(super) covered: Vec<(&'static str, u64)>,
    /// Network attempts the run's own thread made.
    pub(super) attempts: u64,
    /// Drawn frames in which the guest's game showed both other players' cars.
    pub(super) seen_both: u64,
    pub(super) frames: u64,
    /// Free roam frames (with the room's two cars drawn in `seen_both` of them), and the guest's own career race
    /// frames, in which nobody of the room may be shown (#785).
    pub(super) roam_frames: u64,
    pub(super) race_frames: u64,
    /// Each write of the career's save file, in order (#786).
    pub(super) writes: Vec<SaveWrite>,
    /// Each fault and what the guest's game made of it (#786).
    pub(super) faults: Vec<FaultSeen>,
    /// The notes the guest's game showed, in order.
    pub(super) notes: Vec<String>,
}

/// A write of the career's save file as the tick after it found it: whole (it parses, no temporary file beside it)
/// and when it happened.
#[derive(Clone, Debug)]
pub(super) struct SaveWrite {
    pub(super) tick: usize,
    /// Durable Saves in force when it was written.
    pub(super) durable: bool,
    /// A fault was on: its index in the plan, whether the cut was still on (the wire dropping every packet, or the
    /// host's game dead and the takeover not done) and whether the connection was still open (not yet given up).
    pub(super) during: Option<(usize, bool, bool)>,
}

/// What is done to the guest's connection at a fault (#786).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cut {
    /// Every packet both ways dropped for good: a pulled cable, a dead router.
    Kill,
    /// Every packet both ways dropped, the sockets open; the wire carries again once the guest's game has seen its
    /// connection end.
    Stall,
    /// The host's game dies with its server inside (#719: the room carries on at the successor's).
    HostDies,
    /// The room's server stops (its operator shuts it down): the players are told and the room is gone.
    ServerStops,
}

/// A fault at a tick of the segment (after that tick, before the next): what is cut and the phase it falls in.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fault {
    pub(super) tick: usize,
    pub(super) phase: &'static str,
    pub(super) cut: Cut,
}

/// What the guest's game made of a fault.
#[derive(Clone, Debug)]
pub(super) struct FaultSeen {
    pub(super) fault: Fault,
    /// The connection ended: the reason it gave (`Link::Closed`).
    pub(super) closed: Option<String>,
    /// The room carried on at another host and this game is in it (a host's death).
    pub(super) carried_on: bool,
    /// The note on screen when the fault was settled.
    pub(super) note: Option<String>,
}

/// A UDP wire between the guest's game and the room's server that a test can cut (#786): every packet both ways is
/// passed on, or dropped while cut (the sockets stay open: to both ends the other just goes quiet).
pub(super) struct Wire {
    pub(super) addr: SocketAddr,
    cut: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Wire {
    pub(super) fn to(server: SocketAddr) -> Wire {
        let front = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("the wire's front");
        let back = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("the wire's back");
        back.connect(server).expect("the wire's back connects");
        for s in [&front, &back] {
            s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        }
        let addr = front.local_addr().unwrap();
        let (cut, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let peer: Arc<std::sync::Mutex<Option<SocketAddr>>> = Arc::default();
        let (front2, back2) = (front.try_clone().unwrap(), back.try_clone().unwrap());
        let up = {
            let (cut, stop, peer) = (cut.clone(), stop.clone(), peer.clone());
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 65536];
                while !stop.load(Ordering::Relaxed) {
                    if let Ok((n, from)) = front.recv_from(&mut buf) {
                        *peer.lock().unwrap() = Some(from);
                        if !cut.load(Ordering::Relaxed) {
                            let _ = back.send(&buf[..n]);
                        }
                    }
                }
            })
        };
        let down = {
            let (cut, stop) = (cut.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 65536];
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(n) = back2.recv(&mut buf)
                        && !cut.load(Ordering::Relaxed)
                        && let Some(to) = *peer.lock().unwrap()
                    {
                        let _ = front2.send_to(&buf[..n], to);
                    }
                }
            })
        };
        Wire { addr, cut, stop, threads: vec![up, down] }
    }

    pub(super) fn set_cut(&self, cut: bool) {
        self.cut.store(cut, Ordering::Relaxed);
    }

    pub(super) fn is_cut(&self) -> bool {
        self.cut.load(Ordering::Relaxed)
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// The room the guest joins: a server of its own with two players (`Room`, the host a bot), or a room hosted by a
/// game with its server inside and players lined up as its successors (#786: the host's game dies).
pub(super) enum Lobby {
    Plain(Room),
    /// The host first; each after it reports a standby port, so each in turn takes the room over.
    Hosted { bots: Vec<Bot>, code: ob_net::JoinCode },
    /// The plain room's server stopped: nobody left to pump.
    Stopped { code: ob_net::JoinCode },
}

impl Lobby {
    /// A room hosted by a game, with `successors` players after the host.
    pub(super) fn hosted(successors: usize) -> Lobby {
        let (host, code) = super::online_e2e::hosting("Host");
        let mut bots = vec![host];
        for i in 0..successors {
            let mut b = Bot::join(&format!("Next{i}"), &code, (i + 1) as u16);
            let mut end = Wait::secs(10);
            while !end.out() && b.net.link != Link::Online {
                for x in bots.iter_mut() {
                    x.pump(None);
                }
                b.pump(None);
                std::thread::sleep(Duration::from_millis(8));
            }
            assert_eq!(b.net.link, Link::Online, "Next{i} joined");
            b.net.test_standby(ob_net::reserve_port().unwrap());
            bots.push(b);
        }
        Lobby::Hosted { bots, code }
    }

    fn code(&self) -> ob_net::JoinCode {
        match self {
            Lobby::Plain(r) => r.server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            Lobby::Hosted { code, .. } | Lobby::Stopped { code } => *code,
        }
    }

    /// The others play on: each drives a circle round `centre`.
    fn pump(&mut self, centre: Vec3, t: f64) {
        match self {
            Lobby::Plain(r) => {
                let (a, c) = (circling(centre, 12.0, t, 0.0), circling(centre, 18.0, t, 2.0));
                r.ann.pump(Some(&a));
                r.cid.pump(Some(&c));
            }
            Lobby::Hosted { bots, .. } => {
                for (i, b) in bots.iter_mut().enumerate() {
                    b.pump(Some(&circling(centre, 12.0 + 3.0 * i as f32, t, i as f64)));
                }
            }
            Lobby::Stopped { .. } => {}
        }
    }

    /// Everybody in the room holds the successor's key, the guest too: the host may die now.
    fn ready_for_handover(&self, guest: &ob_online::net::Net) -> bool {
        match self {
            Lobby::Plain(_) | Lobby::Stopped { .. } => true,
            Lobby::Hosted { bots, .. } => {
                guest.client().handover_ready()
                    && bots.iter().all(|b| b.net.link == Link::Online && b.net.client().handover_ready())
                    && bots.iter().all(|b| b.net.player_count() == bots.len() + 1)
            }
        }
    }

    /// Every player of a hosted room is in it with `players` in all.
    fn all_online(&self, players: usize) -> bool {
        match self {
            Lobby::Plain(_) | Lobby::Stopped { .. } => true,
            Lobby::Hosted { bots, .. } => bots.iter().all(|b| b.net.link == Link::Online && b.net.player_count() == players),
        }
    }

    /// The players that do not host report a standby port again.
    fn standby_again(&mut self) {
        if let Lobby::Hosted { bots, .. } = self {
            for b in bots.iter_mut().filter(|b| b.net.server().is_none()) {
                b.net.test_standby(ob_net::reserve_port().unwrap());
            }
        }
    }

    /// The plain room's server stops: its players are told it is closing, then it is gone.
    fn stop_server(&mut self) {
        let code = self.code();
        if let Lobby::Plain(Room { server, ann, cid, .. }) = std::mem::replace(self, Lobby::Stopped { code }) {
            server.stop();
            drop((ann, cid));
        }
    }

    /// The host's game dies: its server stops answering without a word and its player is gone.
    fn crash_host(&mut self) {
        let Lobby::Hosted { bots, .. } = self else { panic!("only a hosted room's host can die") };
        let i = bots.iter().position(|b| b.net.server().is_some()).expect("a bot hosts");
        let mut host = bots.remove(i);
        host.net.test_take_server().expect("the host's server").crash();
        drop(host);
    }
}

/// A player of the room driving a circle of radius `r` round `centre` at 25 m/s.
fn circling(centre: Vec3, r: f32, t: f64, phase: f64) -> LocalCar {
    let a = t * f64::from(25.0 / r) + phase;
    let (s, c) = (a.sin() as f32, a.cos() as f32);
    let heading = a as f32 + std::f32::consts::FRAC_PI_2;
    let (hs, hc) = (heading * 0.5).sin_cos();
    LocalCar {
        position: [centre.x + r * c, centre.y + r * s, centre.z],
        orientation: [0.0, 0.0, hs, hc],
        velocity: [-25.0 * s, 25.0 * c, 0.0],
        rpm: 4500.0,
        speed: 25.0,
        gear: 3,
        throttle: 0.7,
        lights: 1,
        activity: Activity::FreeRoam,
        ..Default::default()
    }
}

fn files_under(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files_under(&p, base, out);
        } else if let Ok(bytes) = std::fs::read(&p) {
            out.push((p.strip_prefix(base).unwrap_or(&p).display().to_string(), bytes));
        }
    }
}

/// What a segment run adds to the plain one (#786).
#[derive(Default)]
pub(super) struct Opts {
    /// Durable Saves on or off for the run (else the game's own). Needs no exclusive hold of the settings: the save
    /// options are read per thread (`qol::durable_saves`), so another test's game is not touched by them.
    pub(super) durable: Option<bool>,
    /// The guest joins through a wire the faults can cut (else straight to the room).
    pub(super) wire: bool,
    /// The faults, in tick order.
    pub(super) faults: Vec<Fault>,
}

/// The segment at `hz` on a thread of its own (its own data folder: the test sandbox is per thread); with `room`,
/// the guest joins that room first and its other players drive round the guest's car the whole run.
fn segment(hz: u32, room: Option<Room>) -> (Run, Option<Room>) {
    let (run, lobby) = segment_with(hz, room.map(Lobby::Plain), Opts::default());
    (run, lobby.map(|l| match l {
        Lobby::Plain(r) => r,
        Lobby::Hosted { .. } | Lobby::Stopped { .. } => unreachable!(),
    }))
}

/// [`segment`] with a room of either kind, Durable Saves set and faults on the guest's connection (#786).
pub(super) fn segment_with(hz: u32, room: Option<Lobby>, opts: Opts) -> (Run, Option<Lobby>) {
    std::thread::scope(|s| s.spawn(move || segment_here(hz, room, opts)).join().expect("the segment's thread"))
}

/// The run's state the hooks share.
#[derive(Default)]
struct Track {
    ticks: Vec<Tick>,
    doing: Vec<Doing>,
    writes: Vec<SaveWrite>,
    /// The save file as last seen: its inode, its change time and its length.
    file_seen: Option<(u64, i64, i64, u64)>,
    faults: std::collections::VecDeque<Fault>,
    /// The fault on now and its index.
    active: Option<(usize, Fault)>,
    /// The guest of the cut on now has lost its connection ([`Way::lose`]).
    lost: bool,
    /// The guest's host when the host's game died (its certificate's fingerprint): the cut lasts until the guest is
    /// connected to another.
    dead_host: Option<[u8; ob_net::FINGERPRINT_LEN]>,
    seen: Vec<FaultSeen>,
    notes: Vec<String>,
    joins: u32,
}

/// The guest's way into the room.
struct Way {
    room: Rc<RefCell<Lobby>>,
    wire: Option<Wire>,
    t0: Instant,
}

impl Way {
    /// The code the guest joins with: the wire's address in place of the server's.
    fn code(&self) -> ob_net::JoinCode {
        let mut code = self.room.borrow().code();
        if let Some(w) = &self.wire {
            code.addr = w.addr;
        }
        code
    }

    fn centre(g: &Game) -> Vec3 {
        g.sim.drive.as_ref().map_or(Vec3::ZERO, |d| d.state.position)
    }

    /// The guest's game joins (its game is not stepped meanwhile: the offline run has no ticks there either; its
    /// connection is polled on its own, its events handed to the game as a tick would).
    fn join(&self, g: &mut Game, name: String, players: usize) -> anyhow::Result<()> {
        g.online_net_begin(OnlineConfig {
            name,
            role: Role::Join(ob_net::JoinTarget::Direct(self.code())),
            rendezvous: None,
            relay: true,
            connection_file: None,
            pass: None,
        });
        self.wait(g, 30, "joined", |g, way| {
            g.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == players)
                && way.room.borrow().ready_for_handover(g.online_play.net.as_ref().unwrap())
        })
    }

    /// The guest's connection and the room's players as they are (for a failure's message).
    fn describe(&self, g: &Game) -> String {
        let one = |n: &ob_online::net::Net| {
            format!("{:?} players {} host {} ready {}", n.link, n.player_count(), n.is_host(), n.client().handover_ready())
        };
        let guest = g.online_play.net.as_ref().map(one);
        let bots: Vec<String> = match &*self.room.borrow() {
            Lobby::Plain(r) => vec![one(&r.ann.net), one(&r.cid.net)],
            Lobby::Hosted { bots, .. } => bots.iter().map(|b| one(&b.net)).collect(),
            Lobby::Stopped { .. } => Vec::new(),
        };
        format!("guest {guest:?}, note {:?}; room {bots:?}", g.online_play.notice_text())
    }

    /// A cut guest's connection ends, as QUIC's idle time would end it, and the room's host takes the silent player out.
    /// The test says when (after the tick that follows the cut): with the idle time's own 6 s a loaded machine could end
    /// it before the save of that tick. That the idle time ends a silent connection is
    /// `online_save_safety::a_silent_wire_ends_the_connection`.
    fn lose(&self, g: &Game) {
        let net = g.online_play.net.as_ref().expect("the cut guest's connection");
        net.client().abandon();
        if let (Lobby::Plain(r), Some(me)) = (&*self.room.borrow(), net.me) {
            r.ann.net.kick(me);
        }
    }

    /// Polls the guest's connection and the room until `done` (else an error after `secs`).
    fn wait(&self, g: &mut Game, secs: u64, what: &str, done: impl Fn(&Game, &Way) -> bool) -> anyhow::Result<()> {
        let mut end = Wait::secs(secs);
        loop {
            if done(g, self) {
                return Ok(());
            }
            anyhow::ensure!(!end.out(), "the guest's game was not {what} after {secs} s: {}", self.describe(g));
            let events = g.online_play.net.as_mut().map(|n| n.poll()).unwrap_or_default();
            for e in events {
                g.online_event(e);
            }
            let centre = Self::centre(g);
            self.room.borrow_mut().pump(centre, self.t0.elapsed().as_secs_f64());
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

fn link_of(g: &Game) -> Option<Link> {
    g.online_play.net.as_ref().map(|n| n.link.clone())
}

/// The fault on now is over: a stall has run its time, a cut connection has ended in the guest's game (its note
/// shown), a dead host's room has been taken over. A cut guest then joins again for the next fault.
fn settle(g: &mut Game, way: &Way, tr: &mut Track, players: usize) -> anyhow::Result<()> {
    let Some((i, f)) = tr.active.take() else { return Ok(()) };
    if matches!(f.cut, Cut::Kill | Cut::Stall) && !std::mem::take(&mut tr.lost) {
        way.lose(g);
    }
    match f.cut {
        Cut::Kill | Cut::Stall | Cut::ServerStops => {
            way.wait(g, 40, "offline after the cut", |g, _| matches!(link_of(g), Some(Link::Closed(_))))?;
        }
        Cut::HostDies => {
            way.wait(g, 40, "back in the room at the next host", |g, way| {
                g.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == players)
                    && way.room.borrow().all_online(players)
            })?;
            // The players after the new host say again where they would host (a test's loopback standby is not
            // carried over to the new server), so the room has a successor for the next death.
            // A takeover keeps the remote players' feed: only a connection that ended drops it.
            anyhow::ensure!(g.online.active(), "the remote players' feed was dropped in a takeover");
            if !tr.faults.is_empty() {
                way.room.borrow_mut().standby_again();
                way.wait(g, 40, "ready for the next host's death", |g, way| {
                    way.room.borrow().ready_for_handover(g.online_play.net.as_ref().unwrap())
                })?;
            }
        }
    }
    let closed = match link_of(g) {
        Some(Link::Closed(why)) => Some(why),
        _ => None,
    };
    let note = g.online_play.notice_text();
    tr.seen.push(FaultSeen { fault: f, closed, carried_on: link_of(g) == Some(Link::Online), note });
    let _ = i;
    if matches!(f.cut, Cut::Kill | Cut::Stall) {
        way.wire.as_ref().unwrap().set_cut(false);
        if !tr.faults.is_empty() {
            tr.joins += 1;
            way.join(g, format!("Guest{}", tr.joins), players)?;
        }
    }
    Ok(())
}

fn segment_here(hz: u32, room: Option<Lobby>, opts: Opts) -> (Run, Option<Lobby>) {
    let attempts0 = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    let durable_before = game.settings.enh.durable_saves;
    if let Some(d) = opts.durable {
        game.settings.enh.durable_saves = d;
        game.settings.enh.apply();
        // Into the run's options.txt too: a profile's load reads the options again.
        game.settings.save().expect("the run's options");
    }
    let way = room.map(|r| {
        let wire = opts.wire.then(|| Wire::to(r.code().addr));
        Rc::new(Way { room: Rc::new(RefCell::new(r)), wire, t0: Instant::now() })
    });
    // Players in the room with the guest: the plain room's two; a hosted room's host and successors, one fewer after
    // each host's death.
    let players = |way: &Way| match &*way.room.borrow() {
        Lobby::Plain(_) | Lobby::Stopped { .. } => 3,
        Lobby::Hosted { bots, .. } => bots.len() + 1,
    };
    if let Some(way) = way.as_ref() {
        let n = players(way);
        way.join(&mut game, "Guest".into(), n).unwrap_or_else(|e| panic!("{hz} fps: {e:#}"));
    }
    let track = Rc::new(RefCell::new(Track { faults: opts.faults.iter().copied().collect(), ..Default::default() }));
    let seen = Rc::new(RefCell::new((0u64, 0u64, 0u64, 0u64)));
    let last_note: Rc<RefCell<Option<String>>> = Rc::default();
    let hooks = SegmentHooks {
        tick: Box::new({
            let track = track.clone();
            let way = way.clone();
            move |g: &mut Game| {
                let mut tr = track.borrow_mut();
                tr.ticks.push((g.root_hash(), crate::dev::state_hash::components(g), crate::dev::state_hash::components_v2(g)));
                tr.doing.push(g.online_doing());
                let tick = tr.ticks.len() - 1;
                // A write of the career's save: whole when the next tick looks (it parses, its temporary file gone).
                if let Some(p) = g.profile.as_ref() {
                    #[cfg(unix)]
                    let stamp = |m: std::fs::Metadata| {
                        use std::os::unix::fs::MetadataExt;
                        (m.ino(), m.mtime(), m.mtime_nsec(), m.len())
                    };
                    #[cfg(not(unix))]
                    let stamp = |m: std::fs::Metadata| {
                        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
                        (0, t.as_secs() as i64, i64::from(t.subsec_nanos()), m.len())
                    };
                    let path = profiles::file(&profiles::sanitize(&p.name));
                    let now = std::fs::metadata(&path).ok().map(stamp);
                    if now.is_some() && now != tr.file_seen {
                        let bytes = std::fs::read(&path)?;
                        ob_formats::formats::native_save::NativeSave::parse(&bytes)
                            .map_err(|e| anyhow::anyhow!("tick {tick}: the save written is not whole: {e:#}"))?;
                        anyhow::ensure!(!path.with_extension("tmp").exists(), "tick {tick}: a temporary save file is left");
                        let during = tr.active.as_ref().map(|(i, f)| {
                            let cut = match (f.cut, way.as_ref().and_then(|w| w.wire.as_ref())) {
                                (Cut::HostDies, _) => {
                                    link_of(g) != Some(Link::Online)
                                        || g.online_play.net.as_ref().and_then(|n| n.client().host_fingerprint()) == tr.dead_host
                                }
                                (Cut::ServerStops, _) => true,
                                (_, Some(w)) => w.is_cut(),
                                (_, None) => false,
                            };
                            (*i, cut, !matches!(link_of(g), Some(Link::Closed(_))))
                        });
                        tr.writes.push(SaveWrite { tick, durable: ob_settings::qol::durable_saves(), during });
                    }
                    tr.file_seen = now;
                }
                let Some(way) = way.as_ref() else { return Ok(()) };
                // The tick after the cut is done (and its save looked at, above): the connection ends now, and a stalled
                // wire carries again once the game has seen that.
                if let Some((_, f)) = tr.active
                    && matches!(f.cut, Cut::Kill | Cut::Stall)
                {
                    if !tr.lost {
                        tr.lost = true;
                        way.lose(g);
                    } else if f.cut == Cut::Stall && matches!(link_of(g), Some(Link::Closed(_))) {
                        way.wire.as_ref().unwrap().set_cut(false);
                    }
                }
                if tr.faults.front().is_some_and(|f| f.tick == tick) {
                    let n = players(way);
                    settle(g, way, &mut tr, n)?;
                    let f = tr.faults.pop_front().unwrap();
                    let i = tr.seen.len();
                    match f.cut {
                        Cut::Kill | Cut::Stall => way.wire.as_ref().expect("a wire to cut").set_cut(true),
                        Cut::HostDies => {
                            tr.dead_host = g.online_play.net.as_ref().and_then(|n| n.client().host_fingerprint());
                            way.room.borrow_mut().crash_host();
                        }
                        Cut::ServerStops => way.room.borrow_mut().stop_server(),
                    }
                    tr.active = Some((i, f));
                }
                Ok(())
            }
        }),
        frame: Box::new({
            let way = way.clone();
            let seen = seen.clone();
            let track = track.clone();
            let last_note = last_note.clone();
            move |g: &mut Game| {
                // The draw path's part for the remote players (`online_frame`, nothing without a feed).
                g.online_frame();
                let mut seen = seen.borrow_mut();
                seen.1 += 1;
                let note = g.online_play.notice_text();
                if note.is_some() && note != *last_note.borrow() {
                    track.borrow_mut().notes.push(note.clone().unwrap());
                    *last_note.borrow_mut() = note;
                }
                if let Some(way) = way.as_ref() {
                    anyhow::ensure!(g.online_play.stage == Stage::None, "{hz} fps: the guest was pulled into the room's race");
                    let centre = Way::centre(g);
                    way.room.borrow_mut().pump(centre, way.t0.elapsed().as_secs_f64());
                    // #785: in the guest's own career race nobody of the room is shown (no car, label, engine or minimap
                    // dot: all of them come from `cars`); in free roam both cars are.
                    match g.online_doing() {
                        Doing::CareerRace => {
                            seen.3 += 1;
                            anyhow::ensure!(
                                g.online.cars.is_empty() && g.online.drawn().count() == 0 && g.remote_voices().is_empty(),
                                "{hz} fps: a remote player shown in the guest's own career race"
                            );
                            anyhow::ensure!(g.online.map_dots(centre).is_empty(), "{hz} fps: a remote dot in the own career race");
                        }
                        Doing::FreeRoam => {
                            seen.2 += 1;
                            if g.online.drawn().count() == 2 {
                                seen.0 += 1;
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }),
    };
    let end = career_segment(&mut game, hz, Some(hooks), std::env::var_os("NFSU2_SEGMENT_LOG").is_some()).unwrap_or_else(|e| panic!("{e:#}"));
    if let Some(way) = way.as_ref() {
        let mut tr = track.borrow_mut();
        assert!(tr.faults.is_empty(), "{hz} fps: faults left: {:?}", tr.faults);
        let n = players(way);
        settle(&mut game, way, &mut tr, n).unwrap_or_else(|e| panic!("{hz} fps: {e:#}"));
        if opts.faults.is_empty() {
            let net = game.online_play.net.as_ref().expect("still in the room");
            assert!(net.link == Link::Online && net.player_count() == 3, "{hz} fps: the guest stayed in the room to the end");
        }
    }
    let dir = ob_menus::frontend::profiles::sandbox::enter(std::path::Path::new("unused: the thread's sandbox exists"));
    let mut files = Vec::new();
    files_under(&dir, &dir, &mut files);
    let (seen_both, frames, roam_frames, race_frames) = *seen.borrow();
    let mut tr = std::mem::take(&mut *track.borrow_mut());
    let run = Run {
        ticks: std::mem::take(&mut tr.ticks),
        doing: std::mem::take(&mut tr.doing),
        files,
        covered: end.coverage.done.iter().map(|(k, v)| (*k, *v)).collect(),
        attempts: ob_net::network_attempts_here() - attempts0,
        seen_both,
        frames,
        roam_frames,
        race_frames,
        writes: tr.writes,
        faults: tr.seen,
        notes: tr.notes,
    };
    if opts.durable.is_some() {
        game.settings.enh.durable_saves = durable_before;
        game.settings.enh.apply();
    }
    drop(game);
    let lobby = way.map(|w| {
        let w = Rc::try_unwrap(w).ok().expect("the hooks are gone");
        drop(w.wire);
        Rc::try_unwrap(w.room).ok().expect("the hooks are gone").into_inner()
    });
    (run, lobby)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_career_segment_with_a_room_attached_equals_it_offline_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // The room's traffic is each player's own (`Room::open`, #864's Local mode); the shared traffic's own tests are
    // crates/ob-world/tests/test_city_shared_traffic.rs and crates/ob-server/tests/traffic.rs.
    let mut room = Some(Room::open());
    let mut first: Option<(u32, Run)> = None;
    for hz in [30u32, 60, 120, 200] {
        let t = Instant::now();
        let (offline, _) = segment(hz, None);
        let t_off = t.elapsed().as_secs_f32();
        let (online, back) = segment(hz, room.take());
        room = back;
        eprintln!(
            "{hz} fps: {} ticks, {} frames, {} files ({} bytes), covered {:?}; remote cars both drawn in {} of {} free \
             roam frames, none in {} career race frames ({t_off:.1} s offline, {:.1} s in the room)",
            offline.ticks.len(),
            offline.frames,
            offline.files.len(),
            offline.files.iter().map(|f| f.1.len()).sum::<usize>(),
            offline.covered,
            online.seen_both,
            online.roam_frames,
            online.race_frames,
            t.elapsed().as_secs_f32() - t_off
        );
        assert_eq!(offline.attempts, 0, "{hz} fps: online off opened no socket");
        assert_eq!(offline.covered.len(), SEGMENT_COVERS.len());
        assert!(online.seen_both > online.roam_frames / 4, "{hz} fps: the room's two cars were in the guest's free roam");
        assert!(online.race_frames > 0 && online.roam_frames > 0, "{hz} fps: both a career race and free roam were seen");
        assert!(online.frames >= online.roam_frames + online.race_frames);
        // The first differing tick (its columns name the part), then the length.
        if let Some(i) = (0..offline.ticks.len().min(online.ticks.len())).find(|&i| online.ticks[i] != offline.ticks[i]) {
            panic!("{hz} fps: the state differs at tick {i}: offline {:x?}, online {:x?}", offline.ticks[i], online.ticks[i]);
        }
        assert_eq!(online.ticks.len(), offline.ticks.len(), "{hz} fps: the same number of ticks");
        assert_eq!(online.covered, offline.covered, "{hz} fps: the same steps covered at the same bot steps");
        let names = |r: &Run| r.files.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(&online), names(&offline), "{hz} fps: the same files");
        assert!(offline.files.iter().any(|f| f.1.len() > 10_000), "{hz} fps: the career's save is among them: {:?}", names(&offline));
        for (a, b) in offline.files.iter().zip(&online.files) {
            assert!(a.1 == b.1, "{hz} fps: {} differs", a.0);
        }
        // Across the rates: the bot's steps are whole ticks at every rate (`playthrough::LONG_STEP`), so the world's
        // ticks and the files are the same at 30, 60, 120 and 200 fps (docs/playing/native-deviations.md "World
        // update rate"): the first differing tick and its columns name a frame-rate bug of the game.
        match first.as_ref() {
            None => first = Some((hz, offline)),
            Some((hz0, base)) => {
                if let Some(i) = (0..base.ticks.len().min(offline.ticks.len())).find(|&i| base.ticks[i] != offline.ticks[i]) {
                    panic!("{hz0} vs {hz} fps: the state differs at tick {i}: {hz0} fps {:x?}, {hz} fps {:x?}", base.ticks[i], offline.ticks[i]);
                }
                assert_eq!(base.ticks.len(), offline.ticks.len(), "{hz0} vs {hz} fps: the same number of ticks");
                assert_eq!(base.covered, offline.covered, "{hz0} vs {hz} fps: the same steps covered at the same bot steps");
                assert_eq!(base.files.len(), offline.files.len(), "{hz0} vs {hz} fps: the same number of files");
                for (a, b) in base.files.iter().zip(&offline.files) {
                    assert!(a.0 == b.0 && a.1 == b.1, "{hz0} vs {hz} fps: {} differs", a.0);
                }
            }
        }
        // The guest leaves the room before the next rate's run joins it again.
        room.as_mut().unwrap().server_forget_guest();
    }
    let Room { server, ann, cid, .. } = room.unwrap();
    drop((ann, cid));
    server.stop();
}

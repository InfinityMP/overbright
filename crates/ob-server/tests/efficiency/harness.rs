//! The server's efficiency harness (#794): headless sessions of bot-driven players in one world instance on the [`Hub`]
//! and its pose outbox with a virtual clock. [`run`] measures what the server costs per player: CPU time per 1/30 s step,
//! heap memory, and the bytes and datagrams going out. [`fidelity`] puts a modelled network and the game's own interpolator
//! (`ob_presence`) behind it and measures what a player sees of the others. Driven by `examples/efficiency.rs` (prints
//! the numbers) and `tests/efficiency.rs` (holds the deterministic ones to a budget). No sockets, nothing audible, no
//! game files.
//!
//! The bots drive circuits of 150 to 400 m radius at 25 to 45 m/s around meeting points spread over 1 x 1 km, each
//! sending its pose every second simulation tick (30 a second, as the game does). The routes are generated from the
//! player's number only, so a run is the same on every machine; CPU time is the only number that is not.

use ob_net_proto::codec::{decode_datagram, encode_datagram};
use ob_net_proto::*;
use ob_presence::{Lights, PoseSample, interp::Interpolator};
use ob_server::outbox::PoseOutbox;
use ob_server::{Hub, InterestLimits, Out, ServerConfig};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::Instant;

/// This thread's CPU time, microseconds (not the wall clock: other work on the machine does not count; elsewhere than Linux the
/// wall clock).
fn cpu_us() -> f64 {
    #[cfg(target_os = "linux")]
    {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `t` is a valid timespec the call fills in.
        if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) } == 0 {
            return t.tv_sec as f64 * 1e6 + t.tv_nsec as f64 / 1e3;
        }
    }
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1e6
}

/// What one thread allocated.
#[derive(Clone, Copy)]
struct Heap {
    /// Bytes live now: below zero when the thread freed more of another thread's than it holds.
    live: isize,
    peak: isize,
    calls: usize,
}

thread_local! {
    /// Each thread counts its own: the test runner's threads (a test starting, its result printed) allocate a few kilobytes
    /// while a session runs, and counted with the server's they moved its peak from run to run.
    static HEAP: Cell<Heap> = const { Cell::new(Heap { live: 0, peak: 0, calls: 0 }) };
}

fn count(bytes: isize, calls: usize) {
    HEAP.with(|c| {
        let mut h = c.get();
        h.live += bytes;
        h.peak = h.peak.max(h.live);
        h.calls += calls;
        c.set(h);
    });
}

/// A global allocator that counts this thread's live heap bytes, their peak and its calls (a binary that wants memory
/// numbers installs it with `#[global_allocator]`; without it they read 0).
pub struct CountingAlloc;

// SAFETY: every call is passed to the system allocator unchanged; only counters are added (a `Cell` with a constant start
// and no destructor, so counting never allocates).
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        count(if p.is_null() { 0 } else { l.size() as isize }, 1);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        count(-(l.size() as isize), 0);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, new) };
        count(if q.is_null() { 0 } else { new as isize - l.size() as isize }, 1);
        q
    }
}

fn heap() -> Heap {
    HEAP.with(Cell::get)
}

/// How poses travel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wire {
    /// The full pose, a datagram each: what a 0.15 or 0.16 game speaks, and this server with it.
    #[default]
    Full,
    /// Compact poses up and down, by the feature bit.
    Compact,
}

impl Wire {
    fn features(self) -> u32 {
        match self {
            Wire::Full => features::WORLD,
            Wire::Compact => features::WORLD | features::COMPACT_POSE,
        }
    }

    /// A pose as the game sends it.
    fn encode(self, p: &Pose) -> Vec<u8> {
        let up = match self {
            Wire::Full => DatagramUp::Pose(*p),
            Wire::Compact => DatagramUp::PoseQ(PackedPose::pack(p)),
        };
        encode_datagram(&up).expect("a pose encodes")
    }
}

/// What a run does.
#[derive(Clone, Debug)]
pub struct Params {
    pub wire: Wire,
    pub players: usize,
    /// Simulated seconds of driving (after the join).
    pub secs: f64,
    pub interest: InterestLimits,
}

/// What a run measured. Bytes are datagram payloads as the server sends them; `wire_*` adds the estimated UDP, IP and
/// QUIC overhead of every datagram ([`WIRE_OVERHEAD`]).
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub wire: Wire,
    pub players: usize,
    pub secs: f64,
    pub steps: u64,
    /// Server CPU per 1/30 s step (every player's pose in, the plan, what goes out), microseconds.
    pub step_mean_us: f64,
    pub step_p99_us: f64,
    pub step_max_us: f64,
    /// Heap allocations per step: the part of the CPU's work that is the same on every machine, so a budget can hold it.
    pub allocs_per_step: f64,
    /// CPU per pose taken in (all its work: checks, interest, encoding of what goes out), microseconds.
    pub per_pose_us: f64,
    /// Heap bytes the server holds with everybody joined, per player; and the most it held while running, per player.
    pub heap_join_per_player: f64,
    pub heap_peak_per_player: f64,
    /// Datagram payload bytes in and out, per player per second.
    pub bytes_in_per_player_s: f64,
    pub bytes_out_per_player_s: f64,
    /// Datagrams out per player per second, and poses out per player per second.
    pub dgrams_out_per_player_s: f64,
    pub poses_out_per_player_s: f64,
    /// Payload plus estimated overhead, out, per player per second.
    pub wire_out_per_player_s: f64,
    /// The mean size of a pose as sent (payload bytes per pose, the batch's share included).
    pub bytes_per_pose: f64,
    /// A digest of every pose out (receiver, sender, microsecond): the same on every machine for the same run.
    pub digest: u64,
    /// Mean µs a pose waited in the server's outbox (0 without batching).
    pub batch_delay_us: f64,
}

/// UDP 8 + IPv4 20 + QUIC short header (1 + 8 connection id + 2 packet number) + 16 authentication tag + 1 datagram
/// frame type: an estimate for a server on IPv4, to compare datagrams of different sizes.
pub const WIRE_OVERHEAD: usize = 56;

const US_STEP: u64 = 33_333;
const JOIN_STEP: u64 = 1_000;

fn lcg(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*s >> 33) as f64) / ((1u64 << 31) as f64)
}

/// One bot's circuit.
struct Bot {
    cx: f64,
    cy: f64,
    r: f64,
    v: f64,
    phase: f64,
    dir: f64,
}

fn bots(n: usize) -> Vec<Bot> {
    (0..n)
        .map(|i| {
            let mut s = 0x9E37_79B9_7F4A_7C15u64 ^ (i as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let meet = i % 4;
            let (mx, my) = ((meet % 2) as f64 * 500.0, (meet / 2) as f64 * 500.0);
            Bot {
                cx: mx + (lcg(&mut s) - 0.5) * 300.0,
                cy: my + (lcg(&mut s) - 0.5) * 300.0,
                r: 150.0 + lcg(&mut s) * 250.0,
                v: 25.0 + lcg(&mut s) * 20.0,
                phase: lcg(&mut s) * std::f64::consts::TAU,
                dir: if lcg(&mut s) < 0.5 { 1.0 } else { -1.0 },
            }
        })
        .collect()
}

fn pose_of(b: &Bot, t: f64, seq: u16, sent_us: u32) -> Pose {
    let w = b.dir * b.v / b.r;
    let a = b.phase + w * t;
    let (s, c) = ob_core::detmath::f64::sin_cos(a);
    // The car's heading is the circle's tangent.
    let yaw = a + b.dir * std::f64::consts::FRAC_PI_2;
    let (hs, hc) = ob_core::detmath::f64::sin_cos(yaw / 2.0);
    Pose {
        seq,
        sent_us,
        epoch: 0,
        activity: Activity::FreeRoam,
        position: [(b.cx + b.r * c) as f32, (b.cy + b.r * s) as f32, 12.0],
        velocity: [(-b.dir * b.v * s) as f32, (b.dir * b.v * c) as f32, 0.0],
        orientation: [0.0, 0.0, hs as f32, hc as f32],
        spin: [0.0, 0.0, w as f32],
        steer: (b.dir * 0.3) as f32,
        throttle: 0.6,
        brake: 0.0,
        rpm: 3000.0 + (b.v * 80.0) as f32,
        speed: b.v as f32,
        gear: 3,
        lights: lights::HEADLIGHTS,
    }
}

fn config(p: &Params) -> ServerConfig {
    ServerConfig {
        world: true,
        world_capacity: 256,
        world_instances: 4,
        max_players: 4096,
        // The bots prove no player key: without this the server takes them all out after 10 s.
        world_key_wait_us: 0,
        interest: p.interest.clone(),
        ..ServerConfig::default()
    }
}

/// Runs the session and returns what it measured.
pub fn run(p: &Params) -> Report {
    let heap0 = heap().live;
    let mut hub = Hub::new(config(p));
    let mut now = 0u64;
    for i in 0..p.players {
        let c = i as u64 + 1;
        now += JOIN_STEP;
        hub.connect(c, now);
        hub.control(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() }, now);
        let profile = Profile { name: format!("p{i}"), car: 1, color: 0 };
        hub.control(
            c,
            ClientMsg::JoinWorld { profile, resume: None, instance: None, features: p.wire.features() },
            now,
        );
        hub.drain();
    }
    let peak_base = heap().live;
    let heap_join = peak_base - heap0;
    HEAP.with(|c| c.set(Heap { peak: peak_base, ..c.get() }));
    now += 1_000_000;
    let routes = bots(p.players);
    let steps = (p.secs * 1e6 / US_STEP as f64) as u64;
    let start = now;
    let mut r = Report {
        wire: p.wire,
        players: p.players,
        secs: p.secs,
        steps,
        heap_join_per_player: heap_join as f64 / p.players as f64,
        ..Report::default()
    };
    let mut step_us: Vec<f64> = Vec::with_capacity(steps as usize);
    let (mut bytes_in, mut bytes_out, mut dgrams, mut poses) = (0u64, 0u64, 0u64, 0u64);
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    let mut cpu_total = 0.0f64;
    let mut last_tick = now;
    let mut outbox = PoseOutbox::new(hub.config().pose_batch_us);
    let mut ready: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut ups: Vec<(u64, Vec<u8>)> = Vec::with_capacity(p.players);
    for k in 0..steps {
        let t = k as f64 * US_STEP as f64 / 1e6;
        ups.clear();
        for (i, b) in routes.iter().enumerate() {
            // Each player at its own phase inside the step.
            let at = start + k * US_STEP + (i as u64 * 500) % US_STEP;
            ups.push((at, p.wire.encode(&pose_of(b, t, k as u16, at as u32))));
        }
        // From here on it is the server's work: the bytes of every pose in, the bytes of every datagram out.
        let (t0, calls) = (cpu_us(), heap().calls);
        for (i, (at, up)) in ups.iter().enumerate() {
            let at = *at;
            while last_tick + 50_000 <= at {
                last_tick += 50_000;
                hub.tick(last_tick);
            }
            bytes_in += up.len() as u64;
            hub.datagram_sized(i as u64 + 1, decode_datagram(up).expect("a pose decodes"), up.len(), at);
            for relay in hub.take_relays() {
                poses += relay.to.len() as u64;
                for (to, _) in &relay.to {
                    for x in [*to, u64::from(relay.player), at] {
                        digest = (digest ^ x).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                outbox.push(&relay, at, &mut ready);
            }
            for o in hub.drain() {
                if let Out::Datagram(to, d) = o {
                    ready.extend(encode_datagram(&d).map(|b| (to, b)));
                }
            }
            outbox.flush_due(at, &mut ready);
            for (_, b) in ready.drain(..) {
                bytes_out += b.len() as u64;
                dgrams += 1;
            }
        }
        let us = cpu_us() - t0;
        r.allocs_per_step += (heap().calls - calls) as f64 / steps as f64;
        cpu_total += us;
        step_us.push(us);
    }
    assert_eq!(hub.player_count(), p.players, "everybody drove to the end");
    step_us.sort_by(|a, b| a.total_cmp(b));
    let n = p.players as f64;
    r.step_mean_us = cpu_total / steps.max(1) as f64;
    r.step_p99_us = step_us.get(((step_us.len() as f64) * 0.99) as usize).copied().unwrap_or(0.0);
    r.step_max_us = step_us.last().copied().unwrap_or(0.0);
    r.per_pose_us = cpu_total / (steps.max(1) as f64 * n);
    r.heap_peak_per_player = (heap().peak - peak_base) as f64 / n;
    r.bytes_in_per_player_s = bytes_in as f64 / n / p.secs;
    r.bytes_out_per_player_s = bytes_out as f64 / n / p.secs;
    r.dgrams_out_per_player_s = dgrams as f64 / n / p.secs;
    r.poses_out_per_player_s = poses as f64 / n / p.secs;
    r.wire_out_per_player_s = (bytes_out + dgrams * WIRE_OVERHEAD as u64) as f64 / n / p.secs;
    r.bytes_per_pose = if poses > 0 { bytes_out as f64 / poses as f64 } else { 0.0 };
    r.digest = digest;
    r.batch_delay_us =
        if outbox.stats.poses > 0 { outbox.stats.waited_us as f64 / outbox.stats.poses as f64 } else { 0.0 };
    r
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{} players, {:.0} s ({} steps), {:?} wire", self.players, self.secs, self.steps, self.wire)?;
        writeln!(
            f,
            "  cpu per 1/30 s step: mean {:.1} us, p99 {:.1} us, max {:.1} us; per pose in {:.2} us; {:.1} allocations",
            self.step_mean_us, self.step_p99_us, self.step_max_us, self.per_pose_us, self.allocs_per_step
        )?;
        writeln!(
            f,
            "  heap per player: {:.0} B at join, {:.0} B more at the peak",
            self.heap_join_per_player, self.heap_peak_per_player
        )?;
        writeln!(
            f,
            "  per player per second: in {:.0} B; out {:.0} B in {:.1} datagrams ({:.1} poses, {:.1} B per pose), ~{:.0} B on the wire",
            self.bytes_in_per_player_s,
            self.bytes_out_per_player_s,
            self.dgrams_out_per_player_s,
            self.poses_out_per_player_s,
            self.bytes_per_pose,
            self.wire_out_per_player_s
        )?;
        if self.batch_delay_us > 0.0 {
            writeln!(f, "  a pose waits {:.1} ms in the outbox on average", self.batch_delay_us / 1000.0)?;
        }
        write!(f, "  digest {:016x}", self.digest)
    }
}

/// What a player sees of the others ([`fidelity`]), for the cars within a distance of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// Drawn frames looked at (one car in one frame).
    pub frames: u64,
    /// Metres between the drawn car and where it really is at that moment, mean and largest: the delay shows here.
    pub behind_m: f64,
    pub behind_max_m: f64,
    /// Metres between the drawn car and the road it really drives (its circuit), mean and largest: no delay in it.
    pub off_path_m: f64,
    pub off_path_max_m: f64,
    /// Metres the car's step from one frame to the next differs from its speed over the frame, largest: jerks.
    pub jerk_max_m: f64,
    /// Degrees between the drawn heading and the heading of the road at the drawn place, largest.
    pub turn_max_deg: f64,
}

impl Seen {
    fn add(&mut self, behind: f64, off: f64, jerk: f64, turn: f64) {
        self.frames += 1;
        self.behind_m += behind;
        self.off_path_m += off;
        self.behind_max_m = self.behind_max_m.max(behind);
        self.off_path_max_m = self.off_path_max_m.max(off);
        self.jerk_max_m = self.jerk_max_m.max(jerk);
        self.turn_max_deg = self.turn_max_deg.max(turn);
    }
}

/// What [`fidelity`] measured: cars within 150 m, 400 m, 1 km; and how long after a car's first pose the others first
/// have one of it, milliseconds, mean and largest (the network's way included).
#[derive(Clone, Copy, Debug, Default)]
pub struct Fidelity {
    pub near: Seen,
    pub mid: Seen,
    pub far: Seen,
    pub first_ms: f64,
    pub first_max_ms: f64,
}

/// An event of [`fidelity`]'s modelled network, by time.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    /// A pose of a player reaches the server.
    Up(usize, Vec<u8>),
    /// A datagram of the server reaches a player.
    Down(usize, Vec<u8>),
    /// The server's 50 ms tick.
    Tick,
}

/// Everybody drives for `secs`, every game drawing at `fps`: poses leave on the first frame at or after their
/// simulation tick, take 20 ms and up to 8 ms of jitter each way, and are drawn by the game's interpolator.
pub fn fidelity(wire: Wire, players: usize, fps: u64, secs: f64) -> Fidelity {
    const TICK: u64 = 50_000;
    let p = Params { wire, players, secs, interest: InterestLimits::default() };
    let mut hub = Hub::new(config(&p));
    let mut now = 0u64;
    let mut number = std::collections::HashMap::new();
    for i in 0..players {
        let c = i as u64 + 1;
        now += JOIN_STEP;
        hub.connect(c, now);
        hub.control(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() }, now);
        let profile = Profile { name: format!("p{i}"), car: 1, color: 0 };
        hub.control(c, ClientMsg::JoinWorld { profile, resume: None, instance: None, features: wire.features() }, now);
        for o in hub.drain() {
            if let Out::Control(_, ServerMsg::Joined { player, .. }) = o {
                number.insert(player, i);
            }
        }
    }
    let start = now + 1_000_000;
    let routes = bots(players);
    let mut outbox = PoseOutbox::new(hub.config().pose_batch_us);
    let mut events: BinaryHeap<Reverse<(u64, u64, Event)>> = BinaryHeap::new();
    let mut order = 0u64;
    let mut noise = 0x5DEE_CE66u64;
    let mut way = || 20_000 + (lcg(&mut noise) * 8_000.0) as u64;
    let end = start + (secs * 1e6) as u64;
    // A player comes in every 250 ms, so the first sight of a newcomer is measured too.
    let enters = |i: usize| start + i as u64 * 250_000 / (players as u64 / 16).max(1);
    let frame_us = |f: u64| f * 1_000_000 / fps;
    for (i, b) in routes.iter().enumerate() {
        for k in 0.. {
            // The simulation tick of this pose, and the frame that runs it.
            let tick = enters(i) + k * US_STEP;
            if tick >= end {
                break;
            }
            let sent = start + frame_us(((tick - start) * fps).div_ceil(1_000_000));
            let pose = pose_of(b, (tick - start) as f64 / 1e6, k as u16, tick as u32);
            order += 1;
            events.push(Reverse((sent + way(), order, Event::Up(i, wire.encode(&pose)))));
        }
    }
    order += 1;
    events.push(Reverse((start, order, Event::Tick)));
    let mut cars: Vec<Vec<Interpolator>> = (0..players).map(|_| vec![Interpolator::new(); players]).collect();
    let mut last: Vec<Vec<Option<[f64; 2]>>> = vec![vec![None; players]; players];
    let mut first: Vec<Vec<Option<u64>>> = vec![vec![None; players]; players];
    let mut out = Fidelity::default();
    let mut ready: Vec<(u64, Vec<u8>)> = Vec::new();
    for f in 0.. {
        let frame = start + frame_us(f);
        if frame >= end {
            break;
        }
        loop {
            let event_at = events.peek().map(|e| e.0.0);
            // The outbox's own deadline, as the server's timer serves it.
            if let Some(due) = outbox.next_due().filter(|d| *d <= frame && event_at.is_none_or(|e| *d < e)) {
                outbox.flush_due(due, &mut ready);
                for (to, b) in ready.drain(..) {
                    order += 1;
                    events.push(Reverse((due + way(), order, Event::Down(to as usize - 1, b))));
                }
                continue;
            }
            if event_at.is_none_or(|e| e > frame) {
                break;
            }
            let Some(Reverse((at, _, e))) = events.pop() else { break };
            match e {
                Event::Tick => {
                    hub.tick(at);
                    order += 1;
                    events.push(Reverse((at + TICK, order, Event::Tick)));
                }
                Event::Up(i, b) => {
                    hub.datagram_sized(i as u64 + 1, decode_datagram(&b).expect("a pose"), b.len(), at);
                    for relay in hub.take_relays() {
                        outbox.push(&relay, at, &mut ready);
                    }
                    hub.drain();
                    outbox.flush_due(at, &mut ready);
                    for (to, b) in ready.drain(..) {
                        order += 1;
                        events.push(Reverse((at + way(), order, Event::Down(to as usize - 1, b))));
                    }
                }
                Event::Down(r, b) => {
                    let list = match decode_datagram::<DatagramDown>(&b).expect("a datagram") {
                        DatagramDown::Pose { player, pose } => vec![(player, pose)],
                        DatagramDown::PoseBatch(b) => {
                            b.0.iter().map(|x| (x.player, x.pose.unpack().expect("a pose"))).collect()
                        }
                        _ => vec![],
                    };
                    for (player, q) in list {
                        let s = number[&player];
                        first[r][s].get_or_insert(at);
                        cars[r][s].push(at as f64 / 1e6, sample(&q));
                    }
                }
            }
        }
        let t = (frame - start) as f64 / 1e6;
        for r in 0..players {
            let me = place(&routes[r], t);
            for s in 0..players {
                if s == r || frame < enters(r).max(enters(s)) {
                    continue;
                }
                let Some(d) = cars[r][s].sample(frame as f64 / 1e6) else { continue };
                let drawn = [f64::from(d.pose.position[0]), f64::from(d.pose.position[1])];
                let before = last[r][s].replace(drawn);
                // The first two seconds of a car the interpolator still settles.
                let (Some(seen), Some(before)) = (first[r][s], before) else { continue };
                if frame < seen + 2_000_000 {
                    continue;
                }
                let b = &routes[s];
                let real = place(b, t);
                let (x, y) = (drawn[0] - b.cx, drawn[1] - b.cy);
                let radius = (x * x + y * y).sqrt();
                let step = gap(drawn, before);
                let turn = {
                    // The road's direction at the drawn place against the drawn car's: half-angle form, no inverse needed
                    // beyond a small angle's own size.
                    let (ux, uy) = (-b.dir * y / radius, b.dir * x / radius);
                    let q = d.pose.rotation.map(f64::from);
                    let (hx, hy) = (1.0 - 2.0 * q[2] * q[2], 2.0 * q[2] * q[3]);
                    (ux * hy - uy * hx).abs().to_degrees()
                };
                let near = gap(me, real);
                let to = match near {
                    n if n <= 150.0 => &mut out.near,
                    n if n <= 400.0 => &mut out.mid,
                    _ => &mut out.far,
                };
                to.add(gap(drawn, real), (radius - b.r).abs(), (step - b.v / fps as f64).abs(), turn);
            }
        }
    }
    assert_eq!(hub.player_count(), players, "everybody drove to the end");
    let mut n = 0u64;
    for r in 0..players {
        for s in 0..players {
            if let Some(at) = first[r][s].filter(|_| r != s) {
                // From the moment both were there.
                let ms = at.saturating_sub(enters(r).max(enters(s))) as f64 / 1000.0;
                out.first_ms += ms;
                out.first_max_ms = out.first_max_ms.max(ms);
                n += 1;
            }
        }
    }
    assert_eq!(n as usize, players * (players - 1), "everybody has a pose of everybody");
    out.first_ms /= n as f64;
    for x in [&mut out.near, &mut out.mid, &mut out.far] {
        x.behind_m /= x.frames.max(1) as f64;
        x.off_path_m /= x.frames.max(1) as f64;
    }
    out
}

fn place(b: &Bot, t: f64) -> [f64; 2] {
    let (s, c) = ob_core::detmath::f64::sin_cos(b.phase + b.dir * b.v / b.r * t);
    [b.cx + b.r * c, b.cy + b.r * s]
}

fn gap(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}

/// A pose as the game hands it to the interpolator.
fn sample(p: &Pose) -> PoseSample {
    PoseSample {
        time_s: f64::from(p.sent_us) / 1e6,
        epoch: p.epoch,
        position: p.position,
        rotation: p.orientation,
        velocity: p.velocity,
        steer: p.steer,
        throttle: p.throttle,
        rpm: p.rpm,
        speed: p.speed,
        gear: p.gear,
        lights: Lights(p.lights),
        activity: p.activity as u8,
    }
}

impl std::fmt::Display for Fidelity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (name, s) in [("within 150 m", &self.near), ("150 to 400 m", &self.mid), ("past 400 m", &self.far)] {
            writeln!(
                f,
                "  {name}: behind {:.3} m (max {:.3}), off its road {:.4} m (max {:.4}), jerk max {:.4} m, turn max {:.3} deg ({} car frames)",
                s.behind_m, s.behind_max_m, s.off_path_m, s.off_path_max_m, s.jerk_max_m, s.turn_max_deg, s.frames
            )?;
        }
        write!(f, "  first sight of a car after {:.1} ms (max {:.1})", self.first_ms, self.first_max_ms)
    }
}

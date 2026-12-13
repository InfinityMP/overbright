//! Other players' presence, independent of any protocol and of the network.
//!
//! A transport (the server client, a test's bot) creates a [`feed`] and sends [`Feed`] values into the
//! [`FeedSender`]; the game owns the [`RemotePlayers`] end, drains it once per drawn frame and reads, per remote
//! player, the interpolated [`DrawnPlayer`] to show (car, lights, engine sound, minimap dot, name label). This crate
//! has no socket, thread, clock, window, GPU or audio code and no dependency: nothing in it can reach a network, and
//! with nothing fed it holds nothing.

pub mod interp;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};

pub use interp::{Interpolator, Sampled};

/// Most remote players kept (a feed's extra joins are ignored).
pub const PLAYERS_MAX: usize = 96;
/// A remote player with no sample for this long is not shown (seconds).
pub const STALE_S: f64 = 3.0;
/// Longest name and car name kept (bytes; a feed's longer ones are cut at a character boundary).
pub const NAME_MAX: usize = 32;

/// Light switches of a [`PoseSample`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lights(pub u8);

impl Lights {
    pub const HEAD: u8 = 1;
    pub const BRAKE: u8 = 2;
    pub fn head(self) -> bool {
        self.0 & Self::HEAD != 0
    }
    pub fn brake(self) -> bool {
        self.0 & Self::BRAKE != 0
    }
    pub fn new(head: bool, brake: bool) -> Self {
        Self(u8::from(head) * Self::HEAD | u8::from(brake) * Self::BRAKE)
    }
}

/// One pose of a remote car, in world metres (the game's world axes, Z up), as the sender simulated it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseSample {
    /// The sender's time of this pose in seconds (its tick over its tick rate, or a synchronised clock): any steady
    /// clock, only differences matter. Samples of one player must rise; an older or repeated one is ignored.
    pub time_s: f64,
    /// Changes when the sender jumped (teleport, respawn, new activity): no blending across it.
    pub epoch: u8,
    pub position: [f32; 3],
    /// Unit quaternion x, y, z, w.
    pub rotation: [f32; 4],
    /// Metres per second.
    pub velocity: [f32; 3],
    /// -1 (left) to 1 (right).
    pub steer: f32,
    /// 0 to 1.
    pub throttle: f32,
    pub rpm: f32,
    /// Metres per second along the car (turns the wheels).
    pub speed: f32,
    /// -1 reverse, 0 neutral, 1.. gears.
    pub gear: i8,
    pub lights: Lights,
}

impl Default for PoseSample {
    fn default() -> Self {
        Self {
            time_s: 0.0,
            epoch: 0,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            velocity: [0.0; 3],
            steer: 0.0,
            throttle: 0.0,
            rpm: 0.0,
            speed: 0.0,
            gear: 0,
            lights: Lights::default(),
        }
    }
}

/// What a feed tells the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Feed {
    /// A player is in the room (or renamed); `id` is the feed's own stable number for it.
    Join { id: u32, name: String },
    /// The car the player drives: a car type's name as the game's data names it.
    Car { id: u32, car: String },
    Pose { id: u32, sample: PoseSample },
    Gone { id: u32 },
}

/// The sending end: cloneable, `Send`; a transport thread or a bot holds it. A send after the game dropped its end
/// is dropped silently.
#[derive(Clone)]
pub struct FeedSender(Sender<Feed>);

impl FeedSender {
    pub fn send(&self, f: Feed) {
        let _ = self.0.send(f);
    }
}

/// A feed: the sender for a transport and the receiver for [`RemotePlayers::attach`].
pub fn feed() -> (FeedSender, Receiver<Feed>) {
    let (tx, rx) = channel();
    (FeedSender(tx), rx)
}

/// One remote player as drawn this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnPlayer {
    pub id: u32,
    pub name: String,
    /// The car type's name, once the feed said it.
    pub car: Option<String>,
    pub pose: PoseSample,
    /// The wheels' turn in radians, advanced with the speed between frames.
    pub wheel_roll: f32,
}

struct Player {
    name: String,
    car: Option<String>,
    interp: Interpolator,
    drawn: Option<(PoseSample, f32)>,
}

/// The remote players: fed through a channel, stepped once per drawn frame. Empty and inert until a feed is attached.
#[derive(Default)]
pub struct RemotePlayers {
    rx: Option<Receiver<Feed>>,
    players: BTreeMap<u32, Player>,
    last_now: Option<f64>,
}

fn cut(s: &str) -> String {
    let mut n = s.len().min(NAME_MAX);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    s[..n].to_owned()
}

impl RemotePlayers {
    /// Whether a feed is attached or players are known (the game's frame hooks skip all work when not).
    pub fn active(&self) -> bool {
        self.rx.is_some() || !self.players.is_empty()
    }

    /// Takes a feed's receiving end (replacing an earlier one and forgetting its players).
    pub fn attach(&mut self, rx: Receiver<Feed>) {
        self.players.clear();
        self.rx = Some(rx);
    }

    /// Drops the feed and every player.
    pub fn detach(&mut self) {
        self.rx = None;
        self.players.clear();
    }

    /// One feed value in (also the way a test feeds without a channel). `now` is the caller's steady clock, seconds.
    pub fn apply(&mut self, now: f64, f: Feed) {
        match f {
            Feed::Join { id, name } => {
                if self.players.len() < PLAYERS_MAX || self.players.contains_key(&id) {
                    self.players
                        .entry(id)
                        .or_insert_with(|| Player { name: String::new(), car: None, interp: Interpolator::new(), drawn: None })
                        .name = cut(&name);
                }
            }
            Feed::Car { id, car } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.car = Some(cut(&car));
                }
            }
            Feed::Pose { id, sample } => {
                if let Some(p) = self.players.get_mut(&id).filter(|_| valid(&sample)) {
                    p.interp.push(now, sample);
                }
            }
            Feed::Gone { id } => {
                self.players.remove(&id);
            }
        }
    }

    /// Once per drawn frame: drains the feed, then each player's drawn pose at `now` (seconds on a steady clock; the
    /// same clock for every call). A player with no sample for [`STALE_S`] is not drawn.
    pub fn step(&mut self, now: f64) {
        let mut pending = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(f) = rx.try_recv() {
                pending.push(f);
                if pending.len() >= 4096 {
                    break;
                }
            }
        }
        for f in pending {
            self.apply(now, f);
        }
        let dt = self.last_now.map_or(0.0, |l| (now - l).clamp(0.0, 0.25)) as f32;
        self.last_now = Some(now);
        for p in self.players.values_mut() {
            let fresh = p.interp.last_push().is_some_and(|t| now - t <= STALE_S);
            let Some(s) = p.interp.sample(now).filter(|_| fresh) else {
                p.drawn = None;
                continue;
            };
            let roll = p.drawn.map_or(0.0, |d| d.1);
            p.drawn = Some((s.pose, (roll + s.pose.speed / WHEEL_RADIUS_M * dt).rem_euclid(std::f32::consts::TAU)));
        }
    }

    /// The players with a drawn pose, by id.
    pub fn drawn(&self) -> impl Iterator<Item = DrawnPlayer> + '_ {
        self.players.iter().filter_map(|(id, p)| {
            let (pose, roll) = p.drawn?;
            Some(DrawnPlayer { id: *id, name: p.name.clone(), car: p.car.clone(), pose, wheel_roll: roll })
        })
    }

    /// Players known (drawn or not).
    pub fn len(&self) -> usize {
        self.players.len()
    }

    pub fn is_empty(&self) -> bool {
        self.players.is_empty()
    }
}

/// A wheel's radius for turning it with the speed (metres).
const WHEEL_RADIUS_M: f32 = 0.33;

/// A sample with a non-finite number or an absurd place is dropped (a feed is not trusted).
fn valid(s: &PoseSample) -> bool {
    let finite = s.time_s.is_finite()
        && s.position.iter().chain(&s.rotation).chain(&s.velocity).all(|v| v.is_finite())
        && [s.steer, s.throttle, s.rpm, s.speed].iter().all(|v| v.is_finite());
    finite && s.position.iter().all(|v| v.abs() < 1.0e6) && s.velocity.iter().all(|v| v.abs() < 1.0e4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(i: u32) -> PoseSample {
        PoseSample {
            time_s: 1.0 + f64::from(i) * 0.05,
            position: [i as f32, 0.0, 0.0],
            velocity: [20.0, 0.0, 0.0],
            lights: Lights::new(true, true),
            ..Default::default()
        }
    }

    #[test]
    fn nothing_fed_nothing_drawn() {
        let mut r = RemotePlayers::default();
        assert!(!r.active());
        r.step(1.0);
        assert_eq!(r.drawn().count(), 0);
        assert!(!r.active());
    }

    #[test]
    fn a_fed_player_is_drawn_with_name_car_and_lights() {
        let (tx, rx) = feed();
        let mut r = RemotePlayers::default();
        r.attach(rx);
        tx.send(Feed::Join { id: 3, name: "Ann".into() });
        tx.send(Feed::Car { id: 3, car: "COROLLA".into() });
        for i in 0..8 {
            tx.send(Feed::Pose { id: 3, sample: sample(i) });
        }
        r.step(0.4);
        let d: Vec<_> = r.drawn().collect();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].name.as_str(), d[0].car.as_deref()), ("Ann", Some("COROLLA")));
        assert!(d[0].pose.lights.brake() && d[0].pose.lights.head());
        tx.send(Feed::Gone { id: 3 });
        r.step(0.5);
        assert_eq!(r.drawn().count(), 0);
    }

    #[test]
    fn bad_input_is_dropped_without_panic() {
        let mut r = RemotePlayers::default();
        r.apply(0.0, Feed::Pose { id: 1, sample: sample(0) }); // unknown player
        r.apply(0.0, Feed::Join { id: 1, name: "é".repeat(100) });
        let mut s = sample(0);
        s.position[0] = f32::NAN;
        r.apply(0.0, Feed::Pose { id: 1, sample: s });
        s.position[0] = 1e9;
        r.apply(0.0, Feed::Pose { id: 1, sample: s });
        r.step(0.0);
        assert_eq!(r.drawn().count(), 0);
        assert!(r.players[&1].name.len() <= NAME_MAX);
        for id in 0..500 {
            r.apply(0.0, Feed::Join { id, name: String::new() });
        }
        assert_eq!(r.len(), PLAYERS_MAX);
    }

    #[test]
    fn a_stale_player_is_not_drawn() {
        let mut r = RemotePlayers::default();
        r.apply(0.0, Feed::Join { id: 1, name: "A".into() });
        for i in 0..4 {
            r.apply(f64::from(i) * 0.05, Feed::Pose { id: 1, sample: sample(i) });
        }
        r.step(0.3);
        assert_eq!(r.drawn().count(), 1);
        r.step(10.0);
        assert_eq!(r.drawn().count(), 0);
    }
}

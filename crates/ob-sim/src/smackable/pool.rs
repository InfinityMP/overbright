//! The pool of woken props and its upkeep (issue #1081): at most 32 prop
//! bodies at once, an unhit prop put back to rest, a prop's own life after
//! its first knock, and the clean-up of the props far from the player or
//! under the ground.
//!
//! Traced (SPEED2.EXE):
//! * The pool [0x86B374] is made by 0x5B4230 with 0x20 slots of 0x510
//!   bytes for the factory 0x5B41C0 (+0x18 used, +0x2C slots; 0x43CD20 =
//!   +0x2C − +0x18 the free count, 0x43CD10 full). The wake 0x5B13A0 makes
//!   no body while the pool is full: the prop stays unhit.
//! * At the end of each woken prop's frame (0x5B1DE0 → 0x5ADE20): a prop
//!   never knocked loose (+0x15C still 0) with no pair left (+0x16, the
//!   pairs 0x5A0350 counts up and their deletion counts down) more than
//!   2 s (0x7844C0) after it woke (+0x158) is put back where it stood: its
//!   made bit 0x86AD78 cleared, an unhit body made again (0x5AD900) and the
//!   prop body deleted. A knocked prop whose kind has a life (info +0xC0)
//!   is deleted once that many seconds have passed since its first knock
//!   (vtable +0x90 is a bare `ret`); its made bit stays set.
//! * The world update (0x60A037 → 0x59E360, before every body's frame
//!   0x5F0F10 and the collision step 0x5FFA60): with fewer than 4 free
//!   slots 0x5AD430(1) runs every update, else 0x5AD430(0) when
//!   (0x7FB724 + 0x4D) mod 128 = 0. 0x5AD430(0) deletes each prop body
//!   (+0x11 = 1, +0x12 set, info +0xE4 = 0) whose ground query (body +0x60,
//!   0x5E68E0: the collision pack of the section under it) has no pack
//!   (its section not loaded; never in the clone, which keeps them all), or whose centre of mass plus its reach
//!   (vtable +0x24 → +0x1C) is below the ground under it (0x5E7E80); its
//!   other branch (a speed over 1000 or a turn over 50) runs only while
//!   0x7FC854 is 0, and 0x7FC854 is 1 and never written. Then, with fewer
//!   than 10 free slots, each prop at rest (+0x506 clear) whose distance
//!   to the nearest player car (0x5F1170: world +0x80 / +0x90, the second
//!   9999999 in a one-player game) is over 300 m (20 m with fewer than 4
//!   free), or over 120 m with its first knock more than 15 s ago, is
//!   deleted. The free count is read once before the list walk; the bodies
//!   are deleted after it, in list order. A deleted prop's made bit stays
//!   set: the scenery instance stays hidden (flag 0x10, set when its unhit
//!   body went, 0x5ADAA0) and no unhit body is made for it again until the
//!   track loads anew (0x5B4230 clears the bits).
//!
//! Observed under Wine (free roam, L4RA; docs/formats/cars-1.md, "Pool and
//! clean-up"): unhit street signs went back to rest 1.98–2.17 s after they
//! woke (36 times); unhit water drums kept track-polygon pairs and stayed
//! awake for minutes; a resting drum 37 m away vanished on the update its
//! free count fell under 4 and did not wake again with the car on its
//! place.
//!
//! Inferred: which props keep pairs. The clone counts a car whose box meets
//! the prop's, a live record, a prop–prop pair, and for a prop without a
//! break impulse the track under it (the drums' +0x19 stayed set with 4–9
//! polygon pairs; the signs', break 0.1–0.2, did not; the writer of +0x19
//! for those was not traced). The 4000 Hz tick (0x865188) as the props'
//! own clock from the world's start, and the update counter's phase (0 at
//! the world's start, as `race.replay.world_updates`).

use super::*;

/// The pool's slots (0x5B4230: 0x20).
pub const POOL_SLOTS: usize = 32;
/// 0x7844C0: an unhit prop with no pair goes back to rest after this long.
const REST_AGAIN: f32 = 2.0;
/// 0x59E360: under this many free slots the clean-up runs every update
/// (and 0x5AD430 takes 20 m, 0x7850D8); under 10 it deletes far props
/// (300 m, 0x7852A8; or 120 m, 0x78AF80, 15 s after the first knock,
/// 0x787AF4).
const VERY_LOW: usize = 4;
const LOW: usize = 10;
const FAR_VERY_LOW: f32 = 20.0;
const FAR_LOW: f32 = 300.0;
const FAR_KNOCKED: f32 = 120.0;
const KNOCKED_AGO: f32 = 15.0;
/// 0x59E360: the ground sweep's cadence and phase.
const SWEEP_EVERY: u64 = 128;
const SWEEP_PHASE: u64 = 0x4D;
/// World +0x90 without a second player (0x5F1170 takes the smaller).
const NO_PLAYER: f32 = 9_999_999.0;
/// The sim tick 0x865188 runs at 4000 Hz; differences × 0.00025 (0x784268).
const TICK: f32 = 0.00025;

impl Props {
    /// The sim tick of this update.
    pub(super) fn now(&self) -> u64 {
        (self.clock * 4000.0).round() as u64
    }

    fn since(&self, tick: u64) -> f32 {
        self.now().saturating_sub(tick) as f32 * TICK
    }

    /// Whether the prop's body was deleted for good (its made bit set).
    pub(super) fn is_gone(&self, k: usize) -> bool {
        self.gone.get(k).copied().unwrap_or(false)
    }

    /// Whether another prop may wake (0x43CD10: the pool is not full).
    pub(super) fn has_room(&self) -> bool {
        self.woken.len() < POOL_SLOTS
    }

    /// The pool's free slots (0x43CD20).
    pub fn free_slots(&self) -> usize {
        POOL_SLOTS.saturating_sub(self.woken.len())
    }

    /// The props deleted for good while this track is loaded.
    pub fn removed(&self) -> usize {
        self.gone.iter().filter(|g| **g).count()
    }

    /// Whether prop `k` was deleted for good (it does not come back while
    /// the track is loaded).
    pub fn is_removed(&self, k: usize) -> bool {
        self.is_gone(k)
    }

    /// Whether prop `k` has a body (holds a pool slot).
    pub fn is_awake(&self, k: usize) -> bool {
        self.bodies.get(k).is_some_and(Option::is_some)
    }

    /// The woken props (the pool's used slots).
    pub fn awake(&self) -> usize {
        self.woken.len()
    }

    /// Drops prop `k`'s body; `gone` keeps its made bit (deleted for good),
    /// else it is unhit again at its rest pose.
    pub(super) fn drop_body(&mut self, k: usize, gone: bool) {
        if self.bodies[k].take().is_none() {
            return;
        }
        if let Ok(at) = self.woken.binary_search(&k) {
            self.woken.remove(at);
        }
        self.pairs.retain(|&(a, b), _| a != k && b != k);
        for b in self.bodies.iter_mut().flatten() {
            b.records.retain(|r| r.0 != Partner::Prop(k));
            b.pairs.remove(&Partner::Prop(k));
            b.made.remove(&Partner::Prop(k));
            b.sounds.remove(&Partner::Prop(k));
        }
        if gone {
            if self.gone.len() < self.bodies.len() {
                self.gone.resize(self.bodies.len(), false);
            }
            self.gone[k] = true;
        }
        self.changed.push(k);
        if ob_core::env_value_os!("NFSU2_PROP_LOG").is_some() {
            eprintln!("PROPDROP {k} @{} {}", log_step(), if gone { "gone" } else { "rest" });
        }
    }

    /// Whether prop `k` is in a pair (+0x16 > 0): a car whose box meets
    /// its box, a live record, a prop–prop pair, or the track under a prop
    /// without a break impulse (inferred, see the module notes).
    fn in_pair(&self, world: &World, cars: &[Racer], k: usize) -> bool {
        let (Some(b), prop) = (self.bodies[k].as_ref(), &world.smackables[k]) else { return false };
        if !b.records.is_empty() || self.pairs.keys().any(|&(x, y)| x == k || y == k) {
            return true;
        }
        if prop.info.break_impulse == 0.0 && !world.ground.is_empty() {
            return true;
        }
        let (lo, hi) = (b.centre.truncate() - Vec2::splat(prop.reach), b.centre.truncate() + Vec2::splat(prop.reach));
        cars.iter().filter(|c| c.state.streamed).any(|c| {
            let r = car_radius(c.car);
            let at = CarState::com_at(c.car, &c.state.pose()).truncate();
            !(at.x + r < lo.x || hi.x < at.x - r || at.y + r < lo.y || hi.y < at.y - r)
        })
    }

    /// 0x5ADE20 at the end of each woken prop's frame.
    pub(super) fn expire(&mut self, world: &World, cars: &[Racer]) {
        let woken = self.woken.clone();
        for k in woken {
            let Some(b) = self.bodies[k].as_ref() else { continue };
            match b.knocked_at {
                None => {
                    if self.since(b.woke_at) > REST_AGAIN && !self.in_pair(world, cars, k) {
                        self.drop_body(k, false);
                    }
                }
                Some(t) => {
                    let life = world.smackables[k].info.life;
                    if life != 0.0 && self.since(t) >= life {
                        self.drop_body(k, true);
                    }
                }
            }
        }
    }

    /// 0x59E360 → 0x5AD430 at the start of the world update, before the
    /// bodies' frames; `updates` is 0x7FB724.
    pub(crate) fn clean_up(&mut self, world: &World, cars: &[Racer]) {
        if !self.live(world) {
            return;
        }
        let free = self.free_slots();
        let low = free < VERY_LOW;
        let sweep = !low && (self.updates + SWEEP_PHASE) % SWEEP_EVERY == 0;
        if !low && !sweep {
            return;
        }
        let mut doomed: Vec<usize> = Vec::new();
        if sweep && !world.ground.is_empty() {
            // Phase one (0x7FC854 = 1): no ground, or under it.
            let collision = world.collision();
            for &k in &self.woken {
                let Some(b) = self.bodies[k].as_ref() else { continue };
                // 0x5E68E0 finds the section's collision pack under the
                // point (0x5DFEC0); none only while that section is not
                // loaded, and the clone keeps every section. Under the floor
                // found there, it goes; no floor found, it stays (inferred).
                let under =
                    collision.ground_at(b.centre).is_some_and(|(h, _)| b.centre.z + world.smackables[k].reach < h);
                if under {
                    if ob_core::env_value_os!("NFSU2_PROP_LOG").is_some() {
                        eprintln!("PROPSWEEP {k} centre {:?}", b.centre);
                    }
                    doomed.push(k);
                }
            }
        }
        if free < LOW {
            let far = if low { FAR_VERY_LOW } else { FAR_LOW };
            let players: Vec<Vec3> = cars.iter().filter(|c| c.state.human).map(|c| c.state.position).collect();
            for &k in &self.woken {
                let Some(b) = self.bodies[k].as_ref() else { continue };
                if b.moving || doomed.contains(&k) {
                    continue;
                }
                let d = players.iter().map(|p| p.distance(b.centre)).fold(NO_PLAYER, f32::min);
                let old_knock = b.knocked_at.is_some_and(|t| self.since(t) > KNOCKED_AGO);
                if d > far || (old_knock && d > FAR_KNOCKED) {
                    doomed.push(k);
                }
            }
        }
        for k in doomed {
            self.drop_body(k, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(n: usize) -> Props {
        Props { bodies: vec![None; n], ..Props::default() }
    }

    #[test]
    fn the_pool_has_32_slots() {
        let mut p = props(40);
        for k in 0..40 {
            if p.has_room() {
                p.bodies[k] = Some(wake(&super::super::tests::pylon()));
                p.woken.push(k);
            }
        }
        assert_eq!(p.awake(), POOL_SLOTS);
        assert_eq!(p.free_slots(), 0);
        p.drop_body(3, true);
        assert!(p.is_gone(3) && p.has_room() && p.removed() == 1);
        p.drop_body(4, false);
        assert!(!p.is_gone(4) && p.free_slots() == 2);
        assert_eq!(p.changed, vec![3, 4]);
    }

    /// A flat world (no track packs) with `n` pylons 50 m apart.
    fn flat(n: usize) -> World {
        let mut w = World::flat(5000.0);
        w.smackables = (0..n)
            .map(|k| {
                let mut p = super::super::tests::pylon();
                p.placement = k;
                p.rest = Mat4::from_translation(Vec3::new(50.0 * k as f32, 0.0, 0.4));
                p
            })
            .collect();
        w
    }

    /// The first `awake` pylons woken at rest, `woke` the tick.
    fn woken(w: &World, awake: usize, woke: u64) -> Props {
        let mut p = props(w.smackables.len());
        for k in 0..awake {
            let mut b = wake(&w.smackables[k]);
            b.woke_at = woke;
            p.bodies[k] = Some(b);
            p.woken.push(k);
        }
        p
    }

    /// 0x59E360 → 0x5AD430: with 10 or more free slots nothing far goes;
    /// with fewer, every prop at rest over 300 m from the player (none
    /// here: 9999999 m) goes on the sweep's update, moving ones stay.
    #[test]
    fn far_props_go_when_fewer_than_10_slots_are_free() {
        let w = flat(40);
        let mut p = woken(&w, 22, 0);
        for u in 0..256 {
            p.updates = u;
            p.clean_up(&w, &[]);
        }
        assert_eq!((p.awake(), p.removed()), (22, 0), "10 free: nothing goes");
        let mut p = woken(&w, 23, 0);
        p.bodies[5].as_mut().unwrap().moving = true;
        p.updates = 0;
        p.clean_up(&w, &[]);
        assert_eq!(p.awake(), 23, "9 free: only on (updates + 0x4D) mod 128 = 0");
        p.updates = 128 - 0x4D;
        p.clean_up(&w, &[]);
        assert_eq!((p.awake(), p.removed()), (1, 22), "the moving one stays");
        assert!(p.is_awake(5) && p.is_gone(0) && !p.is_gone(5));
    }

    /// Under 4 free slots the clean-up runs every update.
    #[test]
    fn fewer_than_4_free_cleans_every_update() {
        let w = flat(40);
        let mut p = woken(&w, 29, 0);
        p.updates = 1;
        p.clean_up(&w, &[]);
        assert_eq!((p.awake(), p.removed()), (0, 29));
    }

    /// 0x5ADE20: an unhit prop with no pair goes back to rest (not gone)
    /// once more than 2 s passed since it woke; a knocked one with a life
    /// (info +0xC0) is gone that long after its first knock.
    #[test]
    fn unhit_props_rest_again_after_2_s_and_lives_end() {
        let mut w = flat(2);
        w.smackables[1].info.life = 7.0;
        let mut p = woken(&w, 2, 0);
        p.bodies[1].as_mut().unwrap().knocked_at = Some(0);
        p.clock = 2.0;
        p.expire(&w, &[]);
        assert_eq!(p.awake(), 2, "2 s is not more than 2 s");
        p.clock = 2.0 + 1.0 / 60.0;
        p.expire(&w, &[]);
        assert!(!p.is_awake(0) && !p.is_gone(0), "back at rest");
        p.clock = 7.0 - 1.0 / 60.0;
        p.expire(&w, &[]);
        assert!(p.is_awake(1));
        p.clock = 7.0;
        p.expire(&w, &[]);
        assert!(!p.is_awake(1) && p.is_gone(1), "its life is over: gone");
        let poses = p.poses(&w);
        assert_eq!(poses[0].1, w.smackables[0].rest);
        assert_eq!(poses[1].1.x_axis, glam::Vec4::ZERO, "drawn nowhere");
    }

    #[test]
    fn ticks_follow_seconds() {
        let mut p = props(1);
        for _ in 0..120 {
            p.clock += 1.0 / 60.0;
        }
        assert_eq!(p.now(), 8000);
        assert!((p.since(0) - 2.0).abs() < 1e-6);
    }
}

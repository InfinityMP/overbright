//! The race survives the host leaving (#720): what the host's hub tells the successor while the race runs, and how the
//! successor's hub takes it up.
//!
//! The host's hub sends the room's successor (and only it, on its own authenticated connection) the race as it stands:
//! the setup, the stage with its times, each racer's outcome so far, who loaded, the flags it holds, and what the
//! plausibility checks hold of the racer's positions (the last checked point and the metres driven). A change goes at the
//! next tick; while the race runs the checked progress goes about once a second. The racers' own cars are not in it: each
//! game drives its car.
//!
//! The successor's hub ([`Hub::seed_race`]) puts the race back when the first player is back in the room. Its clock goes
//! on from the host's (`Server::clock_base_us`), so the go time and every report keep their meaning. What the successor
//! may and may not do with the race, and how a forged finish is stopped, is in `docs/developing/ob-server.md`.

use crate::hub::Hub;
use crate::race::ActiveRace;
use ob_net_proto::*;

/// How often the racers' checked progress goes to the successor while the race runs.
const PROGRESS_EVERY_US: u64 = 1_000_000;

/// Whether two carries say the same, not counting the clock they were made at and the racers' checked progress.
fn same_shape(a: &RaceCarry, b: &RaceCarry) -> bool {
    a.setup == b.setup
        && a.stage == b.stage
        && a.host == b.host
        && a.racers.len() == b.racers.len()
        && a.racers.iter().zip(&b.racers).all(|(x, y)| {
            x.player == y.player && x.ready == y.ready && x.outcome == y.outcome && x.flagged == y.flagged && x.flags == y.flags
        })
}

impl Hub {
    /// Starts this hub as the successor of a room that was racing (#720): the race is put back when the first player of
    /// the room is back. Times in `carry` are on the clock this hub runs on (the server's clock goes on from the old
    /// host's).
    pub fn seed_race(&mut self, carry: RaceCarry) {
        self.seed_race = Some(carry);
    }

    /// The race of a room, as the successor would be told it (for tests).
    pub fn race_carry(&self, room: &str, now: u64) -> Option<RaceCarry> {
        let r = self.rooms.get(room)?;
        r.race.as_ref().map(|x| self.carry_of(r.host, x, now))
    }

    fn carry_of(&self, host: u32, race: &ActiveRace, now: u64) -> RaceCarry {
        race.to_carry(host, |p| self.players.get(&p).map_or(0, |p| p.flags), now)
    }

    /// The first player is back: the carried race goes on in the room.
    pub(crate) fn attach_carried_race(&mut self, room: &str, now: u64) {
        let Some(c) = self.seed_race.take() else { return };
        for r in &c.racers {
            if r.flags > 0 {
                self.carried_flags.insert(r.player, r.flags);
                if let Some(p) = self.players.get_mut(&r.player) {
                    p.flags = r.flags;
                }
            }
        }
        let race = ActiveRace::from_carry(&c, now, self.cfg.resume_grace_us);
        if let Some(r) = self.rooms.get_mut(room) {
            r.race = Some(race);
        }
    }

    /// Sends each room's successor the race when it changed (and its progress about once a second).
    pub(crate) fn carry_tick(&mut self, now: u64) {
        if !self.cfg.prepare_handover || self.closing {
            return;
        }
        let rooms: Vec<String> = self
            .rooms
            .iter()
            .filter(|(_, r)| r.handover.as_ref().is_some_and(|h| h.fingerprint.is_some()))
            .map(|(n, _)| n.clone())
            .collect();
        for room in rooms {
            let Some(r) = self.rooms.get(&room) else { continue };
            let Some(h) = r.handover.as_ref() else { continue };
            let Some(cid) = self.players.get(&h.successor).map(|p| p.conn) else { continue };
            let carry = r.race.as_ref().map(|x| self.carry_of(r.host, x, now));
            let due = match (&h.carry_sent, &carry) {
                (None, None) | (Some((None, _)), None) => false,
                (Some((Some(_), _)), None) | (None, Some(_)) | (Some((None, _)), Some(_)) => true,
                (Some((Some(a), at)), Some(b)) => !same_shape(a, b) || now.saturating_sub(*at) >= PROGRESS_EVERY_US,
            };
            if !due {
                continue;
            }
            if let Some(h) = self.rooms.get_mut(&room).and_then(|r| r.handover.as_mut()) {
                h.carry_sent = Some((carry.clone(), now));
            }
            self.send(cid, ServerMsg::RaceCarry(carry));
        }
    }
}

//! What each player is doing (protocol version 4, #767): a busy player sits a picked race out.
//!
//! - A player's game says what it is doing ([`ClientMsg::SetActivity`]) when that changes. The server keeps the newest
//!   value at once (the race pick reads it), and shows it in the room state ([`PlayerInfo::activity`]).
//! - Rate: each change would make a room state for everybody, so the room state takes from the player's lobby
//!   allowance (the one `StageSetup`, `SetReady` and `Start` share). Past it the value is still kept and goes out with
//!   the next room state (at the latest when the allowance has a message again, [`Hub::flush_activities`]); no error is
//!   sent, the sender did nothing wrong. A repeat of the value it has makes nothing. All control messages stay under
//!   the connection's general limit.
//! - The pick ([`Hub::sit_out_busy`]): only players in free roam or its pause ([`Activity::loadable`]) are loaded; each
//!   other one is left out of the load's racers (the race does not wait for its load time-out) and the whole room
//!   gets a [`RaceEvent::SatOut`] for it, so the host and the others can say who is busy and why.
//! - The value is the player's own claim about itself: a wrong one only costs that player the race (it sits out) or
//!   a load its game does not answer (counted out as before). It can never make another player sit out.

use crate::hub::{ConnId, Hub};
use ob_net_proto::*;

impl Hub {
    /// The player says what it is doing now.
    pub(crate) fn set_activity(&mut self, _cid: ConnId, pid: u32, room: &str, activity: Activity, now: u64) {
        let Some(p) = self.players.get_mut(&pid) else { return };
        if p.activity == activity {
            return;
        }
        p.activity = activity;
        if p.lobby.take(now) {
            p.activity_unsent = false;
            if self.rooms.get(room).is_some_and(|r| r.world.is_some()) {
                self.world_changed(room, pid);
            } else {
                self.send_room(room);
            }
        } else {
            p.activity_unsent = true;
        }
    }

    /// Activities that waited for the lobby allowance go out once it has a message again (each tick).
    pub(crate) fn flush_activities(&mut self, now: u64) {
        let mut rooms: Vec<String> = Vec::new();
        let mut world: Vec<(String, u32)> = Vec::new();
        for p in self.players.values_mut() {
            if p.activity_unsent && p.lobby.take(now) {
                p.activity_unsent = false;
                if self.rooms.get(&p.room).is_some_and(|r| r.world.is_some()) {
                    // A world player's change (activity or look) is an update of that player alone (#759).
                    world.push((p.room.clone(), p.id));
                } else if !rooms.contains(&p.room) {
                    rooms.push(p.room.clone());
                }
            }
        }
        for r in rooms {
            self.send_room(&r);
        }
        world.sort_unstable();
        for (r, pid) in world {
            self.world_changed(&r, pid);
        }
    }

    /// The players of `players` that can be loaded into a picked race, and for each busy one its number and activity
    /// (in the same order).
    pub(crate) fn sit_out_busy(&self, players: &[u32]) -> (Vec<u32>, Vec<(u32, Activity)>) {
        let mut racers = Vec::with_capacity(players.len());
        let mut out = Vec::new();
        for &id in players {
            let a = self.players.get(&id).map_or(Activity::FreeRoam, |p| p.activity);
            // A player in a challenge race (#778) races already, whatever its game said last.
            let a = if self.challenges.racing(id).is_some() { Activity::Racing } else { a };
            if a.loadable() {
                racers.push(id);
            } else {
                out.push((id, a));
            }
        }
        (racers, out)
    }

    /// Tells the room who sits the race out (after its load).
    pub(crate) fn send_sat_out(&mut self, room: &str, out: &[(u32, Activity)]) {
        for &(player, activity) in out {
            self.send_to_room(room, ServerMsg::Race(RaceEvent::SatOut { player, activity }));
        }
    }

    /// What a player is doing, as the server holds it (tests and logs).
    pub fn activity_of(&self, player: u32) -> Option<Activity> {
        self.players.get(&player).map(|p| p.activity)
    }
}

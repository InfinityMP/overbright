//! Tuned cars (protocol version 6, [`features::CAR_LOOK`], #791): each player says how its car looks and the room is told.
//!
//! - A game says its look ([`ClientMsg::SetLook`]) when it changes and once after every join. The message is already
//!   validated by the decoder (slots rising and inside the table, performance numbers in range, at most
//!   [`MAX_LOOK_PARTS`] parts, so at most a few hundred bytes). The server holds only numbers: it never reads a game
//!   file, so it cannot be made to load one.
//! - A look is for the car of the sender's profile: one of another car is dropped (the profile's car and the look are
//!   sent in order on one stream, so a game that changes cars sends the profile first). A new car in `SetProfile`
//!   clears the held look.
//! - The server keeps the newest look and tells the others ([`ServerMsg::Look`], never the sender). A joiner gets the
//!   look of every player that has one. Only players that took [`features::CAR_LOOK`] send or hear looks.
//! - Rate: each look goes to up to seven others, so a player has its own allowance (`look_burst` per `look_window_us`).
//!   Past it the newest look is kept and goes out when the allowance has a message again ([`Hub::flush_looks`]); no
//!   error is sent, the sender did nothing wrong. A repeat of the look it has makes nothing.

use crate::hub::Hub;
use ob_net_proto::*;

impl Hub {
    fn look_on(&self, pid: u32) -> bool {
        self.players.get(&pid).is_some_and(|p| p.features & features::CAR_LOOK != 0)
    }

    /// The player says how its car looks.
    pub(crate) fn set_look(&mut self, pid: u32, room: &str, look: CarLook, now: u64) {
        if !self.look_on(pid) {
            return;
        }
        let Some(p) = self.players.get_mut(&pid) else { return };
        if look.car != p.profile.car {
            log::debug!("look: player {pid} sent a look for car {} while it drives {}", look.car, p.profile.car);
            return;
        }
        if p.look.as_ref() == Some(&look) && !p.look_unsent {
            return;
        }
        p.look = Some(look);
        if p.look_allow.take(now) {
            p.look_unsent = false;
            self.send_look(room, pid);
        } else {
            p.look_unsent = true;
        }
    }

    /// Looks that waited for the allowance go out once it has a message again (each tick).
    pub(crate) fn flush_looks(&mut self, now: u64) {
        let mut due: Vec<(String, u32)> = Vec::new();
        for p in self.players.values_mut() {
            if p.look_unsent && p.look_allow.take(now) {
                p.look_unsent = false;
                due.push((p.room.clone(), p.id));
            }
        }
        for (room, pid) in due {
            self.send_look(&room, pid);
        }
    }

    /// Tells the room's other look players the player's look.
    fn send_look(&mut self, room: &str, pid: u32) {
        let Some(look) = self.players.get(&pid).and_then(|p| p.look.clone()) else { return };
        let Some(r) = self.rooms.get(room) else { return };
        let conns: Vec<_> = r
            .players
            .iter()
            .filter(|&&o| o != pid)
            .filter_map(|o| self.players.get(o))
            .filter(|o| o.features & features::CAR_LOOK != 0)
            .map(|o| o.conn)
            .collect();
        for c in conns {
            self.send(c, ServerMsg::Look { player: pid, look: look.clone() });
        }
    }

    /// A player joined: it hears the look of every other player that has said one.
    pub(crate) fn look_joined(&mut self, room: &str, pid: u32) {
        if !self.look_on(pid) {
            return;
        }
        let Some(conn) = self.players.get(&pid).map(|p| p.conn) else { return };
        let Some(r) = self.rooms.get(room) else { return };
        let looks: Vec<(u32, CarLook)> = r
            .players
            .iter()
            .filter(|&&o| o != pid)
            .filter_map(|o| self.players.get(o))
            .filter_map(|o| o.look.clone().map(|l| (o.id, l)))
            .collect();
        for (player, look) in looks {
            self.send(conn, ServerMsg::Look { player, look });
        }
    }

    /// The look the server holds for a player (tests and logs).
    pub fn look_of(&self, player: u32) -> Option<&CarLook> {
        self.players.get(&player).and_then(|p| p.look.as_ref())
    }
}

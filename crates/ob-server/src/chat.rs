//! Typed chat in a room (protocol version 4, the `CHAT` feature bit, #756). Every rule is the server's: the sender is
//! never trusted with rate, size, mutes or bans.
//!
//! - The decoder already refused a line that is not clean (1 to `CHAT_CHARS` chat glyphs, no space at either end, no
//!   two spaces in a row): such a line is a malformed message and never reaches this file.
//! - A line goes out only when both sides have chat, the connection proved a key ([`ClientMsg::ChatKey`] signs the
//!   connection's binding), the key is not banned by the operator, the host has not muted the player, and the
//!   player's own chat allowance has a line left. Otherwise the sender alone hears why ([`ServerMsg::ChatRefused`]).
//! - Mutes are the host's and hold the player's number and its key, so a muted player that comes back under the same
//!   key stays muted. The room's chat players see the mute list ([`ServerMsg::ChatMuted`]).
//! - Nothing of a line is kept or logged: it is relayed and forgotten.

use crate::hub::{ConnId, Hub};
use ob_net_proto::limits::MAX_MUTED;
use ob_net_proto::*;

/// Muted keys a room keeps (the oldest goes first).
pub const MAX_MUTE_KEYS: usize = 32;

impl Hub {
    fn chat_on(&self, pid: u32) -> bool {
        self.players.get(&pid).is_some_and(|p| p.features & features::CHAT != 0)
    }

    /// The chat key proven on the player's connection.
    fn chat_key_of(&self, pid: u32) -> Option<[u8; 32]> {
        let p = self.players.get(&pid)?;
        self.conns.get(&p.conn)?.key
    }

    fn muted(&self, room: &str, pid: u32) -> bool {
        let Some(r) = self.rooms.get(room) else { return false };
        let key = self.chat_key_of(pid);
        r.muted.iter().any(|(p, k)| *p == pid || (k.is_some() && *k == key))
    }

    fn banned(&self, key: &[u8; 32]) -> bool {
        if self.cfg.chat_bans.is_empty() {
            return false;
        }
        let fp = ob_net::player_key::fingerprint_of(key);
        self.cfg.chat_bans.iter().any(|b| b.eq_ignore_ascii_case(&fp))
    }

    /// The muted players now in the room, in join order.
    fn muted_list(&self, room: &str) -> Vec<u32> {
        let Some(r) = self.rooms.get(room) else { return Vec::new() };
        r.players.iter().copied().filter(|&p| self.muted(room, p)).take(MAX_MUTED).collect()
    }

    /// The players of the room that have chat.
    fn chat_conns(&self, room: &str) -> Vec<ConnId> {
        let Some(r) = self.rooms.get(room) else { return Vec::new() };
        r.players
            .iter()
            .filter_map(|id| self.players.get(id))
            .filter(|p| p.features & features::CHAT != 0)
            .map(|p| p.conn)
            .collect()
    }

    fn send_muted(&mut self, room: &str) {
        let players = self.muted_list(room);
        for c in self.chat_conns(room) {
            self.send(c, ServerMsg::ChatMuted { players: players.clone() });
        }
    }

    /// A player joined: it hears the room's mute list when there is one.
    pub(crate) fn chat_joined(&mut self, room: &str, pid: u32) {
        if !self.chat_on(pid) {
            return;
        }
        let players = self.muted_list(room);
        if players.is_empty() {
            return;
        }
        if let Some(c) = self.players.get(&pid).map(|p| p.conn) {
            self.send(c, ServerMsg::ChatMuted { players });
        }
    }

    /// [`ClientMsg::ChatKey`]: the key this connection chats under, if its signature is of this connection's binding.
    pub(crate) fn chat_key(&mut self, cid: ConnId, pid: u32, room: &str, proof: KeyProof, now: u64) {
        if !self.chat_on(pid) {
            return self.send(cid, ServerMsg::ChatRefused(ChatRefusal::Off));
        }
        let Some(conn) = self.conns.get(&cid) else { return };
        if conn.key.is_some() {
            // One key per connection: a second one is ignored, so a muted key cannot be swapped for a fresh one here.
            return;
        }
        let proven = conn.binding.is_some_and(|b| ob_net::player_key::room_key_proven(&proof, &b));
        if !proven {
            log::info!("chat: player {pid} sent a key proof that does not hold");
            return self.strike_conn(cid, now);
        }
        if let Some(c) = self.conns.get_mut(&cid) {
            c.key = Some(proof.key);
        }
        log::info!("chat: player {pid} chats as {}", ob_net::player_key::fingerprint_of(&proof.key));
        // A player muted under this key before is muted again: everybody sees it.
        let by_key =
            self.rooms.get(room).is_some_and(|r| r.muted.iter().any(|(p, k)| *k == Some(proof.key) && *p != pid));
        if by_key {
            if let Some(r) = self.rooms.get_mut(room) {
                r.muted.push((pid, Some(proof.key)));
                trim_mutes(&mut r.muted);
            }
            log::info!("chat: player {pid} came back under a muted key");
            self.send_muted(room);
        }
    }

    /// [`ClientMsg::Chat`]: relays a line to the room's chat players, or tells the sender why not.
    pub(crate) fn chat(&mut self, cid: ConnId, pid: u32, room: &str, text: String, now: u64) {
        let why = if !self.chat_on(pid) {
            Some(ChatRefusal::Off)
        } else if let Some(key) = self.chat_key_of(pid) {
            if self.banned(&key) {
                log::info!("chat: a banned key ({}) tried to chat", ob_net::player_key::fingerprint_of(&key));
                Some(ChatRefusal::Banned)
            } else if self.muted(room, pid) {
                Some(ChatRefusal::Muted)
            } else if !self.players.get_mut(&pid).is_some_and(|p| p.chat.take(now)) {
                Some(ChatRefusal::TooFast)
            } else {
                None
            }
        } else {
            Some(ChatRefusal::NoKey)
        };
        if let Some(why) = why {
            return self.send(cid, ServerMsg::ChatRefused(why));
        }
        for c in self.chat_conns(room) {
            self.send(c, ServerMsg::Chat { player: pid, text: text.clone() });
        }
    }

    /// [`ClientMsg::ChatMute`]: the host mutes or unmutes another player of the room.
    pub(crate) fn chat_mute(&mut self, cid: ConnId, pid: u32, room: &str, target: u32, muted: bool, now: u64) {
        if !self.chat_on(pid) {
            return self.send(cid, ServerMsg::ChatRefused(ChatRefusal::Off));
        }
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if target == pid || !r.players.contains(&target) {
            return;
        }
        // Every change makes a message to the whole room: it takes from the lobby's allowance like a ready mark.
        let ok = self.players.get_mut(&pid).is_some_and(|p| p.lobby.take(now));
        if !ok {
            return self.send(cid, ServerMsg::Error(ErrorCode::TooFast));
        }
        let was = self.muted(room, target);
        if was == muted {
            return;
        }
        let key = self.chat_key_of(target);
        let Some(r) = self.rooms.get_mut(room) else { return };
        if muted {
            r.muted.push((target, key));
            trim_mutes(&mut r.muted);
        } else {
            r.muted.retain(|(p, k)| *p != target && (k.is_none() || *k != key));
        }
        log::info!(
            "chat: the host {} player {target} ({})",
            if muted { "muted" } else { "unmuted" },
            key.map_or_else(|| "no key".to_string(), |k| ob_net::player_key::fingerprint_of(&k))
        );
        self.send_muted(room);
    }
}

fn trim_mutes(m: &mut Vec<(u32, Option<[u8; 32]>)>) {
    if m.len() > MAX_MUTE_KEYS {
        let extra = m.len() - MAX_MUTE_KEYS;
        m.drain(..extra);
    }
}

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
//! - Nothing of a line is logged. It is relayed and forgotten, unless the operator turned chat reports on (#761,
//!   `report.rs`): then each key's own last few lines are kept in memory for a while, for a Report.
//! - **The shared world** (#761): typed chat reaches every player of the instance that has chat. It has no host, so
//!   nobody mutes for the instance (each game hides a player's lines for itself); operator bans hold as in a room, and
//!   the instance's own allowance (`ServerConfig::world_chat_per_sec`) caps what a crowd can send together.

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
        // An operator's mute (#1079) holds in every room and shows there as the host's does.
        if self.admin_muted(pid) {
            return true;
        }
        let key = self.chat_key_of(pid);
        r.muted.iter().any(|(p, k)| *p == pid || (k.is_some() && *k == key))
    }

    pub(crate) fn banned_key(&self, key: &[u8; 32]) -> bool {
        self.banned(key)
    }

    fn banned(&self, key: &[u8; 32]) -> bool {
        if self.admin_chat_banned(key) {
            return true;
        }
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
        // One key per connection: a second one is ignored, so a muted key cannot be swapped for a fresh one here. A
        // key on the operator's ban list or bar takes the connection off the server (#760, trust.rs).
        if self.prove_key(cid, pid, &proof, now).is_none() {
            return;
        }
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
        if let Some(key) = self.chat_key_of(pid) {
            self.report_note(pid, key, room, &text, now);
        }
        for c in self.chat_conns(room) {
            self.send(c, ServerMsg::Chat { player: pid, text: text.clone() });
        }
    }

    /// [`ClientMsg::Chat`] in a shared world instance (#761): the room's rules without a host's mutes, and the
    /// instance's own allowance after the player's.
    pub(crate) fn world_chat(&mut self, cid: ConnId, pid: u32, key: &str, text: String, now: u64) {
        let per_sec = f64::from(self.cfg.world_chat_per_sec.max(1));
        let why = if !self.chat_on(pid) {
            Some(ChatRefusal::Off)
        } else if let Some(k) = self.chat_key_of(pid) {
            let instance_ok = self
                .rooms
                .get_mut(key)
                .map(|r| r.chat.get_or_insert_with(|| crate::hub::Bucket::new(per_sec * 4.0, per_sec, now)).peek(now))
                .unwrap_or(false);
            if self.banned(&k) {
                log::info!("chat: a banned key ({}) tried to chat in the world", ob_net::player_key::fingerprint_of(&k));
                Some(ChatRefusal::Banned)
            } else if self.admin_muted(pid) {
                Some(ChatRefusal::Muted)
            } else if !instance_ok {
                Some(ChatRefusal::TooFast)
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
        if let Some(b) = self.rooms.get_mut(key).and_then(|r| r.chat.as_mut()) {
            b.take(now);
        }
        if let Some(k) = self.chat_key_of(pid) {
            self.report_note(pid, k, key, &text, now);
        }
        for c in self.chat_conns(key) {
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

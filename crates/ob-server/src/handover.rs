//! The host's handover, prepared while everybody is connected (#718).
//!
//! A hosting game's session dies with the host unless somebody can take the server over (#719). Here the Hub
//! prepares that, with no extra connection:
//!
//! 1. Players say how the others could reach them ([`ClientMsg::Reach`]). The successor is the first player in join
//!    order, other than the host, that can be reached (a mapped port, a public address or a meeting-server
//!    registration), not simply the first joiner. It stays the successor until it leaves or says it is unreachable.
//! 2. The server tells the successor to make a server key now ([`ServerMsg::BeSuccessor`]); it answers with the key's
//!    fingerprint, which the server announces to everybody in the room ([`ServerMsg::Successor`]). Everybody
//!    confirms ([`ClientMsg::SuccessorAck`]); when all have, [`ServerMsg::HandoverReady`] goes to the room: every
//!    player holds the fingerprint before the host can leave, so nobody has to trust an unknown key later.
//! 3. With a meeting server, the token of the host's registration ([`Hub::set_handover_token`]) goes to the
//!    successor alone, on its own authenticated connection ([`ServerMsg::HandoverToken`]): only it can take the room
//!    part over at the meeting server (`rendezvous::Mode::Takeover`).
//!
//! The server does not probe the reachability a player claims; a false claim costs the session its successor (the
//! players then fall back to what #719 does without one), not anybody's secret: a claimed fingerprint can only be
//! taken by a host that holds that key and, for a short code, proves the room secret.

use crate::hub::{ConnId, Handover, Hub};
use ob_net_proto::*;

impl Hub {
    /// The meeting server's registration for the room part this server hosts: the room part's bits and the
    /// handover token (`None`: not registered). The token is passed to a room's successor (and again when it
    /// changes), never to anybody else.
    pub fn set_handover_token(&mut self, token: Option<(u32, [u8; 16])>) {
        if self.handover_token == token {
            return;
        }
        self.handover_token = token;
        let rooms: Vec<String> = self.rooms.keys().cloned().collect();
        for room in rooms {
            self.send_token(&room);
        }
    }

    /// The handover a room has prepared (`None` when handover is off or no player can be reached).
    pub fn handover(&self, room: &str) -> Option<&Handover> {
        self.rooms.get(room)?.handover.as_ref()
    }

    /// Whether every player in the room holds the successor's fingerprint.
    pub fn handover_ready(&self, room: &str) -> bool {
        self.rooms.get(room).and_then(|r| r.handover.as_ref()).is_some_and(|h| h.ready_sent)
    }

    fn conn_of(&self, pid: u32) -> Option<ConnId> {
        self.players.get(&pid).map(|p| p.conn)
    }

    fn successor_info(&self, room: &str) -> Option<SuccessorInfo> {
        let h = self.rooms.get(room)?.handover.as_ref()?;
        let p = self.players.get(&h.successor)?;
        let reach = p.reach.clone()?;
        Some(SuccessorInfo { player: h.successor, fingerprint: h.fingerprint?, kind: reach.kind, addrs: reach.addrs })
    }

    pub(crate) fn reach(&mut self, pid: u32, room: &str, reach: Reach) {
        if !self.cfg.prepare_handover {
            return;
        }
        let changed = self.players.get_mut(&pid).is_some_and(|p| {
            let c = p.reach.as_ref() != Some(&reach);
            p.reach = Some(reach);
            c
        });
        if !changed {
            return;
        }
        let is_successor = self.rooms.get(room).and_then(|r| r.handover.as_ref()).is_some_and(|h| h.successor == pid);
        self.handover_plan(room);
        // The successor's addresses changed but it stays: tell everybody the new ones (the key is the same).
        if is_successor && self.handover(room).is_some_and(|h| h.successor == pid && h.fingerprint.is_some()) {
            self.announce(room);
        }
    }

    /// The room code's room part and secret (`None`: unknown), reported by the server; the successor is sent them with
    /// the roster so it can prove the same secret to the players that hold it (#719).
    pub fn set_handover_code(&mut self, code: Option<(u32, u32)>) {
        if self.handover_code == code {
            return;
        }
        self.handover_code = code;
        let rooms: Vec<String> = self.rooms.keys().cloned().collect();
        for room in rooms {
            self.send_roster(&room);
        }
    }

    /// Starts this hub as the successor of a room (#719): the players of the roster may take their slots back with the
    /// resume token they hold (the roster has its digest), under the name and number they had, for the resume grace.
    /// The room itself exists again when the first of them is back; `host` (the successor's own player) is its host as
    /// soon as it is. Digests cannot be used at the host that handed over.
    pub fn seed(&mut self, roster: &HandoverRoster, host: u32, now: u64) {
        self.seed_host = Some(host);
        self.seed_barred = roster.barred.clone();
        self.next_player = self.next_player.max(roster.next_player);
        for e in &roster.players {
            self.reservations.insert(
                e.player,
                crate::hub::Reservation {
                    token: e.digest,
                    hashed: true,
                    name: Some(e.profile.name.to_lowercase()),
                    room: roster.room.clone(),
                    until_us: now + self.cfg.resume_grace_us,
                },
            );
        }
    }

    /// The roster of a room as its successor is sent it.
    fn roster_of(&self, room: &str) -> Option<HandoverRoster> {
        let r = self.rooms.get(room)?;
        Some(HandoverRoster {
            room: r.name.clone(),
            code: self.handover_code,
            next_player: self.next_player,
            players: r
                .players
                .iter()
                .filter_map(|id| self.players.get(id))
                .map(|p| RosterEntry { player: p.id, profile: p.profile.clone(), digest: ob_net::resume_digest(&p.token) })
                .collect(),
            barred: r.barred.iter().map(|(n, _)| n.clone()).collect(),
        })
    }

    /// Sends the successor the room as it is now, when that changed since it was last sent.
    pub(crate) fn send_roster(&mut self, room: &str) {
        if !self.cfg.prepare_handover || self.closing {
            return;
        }
        let Some(h) = self.rooms.get(room).and_then(|r| r.handover.as_ref()) else { return };
        let Some(cid) = self.conn_of(h.successor) else { return };
        let Some(roster) = self.roster_of(room) else { return };
        if h.roster_sent.as_ref() == Some(&roster) {
            return;
        }
        if let Some(h) = self.rooms.get_mut(room).and_then(|r| r.handover.as_mut()) {
            h.roster_sent = Some(roster.clone());
        }
        self.send(cid, ServerMsg::Roster(roster));
    }

    /// Picks (or keeps) the room's successor and asks a new one for its key. Called whenever players or what they
    /// reported changed.
    pub(crate) fn handover_plan(&mut self, room: &str) {
        self.plan_successor(room);
        self.send_roster(room);
    }

    fn plan_successor(&mut self, room: &str) {
        if !self.cfg.prepare_handover || self.closing {
            return;
        }
        let Some(r) = self.rooms.get(room) else { return };
        let current = r.handover.as_ref().map(|h| h.successor);
        let ok = |id: u32| {
            id != r.host
                && r.players.contains(&id)
                && self.players.get(&id).is_some_and(|p| p.reach.as_ref().is_some_and(Reach::reachable))
        };
        // Stay with the successor while it is still reachable and in the room; else the first reachable by join order.
        let want = current.filter(|&c| ok(c)).or_else(|| r.players.iter().copied().find(|&id| ok(id)));
        if want == current {
            self.check_ready(room);
            return;
        }
        if let Some(r) = self.rooms.get_mut(room) {
            r.handover =
                want.map(|successor| Handover { successor, fingerprint: None, acked: Vec::new(), ready_sent: false, roster_sent: None, carry_sent: None });
        }
        if current.is_some() {
            self.send_to_room(room, ServerMsg::Successor(None));
        }
        if let Some(cid) = want.and_then(|id| self.conn_of(id)) {
            self.send(cid, ServerMsg::BeSuccessor);
        }
    }

    pub(crate) fn successor_key(&mut self, cid: ConnId, pid: u32, room: &str, fingerprint: [u8; 16]) {
        let is_successor = self.rooms.get(room).and_then(|r| r.handover.as_ref()).is_some_and(|h| h.successor == pid);
        if !is_successor || fingerprint == [0; 16] {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotSuccessor));
        }
        if let Some(h) = self.rooms.get_mut(room).and_then(|r| r.handover.as_mut()) {
            h.fingerprint = Some(fingerprint);
            h.acked = vec![pid];
            h.ready_sent = false;
        }
        self.announce(room);
        self.send_token(room);
        self.check_ready(room);
    }

    pub(crate) fn successor_ack(&mut self, pid: u32, room: &str, fingerprint: [u8; 16]) {
        let Some(h) = self.rooms.get_mut(room).and_then(|r| r.handover.as_mut()) else { return };
        // An ack of an older key (the successor changed meanwhile) is no ack of this one.
        if h.fingerprint != Some(fingerprint) {
            return;
        }
        if !h.acked.contains(&pid) {
            h.acked.push(pid);
        }
        self.check_ready(room);
    }

    /// A player joined: it gets the successor announced too, and the room is not ready until it confirms.
    pub(crate) fn handover_joined(&mut self, room: &str, _pid: u32, cid: ConnId) {
        if !self.cfg.prepare_handover {
            return;
        }
        if let Some(h) = self.rooms.get_mut(room).and_then(|r| r.handover.as_mut()) {
            h.ready_sent = false;
        }
        if let Some(info) = self.successor_info(room) {
            self.send(cid, ServerMsg::Successor(Some(info)));
        }
        self.handover_plan(room);
    }

    fn announce(&mut self, room: &str) {
        if let Some(info) = self.successor_info(room) {
            self.send_to_room(room, ServerMsg::Successor(Some(info)));
        }
    }

    /// The token goes to the successor's connection alone, and only once its key is announced.
    fn send_token(&mut self, room: &str) {
        let Some((bits, token)) = self.handover_token else { return };
        let Some(h) = self.rooms.get(room).and_then(|r| r.handover.as_ref()) else { return };
        if h.fingerprint.is_none() {
            return;
        }
        if let Some(cid) = self.conn_of(h.successor) {
            self.send(cid, ServerMsg::HandoverToken { room: bits, token });
        }
    }

    fn check_ready(&mut self, room: &str) {
        let Some(r) = self.rooms.get(room) else { return };
        let Some(h) = r.handover.as_ref() else { return };
        if h.ready_sent || h.fingerprint.is_none() || !r.players.iter().all(|p| h.acked.contains(p)) {
            return;
        }
        let successor = h.successor;
        if let Some(h) = self.rooms.get_mut(room).and_then(|r| r.handover.as_mut()) {
            h.ready_sent = true;
        }
        self.send_to_room(room, ServerMsg::HandoverReady { successor });
    }
}

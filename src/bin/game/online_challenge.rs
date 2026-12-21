//! Player challenges in the game (#779, the protocol and the server's rules are #778): a player in free roam picks
//! another player of its room from the pause menu ("Challenge", the original's string 0x6945BB41), then the race on
//! the Quick Race mode strip, track list and options as the host's Online Race does; the other player gets the
//! original's challenge popup (UI_OL_Challenge.fng) with the race's rows and Accept / Decline. An accepted challenge is
//! loaded, held, started and ended by the online race flow of `online_race.rs` (the server's `RaceEvent`s go to the two
//! racers only), and both go back to free roam, where the results list and the server's verdict are shown.
//!
//! Nothing here runs without a session that took the `CHALLENGES` feature: with online off the pause menu, the
//! screens and the sockets are the original's.

use crate::online_race::{Doing, qr_mode, race_mode};
use crate::*;
use ob_net_proto::{
    ChallengeEnd, ChallengeEvent, ChallengeRace, ChallengeRefusal, ChallengeVerdict, Direction, NotCounted,
};

/// What this game has going on in challenges (a field of `OnlinePlay`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Challenges {
    /// The player the race being picked on the Quick Race screens is for.
    pub(crate) picking_for: Option<u32>,
    /// This game's challenge the server passed on, waiting for the answer: (number, to).
    pub(crate) sent: Option<(u32, u32)>,
    /// The accepted challenge whose race is loaded or run (its number), until its verdict.
    pub(crate) racing: Option<u32>,
    /// The sent challenge this game took back (once), waiting for the server's end.
    pub(crate) withdrawn: Option<u32>,
}

/// The players offered to challenge, nearest first: (id, name). `here` is this game's car; a player not drawn (no
/// pose yet) comes after the drawn ones, in the room's order.
pub(crate) fn nearest_first(ids: &[u32], here: Option<Vec3>, at: impl Fn(u32) -> Option<Vec3>) -> Vec<u32> {
    let mut v: Vec<(u32, f32, usize)> = ids
        .iter()
        .enumerate()
        .map(|(i, &id)| {
            let d = match (here, at(id)) {
                (Some(h), Some(p)) => h.distance(p),
                _ => f32::INFINITY,
            };
            (id, d, i)
        })
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
    v.into_iter().map(|e| e.0).collect()
}

/// The mode's name string in UI_OL_Challenge (0x4A2680's GAMEMODE table).
pub(crate) fn mode_label(mode: ob_net_proto::RaceMode) -> u32 {
    use ob_net_proto::RaceMode as M;
    match mode {
        M::Circuit => 0x93FD_EE74,
        M::Sprint => 0xDCB9_F861,
        M::Drag => 0x3510_2EDF,
        M::Drift => 0xD716_2CFA,
        M::Url => 0x75F9_03F4,
        M::StreetX => 0x30DA_61E1,
    }
}

/// The words of a refusal, for the note.
pub(crate) fn refusal_words(why: ChallengeRefusal, name: &str) -> String {
    match why {
        ChallengeRefusal::Off => format!("{name} does not take challenges"),
        ChallengeRefusal::NoSuchPlayer => format!("{name} is not in this game any more"),
        ChallengeRefusal::Yourself => "You cannot challenge yourself".into(),
        ChallengeRefusal::Busy => format!("{name} is busy"),
        ChallengeRefusal::Pending => "Finish your race or challenge first".into(),
        ChallengeRefusal::TooFast => "Too many challenges: wait a moment".into(),
        ChallengeRefusal::Race(_) => "The server cannot run that race".into(),
    }
}

/// The words of a challenge that ended without a race.
pub(crate) fn end_words(why: ChallengeEnd, other: &str, mine: bool) -> String {
    match why {
        ChallengeEnd::Declined if mine => format!("{other} declined your challenge"),
        ChallengeEnd::Declined => "Challenge declined".into(),
        ChallengeEnd::Withdrawn if mine => "Challenge withdrawn".into(),
        ChallengeEnd::Withdrawn => format!("{other} withdrew the challenge"),
        ChallengeEnd::Expired if mine => format!("{other} did not answer your challenge"),
        ChallengeEnd::Expired => "The challenge expired".into(),
        ChallengeEnd::Left => format!("{other} left the game"),
        ChallengeEnd::NoRace => "The challenge race could not start".into(),
    }
}

/// The verdict's words.
pub(crate) fn verdict_words(verdict: ChallengeVerdict, me: Option<u32>, name: impl Fn(u32) -> String) -> String {
    match verdict {
        ChallengeVerdict::Won { winner } if Some(winner) == me => "You won the challenge".into(),
        ChallengeVerdict::Won { winner } => format!("{} won the challenge", name(winner)),
        ChallengeVerdict::NotCounted(NotCounted::NotSeen) => {
            "Challenge not counted: the server did not see both cars race".into()
        }
        ChallengeVerdict::NotCounted(NotCounted::NoFinish) => "Challenge not counted: nobody finished".into(),
        ChallengeVerdict::NotCounted(NotCounted::Flagged) => "Challenge not counted: a result was doubted".into(),
    }
}

impl Game {
    /// The pause menu offers "Challenge": online, the server takes challenges, somebody else is in the room, this game
    /// is in no race and has no challenge open.
    pub(crate) fn challenge_offered(&self) -> bool {
        let p = &self.online_play;
        p.net.as_ref().is_some_and(|n| n.challenges_on() && !n.challengeable().is_empty())
            && p.stage == crate::online_race::Stage::None
            && p.challenges.sent.is_none()
            && p.challenges.racing.is_none()
    }

    /// The players the pause menu's Challenge lists, nearest first.
    pub(crate) fn challenge_candidates(&self) -> Vec<u32> {
        let Some(n) = self.online_play.net.as_ref() else { return Vec::new() };
        let here = self.sim.drive.as_ref().map(|d| d.state.position);
        nearest_first(&n.challengeable(), here, |id| {
            self.online.cars.get(&id).filter(|c| !c.hidden).map(|c| c.state.position)
        })
    }

    /// The strip of players to challenge, in the Quick Race mode screen's package as the removed players' strip.
    pub(crate) fn challenge_players_menu(&self) -> Mode {
        let ids = self.challenge_candidates();
        if ids.is_empty() {
            return self.icon_menu(MenuKind::ExplorePause);
        }
        let names: Vec<String> = match self.online_play.net.as_ref() {
            Some(n) => ids.iter().map(|&id| n.name_of(id)).collect(),
            None => Vec::new(),
        };
        let (options, extra) = screens::challenge_players_menu(&names);
        let title = self.label(screens::CHALLENGE_LABEL, "Challenge");
        let mut m = IconMenu::new(MenuKind::ChallengePlayers.package(), Some(&title), options, self.now());
        m.extra = extra;
        Mode::Menu(Menu::Icons(m, MenuKind::ChallengePlayers))
    }

    /// The nth listed player was picked: the race is chosen next, on the Online Race screens.
    pub(crate) fn online_challenge_pick(&mut self, i: usize) {
        let Some(&to) = self.challenge_candidates().get(i) else {
            self.mode = self.icon_menu(MenuKind::ExplorePause);
            return;
        };
        self.online_play.challenges.picking_for = Some(to);
        self.online_pick_open();
    }

    /// The race of a challenge as the Quick Race record of `mode` has it (the screens just set it).
    pub(crate) fn challenge_race(&self, mode: screens::QrMode) -> Option<ChallengeRace> {
        let setup = self.online_setup(mode)?;
        Some(ChallengeRace {
            mode: setup.mode,
            track: setup.track,
            laps: setup.laps,
            direction: if setup.options & ob_net_proto::race_options::REVERSE != 0 {
                Direction::Reverse
            } else {
                Direction::Forward
            },
        })
    }

    /// The pick of a challenge's race is complete: the challenge goes out, and the player is back in free roam.
    pub(crate) fn online_challenge_send(&mut self, to: u32, mode: screens::QrMode) {
        let race = self.challenge_race(mode);
        let _ = self.back_to_city();
        let Some(race) = race else {
            self.online_play.note("That mode does not race online");
            return;
        };
        if let Some(n) = self.online_play.net.as_mut() {
            n.challenge(to, race);
        }
    }

    /// Once per tick: a challenge this game sent and that is still open is taken back when the player went somewhere
    /// it could not race from (a career race, a shop, a scene, the menus): the other player's popup closes at once
    /// instead of waiting for the expiry.
    pub(crate) fn online_challenge_tick(&mut self) {
        let Some((challenge, _)) = self.online_play.challenges.sent else { return };
        if self.online_doing().busy()
            && !self.online_play.picking
            && self.online_play.challenges.withdrawn != Some(challenge)
        {
            self.online_play.challenges.withdrawn = Some(challenge);
            if let Some(n) = self.online_play.net.as_ref() {
                n.withdraw_challenge(challenge);
            }
        }
    }

    /// A challenge step from the server.
    pub(crate) fn online_challenge_event(&mut self, ev: ChallengeEvent) {
        let name =
            |g: &Game, id: u32| g.online_play.net.as_ref().map_or_else(|| format!("Player {id}"), |n| n.name_of(id));
        match ev {
            ChallengeEvent::Sent { challenge, to, .. } => {
                self.online_play.challenges.sent = Some((challenge, to));
                let who = name(self, to);
                self.online_play.note(format!("Challenge sent to {who}: waiting for the answer"));
            }
            ChallengeEvent::Refused(why) => {
                let who = self
                    .online_play
                    .challenges
                    .picking_for
                    .take()
                    .map(|id| name(self, id))
                    .unwrap_or_else(|| "The player".into());
                let text = refusal_words(why, &who);
                self.online_play.note(text);
            }
            ChallengeEvent::Offered { challenge, from, race } => self.online_challenge_offered(challenge, from, race),
            ChallengeEvent::Accepted { challenge } => {
                self.online_play.challenges.sent = None;
                self.online_play.challenges.racing = Some(challenge);
                // The popup closed with the answer; a popup of this challenge still up (an answer from another way)
                // goes now.
                self.challenge_popup_close(challenge);
                self.online_play.note("Challenge accepted: loading the race");
            }
            ChallengeEvent::Ended { challenge, why } => {
                let mine = self.online_play.challenges.sent.is_some_and(|s| s.0 == challenge);
                let other = match (self.online_play.challenges.sent, self.challenge_popup_from(challenge)) {
                    (Some((c, to)), _) if c == challenge => name(self, to),
                    (_, Some(from)) => name(self, from),
                    _ => "The other player".into(),
                };
                if mine {
                    self.online_play.challenges.sent = None;
                }
                if self.online_play.challenges.racing == Some(challenge) {
                    self.online_play.challenges.racing = None;
                }
                let shown = self.challenge_popup_close(challenge);
                // The popup's own Decline already said nothing more is coming; a decline this game sent needs no note.
                if !(why == ChallengeEnd::Declined && !mine && !shown) {
                    self.online_play.note(end_words(why, &other, mine));
                }
            }
            ChallengeEvent::Result { challenge, verdict } => {
                if self.online_play.challenges.racing == Some(challenge) {
                    self.online_play.challenges.racing = None;
                }
                let me = self.online_play.net.as_ref().and_then(|n| n.me);
                let text = verdict_words(verdict, me, |id| name(self, id));
                self.online_play.note(text);
            }
        }
    }

    /// A challenge to answer: the popup over free roam (or its pause), the race's rows filled in. A player that cannot
    /// race it here (busy since the server's check, in the lobby's screens, without the track or the mode) declines at
    /// once, with a note.
    fn online_challenge_offered(&mut self, challenge: u32, from: u32, race: ChallengeRace) {
        let who = self.online_play.net.as_ref().map_or_else(String::new, |n| n.name_of(from));
        let track = self.game_data.career.tracks.get(&(race.track as u16));
        let runs =
            qr_mode(race.mode).is_some() && track.is_some_and(|t| race.direction == Direction::Forward || t.reversible);
        let free = matches!(self.online_doing(), Doing::FreeRoam | Doing::Paused)
            && !self.online_lobby_screen()
            && !matches!(self.mode, Mode::Menu(Menu::PlayerChallenge(..)));
        if !runs || !free {
            if let Some(n) = self.online_play.net.as_mut() {
                n.answer_challenge(challenge, false);
            }
            let why = if runs {
                format!("you are {}", self.online_doing().words())
            } else {
                "this game cannot run that race".into()
            };
            self.online_play.note(format!("{who} challenged you: declined, {why}"));
            return;
        }
        let assets = &self.game_data.assets;
        let track_name = track
            .map(|t| ob_menus::frontend::quick_race::track_name(assets, &self.game_data.career, t.number, false))
            .unwrap_or_default();
        let now = self.now();
        let popup = screens::PlayerChallenge::new(
            challenge,
            from,
            who,
            screens::ChallengeRows {
                mode: mode_label(race.mode),
                track: track_name,
                laps: race.mode.lapped().then_some(race.laps),
                reverse: race.direction == Direction::Reverse,
            },
            now,
        );
        let under = std::mem::replace(&mut self.mode, Mode::Explore);
        self.mode = Mode::Menu(Menu::PlayerChallenge(popup, Box::new(under)));
    }

    /// The player challenging this game through the popup that is up, when it is `challenge`'s.
    fn challenge_popup_from(&self, challenge: u32) -> Option<u32> {
        match &self.mode {
            Mode::Menu(Menu::PlayerChallenge(p, _)) if p.challenge == challenge => Some(p.from),
            _ => None,
        }
    }

    /// Closes the popup of `challenge` when it is up (back to what was under it). True when it was.
    fn challenge_popup_close(&mut self, challenge: u32) -> bool {
        if self.challenge_popup_from(challenge).is_none() {
            return false;
        }
        let Mode::Menu(Menu::PlayerChallenge(_, under)) = std::mem::replace(&mut self.mode, Mode::Explore) else {
            unreachable!()
        };
        self.mode = *under;
        true
    }

    /// The popup's keys: Left / Right (and Up / Down) move between Accept and Decline, Accept answers with the focused
    /// one, Back declines.
    pub(crate) fn player_challenge_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::PlayerChallenge(p, _)) = &mut self.mode else { unreachable!() };
        let answer = match key {
            Key::Left | Key::Up => {
                p.focus_accept(true, now);
                None
            }
            Key::Right | Key::Down => {
                p.focus_accept(false, now);
                None
            }
            Key::Accept => Some(p.accept_focused()),
            Key::Back => Some(false),
            _ => None,
        };
        if let Some(accept) = answer {
            let challenge = p.challenge;
            self.challenge_popup_close(challenge);
            if let Some(n) = self.online_play.net.as_mut() {
                n.answer_challenge(challenge, accept);
            }
            if !accept {
                self.online_play.note("Challenge declined");
            }
        }
        Ok(())
    }

    /// The race mode an online race mode is listed as on the Quick Race strip (for the shots and tests).
    #[allow(dead_code)]
    pub(crate) fn challenge_mode_listed(mode: ob_net_proto::RaceMode) -> bool {
        qr_mode(mode).and_then(race_mode).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_player_comes_first_and_undrawn_ones_last_in_room_order() {
        let at = |id: u32| match id {
            1 => Some(Vec3::new(100.0, 0.0, 0.0)),
            2 => Some(Vec3::new(10.0, 0.0, 0.0)),
            _ => None,
        };
        assert_eq!(nearest_first(&[3, 1, 4, 2], Some(Vec3::ZERO), at), vec![2, 1, 3, 4]);
        assert_eq!(nearest_first(&[3, 1, 2], None, at), vec![3, 1, 2]);
    }

    #[test]
    fn every_verdict_has_words() {
        let n = |id: u32| format!("P{id}");
        assert_eq!(verdict_words(ChallengeVerdict::Won { winner: 7 }, Some(7), n), "You won the challenge");
        assert_eq!(verdict_words(ChallengeVerdict::Won { winner: 3 }, Some(7), n), "P3 won the challenge");
        for nc in [NotCounted::NotSeen, NotCounted::NoFinish, NotCounted::Flagged] {
            assert!(verdict_words(ChallengeVerdict::NotCounted(nc), None, n).starts_with("Challenge not counted"));
        }
    }
}

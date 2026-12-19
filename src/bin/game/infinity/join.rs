//! Straight into a lobby from the Infinity Launcher's list (`OVERBRIGHT_INFINITY_JOIN`, the listing's room code). Once
//! the main menu is up the game reads the public list itself and enters as if the player had chosen that entry: the
//! code comes from outside, so one that names no open lobby of this version is never connected to.
use super::Page;
use crate::*;
use ob_infinity::service::{Snapshot, Status};

/// The lobby asked for at the start, until it is entered, refused or given up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    /// The main menu is not up yet.
    Asked(String),
    /// The public list was asked for when it had been answered `since` times.
    Looking { code: String, since: u64 },
}

/// Whether to enter: `None` while the sign-in or the list is on its way, else yes or the page to show and why.
fn verdict(n: &Snapshot, code: &str, since: u64, version: &str) -> Option<Result<(), (Page, String)>> {
    let no = |why: &str| Some(Err((Page::Lobbies, why.to_string())));
    match &n.status {
        Status::Connecting => return None,
        Status::SignedOut => {
            return Some(Err((Page::Home, "You are not signed in: sign in with the Infinity Launcher.".into())));
        }
        Status::Problem(why) => return Some(Err((Page::Home, why.clone()))),
        Status::Online => {}
    }
    if n.lobbies_at <= since {
        return None;
    }
    if let Some(why) = &n.lobbies_error {
        return no(why);
    }
    match n.lobbies.iter().find(|l| l.code == code) {
        None => no("That lobby is not open any more."),
        Some(l) if l.version != version => {
            no(&format!("That lobby plays version {}, and this game is {version}.", l.version))
        }
        Some(l) if l.players >= l.capacity => no("That lobby is full."),
        Some(_) => Some(Ok(())),
    }
}

impl Game {
    /// Once per update tick, until the lobby asked for at the start is settled.
    pub(super) fn infinity_join(&mut self) {
        let Some(join) = self.infinity.as_ref().and_then(|i| i.join.clone()) else { return };
        match join {
            Join::Asked(code) => {
                if !matches!(&self.mode, Mode::Menu(Menu::Icons(m, MenuKind::Main)) if m.forward.is_none()) {
                    return;
                }
                let back = self.infinity_page(Page::Home);
                self.mode = self.trial_wait("Joining the lobby...", back);
                if let Some(i) = self.infinity.as_mut() {
                    if let Some(s) = &i.service {
                        s.refresh_lobbies();
                    }
                    i.join = Some(Join::Looking { code, since: i.seen.lobbies_at });
                }
            }
            Join::Looking { code, since } => {
                let waiting = matches!(self.mode, Mode::Menu(Menu::Dialog(..)));
                let Some(i) = self.infinity.as_mut() else { return };
                if !waiting {
                    i.join = None;
                    return;
                }
                let Some(v) = verdict(&i.seen, &code, since, ob_core::build_info::VERSION) else { return };
                i.join = None;
                match v {
                    Ok(()) => self.infinity_enter(Some(code), true),
                    Err((page, why)) => {
                        log::warn!("infinity: the lobby asked for at the start: {why}");
                        let back = self.infinity_page(page);
                        self.mode = self.infinity_dialog(&why, back);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_infinity::beholder::Lobby;

    const CODE: &str = "R7KQ-2XMB-T4A";

    #[test]
    fn only_an_open_lobby_of_this_version_is_entered() {
        let lobby = |version: &str, players| Lobby {
            name: "Ann's lobby".into(),
            players,
            capacity: 6,
            version: version.into(),
            code: CODE.into(),
            racing: false,
        };
        let mut n = Snapshot { lobbies_at: 4, lobbies: vec![lobby("1", 2)], ..Default::default() };
        let says = |n: &Snapshot, since| verdict(n, CODE, since, "1");
        assert_eq!(says(&n, 3), None, "signing in");
        n.status = Status::Online;
        assert_eq!(says(&n, 4), None, "the list is older than the question");
        assert_eq!(says(&n, 3), Some(Ok(())));
        let refused = |n: &Snapshot, word: &str, on: Page| {
            let Some(Err((page, why))) = says(n, 3) else { panic!("let in: {word}") };
            assert!(page == on && why.contains(word), "{why}");
        };
        n.lobbies = vec![lobby("2", 2)];
        refused(&n, "version 2", Page::Lobbies);
        n.lobbies = vec![lobby("1", 6)];
        refused(&n, "full", Page::Lobbies);
        n.lobbies.clear();
        refused(&n, "not open", Page::Lobbies);
        n.lobbies_error = Some("No answer.".into());
        refused(&n, "No answer", Page::Lobbies);
        n.status = Status::SignedOut;
        refused(&n, "sign in", Page::Home);
    }
}

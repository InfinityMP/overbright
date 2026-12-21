//! The Online Main Menu (#769): the original's UI_OLMAIN frame (title "Online Main Menu", the icon strip, the help bar
//! with Back, Continue and Logoff) for the Server Lobby, with only the items that work, a status line with the
//! server's name and its player count, the Logoff question and the path back to the Servers screen when the
//! connection is lost.
//!
//! Where it sits in the flow (#738, online play on): Online, "Initializing network ..." (UI_OLISPConnect), Servers (#766), then the key check and Choose profile (#768), then this screen. With online off (the default) none of it is reached: the Online tab
//! goes from UI_OLISPConnect to the original's EA Login as before, and nothing here runs.
//!
//! The seams to the neighbouring slices:
//! - [`Game::online_after_network`]: "Initializing network ..." ends on the Servers screen (#766) with online on.
//! - [`Game::online_main_enter`]: where Servers, the key check and Choose profile end (`online_server_entered`, #768).
//! - [`Game::online_servers_screen`]: where a lost connection lands: the Servers screen, with a notice.
//! - [`online_hub_options`]: the strip's items for the Server Lobby (#773 adds its entry here).
//!
//! Logoff (Back, or the help bar's Logoff) goes where the EA Login's Back goes: **traced** 0x558830, Yes sends 0x2C0E485A
//! to UI_Main (0x4A0140), so the main menu, not the Servers screen (whose own Back also returns to the main menu).
//!
//! **Traced** (SPEED2.EXE): UI_OLMAIN's package (title 0x42ADB44C "Online Main Menu", "Option title" 0x5E7B09C9, the
//! strip's option templates 0x4B4E3888.., the slot 0xB04669E3, the Event Handler 0x47FF4E7C, the help bar's mask 0x405
//! with Quit Game turned into Logoff in game mode 8 with the network up, 0x54E6F0). The Options item opens
//! UI_OptionsMain with UI_OLMAIN as its return (0x83635C, docs/notes/front-end/lan-online-flow.md).
//! **Inferred**: Back asks the Logoff question the EA Login's Back asks (0xAFFF7C7A, "Are you sure you wish to
//! disconnect and stop playing Online?", Yes → UI_Main, No focused); the original's Online Main Menu is not observed
//! with a server of this kind.

use crate::*;
use ob_menus::frontend::online_text as tx;

/// What the Online Main Menu knows about the server it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OnlineMainState {
    /// The server's address as the player's list shows it.
    pub(crate) server: String,
    /// The players on the server, once known.
    pub(crate) players: Option<u16>,
    /// The profile brought to this server (Choose profile, #768).
    pub(crate) profile: String,
    /// The connection is up. The connection layer clears it; the next tick leaves the screen.
    pub(crate) connected: bool,
    /// Where the server is and the key it proved (the pin of the key check, #768): the shared world's connection
    /// (#771) goes there. `None` in the shots and tests that need no connection.
    pub(crate) link: Option<ServerLink>,
}

/// A server entered from the Servers screen: its address, the certificate key accepted for it and the player's key
/// for that server key (#768; `None`: it could not be read or made, the connection then proves a key of its own).
#[derive(Clone, Debug)]
pub(crate) struct ServerLink {
    pub(crate) addr: std::net::SocketAddr,
    pub(crate) cert: [u8; 32],
    pub(crate) key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>>,
}

impl PartialEq for ServerLink {
    fn eq(&self, o: &Self) -> bool {
        self.addr == o.addr
            && self.cert == o.cert
            && self.key.as_ref().map(|k| k.public()) == o.key.as_ref().map(|k| k.public())
    }
}

impl Eq for ServerLink {}

impl ServerLink {
    /// The certificate pin a connection checks: the first bytes of the accepted key's SHA-256, as the key check's
    /// (`ob_net::verified::probe`).
    pub(crate) fn pin(&self) -> [u8; ob_net::FINGERPRINT_LEN] {
        let mut p = [0u8; ob_net::FINGERPRINT_LEN];
        p.copy_from_slice(&self.cert[..ob_net::FINGERPRINT_LEN]);
        p
    }
}

/// The items of the Server Lobby on the strip, before Options (#773): the Lobby item of UI_OLMAIN, whose accept handler
/// pushes PC_OL_Lobby (0x4BC704) and opens the Server Lobby screen here. **Traced**: the item's icon 0x3B1B7603 and
/// label 0x4AB6A4F8 (0x4BC83D, the first item built in LAN mode); **inferred**: that this item is the Lobby (the order of
/// the three LAN items and their handlers 0x4BC704, 0x4BC730, 0x4BC760).
pub(crate) fn online_hub_options() -> Vec<screens::IconOption> {
    vec![screens::IconOption { icon: 0x3B1B_7603, label: 0x4AB6_A4F8, action: Action::ServerLobby }]
}

impl Game {
    /// UI_OLISPConnect's end (its next tick): with online play on the player's own list of servers (#766), else the
    /// original's EA Login (native).
    pub(crate) fn online_after_network(&mut self, now: f32) -> Mode {
        if self.online_on() {
            return self.servers_open(now);
        }
        Mode::Menu(Menu::EaLogin(screens::EaLogin::new(now), None))
    }

    /// The end of Servers and Choose profile: the Online Main Menu for `server`. HOOK for #766 / #768.
    pub(crate) fn online_main_enter(&mut self, server: OnlineMainState) -> Mode {
        self.fe.online_main = Some(server);
        self.icon_menu(MenuKind::OnlineMain)
    }

    /// The Servers screen with `notice` over it (a lost connection says so there).
    pub(crate) fn online_servers_screen(&mut self, notice: Option<String>) -> Mode {
        self.fe.online_main = None;
        let servers = self.servers_open(self.now());
        match notice {
            Some(text) => self.dialog(&text, servers),
            None => servers,
        }
    }

    /// The server's name or count changed (the Server Lobby's presence, #772, calls this).
    pub(crate) fn online_main_note_players(&mut self, players: u16) {
        if let Some(s) = self.fe.online_main.as_mut() {
            s.players = Some(players);
        }
    }

    /// The connection to the server ended (the connection layer calls this); the tick takes the player out.
    pub(crate) fn online_main_connection_lost(&mut self) {
        if let Some(s) = self.fe.online_main.as_mut() {
            s.connected = false;
        }
    }

    /// Where UI_OptionsMain's Back returns: the Online Main Menu when Options was opened from it (0x83635C), else UI_Main.
    pub(crate) fn options_home(&self) -> MenuKind {
        if self.fe.online_main.is_some() { MenuKind::OnlineMain } else { MenuKind::Main }
    }

    /// The strip: the Server Lobby's items, then Options (UI_OptionsMain, returning here).
    pub(crate) fn online_main_menu(&self) -> Vec<screens::IconOption> {
        let mut options = online_hub_options();
        // The shared world's free roam (#771): the career's with a career under way, and Free Run's.
        if self.fe.online_main.as_ref().is_some_and(|s| s.link.is_some()) {
            options.extend(screens::shared_world_options(self.shared_world_career()));
        }
        // The server's daily run, time trials and boards (#780).
        if self.fe.online_main.as_ref().is_some_and(|s| s.link.is_some()) {
            options.extend(screens::server_boards_options());
        }
        // UI_Main's own Options item (the last of the main menu's seven): the same icon and label.
        options.extend(screens::MAIN_MENU.iter().copied().filter(|o| o.action == Action::Options));
        options
    }

    /// The status line: the server with its player count once known.
    pub(crate) fn online_main_status(&self) -> Option<String> {
        let s = self.fe.online_main.as_ref()?;
        Some(match s.players {
            Some(n) => tx::fill("online_main.status_count", &[("server", &s.server), ("players", &n.to_string())]),
            None => tx::fill("online_main.status", &[("server", &s.server)]),
        })
    }

    /// The Logoff question: Back on this screen and a click on the help bar's Logoff. Yes leaves the online flow for
    /// the main menu, No stays (No focused).
    pub(crate) fn online_logoff_question(&mut self) {
        let stay = self.icon_menu(MenuKind::OnlineMain);
        let leave = self.icon_menu(MenuKind::Main);
        let mut ask = self.ask(0xAFFF_7C7A, leave, stay);
        // The screen stays drawn under the question (it is the outcome of No).
        if let Mode::Menu(Menu::Dialog(d, _)) = &mut ask {
            d.under = Some(1);
        }
        self.mode = ask;
    }

    /// Every tick: a lost connection leaves the screen for the Servers screen with the notice, and the state is
    /// dropped once the player is back on the main menu.
    pub(crate) fn online_main_tick(&mut self) {
        // A trial started from this screen is wound up by `trials_after_tick` on this same tick, which sends the
        // player back here: its state must still be there.
        let trial_ending = self
            .trials
            .as_ref()
            .is_some_and(|t| t.entry != crate::trials::Entry::QuickRace && (t.run.is_some() || t.last.is_some()));
        if matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))) && !trial_ending {
            self.fe.online_main = None;
        }
        let lost = self.fe.online_main.as_ref().is_some_and(|s| !s.connected);
        if lost && matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain) | Menu::ServerLobby(_))) {
            let name = self.fe.online_main.as_ref().map(|s| s.server.clone()).unwrap_or_default();
            let text = tx::fill("online_main.lost", &[("server", &name)]);
            self.mode = self.online_servers_screen(Some(text));
        }
    }
}

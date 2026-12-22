//! Connecting to a listed server from the Online tab (#768): the server's key check and Choose profile.
//!
//! The Servers screen's Connect (#766) calls [`Game::online_server_connect`] with the row's server; the flow asks the
//! server once for its key (`ob_net::verified::probe_game`: one handshake on a lobby and world server's own protocol, nothing signed), then:
//! - the first answer pins the key; the pinned key goes on; **another key stops at a blocking question** in the game's
//!   own dialog look ("Connect anyway" or "Back", Back focused and Back's key answering Back). Only Connect anyway keeps
//!   the new key; Back stores nothing and returns to the Servers screen;
//! - **Choose profile**: the profiles on disk in MC_List's look (the profile list the original's Load shows), headed
//!   "Choose profile". Skipped when there is one profile or the one brought to this server last is still there; a
//!   profile other than the loaded one asks the original's load question first ("loss of any unsaved changes");
//! - the server and the profile are remembered (`ob_net::server_choice`), the player's key for this server key is read
//!   or made, and [`Game::online_server_entered`] hands over to the Server Lobby (#769; until it is there, a message
//!   with the key's short fingerprint).
//!
//! This exists only with online play on: online off, the Online tab is the original's and nothing here runs or reads a
//! file. No key, secret or signature is logged; the log names files only.

use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_net::server_choice::{self as sc, KeyCheck, ProfileStep, Remembered};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::mpsc;

/// How long the version question waits for its answer (a server that does not take it is let through).
const VERSION_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);
/// How long the key question waits for the server.
const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(6);

/// A listed server as the Servers screen hands it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerEntry {
    pub addr: SocketAddr,
    /// The pin the launcher passed (`OVERBRIGHT_ONLINE_VERIFIED`'s `@CERT`; None: not contacted yet).
    pub cert: Option<[u8; 32]>,
}

/// What a finished connect hands to the Server Lobby.
#[derive(Clone, Debug)]
pub(crate) struct Entered {
    pub(crate) server: ServerEntry,
    /// What the server calls itself, when it said.
    pub(crate) name: Option<String>,
    /// The server key accepted for this connect (the pin now in force).
    pub(crate) cert: [u8; 32],
    pub(crate) profile: String,
    /// The player's key for this server key: its short fingerprint (None: the key file could not be read or made).
    pub(crate) key: Option<String>,
    /// The key itself, for the connections to this server (the shared world's, #771).
    pub(crate) player_key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>>,
}

pub enum ServerPage {
    /// The key question is out.
    Connecting,
    /// Another key than the pinned one: the blocking question.
    KeyChanged { pinned: [u8; 32], seen: [u8; 32] },
    /// Choose profile.
    Choose(screens::McList),
    /// The original's load question for this profile (Yes / No, No focused).
    LoadAsk(String, screens::McList),
    /// A message with OK; OK goes back to the Servers screen.
    Said(String),
}

pub struct OnlineServer {
    pub server: ServerEntry,
    /// The name the server gives itself, when it told one.
    pub name: Option<String>,
    pub page: ServerPage,
    pub(crate) opened: f32,
    /// The dialog's focused button.
    pub selected: usize,
    /// The game's data folder (the choices file and the keys).
    pub(crate) dir: PathBuf,
    pub(crate) remembered: Remembered,
    /// The pin in force (the launcher's, after the game's own).
    pub(crate) pin: Option<[u8; 32]>,
    /// The key accepted for this connect.
    pub(crate) cert: Option<[u8; 32]>,
    job: Option<mpsc::Receiver<(Result<ob_net::verified::Probe, String>, Option<String>)>>,
}

/// What a server that answered says of itself: its name, cleaned for the menus (`None`: it gave none, or it does not take
/// the question). Err: why it cannot be played on: it speaks another online version than this game, and the words say
/// which side needs the update (the same ones Refresh and the shared world give). A server that does not
/// answer refuses with the first connection, if it has to. Blocking.
pub fn ask_server(addr: SocketAddr, wait: std::time::Duration) -> Result<Option<String>, String> {
    let Ok((answer, _)) = ob_net::query::ask(addr, wait) else { return Ok(None) };
    if let Some(why) = answer.info.version_words() {
        return Err(tx::fill("servers.other_version", &[("addr", &ob_net::display_server_addr(&addr.to_string())), ("why", &why)]));
    }
    Ok(answer.info.name.as_deref().map(super::servers::clean_name).filter(|n| !n.is_empty()))
}

impl OnlineServer {
    /// The flow for `server`, with the choices of the data folder `dir`; no question asked yet.
    pub fn new(server: ServerEntry, dir: PathBuf, now: f32) -> OnlineServer {
        let remembered = Remembered::load(&dir);
        let pin = remembered.pin_for(&server.addr.to_string(), server.cert);
        OnlineServer { server, name: None, page: ServerPage::Connecting, opened: now, selected: 0, dir, remembered, pin, cert: None, job: None }
    }

    /// A page shown with nothing read or remembered (the hand-over's message, the shots).
    pub fn showing(server: ServerEntry, page: ServerPage, now: f32) -> OnlineServer {
        let pin = server.cert;
        OnlineServer {
            server,
            name: None,
            page,
            opened: now,
            selected: 0,
            dir: PathBuf::new(),
            remembered: Remembered::default(),
            pin,
            cert: None,
            job: None,
        }
    }

    fn addr(&self) -> String {
        self.server.addr.to_string()
    }
}

impl Game {
    /// Connect on a listed server: the key question goes out on a worker thread.
    pub(crate) fn online_server_connect(&mut self, server: ServerEntry, now: f32) -> Mode {
        let mut s = OnlineServer::new(server, ob_core::platform::dirs::config(), now);
        let (tx, rx) = mpsc::channel();
        let (addr, pin) = (s.server.addr, s.pin);
        let spawned = std::thread::Builder::new().name("online-server-key".into()).spawn(move || {
            let r = ob_net::verified::probe_game(addr, pin, ASK_WAIT).map_err(|e| ob_net::verified::failure_words(&e, addr));
            // The handshake says nothing about the version: asked here, so Connect stops with the reason and not later.
            // Not of a server with another key: that question comes first.
            let answer = match r {
                Ok(p @ ob_net::verified::Probe::CertChanged { .. }) => (Ok(p), None),
                Ok(p) => match ask_server(addr, VERSION_WAIT) {
                    Ok(name) => (Ok(p), name),
                    Err(why) => (Err(why), None),
                },
                Err(why) => (Err(why), None),
            };
            let _ = tx.send(answer);
        });
        match spawned {
            Ok(_) => s.job = Some(rx),
            Err(e) => s.page = ServerPage::Said(format!("Could not start the connection: {e}.")),
        }
        Mode::Menu(Menu::OnlineServer(Box::new(s)))
    }

    /// Where the flow's Back goes: the Servers screen (#766).
    pub(crate) fn online_servers_back(&mut self, now: f32) -> Mode {
        self.servers_open(now)
    }

    /// The connect went through: the Online Main Menu (#769), the frame of the Server Lobby, named by what the
    /// server calls itself, else its address. A key that could not be read or made stops at its message (OK goes back to the Servers screen).
    pub(crate) fn online_server_entered(&mut self, e: Entered, now: f32) -> Mode {
        if e.key.is_none() {
            let text = tx::get("server.key_unusable").to_string();
            return Mode::Menu(Menu::OnlineServer(Box::new(OnlineServer::showing(e.server, ServerPage::Said(text), now))));
        }
        self.online_main_enter(crate::menus::online_main::OnlineMainState {
            server: e.name.unwrap_or_else(|| ob_net::display_server_addr(&e.server.addr.to_string())),
            players: None,
            profile: e.profile,
            connected: true,
            link: Some(crate::menus::online_main::ServerLink { addr: e.server.addr, cert: e.cert, key: e.player_key }),
        })
    }

    fn online_server_mut(&mut self) -> Option<&mut OnlineServer> {
        match &mut self.mode {
            Mode::Menu(Menu::OnlineServer(s)) => Some(s),
            _ => None,
        }
    }

    /// The menu tick: the key question's answer, once it is in.
    pub(crate) fn online_server_poll(&mut self) {
        let Some(s) = self.online_server_mut() else { return };
        let Some(rx) = &s.job else { return };
        match rx.try_recv() {
            Ok((r, name)) => {
                s.job = None;
                s.name = name;
                self.online_server_answer(r);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                s.job = None;
                s.page = ServerPage::Said("The connection stopped without an answer.".into());
            }
        }
    }

    /// The server's answer to the key question.
    pub fn online_server_answer(&mut self, r: Result<ob_net::verified::Probe, String>) {
        use ob_net::verified::Probe;
        let now = self.now();
        let Some(s) = self.online_server_mut() else { return };
        s.opened = now;
        let seen = match r {
            Ok(Probe::Reached { cert } | Probe::SignedIn { cert, .. }) => cert,
            Ok(Probe::CertChanged { seen }) => seen,
            Err(why) => {
                s.page = ServerPage::Said(why);
                return;
            }
        };
        match sc::key_check(s.pin, seen) {
            KeyCheck::First => {
                let addr = s.addr();
                s.remembered.accept_pin(&addr, s.server.cert, seen);
                s.cert = Some(seen);
                self.online_server_save();
                self.online_server_profile_step();
            }
            KeyCheck::Same => {
                s.cert = Some(seen);
                self.online_server_profile_step();
            }
            KeyCheck::Changed { pinned, seen } => {
                s.page = ServerPage::KeyChanged { pinned, seen };
                // Back is focused: Connect anyway takes a move and a press.
                s.selected = 1;
            }
        }
    }

    fn online_server_save(&mut self) {
        let Some(s) = self.online_server_mut() else { return };
        if let Err(e) = s.remembered.save(&s.dir) {
            log::warn!("online: {} could not be written: {e}", Remembered::path_in(&s.dir).display());
        }
    }

    /// Connect anyway on the changed key: the new key is pinned in place of the launcher's, then Choose profile.
    fn online_server_trust(&mut self) {
        let Some(s) = self.online_server_mut() else { return };
        let ServerPage::KeyChanged { seen, .. } = s.page else { return };
        let addr = s.addr();
        s.remembered.accept_pin(&addr, s.server.cert, seen);
        s.pin = Some(seen);
        s.cert = Some(seen);
        self.online_server_save();
        self.online_server_profile_step();
    }

    /// Choose profile, or its skip.
    fn online_server_profile_step(&mut self) {
        let names = profiles::list();
        let loaded = profiles::current_name();
        let now = self.now();
        let heading = tx::get("server.choose_profile").to_string();
        let Some(s) = self.online_server_mut() else { return };
        let last = s.remembered.profile_for(&s.addr()).map(str::to_string);
        s.opened = now;
        s.selected = 0;
        match sc::profile_step(&names, last.as_deref(), loaded.as_deref()) {
            ProfileStep::NoProfile => s.page = ServerPage::Said(tx::get("server.no_profile").into()),
            ProfileStep::Skip(name) => self.online_server_pick(name),
            ProfileStep::Choose { selected } => {
                let mut l = screens::McList::new(screens::McOp::Load, names, now);
                l.heading = Some(heading);
                for _ in 0..selected {
                    l.key(Key::Down);
                }
                s.page = ServerPage::Choose(l);
            }
        }
    }

    /// A profile picked (or the skip's): loaded first when another one is, after the original's question.
    fn online_server_pick(&mut self, name: String) {
        let loaded = profiles::current_name();
        if loaded.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&name)) {
            return self.online_server_finish(name);
        }
        if loaded.is_some() || self.profile.is_some() {
            let now = self.now();
            if let Some(s) = self.online_server_mut() {
                let list = match std::mem::replace(&mut s.page, ServerPage::Connecting) {
                    ServerPage::Choose(l) | ServerPage::LoadAsk(_, l) => l,
                    _ => screens::McList::new(screens::McOp::Load, vec![name.clone()], now),
                };
                s.page = ServerPage::LoadAsk(name, list);
                s.selected = 1;
                s.opened = now;
            }
            return;
        }
        self.online_server_load_and_finish(name);
    }

    fn online_server_load_and_finish(&mut self, name: String) {
        match self.profile_load(&name) {
            Ok(()) => self.online_server_finish(name),
            Err(e) => {
                log::warn!("online: the profile {name} could not be loaded: {e:#}");
                let text = self.mc_text(profiles::mc_text::LOAD_FAILED, &name);
                if let Some(s) = self.online_server_mut() {
                    s.page = ServerPage::Said(text);
                }
            }
        }
    }

    /// The profile is in: remembered with the server, the player's key for this server key read or made, handed over.
    fn online_server_finish(&mut self, name: String) {
        let now = self.now();
        let Some(s) = self.online_server_mut() else { return };
        let Some(cert) = s.cert else { return };
        let addr = s.addr();
        s.remembered.remember(&addr, &name);
        self.online_server_save();
        let Some(s) = self.online_server_mut() else { return };
        let store = ob_net::player_key::KeyStore::new(s.dir.join(sc::KEYS_DIR));
        let player_key = match store.key_for(&cert) {
            Ok(k) => Some(std::sync::Arc::new(k)),
            Err(e) => {
                log::warn!("online: the key file {} could not be used: {e}", store.path_for(&cert).display());
                None
            }
        };
        let key = player_key.as_ref().map(|k| k.fingerprint());
        let entered = Entered { server: s.server.clone(), name: s.name.clone(), cert, profile: name, key, player_key };
        self.mode = self.online_server_entered(entered, now);
    }

    pub(crate) fn online_server_key(&mut self, key: Key, now: f32) -> Result<()> {
        enum Then {
            Stay,
            Back,
            Trust,
            Pick(String),
            Load(String),
        }
        let Some(s) = self.online_server_mut() else { return Ok(()) };
        let then = match &mut s.page {
            // Cancel (Accept on its one button) or Back: an answer that comes later goes nowhere. OK on a message too.
            ServerPage::Connecting | ServerPage::Said(_) if matches!(key, Key::Accept | Key::Back) => Then::Back,
            ServerPage::Connecting | ServerPage::Said(_) => Then::Stay,
            ServerPage::KeyChanged { .. } => match key {
                Key::Left | Key::Up => {
                    s.selected = 0;
                    Then::Stay
                }
                Key::Right | Key::Down => {
                    s.selected = 1;
                    Then::Stay
                }
                Key::Accept if s.selected == 0 => Then::Trust,
                Key::Accept | Key::Back => Then::Back,
                _ => Then::Stay,
            },
            ServerPage::Choose(l) => match l.key(key) {
                Some(Some(name)) => Then::Pick(name),
                Some(None) => Then::Back,
                None => Then::Stay,
            },
            ServerPage::LoadAsk(name, _) => match key {
                Key::Left | Key::Up => {
                    s.selected = 0;
                    Then::Stay
                }
                Key::Right | Key::Down => {
                    s.selected = 1;
                    Then::Stay
                }
                Key::Accept if s.selected == 0 => Then::Load(name.clone()),
                // No (and Back): the list again, as the original's No goes back to its list.
                Key::Accept | Key::Back => {
                    let ServerPage::LoadAsk(_, l) = std::mem::replace(&mut s.page, ServerPage::Connecting) else { unreachable!() };
                    s.page = ServerPage::Choose(l);
                    s.selected = 0;
                    Then::Stay
                }
                _ => Then::Stay,
            },
        };
        match then {
            Then::Stay => {}
            Then::Back => self.mode = self.online_servers_back(now),
            Then::Trust => self.online_server_trust(),
            Then::Pick(name) => self.online_server_pick(name),
            Then::Load(name) => self.online_server_load_and_finish(name),
        }
        Ok(())
    }

    /// The dialog a page shows (None: the list alone).
    pub fn online_server_dialog(&self, s: &OnlineServer) -> Option<Dialog> {
        let addr = s.addr();
        let (text, buttons): (String, Vec<String>) = match &s.page {
            ServerPage::Choose(_) => return None,
            ServerPage::Connecting => (tx::fill("server.connecting", &[("server", &addr)]), vec![tx::get("server.cancel").into()]),
            ServerPage::Said(t) => (t.clone(), vec![tx::get("server.ok").into()]),
            ServerPage::KeyChanged { pinned, seen } => (
                tx::fill(
                    "server.key_changed",
                    &[("server", &addr), ("seen", &sc::server_fingerprint(seen)), ("pinned", &sc::server_fingerprint(pinned))],
                ),
                vec![tx::get("server.connect_anyway").into(), tx::get("server.back").into()],
            ),
            ServerPage::LoadAsk(..) => (
                self.label(0x81B1_D73D, "Are you sure you want to load a profile?"),
                vec![self.label(0xF770, "Yes"), self.label(0x061C, "No")],
            ),
        };
        let b: Vec<&str> = buttons.iter().map(String::as_str).collect();
        let mut d = Dialog::new(screens::dialog_package(&self.game_data.assets, &text), &text, &b, s.opened);
        d.selected = s.selected.min(b.len() - 1);
        Some(d)
    }

    pub(crate) fn online_server_quads(&self, s: &OnlineServer, now: f32) -> Vec<Quad> {
        let mut quads = match &s.page {
            ServerPage::Choose(l) | ServerPage::LoadAsk(_, l) => l.quads(&self.game_data.assets, now),
            _ => Vec::new(),
        };
        if let Some(d) = self.online_server_dialog(s) {
            quads.extend(d.quads(&self.game_data.assets, now));
        }
        quads
    }
}

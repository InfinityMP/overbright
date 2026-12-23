//! The Servers screen (#766): the player's own list of online servers (`screens::Servers`, in the lobby's list look),
//! reached from UI_Main's Online with online play on. With online off (the default) Online is the original's connect
//! and account-login screens and nothing here is reachable.
//!
//! The list is the one the launcher keeps (`online.txt`, `server` lines, #765): the screen reads it when it opens and
//! writes it back when the player adds or removes a server, in the same form. Nothing contacts a listed server except
//! the player's press on Refresh (one question per row, only who it is, which version it speaks and how many players
//! it has; no name, key or join is sent) and Connect. Add checks the address and never connects.
//!
//! Add server opens the name box's screen (UI_PC_LAN) relabelled "Server address", with typing, paste and the on-screen
//! keys as the other online boxes. Remove asks first. Connect hands the row's address and pin to #768's flow
//! (`online_server_connect`: the server's key check, then Choose profile), whose Back returns here
//! (`online_servers_back`), with the server connected to last preselected; a row Refresh found on another version says
//! which side needs the update instead.

use crate::menus::lan_online::{LanOnline, LanPage};
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, VpServer};
use ob_launcher::launcher::servers as list;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{Mark, ServerRow, Servers, ServersAction};
use ob_menus::frontend::text_entry::{Pressed, TextField, TextRules};
use std::sync::mpsc;
use std::time::Duration;

/// How long one Refresh question waits for its answer.
const ASK_WAIT: Duration = Duration::from_secs(3);

/// One row's answer to Refresh.
pub(crate) struct Answered {
    addr: String,
    name: Option<String>,
    players: Option<(u16, u16)>,
    ping_ms: Option<u32>,
    mark: Mark,
}

/// A running Refresh: the answers still to come.
pub struct RefreshRun {
    rx: mpsc::Receiver<Answered>,
    left: usize,
}

/// The one question for `addr`, as the row shows its answer. Blocking: a thread of its own calls it.
fn ask(addr: &str) -> Answered {
    let mut a = Answered { addr: addr.to_string(), name: None, players: None, ping_ms: None, mark: Mark::Unknown };
    let Ok(sa) = addr.parse::<std::net::SocketAddr>() else {
        a.mark = Mark::NoAnswer(format!("{} is not an address.", ob_net::display_server_addr(addr)));
        return a;
    };
    match ob_net::query::ask(sa, ASK_WAIT) {
        Ok((ans, took)) => {
            let info = ans.info;
            a.name = info.name.as_deref().map(clean_name).filter(|n| !n.is_empty());
            a.players = Some((info.players, info.max_players));
            a.ping_ms = Some(u32::try_from(took.as_millis()).unwrap_or(u32::MAX));
            a.mark = match info.version_words() {
                None => Mark::Fits,
                Some(w) => Mark::Other(w),
            };
        }
        Err(ob_net::query::QueryFailure::NoAnswer) => {
            a.mark = Mark::NoAnswer(format!("No answer from {}.", ob_net::display_server_addr(addr)));
        }
        Err(e) => a.mark = Mark::NoAnswer(format!("Could not ask {}: {e}.", ob_net::display_server_addr(addr))),
    }
    a
}

/// A name from a server's answer (untrusted): native glyphs only, one line, capped.
pub(crate) fn clean_name(n: &str) -> String {
    n.chars().filter(|&c| ob_net_proto::native_glyph(c)).take(24).collect::<String>().trim().to_string()
}

impl Game {
    /// The file the list is kept in: beside the launcher's other online files.
    fn servers_file(&self) -> Option<std::path::PathBuf> {
        Some(self.online_play.settings.as_ref()?.identity.parent()?.join(OnlinePrefs::FILE))
    }

    /// The stored list (empty when there is no file or it is not ours).
    pub fn servers_read(&self) -> Vec<VpServer> {
        let Some(f) = self.servers_file() else { return Vec::new() };
        use std::io::Read;
        let mut text = String::new();
        let ok = std::fs::File::open(&f)
            .and_then(|h| h.take(list::FILE_MAX).read_to_string(&mut text))
            .is_ok();
        if ok { OnlinePrefs::parse(&text).servers } else { Vec::new() }
    }

    /// Keeps `servers` as the list, leaving the file's other choices as they are.
    fn servers_write(&self, servers: Vec<VpServer>) -> Result<(), String> {
        let f = self.servers_file().ok_or("Online play is off.")?;
        let mut p = match std::fs::read_to_string(&f) {
            Ok(t) if t.len() as u64 <= list::FILE_MAX => OnlinePrefs::parse(&t),
            // A game started with the settings by hand has no file: it is made, with online on as it was started.
            _ => OnlinePrefs {
                on: true,
                name: self.online_play.settings.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
                ..Default::default()
            },
        };
        p.servers = servers;
        ob_core::platform::fs::write_atomic(&f, p.text().as_bytes(), false).map_err(|e| e.to_string())
    }

    fn servers_rows(&self, old: &[ServerRow]) -> Vec<ServerRow> {
        self.servers_read()
            .into_iter()
            .map(|s| {
                let mut r = old.iter().find(|r| r.addr == s.addr).cloned().unwrap_or_else(|| ServerRow::new(s.addr.clone()));
                r.shown = ob_net::display_server_addr(&s.addr);
                r.cert = s.cert;
                r
            })
            .collect()
    }

    /// UI_Main's Online with online play on: the list, as it is stored.
    pub fn servers_open(&mut self, now: f32) -> Mode {
        self.online_play.servers_refresh = None;
        let mut s = Servers::new(now, self.servers_rows(&[]));
        // The server connected to last is preselected (#768's choices file, beside online.txt).
        if let Some(dir) = self.servers_file().and_then(|f| f.parent().map(std::path::Path::to_path_buf))
            && let Some(last) = ob_net::server_choice::Remembered::load(&dir).last_server
        {
            s.select_addr(&last);
        }
        Mode::Menu(Menu::Servers(Box::new(s)))
    }

    /// The list shown now: the screen itself, or the one under its box or dialog.
    fn servers_mut(&mut self) -> Option<&mut Servers> {
        match &mut self.mode {
            Mode::Menu(Menu::Servers(s)) => Some(s),
            Mode::Menu(Menu::LanOnline(o)) => o.servers.as_deref_mut(),
            _ => None,
        }
    }

    /// A box or dialog that stands over the list, with `page`.
    fn servers_over(&mut self, s: Servers, page: LanPage, now: f32) -> &mut LanOnline {
        let mut o = LanOnline::new(now, page);
        o.servers = Some(Box::new(s));
        if page == LanPage::Address {
            o.field = TextField::new(TextRules::ADDRESS);
            o.in_box = true;
        }
        self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
        match &mut self.mode {
            Mode::Menu(Menu::LanOnline(o)) => o,
            _ => unreachable!(),
        }
    }

    /// Back to the list from a box or dialog (the list as it is now).
    pub(crate) fn servers_back(&mut self, now: f32) {
        if let Mode::Menu(Menu::LanOnline(o)) = &mut self.mode
            && let Some(mut s) = o.servers.take()
        {
            s.opened = now;
            s.panel.focus_since = now;
            self.mode = Mode::Menu(Menu::Servers(s));
        }
    }

    /// A one-button dialog over the list.
    fn servers_say(&mut self, why: &str, s: Servers) {
        let back = Mode::Menu(Menu::Servers(Box::new(s)));
        self.mode = self.lan_create_refused(why, back);
    }

    pub(crate) fn servers_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::Servers(s)) = &mut self.mode else { return Ok(()) };
        s.notice = None;
        let Some(action) = s.key(key, now) else { return Ok(()) };
        let snapshot = (**s).clone();
        match action {
            ServersAction::Back => {
                self.online_play.servers_refresh = None;
                self.mode = self.icon_menu(MenuKind::Main);
            }
            ServersAction::Add => {
                self.servers_over(snapshot, LanPage::Address, now);
            }
            ServersAction::Remove(None) | ServersAction::Connect(None) => {
                let why = tx::get("servers.pick_row");
                self.servers_say(why, snapshot);
            }
            ServersAction::Remove(Some(_)) => {
                self.servers_over(snapshot, LanPage::Remove, now);
            }
            ServersAction::Refresh => self.servers_refresh(),
            ServersAction::Connect(Some(i)) => self.servers_connect(i, snapshot),
        }
        Ok(())
    }

    /// Connect on row `i`: a server that Refresh found on another version says which side needs the update; any other
    /// goes to the server's key check and Choose profile (#768, `online_server_connect`), the player's own action.
    fn servers_connect(&mut self, i: usize, s: Servers) {
        let Some(row) = s.rows.get(i).cloned() else { return };
        if let Mark::Other(w) = &row.mark {
            let why = tx::fill("servers.other_version", &[("addr", &ob_net::display_server_addr(&row.addr)), ("why", w)]);
            self.servers_say(&why, s);
            return;
        }
        let Ok(addr) = row.addr.parse() else {
            let why = tx::fill("servers.connect_bad", &[("addr", &ob_net::display_server_addr(&row.addr))]);
            self.servers_say(&why, s);
            return;
        };
        self.online_play.servers_refresh = None;
        let now = self.now();
        self.mode = self.online_server_connect(crate::menus::online_server::ServerEntry { addr, cert: row.cert }, now);
    }

    /// Refresh: one question to each listed server, on threads of their own; the answers come in through
    /// [`Self::servers_poll`]. Nothing else asks a listed server anything.
    pub(crate) fn servers_refresh(&mut self) {
        let Some(addrs) = self.servers_mut().map(|s| s.rows.iter().map(|r| r.addr.clone()).collect::<Vec<_>>()) else { return };
        if addrs.is_empty() {
            if let Some(s) = self.servers_mut() {
                s.notice = Some(tx::get("servers.refresh_none").to_string());
            }
            return;
        }
        if let Some(s) = self.servers_mut() {
            s.asking();
        }
        let (tx_, rx) = mpsc::channel();
        let mut left = 0;
        for a in addrs {
            let (tx_, failed) = (tx_.clone(), (tx_.clone(), a.clone()));
            let spawned = std::thread::Builder::new().name("servers-refresh".into()).spawn(move || {
                let _ = tx_.send(ask(&a));
            });
            left += 1;
            if let Err(e) = spawned {
                let (tx_, addr) = failed;
                let mark = Mark::NoAnswer(format!("Could not ask {addr}: {e}."));
                let _ = tx_.send(Answered { addr, name: None, players: None, ping_ms: None, mark });
            }
        }
        self.online_play.servers_refresh = Some(RefreshRun { rx, left });
        if let Some(s) = self.servers_mut() {
            s.refreshing = left > 0;
        }
    }

    /// Once per front-end tick: the answers that came in fill their rows.
    pub(crate) fn servers_poll(&mut self) {
        // Under a dialog the list waits as the dialog's way back: the answers wait with it.
        if self.servers_mut().is_none() {
            return;
        }
        let Some(run) = &mut self.online_play.servers_refresh else { return };
        let mut got = Vec::new();
        while let Ok(a) = run.rx.try_recv() {
            run.left = run.left.saturating_sub(1);
            got.push(a);
        }
        let done = run.left == 0;
        if done {
            self.online_play.servers_refresh = None;
        }
        if let Some(s) = self.servers_mut() {
            for a in got {
                s.answered(&a.addr, a.name, a.players, a.ping_ms, a.mark);
            }
            if done {
                s.refreshing = false;
            }
        }
    }

    /// The address box's Accept: the address is checked and added, or the dialog says what is wrong. Never connects.
    pub(crate) fn servers_add_typed(&mut self, now: f32) {
        let Mode::Menu(Menu::LanOnline(o)) = &self.mode else { return };
        let typed = o.field.text.clone();
        let mut stored = self.servers_read();
        match list::add(&mut stored, &typed) {
            Err(why) => {
                let back = Mode::Menu(Menu::LanOnline(o.clone()));
                self.mode = self.lan_create_refused(&why, back);
            }
            Ok(()) => {
                let addr = stored.last().map(|s| s.addr.clone()).unwrap_or_default();
                if let Err(e) = self.servers_write(stored) {
                    let back = Mode::Menu(Menu::LanOnline(o.clone()));
                    self.mode = self.lan_create_refused(&format!("The list could not be saved: {e}"), back);
                    return;
                }
                self.servers_back(now);
                let old = self.servers_mut().map(|s| s.rows.clone()).unwrap_or_default();
                let rows = self.servers_rows(&old);
                if let Some(s) = self.servers_mut() {
                    s.set_rows(rows);
                    s.select_addr(&addr);
                }
            }
        }
    }

    /// Remove's Yes: the selected server leaves the list (its address and pin; a key made for it stays).
    fn servers_remove_selected(&mut self, now: f32) {
        let Some((addr, old)) = self.servers_mut().and_then(|s| s.current().map(|r| (r.addr.clone(), s.rows.clone()))) else {
            self.servers_back(now);
            return;
        };
        let mut stored = self.servers_read();
        stored.retain(|s| s.addr != addr);
        if let Err(e) = self.servers_write(stored) {
            let Mode::Menu(Menu::LanOnline(o)) = &mut self.mode else { return };
            let s = o.servers.take();
            if let Some(s) = s {
                self.servers_say(&format!("The list could not be saved: {e}"), *s);
            }
            return;
        }
        self.servers_back(now);
        let rows = self.servers_rows(&old);
        if let Some(s) = self.servers_mut() {
            s.set_rows(rows);
        }
    }

    /// The question's words over Remove.
    pub(crate) fn servers_remove_text(&self, l: &LanOnline) -> String {
        let addr = l.servers.as_ref().and_then(|s| s.current()).map(|r| r.addr.clone()).unwrap_or_default();
        tx::fill("servers.removed_q", &[("addr", &ob_net::display_server_addr(&addr))])
    }

    /// Keys on the address box and on Remove's question (called by the LAN dialog's key handler).
    pub(crate) fn servers_page_key(&mut self, key: Key, now: f32) {
        let Some(l) = self.lan_online_mut_pub() else { return };
        match l.page {
            LanPage::Remove => match key {
                Key::Left | Key::Up => l.selected = 0,
                Key::Right | Key::Down => l.selected = 1,
                Key::Back => self.servers_back(now),
                Key::Accept if l.selected == 0 => self.servers_remove_selected(now),
                Key::Accept => self.servers_back(now),
                _ => {}
            },
            _ => {
                if let Some(keys) = l.field.keys.as_mut() {
                    match key {
                        Key::Up => keys.step(0),
                        Key::Down => keys.step(1),
                        Key::Left => keys.step(2),
                        Key::Right => keys.step(3),
                        Key::Accept => {
                            if l.field.press_key() == Some(Pressed::Done) {
                                l.field.keys = None;
                                self.servers_add_typed(now);
                            }
                        }
                        Key::Back => l.field.keys = None,
                        _ => {}
                    }
                    return;
                }
                match key {
                    Key::Back => self.servers_back(now),
                    Key::Accept => self.servers_add_typed(now),
                    _ => {}
                }
            }
        }
    }

    /// The help bar's mask for the list: the lobby's, as in LAN mode.
    pub(crate) fn servers_help(s: &Servers) -> (Option<u32>, f32) {
        (screens::help_mask(screens::LOBBY_PACKAGE).map(|m| m & !0x4000), s.opened)
    }

    /// The list's screen.
    pub(crate) fn servers_quads(&self, s: &Servers, now: f32) -> Vec<Quad> {
        let title = tx::get("servers.title");
        s.quads(&self.game_data.assets, title, now)
    }

    /// The address box's screen: UI_PC_LAN relabelled "Server address", with the on-screen keys when up.
    pub(crate) fn servers_address_quads(&self, l: &LanOnline, now: f32) -> Vec<Quad> {
        let mut quads =
            screens::lan_name_quads(&self.game_data.assets, tx::get("servers.address"), &l.field.text, l.opened, now);
        if let Some(keys) = &l.field.keys {
            quads.extend(keys.quads(&self.game_data.assets));
        }
        quads
    }
}

//! The Live page (Ctrl+., `ob://<mod>/@live`, `--workspace live`; docs/modding/studio.md, "Live"): watch a server you
//! run. Part A: the servers list and how to add one, the page for no connection, the header and the Overview tab
//! (health tiles, sessions, the last actions). It is a page of [`super::lists`] (rows and chips, walked with the keys
//! and the pad like Saves and Cars) with one more kind of item, the tiles.
//!
//! The window never waits for the server: [`ob_admin::live::Live`] runs the session on a thread of its own and this
//! state copies its newest snapshot each frame it changed; a request is a channel read later. A session ends on a
//! thread of its own too (an ssh forward may take a moment to stop).
//!
//! Part B: the Players, Cases and Audit tabs ([`super::live_tabs`]) and the action panel ([`super::live_panel`]).
//! An action is a request on the session's channel; its answer is read each frame ([`State::poll`]) and becomes a
//! line of **Just done** with a counting-down Undo chip. [`Tab`], [`Id`], [`State::lines`], [`State::items`].

use std::path::Path;

use std::sync::mpsc::Receiver;

use ob_admin::client::CaseDetail;
use ob_admin::live::{Link, Live, Snapshot};
use ob_admin::Error;
use ob_look::lamp::Mark;
use ob_net_proto::admin::{Act as AuditAct, AdminDown, AuditCheck, AuditRow, Role, SessionId, SessionState, Target};

use super::live_panel::Panel;

use super::live_servers::{How, Server, Store};
use super::lists::{Item, Line};
use super::words;

/// The name this program gives the server for its session (the server's audit log may show it).
pub const CLIENT: &str = "overbright-studio";
/// How many of the newest audit lines the Overview shows.
pub const LAST_ACTIONS: usize = 5;
/// The page's width from which the Find field sits beside the tab chips (below it, a row of its own).
pub const WIDE_FROM: f32 = 900.0;

/// The page's tabs (part B adds Players, Cases and Audit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Players,
    Cases,
    Audit,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Players, Tab::Cases, Tab::Audit];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Overview => words::t(words::LIVE_OVERVIEW),
            Tab::Players => words::t(words::LIVE_TILE_PLAYERS),
            Tab::Cases => words::t(words::LIVE_TAB_CASES),
            Tab::Audit => words::t(words::LIVE_TAB_AUDIT),
        }
    }
}

/// A row the keys can stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// The server's header (chip: Servers).
    Header,
    /// The tab chips.
    Tab,
    /// The Find field of Players, Cases or Audit, when it has a row of its own (a narrow window).
    Find,
    /// An action done in this window, inside its undo window (chip: Undo).
    Done(usize),
    /// A player (chips: Kick, Mute or Unmute, Ban, Case).
    Player(usize),
    /// The action panel's rows: the category, the reason, the duration, the scope, Apply and Cancel.
    PanelWhy,
    PanelReason,
    PanelFor,
    PanelWhere,
    PanelGo,
    /// A case (Enter opens or folds it).
    Case(usize),
    /// An open case's note field, and its chips (Kick, Mute, Ban, Add note, Close case).
    CaseNote,
    CaseAct,
    /// The Audit tab's chain row (chip: Check the chain, the owner's).
    Chain,
    /// A session of the Overview.
    Session(usize),
    /// One of the last actions.
    Action(usize),
    /// A way in (chips: Connect and Add a server… for this machine, Add a server… for the others).
    WayLocal,
    WaySsh,
    WayKey,
    /// A saved server (chips: Connect or Disconnect, Remove).
    Saved(usize),
    /// Make an operator key (the key way, part of a later unit).
    MakeKey,
}

/// Which way the add dialog starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayKind {
    Local,
    Ssh,
    Key,
}

/// What the page asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open the Add a server dialog on this way.
    AddServer(WayKind),
}

/// What a row did when it was taken.
pub enum Act {
    /// A line for the page's note (or none).
    Note(Option<(Mark, String)>),
    /// A text field opens with this text.
    Text(String),
    /// Put this on the clipboard.
    Copy(String),
}

/// An action that went through, inside its undo window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub action: u64,
    /// "Banned for 7 days".
    pub result: String,
    /// "Racer (0123-4567-89ab-cdef)".
    pub who: String,
    /// Until when it may be undone (Unix ms).
    pub until_ms: u64,
}

/// A request waiting for its answer.
pub(super) enum Pending {
    Act { rx: Receiver<Result<AdminDown, Error>>, result: String, who: String, case: Option<u32>, undoable: bool },
    UndoOf { rx: Receiver<Result<AdminDown, Error>>, action: u64, who: String },
    Detail { rx: Receiver<Result<AdminDown, Error>>, case: u32 },
    Verify { rx: Receiver<Result<AdminDown, Error>> },
}

/// The session in use.
pub(super) struct Current {
    pub(super) live: Live,
    /// The server's name as saved (or "This machine").
    name: String,
    /// Its place in the saved list, when it is one of them.
    saved: Option<usize>,
}

impl State {
    /// The session in use, for a request the page makes.
    pub(super) fn current(&self) -> Option<&Current> {
        self.current.as_ref()
    }
}

pub struct State {
    pub store: Store,
    current: Option<Current>,
    pub(super) snap: Option<Snapshot>,
    /// The saved list (with Add and Make a key) is shown over the connected server.
    pub servers_open: bool,
    pub tab: usize,
    confirm: Option<usize>,
    /// Set when the rows changed under the focus: the page starts at the top again.
    pub reset: bool,
    pub ask: Option<Ask>,
    /// The time the page counts from: a fixture's own recording time (so a picture does not change from day to day).
    fixture_ms: Option<u64>,
    /// The saved list was read.
    loaded: bool,
    /// The open action panel.
    pub(super) panel: Option<Panel>,
    /// The Find texts of Players, Cases and Audit.
    pub(super) find: [String; 3],
    /// Actions done here whose undo window may still be open, newest first.
    pub(super) done: Vec<Applied>,
    /// The case unfolded on the Cases tab, and what was read of it.
    pub(super) open_case: Option<u32>,
    pub(super) detail: Option<CaseDetail>,
    /// A fixture's cases in detail (a recorded set takes no requests).
    pub(super) fixture_details: Vec<CaseDetail>,
    /// The case note being typed.
    pub(super) note_text: String,
    /// The audit chain's check run from this window.
    pub(super) check: Option<AuditCheck>,
    pub(super) pending: Vec<Pending>,
    /// The page is wide enough for the Find field to sit beside the tabs (set by the page each frame).
    pub wide: bool,
    /// The row the keys are on (set by the page each frame).
    pub at: Option<Id>,
    /// A line for the page's note, from an answer that came.
    pub said: Option<(Mark, String)>,
    /// The row the keys should go to now (a panel opened or closed).
    pub want: Option<Id>,
    /// The key file Make an operator key made last (the Add dialog's key way offers it).
    pub last_key_file: Option<String>,
}

impl State {
    pub fn new() -> State {
        State {
            store: Store::in_memory(vec![]),
            current: None,
            snap: None,
            servers_open: false,
            tab: 0,
            confirm: None,
            reset: false,
            ask: None,
            fixture_ms: None,
            loaded: false,
            panel: None,
            find: Default::default(),
            done: Vec::new(),
            open_case: None,
            detail: None,
            fixture_details: Vec::new(),
            note_text: String::new(),
            check: None,
            pending: Vec::new(),
            wide: true,
            at: None,
            said: None,
            want: None,
            last_key_file: None,
        }
    }

    /// Reads Studio's own saved list, once, when the page is first shown (a window that never opens it never reads it).
    pub fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.store = Store::standard();
        }
    }

    /// Keeps the list in this file instead (tests).
    pub fn set_file(&mut self, file: std::path::PathBuf) {
        self.loaded = true;
        self.store = Store::open(file);
    }

    /// Draws from a recorded fixture (`--live-fixture`): no server, no thread.
    pub fn load_fixture(&mut self, file: &Path) -> Result<(), String> {
        let f = ob_admin::fixture::Fixture::load(file)?;
        let snap = f.snapshot();
        self.fixture_ms = Some(f.recorded_ms);
        self.fixture_details = f.case_details.clone();
        self.reset_work();
        self.snap = Some(snap.clone());
        let old = self.current.take();
        self.end(old);
        self.current = Some(Current { live: Live::from_snapshot(snap), name: f.welcome.server_name.clone(), saved: None });
        self.servers_open = false;
        Ok(())
    }

    pub fn connected(&self) -> bool {
        self.current.is_some()
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snap.as_ref()
    }

    /// Ends a session on a thread of its own: stopping an ssh forward may wait for the child.
    fn end(&mut self, c: Option<Current>) {
        if let Some(c) = c {
            std::thread::spawn(move || drop(c));
        }
    }

    /// Takes the session's newest snapshot when it changed. True when the page must be drawn again.
    pub fn poll(&mut self) -> bool {
        let answered = self.poll_pending();
        let Some(c) = &self.current else { return answered };
        let seen = self.snap.as_ref().map_or(u64::MAX, |s| s.changes);
        if c.live.changed_since(seen) || self.snap.is_none() {
            self.snap = Some(c.live.snapshot());
            self.refresh_detail();
            return true;
        }
        answered
    }

    /// Connects to saved server `i`.
    pub fn connect(&mut self, i: usize) -> Option<(Mark, String)> {
        let s = self.store.servers.get(i)?.clone();
        match s.way() {
            Ok(w) => {
                self.begin(w, s.name, Some(i));
                None
            }
            Err(e) => Some((Mark::Warn, e)),
        }
    }

    fn begin(&mut self, w: ob_admin::Way, name: String, saved: Option<usize>) {
        let old = self.current.take();
        self.end(old);
        self.snap = None;
        self.fixture_ms = None;
        self.fixture_details.clear();
        self.reset_work();
        self.current = Some(Current { live: Live::start(w, CLIENT), name, saved });
        self.servers_open = false;
        self.tab = 0;
        self.reset = true;
    }

    /// Chip Connect of the first saved server (tests).
    #[cfg(test)]
    pub fn activate_chip_connect(&mut self) -> Option<(Mark, String)> {
        self.connect(0)
    }

    /// Connects to this machine's own socket, without saving it.
    pub fn connect_here(&mut self) {
        self.begin(ob_admin::Way::Socket(super::live_servers::default_socket()), words::t(words::LIVE_WAY_LOCAL).into(), None);
    }

    /// What belongs to one session ends with it.
    fn reset_work(&mut self) {
        self.panel = None;
        self.done.clear();
        self.open_case = None;
        self.detail = None;
        self.note_text.clear();
        self.check = None;
        self.pending.clear();
    }

    pub fn disconnect(&mut self) {
        let old = self.current.take();
        self.end(old);
        self.reset_work();
        self.snap = None;
        self.servers_open = false;
        self.reset = true;
    }

    /// The Add dialog's result: save the server, and connect to it when asked.
    pub fn add(&mut self, s: Server, connect: bool) -> Option<(Mark, String)> {
        let name = s.name.trim().to_string();
        if let Err(e) = self.store.add(s) {
            return Some((Mark::Error, words::live_not_saved(&e)));
        }
        if connect && let Some(i) = self.store.servers.iter().position(|x| x.name == name) {
            return self.connect(i).or(Some((Mark::Ok, words::live_connected_named(&name))));
        }
        Some((Mark::Ok, match self.store.file() {
            Some(f) => words::live_saved_at(&f.display().to_string()),
            None => name,
        }))
    }

    /// The Overview's "Last actions": indexes into the snapshot's lines of the newest [`LAST_ACTIONS`] that an operator
    /// did or cares about. The admin tool's own session rows and failed sign-ins stay in the Audit tab.
    pub(super) fn overview_actions(&self) -> Vec<usize> {
        let Some(s) = &self.snap else { return vec![] };
        (0..s.recent.len())
            .filter(|i| !matches!(s.recent[*i].act, AuditAct::SessionOpen | AuditAct::SessionClose | AuditAct::AuthFailed))
            .take(LAST_ACTIONS)
            .collect()
    }

    /// A session's name for the lists. A plain room has no name the admin view may show (its id is a hash of the join
    /// code's room part), so it reads "Room 1", "Room 2" by the order of the ids in the snapshot.
    pub(super) fn session_label(&self, id: &SessionId, name: &str) -> String {
        if let SessionId::Room(n) = id {
            let mut rooms: Vec<u32> = self
                .snap
                .iter()
                .flat_map(|s| s.sessions.iter())
                .filter_map(|r| if let SessionId::Room(n) = r.id { Some(n) } else { None })
                .collect();
            rooms.sort_unstable();
            rooms.dedup();
            if let Some(k) = rooms.iter().position(|x| x == n) {
                return format!("{} {}", words::t(words::LIVE_ROOM), k + 1);
            }
            return words::t(words::LIVE_ROOM).to_string();
        }
        words::live_session_name(id, name)
    }

    /// Whether the page shows the server (else the servers list).
    fn on_server(&self) -> bool {
        self.current.is_some() && !self.servers_open
    }

    pub fn lines(&self) -> Vec<Id> {
        if self.on_server() {
            let mut v = vec![Id::Header, Id::Tab];
            match (&self.snap, self.tab_now()) {
                (Some(s), Tab::Overview) => {
                    v.extend((0..s.sessions.len()).map(Id::Session));
                    v.extend(self.overview_actions().into_iter().map(Id::Action));
                }
                (Some(_), t) => v.extend(self.tab_body(t).0),
                _ => {}
            }
            v
        } else {
            let mut v = vec![Id::WayLocal, Id::WaySsh, Id::WayKey];
            v.extend((0..self.store.servers.len()).map(Id::Saved));
            v.push(Id::MakeKey);
            v
        }
    }

    pub fn chips(&self, id: Id) -> Vec<&'static str> {
        let t = words::t;
        match id {
            Id::Header => vec![t(words::LIVE_SERVERS)],
            Id::Tab => Tab::ALL.iter().map(|x| x.name()).chain(self.field_chip(id).map(|_| t(words::FIND))).collect(),
            Id::Session(_) | Id::MakeKey | Id::Find | Id::PanelReason | Id::CaseNote | Id::Case(_) => vec![],
            Id::Action(i) => if self.undo_left(i).is_some() { vec![t(words::UNDO)] } else { vec![] },
            Id::Done(_) | Id::Player(_) | Id::PanelWhy | Id::PanelFor | Id::PanelWhere | Id::PanelGo | Id::CaseAct | Id::Chain => {
                self.tab_chips(id)
            }
            Id::WayLocal => vec![t(words::LIVE_CONNECT), t(words::LIVE_ADD_SERVER)],
            Id::WaySsh | Id::WayKey => vec![t(words::LIVE_ADD_SERVER)],
            Id::Saved(i) => {
                let here = self.current.as_ref().is_some_and(|c| c.saved == Some(i));
                vec![if here { t(words::LIVE_DISCONNECT) } else { t(words::LIVE_CONNECT) }, t(words::REMOVE)]
            }
        }
    }

    /// The chips as drawn: the Undo chip counts down.
    pub fn chip_labels(&self, id: Id) -> Vec<String> {
        match id {
            Id::Action(i) => match self.undo_left(i) {
                Some(ms) => vec![words::live_undo_chip(ms)],
                None => vec![],
            },
            Id::Done(i) => match self.done_left(i) {
                Some(ms) => vec![words::live_undo_chip(ms)],
                None => vec![],
            },
            Id::Tab if self.field_chip(id).is_some() => {
                let mut v: Vec<String> = Tab::ALL.iter().map(|x| x.name().to_string()).collect();
                v.push(words::live_find_chip(&self.find[self.tab_find()]));
                v
            }
            Id::Player(_) | Id::PanelWhy | Id::PanelFor | Id::PanelWhere | Id::PanelGo | Id::CaseAct | Id::Chain => {
                self.tab_chip_labels(id)
            }
            _ => self.chips(id).into_iter().map(String::from).collect(),
        }
    }

    /// Milliseconds left of the undo window of action `i` of the Overview, when it has one open.
    pub(super) fn undo_left(&self, i: usize) -> Option<u64> {
        if !self.can_act() {
            return None;
        }
        let r = self.snap.as_ref()?.recent.get(i)?;
        let until = r.undo_until_ms?;
        (r.undone_by.is_none() && until > self.now_ms()).then(|| until - self.now_ms())
    }

    /// LB / RB: the next or previous tab. False when the page is not on a server.
    pub fn walk_tab(&mut self, d: i32) -> bool {
        if !self.on_server() {
            return false;
        }
        self.tab = (self.tab as i32 + d).clamp(0, Tab::ALL.len() as i32 - 1) as usize;
        true
    }

    pub fn chip_main(&self, id: Id, k: usize) -> bool {
        match id {
            Id::Tab => k == self.tab,
            Id::PanelWhy | Id::PanelFor | Id::PanelWhere => self.panel_choice(id) == k,
            // The action whose panel is open on this row is the chosen chip (keyboard focus is the lime ring).
            Id::Player(_) | Id::CaseAct => self.panel_kind_chip(id) == Some(k),
            _ => k == 0,
        }
    }

    pub fn default_chip(&self, id: Id) -> usize {
        match id {
            Id::Tab => self.tab,
            Id::PanelWhy | Id::PanelFor | Id::PanelWhere => self.panel_choice(id),
            _ => 0,
        }
    }

    /// Esc / B: the action panel closes first; then from the servers list back to the server. False when neither
    /// was open.
    pub fn back(&mut self) -> bool {
        self.confirm = None;
        if self.panel.is_some() {
            self.close_panel();
            return true;
        }
        if self.servers_open && self.current.is_some() {
            self.servers_open = false;
            self.reset = true;
            return true;
        }
        false
    }

    /// Enter / A on a row with chip `chip` chosen.
    pub fn activate(&mut self, id: Id, chip: usize) -> Act {
        let was = self.confirm.take();
        match id {
            Id::Header => {
                self.servers_open = true;
                self.reset = true;
            }
            Id::Tab if chip >= Tab::ALL.len() => return Act::Text(self.find[self.tab_find()].clone()),
            Id::Tab => {
                self.tab = chip;
                self.panel = None;
            }
            Id::Session(_) => {}
            Id::Action(i) => return Act::Note(self.undo_action(i)),
            Id::Find | Id::Done(_) | Id::Player(_) | Id::PanelWhy | Id::PanelReason | Id::PanelFor | Id::PanelWhere | Id::PanelGo
            | Id::Case(_) | Id::CaseNote | Id::CaseAct | Id::Chain => return self.activate_tab(id, chip),
            Id::WayLocal if chip == 0 => self.connect_here(),
            Id::WayLocal => self.ask = Some(Ask::AddServer(WayKind::Local)),
            Id::WaySsh => self.ask = Some(Ask::AddServer(WayKind::Ssh)),
            Id::WayKey => self.ask = Some(Ask::AddServer(WayKind::Key)),
            Id::MakeKey => return self.make_key(),
            Id::Saved(i) => {
                let here = self.current.as_ref().is_some_and(|c| c.saved == Some(i));
                if chip == 0 {
                    if here {
                        self.disconnect();
                    } else {
                        return Act::Note(self.connect(i));
                    }
                } else if was == Some(i) {
                    let name = self.store.servers.get(i).map(|s| s.name.clone()).unwrap_or_default();
                    if here {
                        self.disconnect();
                    }
                    let note = match self.store.remove(i) {
                        Ok(()) => (Mark::Ok, words::live_removed(&name)),
                        Err(e) => (Mark::Error, words::live_not_saved(&e)),
                    };
                    if let Some(c) = &mut self.current
                        && let Some(s) = c.saved
                        && s > i
                    {
                        c.saved = Some(s - 1);
                    }
                    return Act::Note(Some(note));
                } else {
                    self.confirm = Some(i);
                    let name = self.store.servers.get(i).map(|s| s.name.clone()).unwrap_or_default();
                    return Act::Note(Some((Mark::Warn, words::live_remove_again(&name))));
                }
            }
        }
        Act::Note(None)
    }

    pub(super) fn tab_now(&self) -> Tab {
        Tab::ALL[self.tab.min(Tab::ALL.len() - 1)]
    }

    pub(super) fn now_ms(&self) -> u64 {
        self.fixture_ms.unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
        })
    }

    fn link_mark(l: &Link) -> Mark {
        match l {
            Link::Connected => Mark::Ok,
            Link::Fixture => Mark::Info,
            Link::Connecting | Link::Reconnecting { .. } => Mark::Warn,
            Link::Stopped { .. } => Mark::Error,
        }
    }

    pub(super) fn actor_words(a: &ob_net_proto::admin::Actor) -> String {
        use ob_net_proto::admin::Actor;
        match a {
            Actor::Local { user, .. } => user.clone(),
            Actor::Key { note, key } if note.is_empty() => ob_admin::target::hex(key).chars().take(8).collect(),
            Actor::Key { note, .. } => note.clone(),
            Actor::Server => words::t(words::LIVE_THE_SERVER).to_lowercase(),
        }
    }

    pub(super) fn who(r: &AuditRow) -> String {
        match &r.target {
            None => String::new(),
            Some(t) => {
                let name = t.name.clone().unwrap_or_default();
                let fp = t.fp.clone().or_else(|| match t.who {
                    Target::Key(k) => Some(ob_admin::target::hex(&k).chars().take(19).collect()),
                    Target::Conn { .. } => None,
                });
                match (name.is_empty(), fp) {
                    (false, Some(fp)) => format!("{name} ({fp})"),
                    (false, None) => name,
                    (true, Some(fp)) => fp,
                    (true, None) => String::new(),
                }
            }
        }
    }

    pub(super) fn act_mark(a: AuditAct) -> Mark {
        match a {
            AuditAct::Ban => Mark::Warn,
            AuditAct::AuthFailed => Mark::Error,
            AuditAct::Unban | AuditAct::Unmute | AuditAct::Undo => Mark::Ok,
            _ => Mark::Info,
        }
    }

    /// What the page draws, top to bottom.
    pub fn items(&self) -> Vec<Item> {
        if self.on_server() { self.server_items() } else { self.servers_items() }
    }

    fn servers_items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![];
        if self.current.is_none() {
            v.push(Item::Bar { line: None, mark: Mark::Info, name: t(words::LIVE_NOT_CONNECTED).into(), value: String::new(), button: None });
            v.push(Item::Text { text: t(words::LIVE_INTRO).into(), dim: true, mark: None });
        }
        v.push(Item::Head(t(words::LIVE_WAYS).into()));
        for (id, name, what) in [
            (Id::WayLocal, words::LIVE_WAY_LOCAL, words::LIVE_WAY_LOCAL_WHAT),
            (Id::WaySsh, words::LIVE_WAY_SSH, words::LIVE_WAY_SSH_WHAT),
            (Id::WayKey, words::LIVE_WAY_KEY, words::LIVE_WAY_KEY_WHAT),
        ] {
            v.push(Item::Row { line: Some(Line::Live(id)), mark: Mark::Info, name: t(name).into(), value: String::new(), tag: None });
            v.push(Item::Text { text: t(what).into(), dim: true, mark: None });
            v.push(Item::Chips(Line::Live(id)));
        }
        v.push(Item::Head(t(words::LIVE_YOUR_SERVERS).into()));
        if self.store.servers.is_empty() {
            v.push(Item::Text { text: t(words::LIVE_NO_SERVERS).into(), dim: true, mark: None });
        }
        for (i, s) in self.store.servers.iter().enumerate() {
            let here = self.current.as_ref().is_some_and(|c| c.saved == Some(i));
            let mark = if here { self.snap.as_ref().map_or(Mark::Warn, |s| Self::link_mark(&s.link)) } else { Mark::Info };
            v.push(Item::Row { line: Some(Line::Live(Id::Saved(i))), mark, name: s.name.clone(), value: s.way_words(), tag: None });
            v.push(Item::Chips(Line::Live(Id::Saved(i))));
        }
        v.push(Item::Row {
            line: Some(Line::Live(Id::MakeKey)),
            mark: Mark::Info,
            name: t(words::LIVE_MAKE_KEY).into(),
            value: t(words::LIVE_MAKE_KEY_WHAT).into(),
            tag: None,
        });
        v.push(Item::Text { text: t(words::LIVE_GUIDE).into(), dim: true, mark: None });
        v
    }

    fn server_items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![];
        let (name, snap) = (self.current.as_ref().map_or("", |c| c.name.as_str()), self.snap.as_ref());
        let link = snap.map_or(Link::Connecting, |s| s.link.clone());
        let way = snap.map_or_else(String::new, |s| s.way.clone());
        let role = snap.and_then(|s| s.welcome.as_ref()).map(|w| w.role);
        let role = match role {
            Some(Role::Watch) => Role::Watch.word(),
            Some(Role::Moderate) => Role::Moderate.word(),
            Some(Role::Owner) => Role::Owner.word(),
            None => "",
        };
        let server = snap.and_then(|s| s.welcome.as_ref()).map(|w| w.server_name.clone()).filter(|n| !n.is_empty());
        v.push(Item::Bar {
            line: Some(Line::Live(Id::Header)),
            mark: Self::link_mark(&link),
            name: server.unwrap_or_else(|| name.to_string()),
            value: if role.is_empty() { way } else { words::live_header(&way, role) },
            button: Some(t(words::LIVE_SERVERS).into()),
        });
        match &link {
            Link::Connecting => v.push(Item::Text { text: t(words::LIVE_CONNECTING).into(), dim: false, mark: Some(Mark::Warn) }),
            Link::Reconnecting { why, attempt } => {
                v.push(Item::Text { text: words::live_reconnecting(why, *attempt), dim: false, mark: Some(Mark::Warn) })
            }
            Link::Stopped { why } => v.push(Item::Text { text: words::live_stopped(why), dim: false, mark: Some(Mark::Error) }),
            Link::Fixture => v.push(Item::Text { text: t(words::LIVE_FIXTURE).into(), dim: true, mark: Some(Mark::Info) }),
            // The status line keeps its row when there is nothing to say, so the tabs below do not move (and the clicks
            // aimed at them do not miss) when the link comes up or drops.
            Link::Connected => v.push(Item::Text { text: " ".into(), dim: true, mark: None }),
        }
        v.push(Item::Chips(Line::Live(Id::Tab)));
        let Some(s) = snap else { return v };
        if self.tab_now() != Tab::Overview {
            v.extend(self.tab_body(self.tab_now()).1);
            return v;
        }
        match &s.health {
            None => v.push(Item::Text { text: t(words::LIVE_WAITING).into(), dim: true, mark: None }),
            Some(h) => {
                let warn = h.warnings.len();
                v.push(Item::Tiles(vec![
                    (t(words::LIVE_TILE_PLAYERS).into(), words::live_tile_players(h.players, h.max_players), None),
                    (t(words::LIVE_TILE_ROOMS).into(), words::live_tile_rooms(h.rooms, h.games), None),
                    (t(words::WORLD_2).into(), words::live_tile_world(h.world_players, h.world_instances), None),
                    (t(words::LIVE_TILE_TRAFFIC).into(), words::live_tile_traffic(h.bytes_in_per_s, h.bytes_out_per_s), None),
                    (t(words::LIVE_TILE_TICK).into(), words::live_tile_tick(h.hub_tick_us_p99), None),
                    (t(words::LIVE_TILE_WARNINGS).into(), warn.to_string(), Some(if warn == 0 { Mark::Ok } else { Mark::Warn })),
                ]));
                for w in &h.warnings {
                    use ob_net_proto::admin::HealthWarning as W;
                    let c = match w {
                        W::TickOverBudget => words::LIVE_WARN_TICK,
                        W::QueueNearFull => words::LIVE_WARN_QUEUE,
                        W::StoreWriteFailing => words::LIVE_WARN_STORE,
                        W::BanFileUnreadable => words::LIVE_WARN_BANS,
                        W::ReportSinkDropping => words::LIVE_WARN_SINK,
                        W::AdminKeysUnreadable => words::LIVE_WARN_KEYS,
                        W::AuditWriteFailing => words::LIVE_WARN_AUDIT,
                        W::StateWriteFailing => words::LIVE_WARN_STATE,
                    };
                    v.push(Item::Text { text: t(c).into(), dim: false, mark: Some(Mark::Warn) });
                }
            }
        }
        v.push(Item::Head(t(words::LIVE_SESSIONS).into()));
        if s.sessions.is_empty() {
            v.push(Item::Text { text: t(words::LIVE_NO_SESSIONS).into(), dim: true, mark: None });
        }
        for (i, r) in s.sessions.iter().enumerate() {
            let st = match r.state {
                SessionState::Lobby => 0,
                SessionState::Countdown => 1,
                SessionState::Racing => 2,
                SessionState::Results => 3,
                SessionState::Roaming => 4,
            };
            let mark = if matches!(r.state, SessionState::Racing | SessionState::Roaming) { Mark::Ok } else { Mark::Info };
            v.push(Item::Row {
                line: Some(Line::Live(Id::Session(i))),
                mark,
                name: self.session_label(&r.id, &r.name),
                value: words::live_session_value(r.players, r.capacity, st, r.mode, r.track, r.age_s),
                tag: None,
            });
        }
        v.push(Item::Head(t(words::LIVE_LAST_ACTIONS).into()));
        if self.overview_actions().is_empty() {
            v.push(Item::Text { text: t(words::LIVE_NO_ACTIONS).into(), dim: true, mark: None });
        }
        let now = self.now_ms();
        for i in self.overview_actions() {
            v.extend(self.action_items(i, &s.recent[i], now).1);
        }
        v
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

/// A server for the list, from what the dialog holds.
pub fn server(name: &str, how: How) -> Server {
    Server { name: name.trim().to_string(), how }
}

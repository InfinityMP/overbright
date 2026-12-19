//! The strips, dialogs and steps of Infinity's menus, built as the time trials' (the Quick Race strip and the game's
//! dialog), so pad, keyboard and mouse work as in the rest of the menus.
use super::config::Config;
use super::start::{self, Local};
use super::{InLobby, Infinity, Page, Row};
use crate::online_net::Link;
use crate::*;
use ob_infinity::beholder::Hosted;
use ob_infinity::service::{self, Playing, Service, Snapshot, Status};
use ob_infinity::token::{audience, server_of};
use std::time::{Duration, Instant};

/// How often the lobby's state is looked at for the list and the friends.
const TELL_EVERY: Duration = Duration::from_millis(500);

/// The lobby as the home strip shows it.
pub(super) struct LobbyView {
    pub(super) players: usize,
    /// The most the host lets in.
    pub(super) capacity: usize,
    /// The whole code, when this game hosts.
    pub(super) code: Option<String>,
    pub(super) public: bool,
    /// The Game Room can be gone to from here.
    pub(super) room: bool,
}

/// The entries of `page`. `refreshing`: the list was asked for and has not come.
pub(super) fn rows(
    page: Page,
    n: &Snapshot,
    lobby: Option<&LobbyView>,
    refreshing: bool,
    version: &str,
) -> Vec<(String, Row)> {
    match page {
        Page::Home => home_rows(n, lobby),
        Page::Lobbies if refreshing => vec![("Looking for lobbies...".into(), Row::Nothing)],
        Page::Lobbies => lobby_rows(n, version),
        Page::Friends => friend_rows(n, lobby),
        Page::Record => record_rows(n),
        Page::Invitations if n.invites.is_empty() => vec![("No invitations".into(), Row::Nothing)],
        Page::Invitations => n
            .invites
            .iter()
            .map(|i| {
                (format!("{} invites you\tJoin", i.from), Row::Take { from: i.from.clone(), code: i.code.clone() })
            })
            .collect(),
    }
}

fn home_rows(n: &Snapshot, lobby: Option<&LobbyView>) -> Vec<(String, Row)> {
    let mut v = Vec::new();
    if let Some(l) = lobby {
        let text = match &l.code {
            Some(c) => format!("Your lobby: {}/{} players, code {c}", l.players, l.capacity),
            None => format!("In a lobby: {}/{} players", l.players, l.capacity),
        };
        if l.room {
            v.push((text, Row::Room));
            v.push(("Free roam together".into(), Row::Drive));
        } else {
            v.push((text, Row::Drive));
        }
    }
    match &n.status {
        Status::Online => {
            if lobby.is_none() {
                v.push(("Find a lobby".into(), Row::Go(Page::Lobbies)));
                v.push(("Create a public lobby".into(), Row::Create { public: true }));
                v.push(("Create a friends lobby".into(), Row::Create { public: false }));
            }
            let online = n.friends.iter().filter(|f| f.online).count();
            let asks = if n.requests.is_empty() { String::new() } else { format!(", {} new", n.requests.len()) };
            v.push((format!("Friends: {online} online{asks}"), Row::Go(Page::Friends)));
            v.push((format!("Invitations: {}", n.invites.len()), Row::Go(Page::Invitations)));
            if n.records {
                v.push(("Your record".into(), Row::Go(Page::Record)));
            }
        }
        Status::Connecting => v.push(("Connecting to Infinity...".into(), Row::Nothing)),
        Status::SignedOut => v.push(("Not signed in: use the Infinity Launcher".into(), Row::Nothing)),
        Status::Problem(why) => v.push((why.clone(), Row::Nothing)),
    }
    if let Some(l) = lobby {
        if l.public
            && let Some(Err(why)) = &n.listed
        {
            v.push((format!("Not on the public list: {why}"), Row::Nothing));
        }
        v.push(("Leave the lobby".into(), Row::Leave));
    }
    v
}

fn record_rows(n: &Snapshot) -> Vec<(String, Row)> {
    let s = match &n.stats {
        None => return vec![("Reading your record...".into(), Row::Nothing)],
        Some(Err(why)) => return vec![(why.clone(), Row::Go(Page::Record))],
        Some(Ok(s)) => s,
    };
    let mut v: Vec<String> = Vec::new();
    v.push(match s.month_place {
        Some(p) => format!("Place {p} this month\t{} pts", s.month_points),
        None => "No points yet this month".into(),
    });
    let named = [
        ("circuit", "Circuit"),
        ("sprint", "Sprint"),
        ("drag", "Drag"),
        ("drift", "Drift"),
        ("streetx", "Street X"),
        ("url", "URL"),
    ];
    for m in &s.online {
        let name = named.iter().find(|x| x.0 == m.mode).map_or("Other", |x| x.1);
        let mut text = format!("{name}: {} won, {} lost", m.wins, m.losses);
        if m.disconnects > 0 {
            text += &format!(", {} left early", m.disconnects);
        }
        v.push(text + "\tOnline");
    }
    v.push(format!("{} races, {} laps, {:.0} km\tAll", s.races, s.laps, s.distance / 1000.0));
    v.into_iter().map(|t| (t, Row::Nothing)).collect()
}

fn lobby_rows(n: &Snapshot, version: &str) -> Vec<(String, Row)> {
    let mut v = Vec::new();
    for l in &n.lobbies {
        let other = l.version != version;
        let said = if other {
            format!(" (version {})", l.version)
        } else if l.racing {
            " (racing)".into()
        } else {
            String::new()
        };
        let row = if other || l.players >= l.capacity {
            Row::Nothing
        } else {
            Row::Join { code: l.code.clone(), public: true }
        };
        v.push((format!("{}{said}\t{}/{}", l.name, l.players, l.capacity), row));
    }
    match &n.lobbies_error {
        Some(why) => v.push((format!("{why} Try again"), Row::Refresh)),
        None if n.lobbies.is_empty() => {
            v.push(("No lobbies are open: look again".into(), Row::Refresh));
            v.push(("Create a public lobby".into(), Row::Create { public: true }));
        }
        None => v.push(("Look again".into(), Row::Refresh)),
    }
    v
}

fn friend_rows(n: &Snapshot, lobby: Option<&LobbyView>) -> Vec<(String, Row)> {
    let mut v: Vec<(String, Row)> =
        n.requests.iter().map(|r| (format!("{r} asks to be your friend\tAccept"), Row::Accept(r.clone()))).collect();
    let hosting = lobby.is_some_and(|l| l.code.is_some() && l.players < l.capacity);
    let mut friends: Vec<_> = n.friends.iter().collect();
    friends.sort_by_key(|f| (f.lobby.is_none(), !f.online));
    for f in friends {
        let doing = f.playing.as_ref().map_or_else(|| "online".to_string(), |g| format!("playing {g}"));
        v.push(match &f.lobby {
            Some(code) if lobby.is_none() => {
                (format!("{} has a lobby\tJoin", f.name), Row::Join { code: code.clone(), public: false })
            }
            _ if f.online && hosting => (format!("{}, {doing}\tInvite", f.name), Row::Invite(f.name.clone())),
            _ if f.online => (format!("{}, {doing}", f.name), Row::Nothing),
            _ => (format!("{}, offline", f.name), Row::Nothing),
        });
    }
    if v.is_empty() {
        v.push(("No friends yet: add them in the Infinity Launcher".into(), Row::Nothing));
    }
    v
}

/// The rows as a list's two columns.
fn cells(rows: &[(String, Row)]) -> Vec<[String; 2]> {
    let two = |t: &String| t.split_once('\t').map_or_else(|| [t.clone(), String::new()], |(a, b)| [a.into(), b.into()]);
    rows.iter().map(|r| two(&r.0)).collect()
}

/// Where the entry chosen among `old` is among `new`: by its deed, else by its place.
fn kept(old: &[(String, Row)], new: &[(String, Row)], selected: usize) -> usize {
    let was = old.get(selected).map(|r| &r.1).filter(|r| **r != Row::Nothing);
    was.and_then(|w| new.iter().position(|r| r.1 == *w)).unwrap_or(selected)
}

impl Game {
    /// Infinity from the environment: nothing at all without it.
    pub(crate) fn infinity_start(&mut self) {
        let Some(cfg) = Config::from_env() else { return };
        let ask = service::Config {
            identity: cfg.identity.clone(),
            beholder: cfg.beholder.clone(),
            version: ob_core::build_info::VERSION.into(),
            records: cfg.records.clone(),
            records_file: Some(cfg.home.join("records.json")),
        };
        let service = Service::start(&ask).map_err(|e| log::error!("infinity: {e}")).ok();
        let mut i = Infinity::new(cfg, service);
        if i.service.is_none() {
            i.seen.status = Status::Problem("Infinity could not start: see the log".into());
        }
        i.join = super::config::join().map(super::join::Join::Asked);
        self.infinity = Some(i);
    }

    /// The run is ending: the lobby is left (a host hands it over), the list and the friends are told.
    pub(crate) fn infinity_end(&mut self) {
        self.infinity_left();
        let Some(i) = self.infinity.take() else { return };
        if i.lobby.is_some()
            && let Some(net) = self.online_play.net.take()
        {
            net.close();
        }
    }

    fn infinity_lobby_view(&self) -> Option<LobbyView> {
        let l = self.infinity.as_ref()?.lobby.filter(|l| !l.joining)?;
        let net = self.online_play.net.as_ref()?;
        Some(LobbyView {
            players: net.player_count(),
            capacity: net.room_size(),
            code: net.room_code(),
            public: l.public,
            room: self.infinity_room_near(),
        })
    }

    fn infinity_rows(&self) -> Vec<(String, Row)> {
        let Some(i) = self.infinity.as_ref() else { return Vec::new() };
        let lobby = self.infinity_lobby_view();
        rows(i.page, &i.seen, lobby.as_ref(), i.asked_list.is_some(), ob_core::build_info::VERSION)
    }

    /// The strip of the entries made last.
    pub(crate) fn infinity_menu(&self) -> Mode {
        let Some(i) = self.infinity.as_ref() else { return self.icon_menu(MenuKind::Main) };
        if i.page != Page::Home {
            return self.infinity_list(i);
        }
        let texts: Vec<String> = i.rows.iter().map(|r| r.0.clone()).collect();
        let (options, extra) = screens::trial_strip(&texts, screens::TRIAL_ICON, Action::InfinityRow);
        let title = i.seen.name.as_ref().map_or_else(|| "Infinity".into(), |name| format!("Infinity: {name}"));
        let mut m = IconMenu::new(MenuKind::Infinity.package(), Some(&title), options, self.now());
        m.extra = extra;
        Mode::Menu(Menu::Icons(m, MenuKind::Infinity))
    }

    /// The other pages, in the LAN screen's list.
    fn infinity_list(&self, i: &Infinity) -> Mode {
        let (heading, left, side) = match i.page {
            Page::Lobbies => ("Public lobbies", "NAME", "Racers"),
            Page::Friends => ("Friends", "NAME", ""),
            Page::Invitations => ("Invitations", "NAME", ""),
            _ => ("Your record", "", ""),
        };
        let mut l = screens::ServerList {
            title: "Infinity".into(),
            heading: heading.into(),
            columns: [left.into(), side.into()],
            rows: Vec::new(),
            selected: 0,
            top: 0,
            opened: self.now(),
        };
        l.fill(cells(&i.rows), 0);
        Mode::Menu(Menu::InfinityList(l))
    }

    /// A key on the list.
    pub(crate) fn infinity_list_key(&mut self, key: Key) -> Result<()> {
        let Mode::Menu(Menu::InfinityList(l)) = &mut self.mode else { return Ok(()) };
        match l.key(key) {
            Some(screens::ListKey::Pick(n)) => self.infinity_action(Action::InfinityRow(n)).map(|_| ())?,
            Some(screens::ListKey::Back) => self.mode = self.infinity_back(),
            None => {}
        }
        Ok(())
    }

    /// `page`, its entries made anew.
    pub(crate) fn infinity_page(&mut self, page: Page) -> Mode {
        if let Some(i) = self.infinity.as_mut() {
            i.page = page;
        }
        let rows = self.infinity_rows();
        if let Some(i) = self.infinity.as_mut() {
            i.rows = rows;
        }
        self.infinity_menu()
    }

    /// Back on a strip.
    pub(crate) fn infinity_back(&mut self) -> Mode {
        let (page, in_city) = self.infinity.as_ref().map_or((Page::Home, false), |i| (i.page, i.in_city));
        match page {
            Page::Home if in_city => self.icon_menu(MenuKind::ExplorePause),
            Page::Home => self.icon_menu(MenuKind::Main),
            _ => self.infinity_page(Page::Home),
        }
    }

    /// A one-button dialog whose button leads to `next`.
    pub(crate) fn infinity_dialog(&self, text: &str, next: Mode) -> Mode {
        let ok = self.label(0x0639, "OK");
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, text), text, &[&ok], self.now());
        dialog_over(Mode::Menu(Menu::Dialog(d, vec![next])), true, None)
    }

    /// Infinity's entries and the main menu's Online: true when `action` was one of them.
    pub(crate) fn infinity_action(&mut self, action: Action) -> Result<bool> {
        if self.infinity.is_none() {
            return Ok(false);
        }
        match action {
            Action::Online | Action::Infinity => {
                let in_city = action == Action::Infinity;
                if let Some(i) = self.infinity.as_mut() {
                    i.in_city = in_city;
                }
                self.mode = self.infinity_page(Page::Home);
            }
            Action::InfinityRow(n) => {
                let row = self.infinity.as_ref().and_then(|i| i.rows.get(n)).map(|r| r.1.clone());
                self.infinity_do(row.unwrap_or(Row::Nothing))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn infinity_do(&mut self, row: Row) -> Result<()> {
        match row {
            Row::Nothing => {}
            Row::Go(Page::Lobbies) | Row::Refresh => {
                if let Some(i) = self.infinity.as_mut() {
                    i.asked_list = i.service.as_ref().map(|s| {
                        s.refresh_lobbies();
                        i.seen.lobbies_at
                    });
                }
                self.mode = self.infinity_page(Page::Lobbies);
            }
            Row::Go(page) => {
                if let (Page::Record, Some(s)) = (page, self.infinity.as_ref().and_then(|i| i.service.as_ref())) {
                    s.refresh_stats();
                }
                self.mode = self.infinity_page(page);
            }
            Row::Create { public } => self.infinity_enter(None, public),
            Row::Join { code, public } => self.infinity_enter(Some(code), public),
            Row::Take { from, code } => {
                if let Some(s) = self.infinity.as_ref().and_then(|i| i.service.as_ref()) {
                    s.drop_invite(&from);
                }
                self.infinity_enter(Some(code), false);
            }
            Row::Invite(to) => {
                let code = self.infinity_lobby_view().and_then(|l| l.code);
                if let (Some(s), Some(code)) = (self.infinity.as_ref().and_then(|i| i.service.as_ref()), code) {
                    s.invite(&to, &code);
                }
            }
            Row::Accept(name) => {
                if let Some(s) = self.infinity.as_ref().and_then(|i| i.service.as_ref()) {
                    s.accept_friend(&name);
                }
            }
            Row::Room if self.infinity.as_ref().is_some_and(|i| i.in_city) => self.infinity_room_from_city()?,
            Row::Room => self.infinity_room(),
            Row::Drive => self.infinity_drive()?,
            Row::Leave => {
                self.infinity_leave();
                self.mode = self.infinity_page(Page::Home);
            }
        }
        Ok(())
    }

    /// Free roam in the lobby: where the player is, or Free Run's car select.
    fn infinity_drive(&mut self) -> Result<()> {
        if self.infinity.as_ref().is_some_and(|i| i.in_city) {
            return self.back_to_city();
        }
        self.online_lobby_exit();
        self.clear_saved_race();
        self.mode = self.quick_car_select(None);
        Ok(())
    }

    /// Makes a lobby, or joins the one with `code`, leaving the one this game is in.
    pub(super) fn infinity_enter(&mut self, code: Option<String>, public: bool) {
        self.infinity_leave();
        let local = Local {
            car: self.local_car_index().unwrap_or(0),
            names: self.game_data.car_types.iter().map(|t| t.name.clone()).collect(),
            tracks: self.online_track_table(),
        };
        let text = if code.is_some() { "Joining the lobby..." } else { "Creating your lobby..." };
        let begun = self
            .infinity
            .as_ref()
            .and_then(|i| Some((i.cfg.clone(), i.service.as_ref()?.papers())))
            .ok_or_else(|| "Infinity is not running: see the log.".to_string())
            .and_then(|(cfg, papers)| start::begin(cfg, papers, local, code, public));
        let back = self.infinity_page(Page::Home);
        match begun {
            Ok(s) => {
                self.mode = self.trial_wait(text, back);
                if let Some(i) = self.infinity.as_mut() {
                    i.starting = Some(s);
                }
            }
            Err(e) => self.mode = self.infinity_dialog(&e, back),
        }
    }

    /// Out of the lobby (or the one being entered).
    pub(super) fn infinity_leave(&mut self) {
        self.infinity_left();
        if let Some(i) = self.infinity.as_mut() {
            i.starting = None;
            i.lobby = None;
            i.told = None;
            i.staged = None;
            if let Some(s) = &i.service {
                s.set_hosted(None);
                s.set_playing(None);
            }
        }
        self.online_net_leave();
    }

    /// Once per update tick, and nothing at all with Infinity off.
    pub(crate) fn infinity_after_tick(&mut self) {
        if self.infinity.is_none() {
            return;
        }
        self.infinity_listen();
        self.infinity_join();
        self.infinity_entering();
        self.infinity_hosting();
        self.infinity_staying();
        self.infinity_tell();
        self.infinity_redraw();
    }

    /// The service's news.
    fn infinity_listen(&mut self) {
        // An entry on its way (FORWARD playing) is an index into the rows: nothing moves under it.
        let on_page = match &self.mode {
            Mode::Menu(Menu::Icons(m, MenuKind::Infinity)) if m.forward.is_some() => return,
            Mode::Menu(Menu::Icons(_, k)) => *k == MenuKind::Infinity,
            Mode::Menu(Menu::InfinityList(_)) => true,
            _ => false,
        };
        let Some(i) = self.infinity.as_mut() else { return };
        let Some(s) = &i.service else { return };
        let revision = s.revision();
        if revision != i.revision {
            i.revision = revision;
            i.seen = s.snapshot();
            if i.asked_list.is_some_and(|at| i.seen.lobbies_at > at) {
                i.asked_list = None;
            }
        }
        let notices = s.take_notices();
        if notices.is_empty() {
            return;
        }
        let text = notices.join("\n");
        if on_page {
            let under = std::mem::replace(&mut self.mode, Mode::Explore);
            self.mode = self.infinity_dialog(&text, under);
        } else {
            self.online_play.note(text);
        }
    }

    /// The lobby being made or joined, up to the drive or the reason why not.
    fn infinity_entering(&mut self) {
        let waiting = matches!(self.mode, Mode::Menu(Menu::Dialog(..)));
        let Some(i) = self.infinity.as_mut() else { return };
        if let Some(s) = &i.starting {
            if !waiting {
                // Cancelled: the thread closes what it opened.
                i.starting = None;
                return;
            }
            let done = match s.rx.try_recv() {
                Ok(d) => d,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("The lobby could not be started: see the log.".into()),
            };
            let public = s.public;
            i.starting = None;
            match done {
                Ok((net, rx)) => {
                    i.lobby = Some(InLobby { public, joining: true });
                    self.online_net_take(net, rx);
                }
                Err(why) => self.infinity_refused(&why),
            }
            return;
        }
        let Some(lobby) = i.lobby else { return };
        let link = self.online_play.net.as_ref().map_or(Link::Closed("the lobby is over".into()), |n| n.link.clone());
        match link {
            Link::Connecting | Link::Online if lobby.joining && !waiting => self.infinity_leave(),
            Link::Online if lobby.joining => {
                if let Some(i) = self.infinity.as_mut() {
                    i.lobby = Some(InLobby { joining: false, ..lobby });
                }
                // Entered from free roam, the player drives on; from the menus the Game Room opens.
                if !self.infinity.as_ref().is_some_and(|i| i.in_city) {
                    self.infinity_room();
                } else if let Err(e) = self.infinity_drive() {
                    log::error!("infinity: free roam: {e:#}");
                }
            }
            Link::Connecting | Link::Online => {}
            Link::Closed(why) if lobby.joining => {
                self.infinity_leave();
                if waiting {
                    self.infinity_refused(&why);
                }
            }
            Link::Closed(why) => {
                log::warn!("infinity: the lobby is over: {why}");
                self.infinity_closed(&why);
            }
        }
    }

    fn infinity_refused(&mut self, why: &str) {
        log::warn!("infinity: {why}");
        let back = self.infinity_page(Page::Home);
        self.mode = self.infinity_dialog(&ob_net::status::plain_reason(why), back);
    }

    /// Keeps the public list and the friends told of the lobby.
    fn infinity_tell(&mut self) {
        let Some(i) = self.infinity.as_mut() else { return };
        if i.told.is_some_and(|t| t.elapsed() < TELL_EVERY) {
            return;
        }
        let (Some(lobby), Some(net), Some(s)) = (i.lobby.filter(|l| !l.joining), &self.online_play.net, &i.service)
        else {
            return;
        };
        i.told = Some(Instant::now());
        let players = net.player_count().max(1);
        // Told of only while the code leads here: a lobby on the list that cannot be found is worse than none.
        let reachable = net.registered();
        let code = net.room_code();
        let capacity = net.room_size();
        s.set_playing(match &code {
            Some(c) => Some(Playing { server: server_of(c), joinable: reachable && players < capacity }),
            None => net.room_part().map(|r| Playing { server: audience(&r), joinable: false }),
        });
        let host = i.seen.name.clone().unwrap_or_else(|| "Infinity".into());
        s.set_hosted(code.filter(|_| lobby.public && reachable).map(|code| Hosted {
            name: format!("{host}'s lobby"),
            players: players as u32,
            capacity: capacity as u32,
            code,
            racing: net.racing(),
            addresses: net.host_addresses(),
        }));
    }

    /// The strip on screen follows the news: same place, new words.
    fn infinity_redraw(&mut self) {
        match &self.mode {
            Mode::Menu(Menu::Icons(m, MenuKind::Infinity)) if m.forward.is_none() => {}
            Mode::Menu(Menu::InfinityList(_)) => {}
            _ => return,
        }
        let rows = self.infinity_rows();
        let Some(i) = self.infinity.as_mut().filter(|i| i.rows != rows) else { return };
        let old = std::mem::replace(&mut i.rows, rows);
        if let Mode::Menu(Menu::InfinityList(l)) = &mut self.mode {
            l.fill(cells(&i.rows), kept(&old, &i.rows, l.selected));
            return;
        }
        let Mode::Menu(Menu::Icons(fresh, _)) = self.infinity_menu() else { return };
        let (Some(i), Mode::Menu(Menu::Icons(m, _))) = (self.infinity.as_ref(), &mut self.mode) else { return };
        let at = kept(&old, &i.rows, m.selected).min(fresh.options.len().saturating_sub(1));
        m.options = fresh.options;
        m.extra = fresh.extra;
        m.title = fresh.title;
        if at != m.selected {
            m.select_now(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_infinity::beholder::Lobby;
    use ob_infinity::service::{Friend, Invite};

    const CODE: &str = "R7KQ-2XMB-T4A";

    fn online() -> Snapshot {
        let friend = |name: &str, online: bool, lobby: Option<&str>| Friend {
            name: name.into(),
            online,
            playing: None,
            lobby: lobby.map(Into::into),
        };
        let lobby = |name: &str, players: u32, version: &str| Lobby {
            name: name.into(),
            players,
            capacity: 8,
            code: CODE.into(),
            racing: false,
            version: version.into(),
        };
        Snapshot {
            status: Status::Online,
            friends: vec![friend("Off", false, None), friend("On", true, None), friend("Host", true, Some(CODE))],
            requests: vec!["New".into()],
            invites: vec![Invite { from: "Host".into(), code: CODE.into(), until: Instant::now() }],
            lobbies: vec![lobby("A", 1, "1"), lobby("Full", 8, "1"), lobby("Old", 1, "0")],
            ..Snapshot::default()
        }
    }

    fn deeds(page: Page, n: &Snapshot, l: Option<&LobbyView>) -> Vec<Row> {
        rows(page, n, l, false, "1").into_iter().map(|r| r.1).collect()
    }

    #[test]
    fn home_offers_what_can_be_done() {
        let n = online();
        let d = deeds(Page::Home, &n, None);
        assert!(
            d.contains(&Row::Create { public: true })
                && d.contains(&Row::Go(Page::Lobbies))
                && !d.contains(&Row::Leave)
        );
        let l = LobbyView { players: 2, capacity: 8, code: Some(CODE.into()), public: true, room: true };
        let d = deeds(Page::Home, &n, Some(&l));
        assert!(d[..2] == [Row::Room, Row::Drive] && d.last() == Some(&Row::Leave) && !d.contains(&Row::Create { public: true }));
        // Signed out there is nothing to do but to leave a lobby.
        let out = Snapshot { status: Status::SignedOut, ..Snapshot::default() };
        assert_eq!(deeds(Page::Home, &out, None), [Row::Nothing]);
        assert_eq!(deeds(Page::Home, &out, Some(&l)), [Row::Room, Row::Drive, Row::Nothing, Row::Leave]);
        let career = LobbyView { room: false, ..l };
        assert_eq!(deeds(Page::Home, &out, Some(&career)), [Row::Drive, Row::Nothing, Row::Leave]);
    }

    #[test]
    fn only_lobbies_that_can_be_joined_are() {
        let join = Row::Join { code: CODE.into(), public: true };
        assert_eq!(deeds(Page::Lobbies, &online(), None), [join, Row::Nothing, Row::Nothing, Row::Refresh]);
        assert_eq!(rows(Page::Lobbies, &online(), None, true, "1").len(), 1, "asked for");
        let none = Snapshot { status: Status::Online, ..Snapshot::default() };
        assert_eq!(deeds(Page::Lobbies, &none, None), [Row::Refresh, Row::Create { public: true }]);
    }

    #[test]
    fn friends_are_joined_or_invited() {
        let n = online();
        let join = Row::Join { code: CODE.into(), public: false };
        assert_eq!(deeds(Page::Friends, &n, None), [Row::Accept("New".into()), join, Row::Nothing, Row::Nothing]);
        let host = LobbyView { players: 2, capacity: 4, code: Some(CODE.into()), public: false, room: true };
        let d = deeds(Page::Friends, &n, Some(&host));
        assert_eq!(d[1..], [Row::Invite("Host".into()), Row::Invite("On".into()), Row::Nothing]);
        // A guest does not hold the code to give; a full lobby has no place.
        let guest = LobbyView { code: None, ..host };
        let full = LobbyView { players: 4, capacity: 4, code: Some(CODE.into()), public: false, room: true };
        for l in [guest, full] {
            assert!(!deeds(Page::Friends, &n, Some(&l)).iter().any(|r| matches!(r, Row::Invite(_))));
        }
        assert_eq!(deeds(Page::Invitations, &n, None), [Row::Take { from: "Host".into(), code: CODE.into() }]);
    }
}

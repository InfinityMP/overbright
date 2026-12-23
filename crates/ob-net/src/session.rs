//! One online session at a time, whichever entry started it (#745).
//!
//! A player can start a game from the launcher's Online page (Play) or from the game's own LAN tab. Both entries do
//! the same two things, here:
//!
//! 1. [`Settings`] are what the player chose once (the Online page's switch, name, meeting server, relay, router
//!    mapping and address); [`Settings::to_env`] turns them, with an optional [`Room`] (host, or join this code), into
//!    the variables the game's online code reads. The launcher builds them from its page and starts the game with
//!    them; the game's LAN tab builds them from the settings it was started with and feeds the same variables to the
//!    same parser. [`Settings::from_vars`] reads them back (`None` unless Online is on).
//! 2. The **session file** ([`SessionFile`]) says which entry holds the one session: whoever starts a session
//!    [`claims`](SessionFile::claim) it first and a second start is refused with [`Busy`] naming the holder, so two
//!    lobbies never run at once and each entry can show the other's. A launcher claims for the game it is about to
//!    start (`pending`); that game [`adopts`](SessionFile::adopt) the claim when it starts. The holder refreshes a
//!    heartbeat; a claim that stopped beating (a crash) is stale and can be taken over.
//!
//! Nothing here opens a socket. With Online off nothing here is called.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The variables the game reads. The launcher and the game's own LAN tab fill the same ones.
pub mod env {
    /// The player's name in the room.
    pub const NAME: &str = "OVERBRIGHT_ONLINE_NAME";
    /// A join code: connect to that server.
    pub const JOIN: &str = "OVERBRIGHT_ONLINE_JOIN";
    /// A file holding the server's identity: host a game (the in-process server), keeping that join code.
    pub const HOST: &str = "OVERBRIGHT_ONLINE_HOST";
    /// The address the join code names for a hosted game (default: this machine's LAN address).
    pub const ADVERTISE: &str = "OVERBRIGHT_ONLINE_ADVERTISE";
    /// Ask the home router to forward the hosted port.
    pub const PORTMAP: &str = "OVERBRIGHT_ONLINE_PORTMAP";
    /// A file the game writes the port mapping's result to.
    pub const STATUS: &str = "OVERBRIGHT_ONLINE_STATUS";
    /// A meeting server (`IP:PORT`), empty by default.
    pub const RENDEZVOUS: &str = "OVERBRIGHT_ONLINE_RENDEZVOUS";
    /// `off`: never use the meeting server's relay.
    pub const RELAY: &str = "OVERBRIGHT_ONLINE_RELAY";
    /// `on`: the player keeps a chat log (#757); unset: none.
    pub const CHAT_LOG: &str = "OVERBRIGHT_ONLINE_CHAT_LOG";
    /// `on`: the player's own chat word filter is on (#761, `crate::chat_filter`); unset: off.
    pub const CHAT_FILTER: &str = "OVERBRIGHT_ONLINE_CHAT_FILTER";
    pub const CAREER: &str = "OVERBRIGHT_ONLINE_CAREER";
    /// A file the game keeps its connection status in.
    pub const CONNECTION: &str = "OVERBRIGHT_ONLINE_CONNECTION";
    /// The lobby server the LAN tab also lists internet games of and creates them on (#764): the join code a server's
    /// operator gives out (its address and certificate), empty (the default): none, the LAN tab is this network only.
    pub const LOBBY_SERVER: &str = "OVERBRIGHT_ONLINE_LOBBY_SERVER";
    /// `1`: the player switched Online on (the LAN tab offers Host and Join). Nothing opens until the player acts.
    pub const ON: &str = "OVERBRIGHT_ONLINE_ON";
    /// The server identity file a game started from the LAN tab hosts with (the same one the launcher uses).
    pub const IDENTITY: &str = "OVERBRIGHT_ONLINE_IDENTITY";
    /// The session file ([`super::SessionFile`]).
    pub const SESSION: &str = "OVERBRIGHT_ONLINE_SESSION";
    /// `launcher`: the launcher claimed the session for this game; the game adopts it. Unset: the game's own claim.
    pub const ENTRY: &str = "OVERBRIGHT_ONLINE_ENTRY";
}

/// Who started the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Launcher,
    Game,
}

impl Entry {
    fn word(self) -> &'static str {
        match self {
            Entry::Launcher => "launcher",
            Entry::Game => "game",
        }
    }
}

/// What the session does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Host,
    Join,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Host => "host",
            Kind::Join => "join",
        }
    }
}

/// What a player starts: host a game, or join the game this code names (a join code, or a room code).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Room {
    Host,
    Join(String),
}

impl Room {
    pub fn kind(&self) -> Kind {
        match self {
            Room::Host => Kind::Host,
            Room::Join(_) => Kind::Join,
        }
    }
}

/// What the player chose once for online play (the launcher's Online page holds the same).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub name: String,
    /// The meeting server (`IP:PORT`); empty: none.
    pub rendezvous: String,
    /// The meeting server's relay may carry the game as a last resort.
    pub relay: bool,
    /// A host asks the router to forward its port.
    pub portmap: bool,
    /// A host's address as typed; empty: the router's or this machine's.
    pub address: String,
    /// Keep a text file of the room's chat on this machine (off by default, #757).
    pub chat_log: bool,
    /// Hide the words of the player's own list in chat lines (off by default, #761): `chat-words.txt` beside the
    /// identity, read on this computer only.
    pub chat_filter: bool,
    /// The lobby server for internet games in the LAN tab (#764): a join code (its address and certificate); empty: none.
    pub lobby_server: String,
    /// "Online races count for my career" (off by default, #787): a career event the host picks may count for this
    /// player's own career (the result is applied by #788; this setting only chooses).
    pub career_counts: bool,
    pub identity: PathBuf,
    pub session: PathBuf,
    pub connection: PathBuf,
}

impl Settings {
    pub fn uses_rendezvous(&self) -> bool {
        !self.rendezvous.trim().is_empty()
    }

    /// What is wrong with the player's name, in words for the player.
    pub fn name_problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Type your name.".into());
        }
        if !self.name.trim().chars().all(ob_net_proto::remote_glyph) {
            return Some("Your name cannot hold ^ or characters the game's font does not draw.".into());
        }
        None
    }

    /// The lobby server (#764) as a code to connect to: `None` when none is set, else the code or why it is not one.
    /// A room code names no server, so it is no lobby server.
    pub fn lobby_server_code(&self) -> Option<Result<crate::JoinCode, String>> {
        let t = self.lobby_server.trim();
        if t.is_empty() {
            return None;
        }
        Some(match crate::JoinTarget::parse(t) {
            Ok(crate::JoinTarget::Direct(c)) => Ok(c),
            Ok(crate::JoinTarget::Room(_)) => {
                Err("The lobby server is the join code its operator gives out (an address), not a room code.".into())
            }
            Err(e) => Err(format!("The lobby server's join code is not valid: {e}.")),
        })
    }

    /// Whether `room` can be started with these settings: what is wrong, in words for the player.
    pub fn problem(&self, room: &Room) -> Option<String> {
        if let Some(why) = self.name_problem() {
            return Some(why);
        }
        if let Some(why) = crate::meeting_server_problem(&self.rendezvous) {
            return Some(why);
        }
        match room {
            Room::Join(code) => {
                if code.trim().is_empty() {
                    return Some("Paste the join code the host gave you.".into());
                }
                if let Err(e) = crate::JoinTarget::parse(code) {
                    return Some(format!("{e}."));
                }
            }
            Room::Host => {
                let a = self.address.trim();
                if !a.is_empty() && a.parse::<std::net::IpAddr>().is_err() {
                    return Some("The address is not an IP address like 192.168.1.20.".into());
                }
            }
        }
        None
    }

    /// The variables for a game: with `room`, it also starts that session; with `None`, it only knows Online is on.
    pub fn to_env(&self, room: Option<&Room>) -> Vec<(String, String)> {
        let mut v = vec![
            (env::ON.to_string(), "1".to_string()),
            (env::NAME.to_string(), self.name.trim().to_string()),
            (env::IDENTITY.to_string(), self.identity.display().to_string()),
            (env::SESSION.to_string(), self.session.display().to_string()),
            (env::CONNECTION.to_string(), self.connection.display().to_string()),
        ];
        if self.uses_rendezvous() {
            v.push((env::RENDEZVOUS.into(), crate::meeting_server_full(&self.rendezvous)));
            if !self.relay {
                v.push((env::RELAY.into(), "off".into()));
            }
        }
        if self.chat_log {
            v.push((env::CHAT_LOG.into(), "on".into()));
        }
        if self.chat_filter {
            v.push((env::CHAT_FILTER.into(), "on".into()));
        }
        if !self.lobby_server.trim().is_empty() {
            v.push((env::LOBBY_SERVER.into(), self.lobby_server.trim().to_string()));
        }
        if self.career_counts {
            v.push((env::CAREER.into(), "on".into()));
        }
        // A host's address and router mapping go with a host's start (or wait in the settings for the LAN tab's Host).
        let hosts = !matches!(room, Some(Room::Join(_)));
        if hosts && !self.address.trim().is_empty() {
            v.push((env::ADVERTISE.into(), self.address.trim().to_string()));
        }
        if hosts && self.portmap {
            v.push((env::PORTMAP.into(), "on".into()));
            v.push((env::STATUS.into(), self.identity.with_file_name("online-status.txt").display().to_string()));
        }
        match room {
            None => {}
            Some(Room::Host) => v.push((env::HOST.into(), self.identity.display().to_string())),
            Some(Room::Join(code)) => v.push((env::JOIN.into(), code.trim().to_string())),
        }
        v
    }

    /// The settings a game was started with: `None` unless Online is on (the default: nothing is read, nothing opens).
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Settings> {
        if get(env::ON).as_deref().map(str::trim) != Some("1") {
            return None;
        }
        let text = |k: &str| get(k).map(|s| s.trim().to_string()).unwrap_or_default();
        let path = |k: &str| PathBuf::from(text(k));
        Some(Settings {
            name: text(env::NAME),
            rendezvous: text(env::RENDEZVOUS),
            relay: !matches!(text(env::RELAY).as_str(), "off" | "0"),
            portmap: !text(env::PORTMAP).is_empty() && !text(env::PORTMAP).eq_ignore_ascii_case("off") && text(env::PORTMAP) != "0",
            address: text(env::ADVERTISE),
            chat_log: text(env::CHAT_LOG).eq_ignore_ascii_case("on"),
            chat_filter: text(env::CHAT_FILTER).eq_ignore_ascii_case("on"),
            lobby_server: text(env::LOBBY_SERVER),
            career_counts: text(env::CAREER).eq_ignore_ascii_case("on"),
            identity: path(env::IDENTITY),
            session: path(env::SESSION),
            connection: path(env::CONNECTION),
        })
    }

    /// The session file these settings name.
    pub fn session_file(&self) -> SessionFile {
        SessionFile::new(self.session.clone())
    }
}

/// A hosted game's room code is used up once it started (the next hosted session gets a new one).
pub fn host_started(identity: &Path) {
    let _ = crate::RoomCode::mark_used(&crate::RoomCode::file_beside(identity));
}

/// A claim that has not been adopted stays this long (ms): a launcher starts the game, which may load for a while.
pub const PENDING_MS: u64 = 120_000;
/// A live claim whose holder stopped beating this long ago (ms) is a crash's.
pub const LIVE_MS: u64 = 10_000;
/// How often the holder should beat (ms).
pub const BEAT_MS: u64 = 2_000;

/// Who holds the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub entry: Entry,
    pub kind: Kind,
    /// The process that holds it (the launcher's own until the game it started adopts it).
    pub pid: u32,
    /// The launcher claimed it for a game that has not started yet.
    pub pending: bool,
    /// The last beat, milliseconds since the Unix epoch.
    pub beat_ms: u64,
}

impl SessionInfo {
    fn text(&self) -> String {
        format!(
            "entry {}\nkind {}\npid {}\nstate {}\nbeat {}\n",
            self.entry.word(),
            self.kind.word(),
            self.pid,
            if self.pending { "pending" } else { "live" },
            self.beat_ms
        )
    }

    fn parse(t: &str) -> Option<SessionInfo> {
        let (mut entry, mut kind, mut pid, mut pending, mut beat) = (None, None, None, None, None);
        for l in t.lines() {
            match l.split_once(' ') {
                Some(("entry", "launcher")) => entry = Some(Entry::Launcher),
                Some(("entry", "game")) => entry = Some(Entry::Game),
                Some(("kind", "host")) => kind = Some(Kind::Host),
                Some(("kind", "join")) => kind = Some(Kind::Join),
                Some(("pid", v)) => pid = v.trim().parse().ok(),
                Some(("state", "pending")) => pending = Some(true),
                Some(("state", "live")) => pending = Some(false),
                Some(("beat", v)) => beat = v.trim().parse().ok(),
                _ => {}
            }
        }
        Some(SessionInfo { entry: entry?, kind: kind?, pid: pid?, pending: pending?, beat_ms: beat? })
    }

    /// Whether the holder is gone (no beat for too long).
    pub fn stale(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.beat_ms) > if self.pending { PENDING_MS } else { LIVE_MS }
    }

    /// The words the launcher and the game show for the holder.
    pub fn describe(&self) -> String {
        let what = match self.kind {
            Kind::Host => "hosting a game",
            Kind::Join => "in a game it joined",
        };
        match self.entry {
            Entry::Launcher => format!("A game started from the launcher is {what}."),
            Entry::Game => format!("A game started from the game menu is {what}."),
        }
    }
}

/// A second session was refused: this one holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Busy(pub SessionInfo);

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} Leave it first.", self.0.describe())
    }
}

/// The milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The one session file (`online-session.txt` beside the identity).
#[derive(Clone, Debug)]
pub struct SessionFile {
    path: PathBuf,
}

impl SessionFile {
    pub const NAME: &'static str = "online-session.txt";

    pub fn new(path: PathBuf) -> SessionFile {
        SessionFile { path }
    }

    pub fn beside(identity: &Path) -> SessionFile {
        SessionFile::new(identity.with_file_name(Self::NAME))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Option<SessionInfo> {
        SessionInfo::parse(&std::fs::read_to_string(&self.path).ok()?)
    }

    /// The session that is held now (a stale one is not).
    pub fn current(&self) -> Option<SessionInfo> {
        self.current_at(now_ms())
    }

    pub fn current_at(&self, now: u64) -> Option<SessionInfo> {
        self.read().filter(|i| !i.stale(now))
    }

    /// Takes the session for `pid`; refused with [`Busy`] when a live one is held (by anybody, this process too).
    pub fn claim(&self, entry: Entry, kind: Kind, pid: u32, pending: bool) -> Result<(), Busy> {
        self.claim_at(entry, kind, pid, pending, now_ms())
    }

    pub fn claim_at(&self, entry: Entry, kind: Kind, pid: u32, pending: bool, now: u64) -> Result<(), Busy> {
        let info = SessionInfo { entry, kind, pid, pending, beat_ms: now };
        for _ in 0..3 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&self.path) {
                Ok(mut f) => {
                    let _ = f.write_all(info.text().as_bytes());
                    return Ok(());
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match self.read() {
                    Some(held) if !held.stale(now) => return Err(Busy(held)),
                    // Stale or unreadable: taken over (two takers race on `create_new` above; one loses and loops).
                    _ => {
                        let _ = std::fs::remove_file(&self.path);
                    }
                },
                // The folder is missing or not writable: no shared state can be kept, so nothing is held. The caller
                // goes on (the session still runs, only the other entry cannot see it).
                Err(_) => {
                    if let Some(dir) = self.path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                }
            }
        }
        Ok(())
    }

    /// A game starts with a session its launcher claimed for it (`pending`): it becomes the live holder. With no claim
    /// (the game's own entry, or variables set by hand) it claims as `entry`. A live claim of another process is
    /// [`Busy`].
    pub fn adopt(&self, entry: Entry, kind: Kind, pid: u32) -> Result<(), Busy> {
        self.adopt_at(entry, kind, pid, now_ms())
    }

    pub fn adopt_at(&self, entry: Entry, kind: Kind, pid: u32, now: u64) -> Result<(), Busy> {
        match self.current_at(now) {
            Some(held) if held.pending && held.entry == Entry::Launcher && entry == Entry::Launcher => {
                self.write(&SessionInfo { entry, kind: held.kind, pid, pending: false, beat_ms: now });
                Ok(())
            }
            Some(held) if held.pid == pid && !held.pending => Ok(()),
            Some(held) => Err(Busy(held)),
            None => self.claim_at(entry, kind, pid, false, now),
        }
    }

    fn write(&self, info: &SessionInfo) {
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, info.text()).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    /// The holder says it is still there. Only the holder's own pid refreshes it.
    pub fn beat(&self, pid: u32) {
        self.beat_at(pid, now_ms());
    }

    pub fn beat_at(&self, pid: u32, now: u64) {
        if let Some(mut i) = self.read()
            && i.pid == pid
        {
            i.beat_ms = now;
            self.write(&i);
        }
    }

    /// The holder is done. Only the holder's own pid releases it.
    pub fn release(&self, pid: u32) {
        if self.read().is_some_and(|i| i.pid == pid) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JoinCode, RoomCode};

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ob-session-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn settings(d: &Path) -> Settings {
        Settings {
            name: "Ann".into(),
            rendezvous: String::new(),
            relay: true,
            portmap: false,
            address: String::new(),
            chat_log: false,
            chat_filter: false,
            lobby_server: String::new(),
            career_counts: false,
            identity: d.join("online-host.id"),
            session: d.join(SessionFile::NAME),
            connection: d.join("online-connection.txt"),
        }
    }

    #[test]
    fn the_settings_make_the_games_variables_and_read_back() {
        let d = dir("env");
        let s = settings(&d);
        let get = |v: Vec<(String, String)>| move |k: &str| v.iter().find(|(n, _)| n == k).map(|(_, x)| x.clone());
        assert_eq!(Settings::from_vars(get(s.to_env(None))), Some(s.clone()));
        let host = s.to_env(Some(&Room::Host));
        assert!(host.iter().any(|(k, _)| k == env::HOST) && host.iter().all(|(k, _)| k != env::JOIN));
        let join = s.to_env(Some(&Room::Join("abc".into())));
        assert!(join.iter().any(|(k, v)| k == env::JOIN && v == "abc") && join.iter().all(|(k, _)| k != env::HOST));
        assert_eq!(Settings::from_vars(|_| None), None, "Online off: nothing is read");
        assert_eq!(Settings::from_vars(|k| (k == env::ON).then(|| "0".into())), None);
        let mut m = s.clone();
        m.rendezvous = "203.0.113.5:27030".into();
        m.relay = false;
        m.portmap = true;
        m.address = "192.168.1.9".into();
        m.chat_log = true;
        m.lobby_server = JoinCode::new("203.0.113.7:27020".parse().unwrap(), [7; crate::FINGERPRINT_LEN]).to_text();
        assert_eq!(Settings::from_vars(get(m.to_env(None))), Some(m.clone()));
        assert!(matches!(m.lobby_server_code(), Some(Ok(c)) if c.addr.port() == 27020), "a server's join code names it");
        assert!(s.lobby_server_code().is_none(), "none set: no lobby server");
        let mut room = s.clone();
        room.lobby_server = RoomCode::generate().to_text();
        assert!(matches!(room.lobby_server_code(), Some(Err(_))), "a room code names no server");
        room.lobby_server = "nonsense".into();
        assert!(matches!(room.lobby_server_code(), Some(Err(_))));
        assert!(m.problem(&Room::Host).is_none());
        let mut bad = m.clone();
        bad.rendezvous = "meet.example".into();
        assert!(bad.problem(&Room::Host).unwrap().contains("IP address"));
        bad.rendezvous = "203.0.113.5:0".into();
        assert!(bad.problem(&Room::Host).unwrap().contains("cannot be 0"));
        bad.rendezvous = "203.0.113.5".into();
        assert!(bad.problem(&Room::Host).is_none(), "no port: the default");
        let given = bad.to_env(None);
        assert!(given.iter().any(|(k, v)| k == env::RENDEZVOUS && v == "203.0.113.5:27020"), "the game is told the full address");
        let mut caret = m.clone();
        caret.name = "a^b".into();
        assert!(caret.problem(&Room::Host).unwrap().contains('^'), "a name with ^ would break a line where it is drawn");
        assert!(s.problem(&Room::Join(String::new())).is_some());
    }

    #[test]
    fn a_second_session_is_refused_and_names_the_holder() {
        let d = dir("busy");
        let f = SessionFile::new(d.join(SessionFile::NAME));
        assert!(f.current().is_none());
        f.claim(Entry::Game, Kind::Host, 100, false).unwrap();
        let held = f.current().unwrap();
        assert_eq!((held.entry, held.kind, held.pid, held.pending), (Entry::Game, Kind::Host, 100, false));
        let Busy(by) = f.claim(Entry::Launcher, Kind::Join, 200, true).unwrap_err();
        assert_eq!(by.entry, Entry::Game);
        assert!(by.describe().contains("game menu"));
        assert!(f.adopt(Entry::Game, Kind::Host, 300).is_err(), "another process cannot adopt a live claim");
        f.release(999);
        assert!(f.current().is_some(), "only the holder releases");
        f.release(100);
        assert!(f.current().is_none());
        f.claim(Entry::Launcher, Kind::Join, 200, true).unwrap();
    }

    #[test]
    fn a_launchers_claim_is_adopted_by_its_game() {
        let d = dir("adopt");
        let f = SessionFile::new(d.join(SessionFile::NAME));
        f.claim(Entry::Launcher, Kind::Host, 10, true).unwrap();
        assert!(f.current().unwrap().pending);
        f.adopt(Entry::Launcher, Kind::Host, 11).unwrap();
        let i = f.current().unwrap();
        assert_eq!((i.entry, i.pid, i.pending), (Entry::Launcher, 11, false));
        // The launcher cannot start a second one meanwhile, nor can the game's own entry.
        assert!(f.claim(Entry::Launcher, Kind::Host, 10, true).is_err());
        assert!(f.claim(Entry::Game, Kind::Join, 11, false).is_err());
        f.beat(11);
        f.release(11);
        assert!(f.current().is_none());
    }

    #[test]
    fn a_holder_that_stopped_beating_is_taken_over() {
        let d = dir("stale");
        let f = SessionFile::new(d.join(SessionFile::NAME));
        f.claim_at(Entry::Game, Kind::Host, 1, false, 1_000).unwrap();
        assert!(f.claim_at(Entry::Launcher, Kind::Join, 2, true, 1_000 + LIVE_MS).is_err());
        assert!(f.current_at(1_000 + LIVE_MS + 1).is_none());
        f.claim_at(Entry::Launcher, Kind::Join, 2, true, 1_000 + LIVE_MS + 1).unwrap();
        // A pending claim waits much longer.
        assert!(f.claim_at(Entry::Game, Kind::Host, 3, false, 1_000 + LIVE_MS + 1 + PENDING_MS).is_err());
        f.beat_at(2, 5_000 + PENDING_MS);
        assert!(f.current_at(5_000 + PENDING_MS + 1).is_some());
        // Garbage in the file is nobody's.
        std::fs::write(f.path(), "x").unwrap();
        assert!(f.current().is_none());
        f.claim(Entry::Game, Kind::Host, 4, false).unwrap();
    }
}

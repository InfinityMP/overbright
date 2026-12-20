//! The Online page's data (experimental): what the player chose, kept in `online.txt` beside `launcher.txt`, and what the
//! game is told from it.
//!
//! Online is off by default. With it off the launcher opens no socket, passes the game nothing and the game starts
//! as it always did; the only code here that could reach a network is [`host_code`], and it only reads or writes a
//! key file and formats text.

use std::path::{Path, PathBuf};

/// The environment variables the game reads (`ob_net::session::env`, which the game's own LAN tab fills too).
pub const ENV_ADVERTISE: &str = ob_net::session::env::ADVERTISE;
pub const ENV_CONNECTION: &str = ob_net::session::env::CONNECTION;
pub const ENV_ENTRY: &str = ob_net::session::env::ENTRY;
pub const ENV_HOST: &str = ob_net::session::env::HOST;
pub const ENV_IDENTITY: &str = ob_net::session::env::IDENTITY;
pub const ENV_JOIN: &str = ob_net::session::env::JOIN;
pub const ENV_NAME: &str = ob_net::session::env::NAME;
pub const ENV_ON: &str = ob_net::session::env::ON;
pub const ENV_PORTMAP: &str = ob_net::session::env::PORTMAP;
pub const ENV_RELAY: &str = ob_net::session::env::RELAY;
pub const ENV_RENDEZVOUS: &str = ob_net::session::env::RENDEZVOUS;
pub const ENV_SESSION: &str = ob_net::session::env::SESSION;
pub const ENV_STATUS: &str = ob_net::session::env::STATUS;
/// Verified play: the servers the player listed, `IP:PORT@CERT` joined by `;` (`CERT` is the pinned certificate's SHA-256
/// in hex, or missing for a server not contacted yet). Set only with Online and Verified play on and a server listed.
pub const ENV_VERIFIED: &str = "OVERBRIGHT_ONLINE_VERIFIED";
/// Verified play: the folder of the player's keys (`ob_net::player_key::KeyStore`), set beside [`ENV_VERIFIED`].
pub const ENV_KEYS: &str = "OVERBRIGHT_ONLINE_KEYS";

/// The UDP port a hosted game listens on.
pub const PORT: u16 = 27020;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Host,
    Join,
}

/// A verified-play server the player listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpServer {
    /// `IP:PORT`.
    pub addr: String,
    /// The SHA-256 of the certificate it showed the first time (pinned); `None` until it was contacted.
    pub cert: Option<[u8; 32]>,
}

/// Most servers in the list.
pub const MAX_SERVERS: usize = 6;

/// The folder of the player's keys inside the game's data folder.
pub fn keys_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(ob_net::server_choice::KEYS_DIR)
}

/// Puts the server keys the game's Online tab pinned (`ob_net::server_choice`, #768) in force on the listed servers: a
/// game pin counts only while the list still holds the pin it replaced, so a key trusted on this page later wins.
pub fn apply_game_pins(p: &mut OnlinePrefs, game: &ob_net::server_choice::Remembered) {
    for s in &mut p.servers {
        s.cert = game.pin_for(&s.addr, s.cert);
    }
}

/// The fingerprint of a server certificate as the operator's `ob-server` prints it (the first 16 bytes of the hash, hex),
/// in groups of four so it can be read out and compared by eye.
pub fn server_fingerprint(cert: &[u8; 32]) -> String {
    ob_net::grouped_hex(&cert[..ob_net::FINGERPRINT_LEN])
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Checks a server address as typed: the address (`IP:PORT`) when it is usable, else what is wrong
/// ([`super::servers::normalize_address`]).
pub fn check_server_address(typed: &str) -> Result<std::net::SocketAddr, String> {
    super::servers::normalize_address(typed).map(|a| a.parse().expect("a normalised address parses"))
}

/// The Online page's choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePrefs {
    pub on: bool,
    pub name: String,
    pub mode: Mode,
    /// Join: the code pasted.
    pub code: String,
    /// Host: the address the code names (empty: this computer's LAN address).
    pub address: String,
    /// Host: ask the router to forward the port (UPnP / NAT-PMP). Off by default.
    pub portmap: bool,
    /// Keep a text file of the room's chat on this computer (#757). Off by default.
    pub chat_log: bool,
    /// Hide the words of the player's own list in chat lines (#761). Off by default.
    pub chat_filter: bool,
    /// The lobby server for internet games in the game's LAN tab (#764): the join code its operator gives out (empty:
    /// none, the default: the LAN tab is this network only, and the game holds no server address).
    pub lobby_server: String,
    /// "Online races count for my career" (#787). Off by default.
    pub career: bool,
    /// The meeting server (`IP:PORT`, empty: none, the default: the game holds no server address).
    pub rendezvous: String,
    /// With a meeting server: its relay may carry the game when a direct and a punched connection fail (default on;
    /// the traffic stays encrypted end to end).
    pub relay: bool,
    /// Verified play (time trials a server keeps and checks): off by default. Only with it on is a key made or read.
    pub verified: bool,
    /// The verified-play servers the player listed (empty by default: the game holds no server address).
    pub servers: Vec<VpServer>,
}

impl Default for OnlinePrefs {
    fn default() -> Self {
        OnlinePrefs { on: false, name: "Player".into(), mode: Mode::Join, code: String::new(), address: String::new(), portmap: false, chat_log: false, chat_filter: false, lobby_server: String::new(), career: false, rendezvous: String::new(), relay: true, verified: false, servers: Vec::new() }
    }
}

impl OnlinePrefs {
    pub const FILE: &'static str = "online.txt";
    pub const NAME_MAX: usize = 24;

    pub fn text(&self) -> String {
        let mut out = format!(
            "# Online play (experimental).\nonline {}\nname {}\nmode {}\ncode {}\naddress {}\nportmap {}\nrendezvous {}\nrelay {}\nverified {}\nchatlog {}\nchatfilter {}\nlobbyserver {}\ncareer {}\n",
            if self.on { "on" } else { "off" },
            one_line(&self.name),
            if self.mode == Mode::Host { "host" } else { "join" },
            one_line(&self.code),
            one_line(&self.address),
            if self.portmap { "on" } else { "off" },
            one_line(&self.rendezvous),
            if self.relay { "on" } else { "off" },
            if self.verified { "on" } else { "off" },
            if self.chat_log { "on" } else { "off" },
            if self.chat_filter { "on" } else { "off" },
            one_line(&self.lobby_server),
            if self.career { "on" } else { "off" },
        );
        for sv in &self.servers {
            out.push_str(&format!("server {}{}\n", one_line(&sv.addr).replace(' ', ""), sv.cert.map_or(String::new(), |c| format!(" {}", hex32(&c)))));
        }
        out
    }

    /// Reads the file's text (untrusted: bad lines are skipped, the server list is rebuilt by [`super::servers::from_lines`]).
    pub fn parse(t: &str) -> OnlinePrefs {
        let mut p = OnlinePrefs::default();
        for l in t.lines().map(str::trim) {
            match l.split_once(' ') {
                Some(("online", v)) => p.on = v.trim() == "on",
                Some(("name", v)) => p.name = v.trim().chars().take(Self::NAME_MAX).collect(),
                Some(("mode", v)) => p.mode = if v.trim() == "host" { Mode::Host } else { Mode::Join },
                Some(("code", v)) => p.code = v.trim().chars().take(100).collect(),
                Some(("address", v)) => p.address = v.trim().chars().take(64).collect(),
                Some(("portmap", v)) => p.portmap = v.trim() == "on",
                Some(("rendezvous", v)) => p.rendezvous = v.trim().chars().take(64).collect(),
                Some(("relay", v)) => p.relay = v.trim() != "off",
                Some(("verified", v)) => p.verified = v.trim() == "on",
                Some(("chatlog", v)) => p.chat_log = v.trim() == "on",
                Some(("chatfilter", v)) => p.chat_filter = v.trim() == "on",
                Some(("lobbyserver", v)) => p.lobby_server = v.trim().chars().filter(|c| !c.is_whitespace()).take(80).collect(),
                Some(("career", v)) => p.career = v.trim() == "on",
                _ => {}
            }
        }
        p.servers = super::servers::from_lines(t.lines().map(str::trim).filter_map(|l| l.split_once(' ')).map(|(k, v)| (k, v.trim())));
        p
    }

    /// What is wrong with the lobby server's join code, in words (`None`: fine or empty).
    pub fn lobby_server_problem(&self) -> Option<String> {
        self.settings(std::path::Path::new("")).lobby_server_code().and_then(Result::err)
    }

    /// A meeting server is set.
    pub fn uses_rendezvous(&self) -> bool {
        !self.rendezvous.trim().is_empty()
    }

    /// The meeting server's address when it is not usable (the page says so).
    pub fn rendezvous_problem(&self) -> Option<String> {
        let r = self.rendezvous.trim();
        if r.is_empty() || r.parse::<std::net::SocketAddr>().is_ok() {
            return None;
        }
        Some(if r.parse::<std::net::IpAddr>().is_ok() {
            "The meeting server needs a port: 203.0.113.5:27030.".into()
        } else {
            "The meeting server is an IP address and a port, like 203.0.113.5:27030.".into()
        })
    }

    /// The game offers time trials with these choices: verified play on and a server listed.
    pub fn plays_trials(&self) -> bool {
        self.on && self.verified && !self.servers.is_empty()
    }

    /// Whether the game can host or join a room with these choices (else the page says what is missing).
    pub fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Type your name.".into());
        }
        if let Some(why) = self.rendezvous_problem() {
            return Some(why);
        }
        match self.mode {
            Mode::Join => {
                if self.code.trim().is_empty() {
                    return Some("Paste the join code the host gave you.".into());
                }
                if let Err(e) = ob_net::JoinTarget::parse(&self.code) {
                    return Some(format!("{e}."));
                }
            }
            Mode::Host => {
                let a = self.address.trim();
                if !a.is_empty() && a.parse::<std::net::IpAddr>().is_err() {
                    return Some("The address is not an IP address like 192.168.1.20.".into());
                }
            }
        }
        None
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// The file that keeps a hosted game's key (so its join code stays the same).
pub fn identity_file(data_dir: &Path) -> PathBuf {
    data_dir.join("online-host.id")
}

/// The file the hosting game writes the port mapping's result to (beside the key).
pub fn status_file(identity: &Path) -> PathBuf {
    identity.with_file_name("online-status.txt")
}

/// What the last hosting game learned from the router.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortmapReport {
    /// `ok`, `shared`, `private` or `failed`.
    pub kind: String,
    /// The public address the router reported (`ok`; else the address it gave).
    pub address: String,
    pub message: String,
}

impl PortmapReport {
    pub fn parse(t: &str) -> Option<PortmapReport> {
        let (mut kind, mut address, mut message) = (None, String::new(), String::new());
        for l in t.lines() {
            match l.split_once(' ') {
                Some(("portmap", v)) => kind = Some(v.trim().to_string()),
                Some(("address", v)) => address = v.trim().to_string(),
                Some(("message", v)) => message = v.trim().to_string(),
                _ => {}
            }
        }
        Some(PortmapReport { kind: kind.filter(|k| ["ok", "shared", "private", "failed"].contains(&k.as_str()))?, address, message })
    }

    /// The public address to put in the join code, when the router gave one.
    pub fn public_address(&self) -> Option<std::net::IpAddr> {
        (self.kind == "ok").then(|| self.address.parse().ok()).flatten()
    }
}

/// The last report, read from the file (nothing else is done: no socket).
pub fn read_report(identity: &Path) -> Option<PortmapReport> {
    PortmapReport::parse(&std::fs::read_to_string(status_file(identity)).ok()?)
}

/// What the Online page holds, as the settings both entries share (`ob_net::session`).
impl OnlinePrefs {
    pub fn settings(&self, identity: &Path) -> ob_net::session::Settings {
        ob_net::session::Settings {
            name: self.name.trim().to_string(),
            rendezvous: self.rendezvous.trim().to_string(),
            relay: self.relay,
            portmap: self.portmap,
            chat_log: self.chat_log,
            chat_filter: self.chat_filter,
            lobby_server: self.lobby_server.trim().to_string(),
            career_counts: self.career,
            address: self.address.trim().to_string(),
            identity: identity.to_path_buf(),
            session: ob_net::session::SessionFile::beside(identity).path().to_path_buf(),
            connection: connection_file(identity),
        }
    }

    /// What Play starts: the page's mode.
    pub fn room(&self) -> ob_net::session::Room {
        match self.mode {
            Mode::Host => ob_net::session::Room::Host,
            Mode::Join => ob_net::session::Room::Join(self.code.trim().to_string()),
        }
    }
}

/// The session file the page and the game share (beside the key).
pub fn session_file(identity: &Path) -> ob_net::session::SessionFile {
    ob_net::session::SessionFile::beside(identity)
}

/// The environment the game is started with: empty with Online off, so the game does what it always did. With it on the
/// game learns the settings (so its LAN tab can host and join) and, when the page's choices are usable, the room to start.
/// A room (host or join) and verified play stand on their own: time trials need no join code.
pub fn game_env(p: &OnlinePrefs, identity: &Path) -> Vec<(String, String)> {
    game_env_for(p, identity, p.problem().is_none())
}

fn game_env_for(p: &OnlinePrefs, identity: &Path, with_room: bool) -> Vec<(String, String)> {
    if !p.on {
        return Vec::new();
    }
    let s = p.settings(identity);
    let mut v = if s.name.is_empty() { Vec::new() } else { s.to_env(with_room.then(|| p.room()).as_ref()) };
    if p.plays_trials() {
        let name = p.name.trim();
        if v.is_empty() && !name.is_empty() {
            v.push((ENV_NAME.into(), name.to_string()));
        }
        let list: Vec<String> =
            p.servers.iter().map(|s| format!("{}{}", s.addr, s.cert.map_or(String::new(), |c| format!("@{}", hex32(&c))))).collect();
        v.push((ENV_VERIFIED.into(), list.join(";")));
        if let Some(dir) = identity.parent() {
            v.push((ENV_KEYS.into(), keys_dir(dir).display().to_string()));
        }
    }
    v
}

/// What Play starts the game with, claiming the one session first (the same call the game's LAN tab makes for its own
/// entry): with a usable room the launcher holds the session for the game (`pending`, which the game adopts), and the
/// game is told to start it. When another entry already holds a session, the game starts without a room and the
/// holder is returned for the page to say so.
pub fn start_env(p: &OnlinePrefs, identity: &Path) -> (Vec<(String, String)>, Option<ob_net::session::Busy>) {
    if !p.on || p.problem().is_some() {
        return (game_env(p, identity), None);
    }
    let room = p.room();
    match session_file(identity).claim(ob_net::session::Entry::Launcher, room.kind(), std::process::id(), true) {
        Ok(()) => {
            let mut v = game_env_for(p, identity, true);
            v.push((ENV_ENTRY.into(), "launcher".into()));
            (v, None)
        }
        Err(busy) => (game_env_for(p, identity, false), Some(busy)),
    }
}

/// The file the game keeps its connection status in (beside the key).
pub fn connection_file(identity: &Path) -> PathBuf {
    identity.with_file_name("online-connection.txt")
}

/// What the running (or last) game said about its connection; `None` when there is no such file.
pub fn read_connection(identity: &Path) -> Option<ob_net::ConnStatus> {
    ob_net::ConnStatus::parse(&std::fs::read_to_string(connection_file(identity)).ok()?)
}

/// The game has quit: a status that still says it is running (it crashed, or was stopped) is marked over.
pub fn game_ended(identity: &Path) {
    if let Some(s) = read_connection(identity)
        && !matches!(s.phase, ob_net::Phase::Ended | ob_net::Phase::Failed)
    {
        let _ = std::fs::write(connection_file(identity), s.ended().to_text());
    }
}

/// The join code a hosted game will have: the address as typed, else this computer's LAN address, with the port, and
/// the secret of the room code (new for each hosted session: the one kept beside the identity, made when missing or
/// when the last session used it). The second text is the room code, for a player on the same network. Nothing is
/// sent.
pub fn host_code(p: &OnlinePrefs, identity: &Path) -> Result<(String, String), String> {
    // The identity (the key the connection is encrypted with) is made on first use.
    ob_net::ServerIdentity::load_or_create(identity).map_err(|e| e.to_string())?;
    let room = ob_net::RoomCode::for_next_session(&ob_net::RoomCode::file_beside(identity)).map_err(|e| e.to_string())?;
    let secret = room.secret;
    if p.uses_rendezvous() {
        // Players find the host through the meeting server by the room code; there is no address to give out.
        return Ok((String::new(), room.to_text()));
    }
    let ip = match p.address.trim() {
        "" if p.portmap && read_report(identity).and_then(|r| r.public_address()).is_some() => {
            read_report(identity).and_then(|r| r.public_address()).unwrap()
        }
        "" => ob_net::local_address_guess().ok_or("No network address found: type the address others reach you at.")?,
        a => a.parse::<std::net::IpAddr>().map_err(|_| "The address is not an IP address.".to_string())?,
    };
    let code = ob_net::JoinCode::with_secret(std::net::SocketAddr::new(ip, PORT), secret).to_text();
    Ok((code, room.to_text()))
}

/// A hosted game is about to start with the secret kept beside `identity`: the next session gets a new one.
pub fn session_started(p: &OnlinePrefs, identity: &Path) {
    if p.on && p.mode == Mode::Host && p.problem().is_none() {
        let _ = ob_net::RoomCode::mark_used(&ob_net::RoomCode::file_beside(identity));
    }
}

/// The tests that count the process's network attempts ([`ob_net::network_attempts`]) hold it to write ([`net_count`]);
/// every socket the launcher opens holds it to read while its thread runs ([`net_socket`], taken by
/// [`super::model::RealEnv`]'s connection test before its thread starts). The launcher opens its sockets on threads of
/// their own, which the calling thread's count ([`ob_net::network_attempts_here`]) does not see, so the process-wide
/// count is the measure; it is sound while no other test's socket can open during the counting test.
#[cfg(test)]
static NET_COUNT: std::sync::Mutex<(bool, usize)> = std::sync::Mutex::new((false, 0));
#[cfg(test)]
static NET_CHANGED: std::sync::Condvar = std::sync::Condvar::new();

#[cfg(test)]
thread_local! {
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The state, waited on while `busy` says so.
#[cfg(test)]
fn net_wait(busy: impl Fn(&(bool, usize)) -> bool) -> std::sync::MutexGuard<'static, (bool, usize)> {
    let mut s = NET_COUNT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    while busy(&s) {
        s = NET_CHANGED.wait(s).unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    s
}

/// A counting test's hold ([`net_count`]).
#[cfg(test)]
pub(crate) struct NetCount;

#[cfg(test)]
impl Drop for NetCount {
    fn drop(&mut self) {
        COUNTING.with(|c| c.set(false));
        net_wait(|_| false).0 = false;
        NET_CHANGED.notify_all();
    }
}

/// For a test that counts the process's network attempts: waits for the other tests' launcher sockets to end, and
/// no other one opens until it is dropped.
#[cfg(test)]
pub(crate) fn net_count() -> NetCount {
    net_wait(|s| s.0 || s.1 > 0).0 = true;
    COUNTING.with(|c| c.set(true));
    NetCount
}

/// A launcher socket's hold ([`net_socket`]), moved to its thread.
#[cfg(test)]
pub(crate) struct NetSocket;

#[cfg(test)]
impl Drop for NetSocket {
    fn drop(&mut self) {
        net_wait(|_| false).1 -= 1;
        NET_CHANGED.notify_all();
    }
}

/// Taken on the calling thread before a launcher socket's thread starts, held by that thread: waits while another
/// test counts. None on the counting test's own thread: its own sockets are what it counts.
#[cfg(test)]
pub(crate) fn net_socket() -> Option<NetSocket> {
    if COUNTING.with(|c| c.get()) {
        return None;
    }
    net_wait(|s| s.0).1 += 1;
    Some(NetSocket)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `dir`/`name` as the launcher writes it on this platform (`/x\name` on Windows: the separator joined is the
    /// platform's, the directory is as given).
    fn beside(dir: &str, name: &str) -> String {
        Path::new(dir).join(name).display().to_string()
    }

    #[test]
    fn off_by_default_and_the_game_is_told_nothing() {
        let p = OnlinePrefs::default();
        assert!(!p.on);
        assert!(game_env(&p, Path::new("/x/id")).is_empty());
        let mut q = p.clone();
        q.name = "Ann".into();
        q.mode = Mode::Host;
        assert!(game_env(&q, Path::new("/x/id")).is_empty(), "off: nothing, whatever else is set");
    }

    #[test]
    fn the_choices_round_trip_and_make_the_games_environment() {
        let code = ob_net::JoinCode::with_secret("10.0.0.5:27020".parse().unwrap(), ob_net::Secret::from_bits(99)).to_text();
        let p =
            OnlinePrefs { on: true, name: "Ann".into(), mode: Mode::Join, code: code.clone(), address: String::new(), portmap: false, rendezvous: String::new(), relay: true, ..Default::default() };
        assert_eq!(OnlinePrefs::parse(&p.text()), p);
        let env = game_env(&p, Path::new("/x/id"));
        let has = |env: &[(String, String)], k: &str| env.iter().any(|(n, _)| n == k);
        for (k, v) in [
            (ENV_ON, "1"),
            (ENV_NAME, "Ann"),
            (ENV_JOIN, code.as_str()),
            (ENV_CONNECTION, beside("/x", "online-connection.txt").as_str()),
            (ENV_SESSION, beside("/x", "online-session.txt").as_str()),
            (ENV_IDENTITY, "/x/id"),
        ] {
            assert!(env.contains(&(k.to_string(), v.to_string())), "{k}: {env:?}");
        }
        assert!(!has(&env, ENV_HOST), "a join starts no host");
        let h = OnlinePrefs { mode: Mode::Host, address: "192.168.1.9".into(), ..p };
        let env = game_env(&h, Path::new("/x/id"));
        assert!(env.contains(&(ENV_HOST.to_string(), "/x/id".to_string())));
        assert!(env.contains(&(ENV_ADVERTISE.to_string(), "192.168.1.9".to_string())));
        assert!(!has(&env, ENV_JOIN) && !has(&env, ENV_PORTMAP), "port mapping is not asked for unless switched on");
        let m = OnlinePrefs { portmap: true, ..h };
        assert_eq!(OnlinePrefs::parse(&m.text()), m);
        let env = game_env(&m, Path::new("/x/id"));
        assert!(env.contains(&(ENV_PORTMAP.to_string(), "on".to_string())));
        assert!(env.contains(&(ENV_STATUS.to_string(), beside("/x", "online-status.txt"))));
        let j = OnlinePrefs { mode: Mode::Join, ..m };
        assert!(game_env(&j, Path::new("/x/id")).iter().all(|(k, _)| k != ENV_PORTMAP), "only a host asks the router");
    }

    /// The launcher's defaults carry no server address (#783): the file a fresh install writes has an empty code, address,
    /// lobby server, meeting server and server list; a tester's address is a line the tester added.
    #[test]
    fn the_defaults_carry_no_server_address_and_a_testers_entry_is_a_line_they_added() {
        let d = OnlinePrefs::default();
        let text = d.text();
        for key in ["code", "address", "rendezvous", "lobbyserver"] {
            assert!(text.lines().any(|l| l == key || l == format!("{key} ")), "the default {key} line is empty: {text}");
        }
        assert!(!text.lines().any(|l| l.starts_with("server ")), "no listed server by default: {text}");
        assert!(d.servers.is_empty() && !d.on);
        // A server the tester adds by hand is the one `server` line in the player's own file.
        let mine = OnlinePrefs { servers: vec![VpServer { addr: "203.0.113.9:27040".into(), cert: None }], ..OnlinePrefs::default() };
        assert_eq!(mine.text().lines().filter(|l| l.starts_with("server ")).collect::<Vec<_>>(), ["server 203.0.113.9:27040"]);
    }

    #[test]
    fn verified_play_is_off_and_empty_by_default_and_the_game_is_told_only_what_is_listed() {
        let id = Path::new("/x/id");
        let code = ob_net::JoinCode::with_secret("10.0.0.5:27020".parse().unwrap(), ob_net::Secret::from_bits(99)).to_text();
        let base = OnlinePrefs { on: true, name: "Ann".into(), code, ..Default::default() };
        assert!(base.problem().is_none(), "{:?}", base.problem());
        assert!(!base.verified && base.servers.is_empty());
        let plain = game_env(&base, id);
        assert!(plain.iter().all(|(k, _)| k != ENV_VERIFIED && k != ENV_KEYS), "nothing about verified play");
        // Servers listed but verified play off, or on with an empty list: still nothing.
        let sv = VpServer { addr: "203.0.113.5:27040".into(), cert: Some([0xAB; 32]) };
        let off = OnlinePrefs { servers: vec![sv.clone()], ..base.clone() };
        assert_eq!(game_env(&off, id), plain);
        assert_eq!(game_env(&OnlinePrefs { verified: true, ..base.clone() }, id), plain);
        // Online off: nothing at all.
        assert!(game_env(&OnlinePrefs { on: false, verified: true, servers: vec![sv.clone()], ..base.clone() }, id).is_empty());
        // On with a server: the list and the key folder.
        let two = OnlinePrefs {
            verified: true,
            servers: vec![sv.clone(), VpServer { addr: "[2001:db8::1]:27040".into(), cert: None }],
            ..base.clone()
        };
        let env = game_env(&two, Path::new("/data/online-host.id"));
        let want = format!("203.0.113.5:27040@{};[2001:db8::1]:27040", "ab".repeat(32));
        assert!(env.contains(&(ENV_VERIFIED.to_string(), want)));
        assert!(env.contains(&(ENV_KEYS.to_string(), beside("/data", "online-keys"))));
        // The choices round trip; a damaged line is dropped, duplicates and the sixth-plus are ignored.
        assert_eq!(OnlinePrefs::parse(&two.text()), two);
        let junk = format!("verified on\nserver nonsense\nserver 1.2.3.4:5 zz\nserver 1.2.3.4:5\nserver 1.2.3.4:5\n{}", (6..12).map(|i| format!("server 10.0.0.{i}:1\n")).collect::<String>());
        let p = OnlinePrefs::parse(&junk);
        assert_eq!(p.servers.len(), MAX_SERVERS);
        assert_eq!(p.servers[0], VpServer { addr: "1.2.3.4:5".into(), cert: None });
    }

    /// The list in `online.txt` (#765): written in one form, read back the same;
    /// hostile text cannot grow it or smuggle an entry in.
    #[test]
    fn the_saved_list_round_trips() {
        let p = OnlinePrefs { servers: vec![VpServer { addr: "203.0.113.5:27040".into(), cert: Some([7; 32]) }, VpServer { addr: "[2001:db8::1]:1".into(), cert: None }], ..Default::default() };
        let back = OnlinePrefs::parse(&p.text());
        assert_eq!(back.servers, p.servers);
        assert_eq!(back.text(), p.text());
        // A value with a newline or other lines inside one entry cannot add a second entry.
        let mut p2 = p.clone();
        p2.servers[0].addr = "203.0.113.5:27040\nserver 10.0.0.1:1".into();
        assert!(OnlinePrefs::parse(&p2.text()).servers.iter().all(|s| s.addr != "10.0.0.1:1"));
    }

    #[test]
    fn the_games_pins_are_in_force_until_the_page_trusts_another() {
        let mut r = ob_net::server_choice::Remembered::default();
        r.accept_pin("203.0.113.5:27040", Some([1; 32]), [2; 32]);
        r.accept_pin("198.51.100.7:27040", None, [5; 32]);
        let mut p = OnlinePrefs {
            servers: vec![
                VpServer { addr: "203.0.113.5:27040".into(), cert: Some([1; 32]) },
                VpServer { addr: "198.51.100.7:27040".into(), cert: Some([9; 32]) },
                VpServer { addr: "192.0.2.1:1".into(), cert: None },
            ],
            ..Default::default()
        };
        apply_game_pins(&mut p, &r);
        let certs: Vec<_> = p.servers.iter().map(|s| s.cert).collect();
        assert_eq!(certs, vec![Some([2; 32]), Some([9; 32]), None]);
    }

    #[test]
    fn server_addresses_are_checked_and_fingerprints_read_like_the_operators() {
        assert!(check_server_address(" 203.0.113.5:27040 ").is_ok());
        assert!(check_server_address("").unwrap_err().contains("Type"));
        assert!(check_server_address("203.0.113.5").unwrap_err().contains("needs a port"));
        assert!(check_server_address("play.example:1").unwrap_err().contains("IP address and a port"));
        let mut c = [0u8; 32];
        for (i, b) in c.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(17);
        }
        assert_eq!(server_fingerprint(&c), "0011-2233-4455-6677-8899-aabb-ccdd-eeff");
    }

    #[test]
    fn the_report_fills_the_address_others_use() {
        let r = PortmapReport::parse("portmap ok\naddress 203.0.113.7\nmessage port opened automatically (UPnP); others use 203.0.113.7:27020\n").unwrap();
        assert_eq!(r.public_address(), Some("203.0.113.7".parse().unwrap()));
        let s = PortmapReport::parse("portmap shared\naddress 100.70.0.1\nmessage x\n").unwrap();
        assert_eq!(s.public_address(), None, "a shared provider address is not one others can use");
        assert!(PortmapReport::parse("portmap maybe\n").is_none());
        let dir = std::env::temp_dir().join(format!("ob-launcher-portmap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
        std::fs::write(status_file(&id), "portmap ok\naddress 203.0.113.7\nmessage m\n").unwrap();
        let p = OnlinePrefs { mode: Mode::Host, portmap: true, ..Default::default() };
        let _count = net_count();
        let before = ob_net::network_attempts();
        let code = ob_net::JoinCode::parse(&host_code(&p, &id).unwrap().0).unwrap();
        assert_eq!(code.addr.ip().to_string(), "203.0.113.7");
        let typed = OnlinePrefs { address: "192.168.1.9".into(), ..p.clone() };
        assert_eq!(ob_net::JoinCode::parse(&host_code(&typed, &id).unwrap().0).unwrap().addr.ip().to_string(), "192.168.1.9");
        assert_eq!(ob_net::network_attempts(), before, "reading the report opens no socket");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_meeting_server_and_relay_are_chosen_and_passed_on() {
        let base = OnlinePrefs { on: true, name: "Ann".into(), mode: Mode::Host, ..Default::default() };
        let id = Path::new("/x/id");
        // Empty by default: the game is told no server address and nothing about a relay.
        assert!(base.rendezvous.is_empty() && base.relay);
        let env = game_env(&base, id);
        assert!(env.iter().all(|(k, _)| k != ENV_RENDEZVOUS && k != ENV_RELAY));
        let r = OnlinePrefs { rendezvous: " 203.0.113.5:27030 ".into(), ..base.clone() };
        assert_eq!(OnlinePrefs::parse(&r.text()).rendezvous, "203.0.113.5:27030");
        let env = game_env(&r, id);
        assert!(env.contains(&(ENV_RENDEZVOUS.to_string(), "203.0.113.5:27030".to_string())));
        assert!(env.iter().all(|(k, _)| k != ENV_RELAY), "the relay is allowed unless switched off");
        let n = OnlinePrefs { relay: false, rendezvous: "203.0.113.5:27030".into(), ..r.clone() };
        assert_eq!(OnlinePrefs::parse(&n.text()), n);
        assert!(game_env(&n, id).contains(&(ENV_RELAY.to_string(), "off".to_string())));
        // Relay permission means nothing without a meeting server: not passed.
        let no_rv = OnlinePrefs { relay: false, ..base.clone() };
        assert!(game_env(&no_rv, id).iter().all(|(k, _)| k != ENV_RELAY));
        // A server address that cannot be used is explained, and nothing starts.
        for bad in ["meet.example", "203.0.113.5", "203.0.113.5:port"] {
            let p = OnlinePrefs { rendezvous: bad.into(), ..base.clone() };
            assert!(p.problem().unwrap().contains("meeting server"), "{bad}");
            assert!(game_env(&p, id).iter().all(|(k, _)| k != ENV_HOST && k != ENV_JOIN), "{bad}: no room starts");
        }
        // Off: nothing at all, whatever is typed.
        assert!(game_env(&OnlinePrefs { on: false, ..r }, id).is_empty());
    }

    #[test]
    fn a_hosted_game_with_a_meeting_server_gives_only_the_room_code() {
        let dir = std::env::temp_dir().join(format!("ob-launcher-online-rv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
        let _count = net_count();
        let before = ob_net::network_attempts();
        let p = OnlinePrefs { mode: Mode::Host, rendezvous: "203.0.113.5:27030".into(), ..Default::default() };
        let (long, room) = host_code(&p, &id).unwrap();
        assert!(long.is_empty(), "no address to give out");
        assert!(matches!(ob_net::JoinTarget::parse(&room), Ok(ob_net::JoinTarget::Room(_))));
        assert_eq!(ob_net::network_attempts(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_games_status_is_read_and_a_crashed_run_is_marked_over() {
        let dir = std::env::temp_dir().join(format!("ob-launcher-online-conn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
        assert!(read_connection(&id).is_none());
        let mut s = ob_net::ConnStatus::new(false);
        s.phase = ob_net::Phase::Connected;
        s.route = Some(ob_net::Route::Relayed);
        std::fs::write(connection_file(&id), s.to_text()).unwrap();
        assert_eq!(read_connection(&id), Some(s.clone()));
        game_ended(&id);
        assert_eq!(read_connection(&id).unwrap().phase, ob_net::Phase::Ended);
        s.phase = ob_net::Phase::Failed;
        s.reason = "The meeting server did not answer".into();
        std::fs::write(connection_file(&id), s.to_text()).unwrap();
        game_ended(&id);
        assert_eq!(read_connection(&id), Some(s), "a failure keeps its reason");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unusable_choices_are_explained_and_start_nothing() {
        let mut p = OnlinePrefs { on: true, ..Default::default() };
        assert!(p.problem().unwrap().contains("join code"));
        p.code = "nonsense".into();
        assert!(p.problem().is_some() && game_env(&p, Path::new("/x")).iter().all(|(k, _)| k != ENV_HOST && k != ENV_JOIN));
        p.name = " ".into();
        assert!(p.problem().unwrap().contains("name"));
    }

    /// The page's defaults (Join with no code) with verified play on and a server listed: the game gets the trials and
    /// nothing about a room.
    #[test]
    fn time_trials_need_no_join_code() {
        let sv = VpServer { addr: "203.0.113.5:27040".into(), cert: None };
        let p = OnlinePrefs { on: true, name: "Ann".into(), verified: true, servers: vec![sv], ..Default::default() };
        assert!(p.problem().unwrap().contains("join code"));
        let id = Path::new("/data/online-host.id");
        let keys = beside("/data", "online-keys");
        let trials = [(ENV_VERIFIED, "203.0.113.5:27040"), (ENV_KEYS, keys.as_str())];
        let want: Vec<_> = trials.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let env = game_env(&p, id);
        assert!(env.ends_with(&want) && env.iter().all(|(k, _)| k != ENV_JOIN && k != ENV_HOST), "{env:?}");
        // A wrong code: the same trials. No name: the settings are not passed (the game uses its own default).
        assert!(game_env(&OnlinePrefs { code: "nonsense".into(), ..p.clone() }, id).ends_with(&want));
        assert_eq!(game_env(&OnlinePrefs { name: " ".into(), ..p.clone() }, id), want);
        assert!(game_env(&OnlinePrefs { on: false, ..p }, id).is_empty());
    }

    /// The launcher's Play claims the one session first: a second start, from either entry, is refused and names the holder.
    #[test]
    fn play_claims_the_one_session_and_a_second_start_gets_no_room() {
        let dir = std::env::temp_dir().join(format!("ob-launcher-online-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
        let code = ob_net::JoinCode::with_secret("10.0.0.5:27020".parse().unwrap(), ob_net::Secret::from_bits(99)).to_text();
        let p = OnlinePrefs { on: true, name: "Ann".into(), mode: Mode::Join, code, ..Default::default() };
        let rooms = |env: &[(String, String)]| env.iter().any(|(k, _)| k == ENV_HOST || k == ENV_JOIN);
        let (env, busy) = start_env(&p, &id);
        assert!(busy.is_none() && rooms(&env));
        assert!(env.contains(&(ENV_ENTRY.to_string(), "launcher".to_string())));
        let held = session_file(&id).current().expect("claimed for the game");
        assert!((held.entry, held.pending) == (ob_net::session::Entry::Launcher, true));
        // The game it started adopts the claim; a second Play (or the game menu) is refused and names the holder.
        session_file(&id).adopt(ob_net::session::Entry::Launcher, ob_net::session::Kind::Join, 4242).unwrap();
        let (env2, busy2) = start_env(&p, &id);
        assert!(busy2.is_some() && !rooms(&env2), "no second room: {env2:?}");
        assert!(env2.iter().any(|(k, _)| k == ENV_ON), "the game still learns Online is on");
        assert!(busy2.unwrap().0.describe().contains("launcher"));
        // Off: nothing is claimed, nothing is passed.
        session_file(&id).release(4242);
        assert!(start_env(&OnlinePrefs { on: false, ..p }, &id).0.is_empty());
        assert!(session_file(&id).current().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A test counting the process's network attempts holds every other test's launcher socket off until it ends;
    /// its own thread's sockets are not held (they are what it counts).
    #[test]
    fn a_counting_test_holds_the_other_tests_sockets_off() {
        let count = net_count();
        assert!(net_socket().is_none(), "the counting thread's own socket is not held");
        let (tx, rx) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            let _socket = net_socket();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "another test's socket waits");
        drop(count);
        rx.recv_timeout(std::time::Duration::from_secs(30)).expect("and opens once the count ends");
        other.join().unwrap();
    }

    #[test]
    fn the_host_code_is_stable_and_makes_no_network_attempt() {
        let _count = net_count();
        let before = ob_net::network_attempts();
        let dir = std::env::temp_dir().join(format!("ob-launcher-online-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
        let p = OnlinePrefs { mode: Mode::Host, address: "192.168.1.9".into(), ..Default::default() };
        let (a, a_lan) = host_code(&p, &id).unwrap();
        let (b, _) = host_code(&p, &id).unwrap();
        assert_eq!(a, b, "the key and the secret are kept, so the code is");
        assert!(ob_net::JoinCode::parse(&a).is_ok());
        assert!(a.len() <= 17, "a short code: {a}");
        assert!(matches!(ob_net::JoinTarget::parse(&a_lan), Ok(ob_net::JoinTarget::Room(_))));
        // A session that ran used the secret up: the next code is new.
        let mut on = p.clone();
        on.on = true;
        on.name = "Ann".into();
        session_started(&on, &id);
        let (c, _) = host_code(&p, &id).unwrap();
        assert_ne!(a, c, "a new secret for the next hosted session");
        assert_eq!(host_code(&p, &id).unwrap().0, c);
        assert_eq!(ob_net::network_attempts(), before, "the launcher opens no socket");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_lobby_server_is_kept_passed_on_and_checked() {
        let none = OnlinePrefs::default();
        assert!(none.lobby_server.is_empty() && none.lobby_server_problem().is_none(), "none by default");
        assert!(!none.text().contains("lobbyserver x"));
        let code = ob_net::JoinCode::new("203.0.113.7:27020".parse().unwrap(), [9; ob_net::FINGERPRINT_LEN]).to_text();
        let p = OnlinePrefs { on: true, name: "Ann".into(), lobby_server: format!(" {code} "), ..Default::default() };
        assert_eq!(OnlinePrefs::parse(&p.text()).lobby_server, code, "kept without its spaces");
        assert!(p.lobby_server_problem().is_none());
        let vars = p.settings(std::path::Path::new("id")).to_env(None);
        assert!(vars.iter().any(|(k, v)| k == ob_net::session::env::LOBBY_SERVER && *v == code), "the game gets it");
        let bad = OnlinePrefs { lobby_server: "not a code".into(), ..p };
        assert!(bad.lobby_server_problem().is_some());
    }
}

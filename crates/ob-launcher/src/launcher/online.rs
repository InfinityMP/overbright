//! The Online page's data (experimental): what the player chose, kept in `online.txt` beside `launcher.txt`, and what the
//! game is told from it.
//!
//! Online is off by default. With it off the launcher opens no socket, passes the game nothing and the game starts
//! as it always did; the only code here that could reach a network is [`host_code`], and it only reads or writes a
//! key file and formats text.

use std::path::{Path, PathBuf};

/// The environment variables the game reads (`src/bin/game/online_net.rs`).
pub const ENV_NAME: &str = "OVERBRIGHT_ONLINE_NAME";
pub const ENV_JOIN: &str = "OVERBRIGHT_ONLINE_JOIN";
pub const ENV_HOST: &str = "OVERBRIGHT_ONLINE_HOST";
pub const ENV_ADVERTISE: &str = "OVERBRIGHT_ONLINE_ADVERTISE";
pub const ENV_PORTMAP: &str = "OVERBRIGHT_ONLINE_PORTMAP";
pub const ENV_STATUS: &str = "OVERBRIGHT_ONLINE_STATUS";
pub const ENV_RENDEZVOUS: &str = "OVERBRIGHT_ONLINE_RENDEZVOUS";
pub const ENV_RELAY: &str = "OVERBRIGHT_ONLINE_RELAY";
pub const ENV_CONNECTION: &str = "OVERBRIGHT_ONLINE_CONNECTION";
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
    data_dir.join("online-keys")
}

/// The fingerprint of a server certificate as the operator's `ob-server` prints it (the first 16 bytes of the hash, hex),
/// in groups of four so it can be read out and compared by eye.
pub fn server_fingerprint(cert: &[u8; 32]) -> String {
    ob_net::grouped_hex(&cert[..ob_net::FINGERPRINT_LEN])
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn parse_hex32(t: &str) -> Option<[u8; 32]> {
    if t.len() != 64 || !t.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Checks a server address as typed: the address (`IP:PORT`) when it is usable, else what is wrong.
pub fn check_server_address(typed: &str) -> Result<std::net::SocketAddr, String> {
    let t = typed.trim();
    if t.is_empty() {
        return Err("Type the server's address first.".into());
    }
    t.parse::<std::net::SocketAddr>().map_err(|_| {
        if t.parse::<std::net::IpAddr>().is_ok() {
            "The server needs a port: 203.0.113.5:27040.".to_string()
        } else {
            "The server is an IP address and a port, like 203.0.113.5:27040.".to_string()
        }
    })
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
        OnlinePrefs { on: false, name: "Player".into(), mode: Mode::Join, code: String::new(), address: String::new(), portmap: false, rendezvous: String::new(), relay: true, verified: false, servers: Vec::new() }
    }
}

impl OnlinePrefs {
    pub const FILE: &'static str = "online.txt";
    pub const NAME_MAX: usize = 24;

    pub fn text(&self) -> String {
        let mut out = format!(
            "# Online play (experimental).\nonline {}\nname {}\nmode {}\ncode {}\naddress {}\nportmap {}\nrendezvous {}\nrelay {}\nverified {}\n",
            if self.on { "on" } else { "off" },
            one_line(&self.name),
            if self.mode == Mode::Host { "host" } else { "join" },
            one_line(&self.code),
            one_line(&self.address),
            if self.portmap { "on" } else { "off" },
            one_line(&self.rendezvous),
            if self.relay { "on" } else { "off" },
            if self.verified { "on" } else { "off" },
        );
        for sv in &self.servers {
            out.push_str(&format!("server {}{}\n", one_line(&sv.addr).replace(' ', ""), sv.cert.map_or(String::new(), |c| format!(" {}", hex32(&c)))));
        }
        out
    }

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
                Some(("server", v)) => {
                    let mut it = v.split_whitespace();
                    if let Some(a) = it.next().and_then(|a| check_server_address(a).ok()).map(|a| a.to_string())
                        && p.servers.len() < MAX_SERVERS
                        && !p.servers.iter().any(|s| s.addr == a)
                    {
                        p.servers.push(VpServer { addr: a, cert: it.next().and_then(parse_hex32) });
                    }
                }
                _ => {}
            }
        }
        p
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

/// The environment the game is started with: empty with Online off (or nothing usable chosen), so the game does what
/// it always did. A room (host or join) and verified play stand on their own: time trials need no join code.
pub fn game_env(p: &OnlinePrefs, identity: &Path) -> Vec<(String, String)> {
    if !p.on {
        return Vec::new();
    }
    let mut v = if p.problem().is_none() { room_env(p, identity) } else { Vec::new() };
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

/// [`game_env`]'s part for a room: the name, the role and how to connect (the choices are usable).
fn room_env(p: &OnlinePrefs, identity: &Path) -> Vec<(String, String)> {
    let mut v = vec![(ENV_NAME.to_string(), p.name.trim().to_string())];
    match p.mode {
        Mode::Join => v.push((ENV_JOIN.into(), p.code.trim().to_string())),
        Mode::Host => {
            v.push((ENV_HOST.into(), identity.display().to_string()));
            if !p.address.trim().is_empty() {
                v.push((ENV_ADVERTISE.into(), p.address.trim().to_string()));
            }
            if p.portmap {
                v.push((ENV_PORTMAP.into(), "on".into()));
                v.push((ENV_STATUS.into(), status_file(identity).display().to_string()));
            }
        }
    }
    if p.uses_rendezvous() {
        v.push((ENV_RENDEZVOUS.into(), p.rendezvous.trim().to_string()));
        if !p.relay {
            v.push((ENV_RELAY.into(), "off".into()));
        }
    }
    v.push((ENV_CONNECTION.into(), connection_file(identity).display().to_string()));
    v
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            env,
            vec![
                (ENV_NAME.to_string(), "Ann".to_string()),
                (ENV_JOIN.to_string(), code),
                (ENV_CONNECTION.to_string(), "/x/online-connection.txt".to_string())
            ]
        );
        let h = OnlinePrefs { mode: Mode::Host, address: "192.168.1.9".into(), ..p };
        let env = game_env(&h, Path::new("/x/id"));
        assert_eq!(env[1].0, ENV_HOST);
        assert_eq!(env[2], (ENV_ADVERTISE.to_string(), "192.168.1.9".to_string()));
        assert_eq!(env.len(), 4, "port mapping is not asked for unless switched on");
        let m = OnlinePrefs { portmap: true, ..h };
        assert_eq!(OnlinePrefs::parse(&m.text()), m);
        let env = game_env(&m, Path::new("/x/id"));
        assert!(env.contains(&(ENV_PORTMAP.to_string(), "on".to_string())));
        assert!(env.contains(&(ENV_STATUS.to_string(), "/x/online-status.txt".to_string())));
        let j = OnlinePrefs { mode: Mode::Join, ..m };
        assert!(game_env(&j, Path::new("/x/id")).iter().all(|(k, _)| k != ENV_PORTMAP), "only a host asks the router");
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
        assert!(env.contains(&(ENV_KEYS.to_string(), "/data/online-keys".to_string())));
        // The choices round trip; a damaged line is dropped, duplicates and the sixth-plus are ignored.
        assert_eq!(OnlinePrefs::parse(&two.text()), two);
        let junk = format!("verified on\nserver nonsense\nserver 1.2.3.4:5 zz\nserver 1.2.3.4:5\nserver 1.2.3.4:5\n{}", (6..12).map(|i| format!("server 10.0.0.{i}:1\n")).collect::<String>());
        let p = OnlinePrefs::parse(&junk);
        assert_eq!(p.servers.len(), MAX_SERVERS);
        assert_eq!(p.servers[0], VpServer { addr: "1.2.3.4:5".into(), cert: None });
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
            assert!(game_env(&p, id).is_empty(), "{bad}");
        }
        // Off: nothing at all, whatever is typed.
        assert!(game_env(&OnlinePrefs { on: false, ..r }, id).is_empty());
    }

    #[test]
    fn a_hosted_game_with_a_meeting_server_gives_only_the_room_code() {
        let dir = std::env::temp_dir().join(format!("ob-launcher-online-rv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = identity_file(&dir);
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
        assert!(p.problem().is_some() && game_env(&p, Path::new("/x")).is_empty());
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
        let want = [(ENV_NAME, "Ann"), (ENV_VERIFIED, "203.0.113.5:27040"), (ENV_KEYS, "/data/online-keys")];
        let want: Vec<_> = want.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let id = Path::new("/data/online-host.id");
        assert_eq!(game_env(&p, id), want);
        // A wrong code or no name: the same trials (without a name the game uses its own default).
        assert_eq!(game_env(&OnlinePrefs { code: "nonsense".into(), ..p.clone() }, id), want);
        assert_eq!(game_env(&OnlinePrefs { name: " ".into(), ..p.clone() }, id), want[1..]);
        assert!(game_env(&OnlinePrefs { on: false, ..p }, id).is_empty());
    }

    #[test]
    fn the_host_code_is_stable_and_makes_no_network_attempt() {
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
}

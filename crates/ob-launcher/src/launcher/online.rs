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

/// The UDP port a hosted game listens on.
pub const PORT: u16 = 27020;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Host,
    Join,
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
}

impl Default for OnlinePrefs {
    fn default() -> Self {
        OnlinePrefs { on: false, name: "Player".into(), mode: Mode::Join, code: String::new(), address: String::new() }
    }
}

impl OnlinePrefs {
    pub const FILE: &'static str = "online.txt";
    pub const NAME_MAX: usize = 24;

    pub fn text(&self) -> String {
        format!(
            "# Online play (experimental).\nonline {}\nname {}\nmode {}\ncode {}\naddress {}\n",
            if self.on { "on" } else { "off" },
            one_line(&self.name),
            if self.mode == Mode::Host { "host" } else { "join" },
            one_line(&self.code),
            one_line(&self.address),
        )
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
                _ => {}
            }
        }
        p
    }

    /// Whether the game can be started online with these choices (else the page says what is missing).
    pub fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Type your name.".into());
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

/// The environment the game is started with: empty with Online off (or the choices not usable), so the game does
/// what it always did.
pub fn game_env(p: &OnlinePrefs, identity: &Path) -> Vec<(String, String)> {
    if !p.on || p.problem().is_some() {
        return Vec::new();
    }
    let mut v = vec![(ENV_NAME.to_string(), p.name.trim().to_string())];
    match p.mode {
        Mode::Join => v.push((ENV_JOIN.into(), p.code.trim().to_string())),
        Mode::Host => {
            v.push((ENV_HOST.into(), identity.display().to_string()));
            if !p.address.trim().is_empty() {
                v.push((ENV_ADVERTISE.into(), p.address.trim().to_string()));
            }
        }
    }
    v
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
    let ip = match p.address.trim() {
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
            OnlinePrefs { on: true, name: "Ann".into(), mode: Mode::Join, code: code.clone(), address: String::new() };
        assert_eq!(OnlinePrefs::parse(&p.text()), p);
        let env = game_env(&p, Path::new("/x/id"));
        assert_eq!(env, vec![(ENV_NAME.to_string(), "Ann".to_string()), (ENV_JOIN.to_string(), code)]);
        let h = OnlinePrefs { mode: Mode::Host, address: "192.168.1.9".into(), ..p };
        let env = game_env(&h, Path::new("/x/id"));
        assert_eq!(env[1].0, ENV_HOST);
        assert_eq!(env[2], (ENV_ADVERTISE.to_string(), "192.168.1.9".to_string()));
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

//! Where verified play is set up: the launcher's two environment variables (crates/ob-launcher `online.rs`). Both are
//! set only with Online and Verified play on and a server listed; with either missing nothing of this feature exists.
use std::net::SocketAddr;
use std::path::PathBuf;

/// A verified-play server of the player's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    pub(crate) addr: SocketAddr,
    /// The pinned certificate's SHA-256 (None: not contacted yet).
    pub(crate) cert: Option<[u8; 32]>,
}

/// The player's key for a server, when the Online tab already made it (#768): the trials use it as it is.
#[derive(Clone, Debug)]
pub(crate) struct KeyHandle(pub(crate) std::sync::Arc<ob_net::player_key::PlayerKey>);

impl PartialEq for KeyHandle {
    fn eq(&self, o: &Self) -> bool {
        self.0.public() == o.0.public()
    }
}

impl Eq for KeyHandle {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub(crate) servers: Vec<Server>,
    /// The folder of the player's keys.
    pub(crate) keys: PathBuf,
    /// The name the board shows (`OVERBRIGHT_ONLINE_NAME`).
    pub(crate) name: String,
    /// The key of the server the Online tab is on (None: read from `keys`, as the launcher's verified play does).
    pub(crate) key: Option<KeyHandle>,
    /// How long a test lets the server and the link be silent before it gives up: the waits of the client and the
    /// connection's QUIC idle time. None (always, outside tests): the player's own, [`super::net::WAIT`] and
    /// `ob_net::IDLE_TIMEOUT`. A test that runs the game and its server in one process sets it long, as a machine that
    /// does not run the process for a while is not a lost server.
    pub(crate) patience: Option<std::time::Duration>,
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

impl Config {
    /// The set-up from the environment: None unless both variables are set and name a server.
    pub(crate) fn from_env() -> Option<Config> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    /// The server the player is on in the Online tab (#780): its address and pinned key, the profile's name and the
    /// key the Online tab made for it. The privacy notice's file lies beside the keys' folder, as the launcher's.
    pub(crate) fn for_link(addr: SocketAddr, cert: [u8; 32], name: &str, key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>>) -> Config {
        Config {
            servers: vec![Server { addr, cert: Some(cert) }],
            keys: ob_core::platform::dirs::config().join(ob_net::server_choice::KEYS_DIR),
            name: name.to_string(),
            key: key.map(KeyHandle),
            patience: None,
        }
    }

    pub(crate) fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Config> {
        let list = get("OVERBRIGHT_ONLINE_VERIFIED").filter(|s| !s.trim().is_empty())?;
        let keys = PathBuf::from(get("OVERBRIGHT_ONLINE_KEYS").filter(|s| !s.trim().is_empty())?);
        let servers: Vec<Server> = list
            .split(';')
            .filter_map(|e| {
                let (addr, cert) = match e.trim().split_once('@') {
                    Some((a, c)) => (a, parse_hex32(c)),
                    None => (e.trim(), None),
                };
                Some(Server { addr: addr.parse().ok()?, cert })
            })
            .collect();
        if servers.is_empty() {
            return None;
        }
        let name = get("OVERBRIGHT_ONLINE_NAME")
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Player".into());
        Some(Config { servers, keys, name, key: None, patience: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn nothing_without_both_variables_and_a_server() {
        assert!(Config::from_vars(vars(&[])).is_none());
        assert!(Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_VERIFIED", "127.0.0.1:27030")])).is_none());
        assert!(Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_KEYS", "/k")])).is_none());
        assert!(
            Config::from_vars(vars(&[
                ("OVERBRIGHT_ONLINE_VERIFIED", "not an address"),
                ("OVERBRIGHT_ONLINE_KEYS", "/k")
            ]))
            .is_none()
        );
        assert!(
            Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_VERIFIED", " "), ("OVERBRIGHT_ONLINE_KEYS", "/k")])).is_none()
        );
    }

    /// From the launcher's Online page to the game: verified play on and a server listed, everything else as the page
    /// starts (Join with no code). The game has the trials and opens no room.
    #[test]
    fn the_launchers_defaults_with_a_server_give_the_trials_and_no_room() {
        use ob_launcher::launcher::online::{OnlinePrefs, VpServer, game_env};
        let servers = vec![VpServer { addr: "127.0.0.1:27030".into(), cert: Some([0xab; 32]) }];
        let p = OnlinePrefs { on: true, verified: true, servers, ..Default::default() };
        let env = game_env(&p, std::path::Path::new("/data/online-host.id"));
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let c = Config::from_vars(get).expect("time trials are on");
        assert_eq!((c.servers.len(), c.servers[0].cert, c.name.as_str()), (1, Some([0xab; 32]), "Player"));
        assert!(crate::online_net::OnlineConfig::from_vars(get).is_none(), "no room is opened");
    }

    #[test]
    fn the_list_is_read_with_its_pins() {
        let cert = "ab".repeat(32);
        let list: &'static str = Box::leak(format!("127.0.0.1:27030@{cert};10.0.0.2:27030;bad").into_boxed_str());
        let pairs: &'static [(&str, &str)] = Box::leak(
            vec![
                ("OVERBRIGHT_ONLINE_VERIFIED", list),
                ("OVERBRIGHT_ONLINE_KEYS", "/k"),
                ("OVERBRIGHT_ONLINE_NAME", "Ann"),
            ]
            .into_boxed_slice(),
        );
        let c = Config::from_vars(vars(pairs)).unwrap();
        assert_eq!(c.servers.len(), 2);
        assert_eq!(c.servers[0].cert, Some([0xab; 32]));
        assert_eq!(c.servers[1].cert, None);
        assert_eq!(c.name, "Ann");
    }
}

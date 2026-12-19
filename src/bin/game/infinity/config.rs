//! Where Infinity is set up: the environment the Infinity Launcher starts the game with.

/// Set by the Infinity Launcher for every game it starts.
const LAUNCHER: &str = "INFINITY_LAUNCHER";
/// `1`: on without the Launcher (development); `0`: off.
const SWITCH: &str = "OVERBRIGHT_INFINITY";
const IDENTITY: &str = "INFINITY_IDENTITY";
const BEHOLDER: &str = "OVERBRIGHT_BEHOLDER";
const RECORDS: &str = "OVERBRIGHT_RECORDS";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub(crate) identity: String,
    pub(crate) beholder: String,
    /// The meeting server as `HOST:PORT` (`OVERBRIGHT_ONLINE_RENDEZVOUS`, set by the Launcher's entry for the game).
    /// The game names none itself: without it lobbies cannot be made or joined.
    pub(crate) meeting: Option<String>,
    /// The meeting server's relay may be used (`OVERBRIGHT_ONLINE_RELAY`).
    pub(crate) relay: bool,
    /// The records server's address (`OVERBRIGHT_RECORDS`, set by the Launcher's entry too). Without it nothing about
    /// the player's races leaves this computer.
    pub(crate) records: Option<String>,
    /// Where a hosted lobby's key and code are kept, and the records the server has not taken yet.
    pub(crate) home: std::path::PathBuf,
}

impl Config {
    /// `None`: Infinity is off.
    pub(crate) fn from_env() -> Option<Config> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    pub(crate) fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Config> {
        let get = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let on = match get(SWITCH).as_deref() {
            Some("0" | "off") => false,
            Some(_) => true,
            None => get(LAUNCHER).as_deref() == Some("1"),
        };
        on.then(|| Config {
            identity: get(IDENTITY).unwrap_or_else(|| ob_infinity::IDENTITY.into()),
            beholder: get(BEHOLDER).unwrap_or_else(|| ob_infinity::BEHOLDER.into()),
            meeting: get(crate::online_net::env::RENDEZVOUS),
            relay: !matches!(get(crate::online_net::env::RELAY).as_deref(), Some("off" | "0")),
            records: get(RECORDS),
            home: ob_core::platform::dirs::app().join("infinity"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Option<Config> {
        Config::from_vars(|k| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string()))
    }

    #[test]
    fn only_the_launcher_or_the_switch_turns_it_on() {
        assert_eq!(with(&[]), None);
        assert_eq!(with(&[(IDENTITY, "https://id.example"), (LAUNCHER, "0")]), None);
        assert_eq!(with(&[(LAUNCHER, "1"), (SWITCH, "0")]), None);
        let c = with(&[(LAUNCHER, "1")]).unwrap();
        assert_eq!((c.identity.as_str(), c.beholder.as_str()), (ob_infinity::IDENTITY, ob_infinity::BEHOLDER));
        assert!(c.meeting.is_none() && c.relay && c.records.is_none());
        let c = with(&[
            (SWITCH, "1"),
            (IDENTITY, "http://127.0.0.1:7999"),
            (crate::online_net::env::RENDEZVOUS, " meet.example:27021 "),
            (crate::online_net::env::RELAY, "off"),
        ])
        .unwrap();
        assert_eq!(c.identity, "http://127.0.0.1:7999");
        assert_eq!((c.meeting.as_deref(), c.relay), (Some("meet.example:27021"), false));
    }
}

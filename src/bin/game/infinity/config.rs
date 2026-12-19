//! Where Infinity is set up: the environment the Infinity Launcher starts the game with.

/// Set by the Infinity Launcher for every game it starts.
const LAUNCHER: &str = "INFINITY_LAUNCHER";
/// `1`: on without the Launcher (development); `0`: off.
const SWITCH: &str = "OVERBRIGHT_INFINITY";
const IDENTITY: &str = "INFINITY_IDENTITY";
const BEHOLDER: &str = "OVERBRIGHT_BEHOLDER";
const RECORDS: &str = "OVERBRIGHT_RECORDS";
/// The room code of the public lobby to go to at the start (`join`).
const JOIN: &str = "OVERBRIGHT_INFINITY_JOIN";

/// The lobby the Launcher started the game for, if what it says is a room code at all.
pub(super) fn join() -> Option<String> {
    let said = std::env::var(JOIN).ok().filter(|v| !v.trim().is_empty())?;
    let code = room_code(&said);
    if code.is_none() {
        log::warn!("infinity: {JOIN} is not a room code: ignored");
    }
    code
}

/// A room code as the list gives it. Never a code with an address in it, which `JoinTarget` would take too.
fn room_code(said: &str) -> Option<String> {
    let code = said.trim();
    let room = ob_infinity::token::code_shaped(code)
        && matches!(ob_net::JoinTarget::parse(code), Ok(ob_net::JoinTarget::Room(_)));
    room.then(|| code.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub(crate) identity: String,
    pub(crate) beholder: String,
    /// The meeting server as `HOST:PORT` (`OVERBRIGHT_ONLINE_RENDEZVOUS`, `off` for none), else Infinity's. Without one
    /// lobbies cannot be made or joined.
    pub(crate) meeting: Option<String>,
    /// The meeting server's relay may be used (`OVERBRIGHT_ONLINE_RELAY`).
    pub(crate) relay: bool,
    /// The records server's address (`OVERBRIGHT_RECORDS`, `off` for none), else Infinity's. Without it nothing about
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
        if !on {
            return None;
        }
        let identity = get(IDENTITY).unwrap_or_else(|| ob_infinity::IDENTITY.into());
        // Infinity's own servers go with Infinity's accounts: another network (a test's) names its own or has none.
        let ours = ob_infinity::canonical(&identity) == ob_infinity::IDENTITY;
        let server = |var: &str, default: &str| match get(var) {
            Some(v) if v == "off" || v == "0" => None,
            Some(v) => Some(v),
            None => ours.then(|| default.to_string()),
        };
        Some(Config {
            beholder: get(BEHOLDER).unwrap_or_else(|| ob_infinity::BEHOLDER.into()),
            meeting: server(crate::online_net::env::RENDEZVOUS, ob_infinity::MEETING),
            relay: !matches!(get(crate::online_net::env::RELAY).as_deref(), Some("off" | "0")),
            records: server(RECORDS, ob_infinity::RECORDS),
            home: ob_core::platform::dirs::app().join("infinity"),
            identity,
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
    fn only_a_room_code_is_joined() {
        let code = ob_net::RoomCode::generate().to_text();
        assert_eq!(room_code(&format!(" {code} ")), Some(code.clone()));
        let mistyped = format!("{}{}", &code[..12], if code.ends_with('A') { 'B' } else { 'A' });
        for bad in ["", "R7KQ", "203.0.113.5:27020", &code.to_lowercase(), &format!("{code}-X"), &mistyped] {
            assert_eq!(room_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_launcher_or_the_switch_turns_it_on() {
        assert_eq!(with(&[]), None);
        assert_eq!(with(&[(IDENTITY, "https://id.example"), (LAUNCHER, "0")]), None);
        assert_eq!(with(&[(LAUNCHER, "1"), (SWITCH, "0")]), None);
        let c = with(&[(LAUNCHER, "1")]).unwrap();
        assert_eq!((c.identity.as_str(), c.beholder.as_str()), (ob_infinity::IDENTITY, ob_infinity::BEHOLDER));
        assert_eq!(
            (c.meeting.as_deref(), c.records.as_deref()),
            (Some(ob_infinity::MEETING), Some(ob_infinity::RECORDS))
        );
        assert!(c.relay);
        let c = with(&[(LAUNCHER, "1"), (RECORDS, "off"), (crate::online_net::env::RENDEZVOUS, "off")]).unwrap();
        assert!(c.meeting.is_none() && c.records.is_none());
        let c = with(&[
            (SWITCH, "1"),
            (IDENTITY, "http://127.0.0.1:7999"),
            (crate::online_net::env::RENDEZVOUS, " meet.example:27021 "),
            (crate::online_net::env::RELAY, "off"),
        ])
        .unwrap();
        assert_eq!(c.identity, "http://127.0.0.1:7999");
        assert_eq!((c.meeting.as_deref(), c.relay), (Some("meet.example:27021"), false));
        assert_eq!(c.records, None, "another network's players are not sent to Infinity's records");
    }
}

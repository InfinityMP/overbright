//! Making or joining a lobby, on a thread of its own: the name, the keys, the meeting server and the token are all
//! asked over the network, and the game goes on drawing meanwhile.
use super::config::Config;
use crate::online_net::{DEFAULT_PORT, Net, OnlineConfig, Pass, Role};
use ob_infinity::service::Papers;
use ob_infinity::token::{Keyring, audience};
use ob_presence::Feed;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

pub(super) type Started = Result<(Net, Receiver<Feed>), String>;

pub(super) struct Starting {
    pub(super) rx: Receiver<Started>,
    pub(super) public: bool,
}

/// What the game gives its connection: the car driven, every car's name, the tracks.
pub(super) struct Local {
    pub(super) car: u16,
    pub(super) names: Vec<String>,
    pub(super) tracks: ob_server::TrackTable,
}

/// `code`: the lobby to join; `None` makes one.
pub(super) fn begin(
    cfg: Config,
    papers: Papers,
    local: Local,
    code: Option<String>,
    public: bool,
) -> Result<Starting, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let run = move || {
        // Given up while it was under way: the lobby is left at once.
        if let Err(unsent) = tx.send(start(&cfg, &papers, local, code.as_deref()))
            && let Ok((net, _)) = unsent.0
        {
            net.close();
        }
    };
    std::thread::Builder::new().name("infinity lobby".into()).spawn(run).map_err(|e| e.to_string())?;
    Ok(Starting { rx, public })
}

/// The meeting server's address. IPv4 first: that is what most players' routers can be punched through on.
fn meeting(cfg: &Config) -> Result<SocketAddr, String> {
    let Some(host) = &cfg.meeting else {
        return Err("Lobbies are not available yet: this game was not told of a meeting server.".into());
    };
    let found: Vec<SocketAddr> = host
        .to_socket_addrs()
        .map_err(|e| {
            log::warn!("infinity: the meeting server {host}: {e}");
            "The meeting server cannot be found right now.".to_string()
        })?
        .collect();
    found
        .iter()
        .find(|a| a.is_ipv4())
        .or(found.first())
        .copied()
        .ok_or_else(|| "The meeting server has no address.".into())
}

/// A host's check: the joiner brings a token for this very lobby, and goes by the name in it.
fn check(keys: &Keyring, ask: &ob_server::GateAsk<'_>) -> Result<(), String> {
    let Some((_, token)) = ask.build.rsplit_once(' ') else {
        return Err(
            "this lobby is for players signed in to Infinity (start the game from the Infinity Launcher)".into()
        );
    };
    let room = ask.room.ok_or("the lobby is not ready yet: try again in a moment")?;
    let room = ob_net::RoomCode { room: ob_net::RoomId::from_bits(room), secret: ob_net::Secret::from_bits(0) };
    let name = keys.check(token, &audience(&room.room_text()), ob_infinity::unix_now())?;
    if name == ask.name { Ok(()) } else { Err("that name is not the one signed in".into()) }
}

fn start(cfg: &Config, papers: &Papers, local: Local, code: Option<&str>) -> Started {
    let rendezvous = meeting(cfg)?;
    let name = papers.name()?;
    let role = match code {
        Some(c) => {
            Role::Join(ob_net::JoinTarget::parse(c).map_err(|e| format!("That lobby's code cannot be read: {e}."))?)
        }
        None => host_role(&cfg.home).map_err(|e| format!("The lobby cannot be made: {e}."))?,
    };
    // A host needs the keys now; a guest only if the lobby is ever handed to it, and the service fetches them by then.
    let keys = if code.is_none() { papers.keys()? } else { papers.keyring() };
    let asked = papers.clone();
    let online = OnlineConfig {
        name,
        role,
        rendezvous: Some(rendezvous),
        relay: cfg.relay,
        connection_file: None,
        pass: Some(Pass {
            token: Arc::new(move |room| asked.token(room)),
            gate: ob_server::Gate::new(move |ask| check(&keys, ask)),
        }),
    };
    Net::start(&online, local.car, 0x336699, local.names, Some(local.tracks))
}

/// Hosting: a room code nobody has seen before, and the usual port when it is free.
fn host_role(dir: &std::path::Path) -> Result<Role, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let identity = dir.join("host-identity");
    ob_net::RoomCode::generate().save(&ob_net::RoomCode::file_beside(&identity)).map_err(|e| e.to_string())?;
    let free = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)).is_ok();
    let port = if free { DEFAULT_PORT } else { 0 };
    Ok(Role::Host { identity, advertise: None, port, portmap: None, status_file: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_infinity::token::test_issuer::Issuer;
    use ob_server::GateAsk;

    #[test]
    fn the_host_lets_in_who_the_token_names() {
        let issuer = Issuer::new(ob_infinity::IDENTITY, 3);
        let keys = Keyring::new(ob_infinity::IDENTITY);
        let code = ob_net::RoomCode::generate();
        let token = issuer.sign("Ann", &audience(&code.room_text()), ob_infinity::unix_now());
        let ask = |build: &str, name: &str, room: Option<u32>| check(&keys, &GateAsk { build, name, room });
        let room = Some(code.room.bits());
        let hello = format!("0.12.0 {token}");
        assert!(ask(&hello, "Ann", room).is_err(), "no keys yet");
        keys.fill(&issuer.keys()).unwrap();
        assert_eq!(ask(&hello, "Ann", room), Ok(()));
        assert!(ask(&hello, "Bob", room).is_err() && ask(&hello, "ann", room).is_err(), "another name");
        assert!(ask(&hello, "Ann", Some(code.room.bits() ^ 1)).is_err(), "another lobby");
        assert!(ask(&hello, "Ann", None).is_err());
        assert!(ask("0.12.0", "Ann", room).is_err(), "no token");
    }

    #[test]
    fn a_game_without_a_meeting_server_says_so() {
        let cfg = Config {
            identity: String::new(),
            beholder: String::new(),
            meeting: None,
            relay: true,
            records: None,
            home: Default::default(),
        };
        assert!(meeting(&cfg).unwrap_err().contains("not available"));
        let cfg = Config { meeting: Some("127.0.0.1:5".into()), ..cfg };
        assert_eq!(meeting(&cfg).unwrap(), "127.0.0.1:5".parse().unwrap());
    }
}

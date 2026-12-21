//! `trials::config`'s unit tests (were `crates/ob-game/src/trials/config.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::trials::config::*;

fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
}

#[test]
fn nothing_without_both_variables_and_a_server() {
    assert!(Config::from_vars(vars(&[])).is_none());
    assert!(Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_VERIFIED", "127.0.0.1:27030")])).is_none());
    assert!(Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_KEYS", "/k")])).is_none());
    assert!(
        Config::from_vars(vars(&[("OVERBRIGHT_ONLINE_VERIFIED", "not an address"), ("OVERBRIGHT_ONLINE_KEYS", "/k")]))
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
    assert!(ob_online::net::OnlineConfig::from_vars(get).is_none(), "no room is opened");
}

#[test]
fn the_list_is_read_with_its_pins() {
    let cert = "ab".repeat(32);
    let list: &'static str = Box::leak(format!("127.0.0.1:27030@{cert};10.0.0.2:27030;bad").into_boxed_str());
    let pairs: &'static [(&str, &str)] = Box::leak(
        vec![("OVERBRIGHT_ONLINE_VERIFIED", list), ("OVERBRIGHT_ONLINE_KEYS", "/k"), ("OVERBRIGHT_ONLINE_NAME", "Ann")]
            .into_boxed_slice(),
    );
    let c = Config::from_vars(vars(pairs)).unwrap();
    assert_eq!(c.servers.len(), 2);
    assert_eq!(c.servers[0].cert, Some([0xab; 32]));
    assert_eq!(c.servers[1].cert, None);
    assert_eq!(c.name, "Ann");
}

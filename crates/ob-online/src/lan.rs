//! The local network's discovery port (moved with the online client from the game's LAN lobby,
//! crates/ob-game/src/menus/lan_lobby.rs, which re-exports it).

/// The lobby query's port, and the one a hosted game answers on (tests use one of their own).
pub fn discovery_port() -> u16 {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(p) = TEST_DISCOVERY.with(|c| c.get()) {
        return p;
    }
    // The developer harness's two-process check (scripts/checks/online_two_hosts.sh, case lan-lobby) names a port of its
    // own, so it never takes the game's. Without the harness build the variable is not read.
    #[cfg(feature = "dev-harness")]
    if let Some(p) = std::env::var("OB_LOBBY_DISCOVERY_PORT").ok().and_then(|v| v.trim().parse::<u16>().ok()) {
        return p;
    }
    ob_net::discovery::DISCOVERY_PORT
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static TEST_DISCOVERY: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
}

//! The online tests' patient waits (moved with the online client from the game's test module, src/bin/game/tests/mod.rs;
//! the game's tests re-export every item here). Built for this crate's own tests and, through the `test-hooks` feature
//! the game's dev-dependency turns on, for the game's test binary; never in a shipped or harness build.

/// How long a test with a game and a verified-play server in one process lets either end be silent. The waits of the
/// connection are wall clock (QUIC's idle time, the client's read waits, the server's sign-in and idle times), and a
/// machine that does not run the test process for a while (a loaded gate, a debugger) stops both ends at once, which a
/// lost server cannot be told from. The tests give them minutes; a test of the lost server itself does not use this.
pub const PATIENCE: std::time::Duration = std::time::Duration::from_secs(600);

/// Whether the online tests run with patient waits (the default of every test process, see [`calm_net`]).
static CALM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Every online test runs with both ends of its connections in this process, and the connections' waits are wall clock
/// (QUIC's idle time of 6 s, the server's hello and join steps, its wait for a closing connection to take the last
/// bytes). A machine that does not run the test process for a few seconds (a loaded gate) stops both ends at once, which
/// a lost peer cannot be told from, and the test fails with a closed connection or a join that ran out. So the process's
/// connections get [`PATIENCE`] (`ob_net::set_test_idle`, [`patient_cfg`]); the tests of the lost peer itself give
/// their own server [`real_timing`]. Called by `Game::new`, once.
pub fn calm_net() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ob_net::set_test_idle(Some(PATIENCE));
        ob_net::verified::set_test_witness_stall(Some(PATIENCE));
        CALM.store(true, std::sync::atomic::Ordering::SeqCst);
    });
}

/// `config` with the server's waits for the joiners and for a closing connection given patience (a server with
/// [`real_timing`] does not take this).
pub fn patient_cfg(mut config: ob_server::ServerConfig) -> ob_server::ServerConfig {
    // Tests with bots and no `Game` start their server here first.
    calm_net();
    config.hello_timeout_us = PATIENCE.as_micros() as u64;
    config.join_cap_us = PATIENCE.as_micros() as u64;
    config.close_wait_us = 10_000_000;
    config.close_linger_us = 300_000;
    // How long a race waits for a player who has not loaded, has not finished or is coming back, a challenge for its answer
    // and the shared world for a player's key: a loaded machine is slow to do each. A test of one of these times sets its
    // own.
    let normal = ob_server::ServerConfig::default();
    for (wait, default) in [
        (&mut config.load_timeout_us, normal.load_timeout_us),
        (&mut config.straggler_timeout_us, normal.straggler_timeout_us),
        (&mut config.resume_grace_us, normal.resume_grace_us),
        (&mut config.challenge_expiry_us, normal.challenge_expiry_us),
        (&mut config.world_key_wait_us, normal.world_key_wait_us),
    ] {
        if *wait == default {
            *wait = PATIENCE.as_micros() as u64;
        }
    }
    config
}

/// Gives `server` the product's own waits (QUIC's 6 s idle time for its connections, its 5 s hello): for a test of a lost
/// or stalled peer, as the closing of the connection is the thing it looks at. Only this server's connections have them;
/// the process's patience stays, as other online tests run beside this one.
pub fn real_timing(server: &mut ob_server::Server) {
    calm_net();
    server.idle = Some(ob_net::IDLE_TIMEOUT);
}

thread_local! {
    /// When this test thread last stepped a game, the stalls it lived through, and when the last one ended.
    static LAST_STEP: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static STALLED_FOR: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    static STALLED_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// A game is about to step. A gap of over a second since the thread's last step means the test process was not run (a
/// loaded machine, a debugger) or a step took that long: the game's own wall-clock waits for the server (the Server
/// Lobby's, the look-up's, the world entry's, the host's silence) would count it against a server that was stopped too.
/// The gap is noted ([`stall_credit`], [`just_stalled`]).
pub fn note_step() {
    if !CALM.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let now = std::time::Instant::now();
    if let Some(last) = LAST_STEP.with(|l| l.replace(Some(now))) {
        let gap = now.saturating_duration_since(last);
        if gap > std::time::Duration::from_secs(1) {
            STALLED_FOR.with(|s| s.set(s.get() + gap));
            STALLED_AT.with(|s| s.set(Some(now)));
        }
    }
}

/// The time this thread's test has lived through in stalls: added to a wall-clock wait of the game's.
pub fn stall_credit() -> std::time::Duration {
    STALLED_FOR.with(|s| s.get())
}

/// A stall ended a moment ago: what a server was silent about for the length of it is not yet a lost server.
pub fn just_stalled() -> bool {
    STALLED_AT.with(|s| s.get()).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(4))
}

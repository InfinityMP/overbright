//! `ob-server`: Overbright's own online server as a program.
//!
//!   ob-server [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--rendezvous [--max-rooms N]] [--relay [--max-channels N] [--channels-per-address N]] [--no-long-codes] [--max-players N] [--room-capacity N] [--countdown SECS]
//!
//! `--rendezvous` runs a meeting server instead (no rooms of its own): hosts register the room part of their code with
//! it and joiners look it up. It never learns the secret part of a code; only `--port`, `--bind`, `--identity` and
//! `--max-rooms` apply. Anyone can run one; the game contains no address of one.
//!
//! `--relay` is a meeting server that also forwards the packets of players who cannot reach their host directly (the
//! host and the joiner both talk to it, on the same UDP port). It forwards only what the games encrypt, so it cannot
//! read or take over a join; it opens a channel only for an address that looked the room up, and only to that room's
//! host; channels and bytes per channel are capped. Nothing is built into the game: players type its address.
//!
//! Prints the codes players enter, and a new one when five wrong tries renewed it. Nothing is stored except the
//! identity file, when `--identity` is given (it and a `FILE.secret` beside it keep the codes the same across restarts;
//! a renewed code is written there). Stop with Ctrl-C.

use ob_server::{Server, ServerConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn usage() -> ! {
    eprintln!(
        "usage: ob-server [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--rendezvous [--max-rooms N]] [--relay [--max-channels N] [--channels-per-address N]] [--no-long-codes] [--max-players N] [--room-capacity N] [--countdown SECS]\n\
         \n  --port N           UDP port to listen on (default 27020)\n  --bind ADDR        address to listen on (default 0.0.0.0)\n  \
         --advertise IP     the address players reach this server at, for the join code (default: the bind address)\n  \
         --identity FILE    keep the server's key and certificate in FILE (a stable join code); made if missing\n  \
         --rendezvous       run a meeting server: maps the room part of a code to the host's address (rate limited per\n                     address, entries end when the host leaves or after 24 h); no rooms, no secret\n  \
         --relay            run a meeting server that also relays encrypted traffic between a joiner and its host (same port; channels
                     only for addresses that looked the room up; capped per address, per room, in all and in bytes per second)
  \
         --max-channels N   with --relay: most channels open at once (default 1024)
  \
         --channels-per-address N  with --relay: most channels one address may hold (default 8)
  \
         --max-rooms N      with --rendezvous: most room parts held at once (default 4096)\n  \
         --no-long-codes    long codes only take a dropped player's slot back (a long code lets in anybody who\n                     can reach the server; the room code's secret is checked only without them)\n  \
         --max-players N    most players at once (default 64)\n  --room-capacity N  most players in a room (default and highest 8)\n  \
         --countdown SECS   seconds from \"everyone is ready\" to the green (default 14; the start scene needs about 11)"
    );
    std::process::exit(2)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let mut port = 27020u16;
    let mut bind = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut advertise: Option<IpAddr> = None;
    let mut identity: Option<std::path::PathBuf> = None;
    let mut long_codes = true;
    let mut rendezvous = false;
    let mut relay = false;
    let mut relay_cfg = ob_server::RelayConfig::default();
    let mut max_rooms: Option<usize> = None;
    let mut code_file: Option<std::path::PathBuf> = None;
    let mut cfg = ServerConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--port" => port = val().parse().unwrap_or_else(|_| usage()),
            "--bind" => bind = val().parse().unwrap_or_else(|_| usage()),
            "--advertise" => advertise = Some(val().parse().unwrap_or_else(|_| usage())),
            "--identity" => identity = Some(val().into()),
            "--no-long-codes" => long_codes = false,
            "--rendezvous" => rendezvous = true,
            "--relay" => relay = true,
            "--max-channels" => relay_cfg.max_channels = val().parse().unwrap_or_else(|_| usage()),
            "--channels-per-address" => relay_cfg.max_per_address = val().parse().unwrap_or_else(|_| usage()),
            "--max-rooms" => max_rooms = Some(val().parse().unwrap_or_else(|_| usage())),
            "--max-players" => cfg.max_players = val().parse().unwrap_or_else(|_| usage()),
            "--room-capacity" => {
                cfg.room_capacity = val().parse().unwrap_or_else(|_| usage());
                if cfg.room_capacity > ob_net_proto::limits::MAX_ROOM_PLAYERS {
                    eprintln!("ob-server: a room holds at most {} players (a race grid has that many slots)", ob_net_proto::limits::MAX_ROOM_PLAYERS);
                    std::process::exit(2);
                }
            }
            "--countdown" => {
                let s: f64 = val().parse().unwrap_or_else(|_| usage());
                if !(1.0..=120.0).contains(&s) {
                    usage()
                }
                cfg.countdown_us = (s * 1.0e6) as u64;
            }
            _ => usage(),
        }
    }
    if rendezvous || relay {
        run_rendezvous(SocketAddr::new(bind, port), identity, max_rooms, relay.then_some(relay_cfg));
        return;
    }
    let mut server = Server::new(SocketAddr::new(bind, port));
    server.config = cfg;
    server.accept_long_codes = long_codes;
    if let Some(p) = identity {
        match ob_net::ServerIdentity::load_or_create(&p) {
            Ok(i) => {
                server.identity = Some(i);
                let f = ob_net::RoomCode::file_beside(&p);
                match ob_net::RoomCode::load_or_create(&f) {
                    Ok(c) => {
                        server.code = Some(c);
                        code_file = Some(f);
                    }
                    Err(e) => {
                        eprintln!("ob-server: {e}");
                        std::process::exit(1);
                    }
                }
            }
            Err(e) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
        }
    }
    let handle = match server.start() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("ob-server: could not start: {e}");
            std::process::exit(1);
        }
    };
    let ip = advertise.unwrap_or(if bind.is_unspecified() { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { bind });
    println!("ob-server listening on {}", handle.local_addr());
    println!("join code: {}", handle.join_code(ip).to_text());
    println!("room code (same network): {}", handle.room_code().to_text());
    if long_codes {
        println!("0.10.0 long code (also accepted): {}", handle.long_join_code(ip).to_text());
    }
    if advertise.is_none() && bind.is_unspecified() {
        println!("(the code names {ip}; give --advertise PUBLIC_IP for the address players reach you at)");
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(async {
        let stop = wait_for_stop();
        tokio::pin!(stop);
        let mut seen = 0;
        let mut every = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = &mut stop => break,
                _ = every.tick() => {
                    let st = handle.code_status();
                    if st.renewals != seen {
                        seen = st.renewals;
                        println!(
                            "code renewed ({} failed tries): join code {}, room code {}",
                            st.failed_tries,
                            handle.join_code(ip).to_text(),
                            st.code.to_text()
                        );
                        if let Some(f) = &code_file {
                            if let Err(e) = st.code.save(f) {
                                eprintln!("ob-server: {}: {e}", f.display());
                            }
                        }
                    }
                }
            }
        }
    });
    println!("stopping");
    handle.stop();
}

async fn wait_for_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// The meeting server: prints its address, runs until stopped.
fn run_rendezvous(bind: SocketAddr, identity: Option<std::path::PathBuf>, max_rooms: Option<usize>, relay: Option<ob_server::RelayConfig>) {
    let mut rv = ob_server::Rendezvous::new(bind);
    rv.relay = relay;
    if let Some(n) = max_rooms {
        rv.config.max_registrations = n;
    }
    if let Some(p) = identity {
        match ob_net::ServerIdentity::load_or_create(&p) {
            Ok(i) => rv.identity = Some(i),
            Err(e) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
        }
    }
    let handle = match rv.start() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("ob-server: could not start: {e}");
            std::process::exit(1);
        }
    };
    println!("ob-server meeting server (rendezvous) listening on {}", handle.local_addr());
    println!("players enter this address in the game's rendezvous field; it never sees a room's secret");
    if relay.is_some() {
        println!("relay on: it forwards encrypted traffic on the same port for players who cannot reach their host directly");
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(async {
        // With the relay on, a line whenever what it carried changed (operators, and the router test network that
        // checks a punched race sent nothing through it).
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(2));
        let mut last = None;
        let stop = wait_for_stop();
        tokio::pin!(stop);
        loop {
            tokio::select! {
                _ = &mut stop => break,
                _ = tick.tick(), if relay.is_some() => {
                    let (st, channels, hosts) = handle.relay_state();
                    let now = (st.opened, st.forwarded, st.bytes, channels, hosts);
                    if last != Some(now) {
                        println!(
                            "relay: opened={} forwarded={} bytes={} channels={} hosts={}",
                            st.opened, st.forwarded, st.bytes, channels, hosts
                        );
                        last = Some(now);
                    }
                }
            }
        }
    });
    println!("stopping");
    handle.stop();
}

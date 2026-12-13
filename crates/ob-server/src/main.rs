//! `ob-server`: Overbright's own online server as a program.
//!
//!   ob-server [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--max-players N] [--room-capacity N] [--countdown SECS]
//!
//! Prints the join code players enter. Nothing is stored except the identity file, when `--identity` is given
//! (it keeps the join code the same across restarts). Stop with Ctrl-C.

use ob_server::{Server, ServerConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn usage() -> ! {
    eprintln!(
        "usage: ob-server [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--max-players N] [--room-capacity N] [--countdown SECS]\n\
         \n  --port N           UDP port to listen on (default 27020)\n  --bind ADDR        address to listen on (default 0.0.0.0)\n  \
         --advertise IP     the address players reach this server at, for the join code (default: the bind address)\n  \
         --identity FILE    keep the server's key and certificate in FILE (a stable join code); made if missing\n  \
         --max-players N    most players at once (default 64)\n  --room-capacity N  most players in a room (default 8)\n  \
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
    let mut cfg = ServerConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--port" => port = val().parse().unwrap_or_else(|_| usage()),
            "--bind" => bind = val().parse().unwrap_or_else(|_| usage()),
            "--advertise" => advertise = Some(val().parse().unwrap_or_else(|_| usage())),
            "--identity" => identity = Some(val().into()),
            "--max-players" => cfg.max_players = val().parse().unwrap_or_else(|_| usage()),
            "--room-capacity" => cfg.room_capacity = val().parse().unwrap_or_else(|_| usage()),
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
    let mut server = Server::new(SocketAddr::new(bind, port));
    server.config = cfg;
    if let Some(p) = identity {
        match ob_net::ServerIdentity::load_or_create(&p) {
            Ok(i) => server.identity = Some(i),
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
    if advertise.is_none() && bind.is_unspecified() {
        println!("(the code names {ip}; give --advertise PUBLIC_IP for the address players reach you at)");
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(wait_for_stop());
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

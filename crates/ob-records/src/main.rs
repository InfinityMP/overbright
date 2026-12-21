//! `ob-records`: the server of docs/developing/infinity.md as a program.
use ob_records::flood::{Flood, Mode};
use ob_records::{App, store::Store};
use std::net::SocketAddr;
use std::path::PathBuf;

const USAGE: &str = "usage: ob-records --db FILE --url URL [--bind ADDR:PORT] [--identity URL]
                  [--meeting ADDR:PORT [--meeting-identity FILE] [--relay]] [--flood off|watch|enforce]
       ob-records export NAME --db FILE     everything kept of a player, as JSON
       ob-records delete NAME --db FILE     forget a player
       ob-records backup TO --db FILE       a copy of the database, also while the server runs

  --db FILE                the one SQLite file (made if missing)
  --url URL                this server's public address, as the games are told it: players' tokens are for it
  --bind ADDR:PORT         where to listen for HTTP, behind your TLS proxy (default 127.0.0.1:7300)
  --identity URL           the Identity Provider whose accounts play here (default: Infinity's)
  --meeting ADDR:PORT      also run the meeting server lobbies are found through, on this UDP port
  --meeting-identity FILE  keep its certificate in FILE (made if missing)
  --relay                  the meeting server also relays for players who cannot reach their host directly
  --flood MODE             players who flood the server: watch (the default) logs them, enforce kicks them, off
                           ignores them; also OVERBRIGHT_FLOOD=MODE (the flag wins)";

fn fail(why: impl std::fmt::Display) -> ! {
    eprintln!("ob-records: {why}");
    std::process::exit(1)
}

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2)
}

#[derive(Default)]
struct Args {
    command: Option<(String, String)>,
    db: Option<PathBuf>,
    url: Option<String>,
    bind: Option<SocketAddr>,
    identity: Option<String>,
    meeting: Option<SocketAddr>,
    meeting_identity: Option<PathBuf>,
    relay: bool,
    flood: Option<Mode>,
}

fn args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match x.as_str() {
            "export" | "delete" | "backup" if a.command.is_none() => a.command = Some((x.clone(), val())),
            "--db" => a.db = Some(val().into()),
            "--url" => a.url = Some(val()),
            "--bind" => a.bind = Some(val().parse().unwrap_or_else(|_| usage())),
            "--identity" => a.identity = Some(val()),
            "--meeting" => a.meeting = Some(val().parse().unwrap_or_else(|_| usage())),
            "--meeting-identity" => a.meeting_identity = Some(val().into()),
            "--relay" => a.relay = true,
            "--flood" => a.flood = Some(val().parse().unwrap_or_else(|_| usage())),
            _ => usage(),
        }
    }
    a
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let a = args();
    let Some(db) = a.db else { usage() };
    if a.command.is_some() && !db.is_file() {
        fail(format!("{} is not there", db.display()));
    }
    let mut store = Store::open(&db).unwrap_or_else(|e| fail(format!("{}: {e}", db.display())));
    if let Some((what, arg)) = a.command {
        match what.as_str() {
            "export" => match store.export(&arg).unwrap_or_else(|e| fail(e)) {
                Some(v) => println!("{v:#}"),
                None => fail("no such player"),
            },
            "delete" if store.delete(&arg).unwrap_or_else(|e| fail(e)) => println!("{arg} is forgotten"),
            "delete" => fail("no such player"),
            _ if std::path::Path::new(&arg).exists() => fail(format!("{arg} is there already")),
            _ => store.backup(std::path::Path::new(&arg)).unwrap_or_else(|e| fail(e)),
        }
        return;
    }
    let Some(url) = a.url else { usage() };
    if a.meeting.is_none() && (a.relay || a.meeting_identity.is_some()) {
        usage()
    }
    let mode = match (a.flood, std::env::var("OVERBRIGHT_FLOOD")) {
        (Some(m), _) => m,
        (None, Ok(v)) => v.parse().unwrap_or_else(|_| fail(format!("OVERBRIGHT_FLOOD={v}: not off, watch or enforce"))),
        (None, Err(_)) => Mode::default(),
    };
    let flood = Flood::new(mode);
    flood.watch();
    log::info!("flooding rule: {mode}");
    let meeting = a.meeting.map(|at| {
        let mut rv = ob_server::Rendezvous::new(at);
        rv.relay = a.relay.then(ob_server::RelayConfig::default);
        if mode != Mode::Off {
            rv.gate = Some(flood.clone());
        }
        rv.identity =
            a.meeting_identity.map(|f| ob_net::ServerIdentity::load_or_create(&f).unwrap_or_else(|e| fail(e)));
        let h = rv.start().unwrap_or_else(|e| fail(format!("meeting server: {e}")));
        log::info!("meeting server on UDP {}{}", h.local_addr(), if a.relay { ", with the relay" } else { "" });
        h
    });
    let identity = a.identity.unwrap_or_else(|| ob_infinity::IDENTITY.into());
    let app = App::with_flood(store, &url, &identity, flood);
    app.watch_keys(&identity);
    let bind = a.bind.unwrap_or(SocketAddr::from(([127, 0, 0, 1], 7300)));
    let l = std::net::TcpListener::bind(bind).unwrap_or_else(|e| fail(format!("{bind}: {e}")));
    log::info!("records of {url} in {}, on http://{bind}", db.display());
    let served = ob_records::serve(app, l, stopped());
    if let Some(m) = meeting {
        m.stop();
    }
    if let Err(e) = served {
        fail(e);
    }
}

async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

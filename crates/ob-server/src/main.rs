//! `ob-server`: Overbright's own online server as a program.
//!
//!   ob-server [prepare] [--game-dir DIR] [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--verified --store FILE [--max-run BYTES] [--retain-days N] [--worker PATH] [--workers N] [--queue N] [--daily-seed HEX] [--weak-sandbox]] [--rendezvous [--max-rooms N]] [--relay [--max-channels N] [--channels-per-address N]] [--no-long-codes] [--name TEXT] [--no-query] [--max-players N] [--room-capacity N] [--countdown SECS] [--no-chat] [--chat-ban FINGERPRINT]... [--game-rooms [--max-games N]] [--world ...] [--ban FINGERPRINT]... [--ban-file FILE] [--name-filter FILE]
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
//! `ob-server sandbox-check` starts the verify worker as the server does and says whether its lockdown (Landlock, the
//! system-call allowlist) is complete in this environment (a container runtime can block it).
//! `ob-server prepare --game-dir DIR` checks the operator's own copy of the game and reads the data the simulation
//! needs from it (the track table), then prints what it found; with `--game-dir DIR` (or `OVERBRIGHT_SERVER_GAME_DIR`)
//! a running server uses that data for the minimum lap time and route progress checks. Without it the server says what
//! is missing and runs with the checks that need no game data (docs/developing/operator-data.md).
//!
//! `--verified --store FILE` runs a verified-play server instead (0.12): players sign in with a key their game made
//! for this server and submit run files, kept in the SQLite file FILE by content hash. Use `--identity` so the server
//! keeps its certificate: a player's key belongs to the certificate, so a new one makes every player new. With
//! `--game-dir DIR` it also offers time trials and a daily run (#733, docs/developing/trials.md): attempts, runs
//! re-simulated by the locked-down `ob-verify-worker` (`--worker`, beside this program by default; `--workers N` at
//! once, `--queue N` waiting), boards and ghosts.
//!
//! A lobby or world server given `--store FILE` (without `--verified`) offers the same on its own address (#991): the
//! socket also answers verified play, with the same certificate, its own limits and its own thread; `--game-dir` then
//! also turns the trials on. Without `--store` it answers the game's protocol only.
//!
//! Prints the codes players enter, and a new one when five wrong tries renewed it. Nothing is stored except the
//! identity file, when `--identity` is given (it and a `FILE.secret` beside it keep the codes the same across restarts;
//! a renewed code is written there). Stop with Ctrl-C.

use ob_server::{Server, ServerConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// `ob-server sandbox-check [--worker PATH] [--game-dir DIR]`: starts the verify worker the way the server starts it for a
/// run (same options, `--require-sandbox`) on a request that is not a run, and prints the layers of its lockdown (Landlock,
/// the system-call allowlist). Exit 0 only when both are in force here: a container runtime or a kernel that blocks them
/// makes the server refuse every run, and this says so before a player finds out. It needs no game files.
fn sandbox_check(mut args: impl Iterator<Item = String>, mut game_dir: Option<std::path::PathBuf>) {
    use ob_verify_worker::pool::{WorkerCommand, WorkerLimits, run_one};
    let mut worker: Option<std::path::PathBuf> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--worker" => worker = args.next().map(Into::into),
            "--game-dir" => game_dir = args.next().map(Into::into),
            _ => usage(),
        }
    }
    let program = worker.unwrap_or_else(|| {
        let me = std::env::current_exe().unwrap_or_default();
        me.with_file_name(if cfg!(windows) { "ob-verify-worker.exe" } else { "ob-verify-worker" })
    });
    if !program.is_file() {
        eprintln!("ob-server: the verify worker {} is missing (give --worker PATH)", program.display());
        std::process::exit(1);
    }
    // The folder the worker may read: the operator's copy when there is one, else the worker's own folder.
    let data = game_dir.or_else(|| program.parent().map(Into::into)).unwrap_or_else(|| ".".into());
    let cmd = WorkerCommand { program: program.clone(), args: vec!["--data".into(), data.into_os_string(), "--require-sandbox".into()] };
    let v = run_one(&cmd, &WorkerLimits::default(), b"this is not a run file\n");
    let words = v.sandbox.join("; ");
    println!("verify worker {}: {words}", program.display());
    let has = |w: &str| v.sandbox.iter().any(|x| x.starts_with(w));
    let refused_for_sandbox = v.report.verdict.words().contains("sandbox");
    if v.sandbox.is_empty() || refused_for_sandbox || !has("landlock: files read-only") || !has("seccomp: system-call allowlist") {
        eprintln!(
            "ob-server: the worker's lockdown is NOT complete here, so the server would refuse every run ({}; {})",
            v.report.verdict.words(),
            v.log.trim()
        );
        std::process::exit(1);
    }
    println!("sandbox: complete (a request that is not a run is refused in words: {})", v.report.verdict.words());
}

/// `--idle-timeout`'s default: a minute without a word (a game pings twice a second).
const DEFAULT_IDLE_TIMEOUT_US: u64 = 60_000_000;

fn usage() -> ! {
    if let Some(why) = ob_server::option_words::problem() {
        eprintln!("ob-server: {why}");
        std::process::exit(2)
    }
    eprintln!(
        "usage: ob-server players|export|delete|ban|unban|bans|prune|backup --store FILE ... (the operator kit: docs/running-a-server.md)\n       ob-server admin [--socket PATH | --ssh USER@HOST] [--json] COMMAND   (a running server's admin socket: ob-server admin --help)\n       ob-server sandbox-check [--worker PATH] [--game-dir DIR]   (is the verify worker's lockdown complete here?)\n       ob-server [prepare] [--game-dir DIR] [--port N] [--bind ADDR] [--advertise IP] [--identity FILE] [--verified --store FILE [--max-run BYTES] [--retain-days N] [--worker PATH] [--workers N] [--queue N] [--daily-seed HEX] [--weak-sandbox]] [--rendezvous [--max-rooms N]] [--relay [--max-channels N] [--channels-per-address N]] [--no-long-codes] [--name TEXT] [--no-query] [--max-players N] [--room-capacity N] [--countdown SECS] [--no-chat] [--chat-ban FINGERPRINT]... [--world-chat-rate N] [--report-log FILE] [--report-url URL] [--report-lines N] [--game-rooms [--max-games N] [--rooms-per-address N]] [--player-bandwidth KIB] [--pose-batch-ms N] [--max-message BYTES] [--idle-timeout SECS] [--world [--world-capacity N] [--world-instances N] [--world-pose-cap N] [--world-key-wait SECS]] [--traffic shared|ghost|local] [--hub] [--ban FINGERPRINT]... [--ban-file FILE] [--name-filter FILE] [--accept-build BUILD]... [--reset-notice-file FILE] [--no-challenges] [--store FILE [verified-play options]]\n       ob-server --config FILE [--check-config] [other options]   (lobby and world servers: docs/running-a-lobby-server.md)\n\
         \n  --port N           UDP port to listen on (default 27020)\n  --bind ADDR        address to listen on (default 0.0.0.0)\n  \
         --advertise IP     the address players reach this server at, for the join code (default: the bind address)\n  \
         --game-dir DIR     the folder of your own copy of Need for Speed Underground 2 (or OVERBRIGHT_SERVER_GAME_DIR): with it the\n                     server also refuses a finish under the track's minimum lap time and one without the route's progress\n  \
         --identity FILE    keep the server's key and certificate in FILE (a stable join code); made if missing\n  \
         --rendezvous       run a meeting server: maps the room part of a code to the host's address (rate limited per\n                     address, entries end when the host leaves or after 24 h); no rooms, no secret\n  \
         --relay            run a meeting server that also relays encrypted traffic between a joiner and its host (same port; channels
                     only for addresses that looked the room up; capped per address, per room, in all and in bytes per second)
  \
         --max-channels N   with --relay: most channels open at once (default 1024)
  \
         --channels-per-address N  with --relay: most channels one address may hold (default 8)
  \
         --verified         run a verified-play server: players sign in with their own per-server key and submit\n                     run files (needs --store; keep --identity so players keep their keys)\n  \
         --store FILE       with --verified: the SQLite file of players, runs and results (made if missing, owner-only)\n  \
         --max-run BYTES    with --verified: the largest run file taken (default 4194304)\n  \
         --retain-days N    with --verified: delete players not seen for N days with their runs (default 365; 0 keeps everything)\n  \
         with --verified and --game-dir: time trials and a daily run, re-simulated by the verify worker:\n  \
         --worker PATH      the ob-verify-worker program (default: the one beside ob-server)\n  \
         --workers N        runs re-simulated at once, one CPU core each (default: half the cores)\n  \
         --queue N          runs waiting for a worker; past it players are told to submit later (default 64)\n  \
         --daily-seed HEX   the daily run's seed, 64 hex digits (default: made once and kept in the store)\n  \
         --weak-sandbox     verify even where the kernel lacks a sandbox layer (Landlock); not recommended\n  \
         --max-rooms N      with --rendezvous: most room parts held at once (default 4096)\n  \
         --no-long-codes    long codes only take a dropped player's slot back (a long code lets in anybody who\n                     can reach the server; the room code's secret is checked only without them)\n  \
         --name TEXT        the server's name as the server-info query tells it (up to 24 characters the game's font draws)\n  \
         --no-query         do not answer the server-info query (players' Servers screen then cannot see this server without joining)\n  \
         --max-players N    most players at once (default 64)\n  --room-capacity N  most players in a room (default and highest 8)\n  \
         --countdown SECS   seconds from \"everyone is ready\" to the green (default 14; the start scene needs about 11)\n  \
         --no-chat          offer no typed chat in the rooms\n  \
         --no-challenges    offer no player challenges (version 6)\n  \
         --chat-ban FP      refuse chat from the key with this fingerprint (as the log writes it); repeat for more\n  \
         --game-rooms       hosts create lobby games here, each with a join code this server makes and resolves,\n                     and players see the server's list of games (protocol version 5)\n  \
         --max-games N      with --game-rooms: most rooms at once (default 16)\n  \
         --rooms-per-address N  with --game-rooms: most rooms one address holds open (default 2)\n  \
         --player-bandwidth KIB  KiB per second each player may send, every message counted (default 8, at least 4)\n  \
         --max-message BYTES  the longest control message taken (default and highest 4096, at least 1024)\n  \
         --idle-timeout SECS  close a connection nothing was heard from for this long (default 60; 0 never)\n  \
         --world            run the shared world: free roam with no host, in instances\n  \
         --world-capacity N  with --world: most players in one world instance (default 64)\n  \
         --world-instances N  with --world: most instances; a full one sends new players to the next (default 4)\n  \
         --pose-batch-ms N  how long a pose may wait to leave with others for the same player in one datagram (default 20, 0..200)\n  \
         --world-pose-cap N  with --world: most poses a second one player is sent, nearest players first (default 240, 0: no cap)\n  \
         --traffic MODE     free roam's traffic for nearby players: shared (default; the same cars for all), ghost\n                     (shared, but cars go through each other) or local (each player its own, as offline)\n  \
         --hub              the Server Lobby: who is on the server, the lobby games pushed to it, and invites\n  \
         --config FILE      read settings from FILE (name = value lines; the options without the dashes); the command line wins\n  \
         --accept-build B   a test server: take only build B (repeat for more); another build is refused with words naming B\n  \
         --reset-notice-file F  a test server: on stop, the first line of F is what players' games show as the reason (a wipe's notice)\n  \
         --check-config     read the settings, say what would run, and stop\n  \
         --chat-ban-file F  the ban list: one key fingerprint a line, # comments\n  \
         --chat-burst N, --chat-window-secs N  chat lines a player may send per window (default 4 per 8 s)\n  \
         --world-chat-rate N  chat lines one world instance relays per second, all players together (default 2)\n  \
         --report-log FILE, --report-url URL, --report-lines N  where a player's Report goes (off unless set; docs/running-a-lobby-server.md)\n  \
         --tries-per-address N, --lockout-minutes N  join code tries one address may have (default 3), lockout (default 10)\n  \
         --connections-per-address N, --handshake-burst N, --handshakes-per-minute N  (defaults 8, 8, 12)\n  \
         --game-code-misses N, --game-lockout-minutes N  with --game-rooms (defaults 5, 10)\n  \
         --world-key-wait SECS  with --world: how long a player has to prove its key after entering (default 10; 0: no key needed,\n                     and then no ban by key holds in the world)\n  \
         --ban FP           remove the key with this fingerprint from the server (rooms, games, world) whenever it proves itself;\n                     repeat for more\n  \
         --ban-file FILE    the ban file: a line 'FINGERPRINT [note]' bans a key, 'kick FINGERPRINT [note]' takes it off the server\n                     once and bars it for 10 minutes; # comments. Read again within seconds of every change\n  \
         --name-filter FILE  words a player name may not contain, one per line (case, spaces and punctuation ignored)\n  \
         --admin-state FILE  the admin's own bans, mutes and cases, written by the server (default moderation.json beside\n                     --identity; off: kept in memory). A file that does not read stops the start\n  \
         --admin-audit FILE  the admin's audit log, one file a month (default admin-audit.jsonl beside the state file)\n  \
         --admin-undo-minutes N, --admin-actions-per-minute N, --admin-actions-per-hour N  the undo window (default 10) and\n                     the admin's action limits (10 a minute per operator after a burst of 10; 120 an hour in all)\n  \
         --admin-audit-retain-months N  month files of the audit log kept (default 12, 0 keeps every file); older ones are\n                     removed at the start and once a day\n  \
         --admin-socket PATH  the local admin socket (Linux, macOS; default $RUNTIME_DIRECTORY/admin.sock, else\n                     $XDG_RUNTIME_DIR/ob-server-PORT/admin.sock; off: none). Only the server's user and root reach it\n  \
         --admin-group G    members of group G may moderate through the socket; --admin-watch-group G: may watch\n  \
         --admin-sessions N  admin sessions on the socket at once (default 8)\n  \
         --admin-remote --admin-keys FILE [--admin-from CIDR,...]  operators with keys reach the admin protocol on this\n                     server's own port (off by default; keys file: ed25519:<64 hex> watch|moderate [until=YYYY-MM-DD] NOTE)"
    );
    std::process::exit(2)
}

/// `ob-server prepare [--game-dir DIR]`: checks the operator's copy of the game and reads what the simulation needs
/// from it, prints what it found. Exit code 0 when the copy is good, 1 with a plain message when it is missing or
/// different.
fn prepare(mut args: impl Iterator<Item = String>, mut game_dir: Option<std::path::PathBuf>) {
    while let Some(a) = args.next() {
        match a.as_str() {
            "--game-dir" => game_dir = Some(args.next().unwrap_or_else(|| usage()).into()),
            _ => usage(),
        }
    }
    let Some(dir) = game_dir else {
        eprintln!("ob-server prepare: {}", ob_operator::CopyError::NotSet);
        std::process::exit(1);
    };
    match ob_server::operator::read_copy(&dir) {
        Ok(data) => {
            for line in ob_server::operator::prepared_report(&data) {
                println!("{line}");
            }
            println!("prepared: ok");
        }
        Err(e) => {
            eprintln!("ob-server prepare: {e}");
            std::process::exit(1);
        }
    }
}

/// The local admin socket's settings: None when off (or no default place), or what is wrong (a group that does not
/// exist; a group on a system without the socket).
fn admin_socket_config(
    path: Option<&str>,
    group: Option<&str>,
    watch: Option<&str>,
    sessions: usize,
    port: u16,
) -> Result<Option<ob_server::admin::socket::SocketConfig>, String> {
    use ob_server::admin::socket::{SocketConfig, resolve};
    let Some(p) = resolve(path, port) else { return Ok(None) };
    let mut c = SocketConfig::new(p);
    c.sessions = sessions;
    #[cfg(unix)]
    {
        use ob_server::admin::socket::lookup_group;
        c.group = group.map(lookup_group).transpose().map_err(|e| format!("admin socket: {e}"))?;
        c.watch_group = watch.map(lookup_group).transpose().map_err(|e| format!("admin-watch-group: {e}"))?;
        // A folder that was there before the server is never changed: it must already fit the groups.
        ob_server::admin::socket::check_existing_folder(&c).map_err(|e| format!("admin socket: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        if group.is_some() || watch.is_some() {
            return Err("admin-group and admin-watch-group need the local admin socket, which this system does not have yet".into());
        }
    }
    Ok(Some(c))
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
    let mut max_players_given = false;
    let mut code_file: Option<std::path::PathBuf> = None;
    // A standalone server closes connections that stay silent (a game that hosts does not, ServerConfig's default).
    let mut cfg = ServerConfig { idle_timeout_us: DEFAULT_IDLE_TIMEOUT_US, ..ServerConfig::default() };
    // The admin's moderation state (#1079): `--admin-state FILE` (`off`: in memory), else moderation.json beside the
    // identity file.
    let mut admin = ob_server::admin::AdminConfig::default();
    let mut admin_state: Option<String> = None;
    let mut admin_audit: Option<std::path::PathBuf> = None;
    let mut admin_socket: Option<String> = None;
    let mut admin_group: Option<String> = None;
    let mut admin_watch_group: Option<String> = None;
    let mut admin_sessions: usize = ob_net_proto::admin::limits::LOCAL_SESSIONS;
    let mut admin_keys: Option<std::path::PathBuf> = None;
    let mut admin_remote = false;
    let mut admin_from: Vec<ob_server::admin::remote::Cidr> = Vec::new();
    let mut game_dir: Option<std::path::PathBuf> = std::env::var_os("OVERBRIGHT_SERVER_GAME_DIR").filter(|v| !v.is_empty()).map(Into::into);
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "sandbox-check") {
        args.next();
        return sandbox_check(args, game_dir);
    }
    if args.peek().is_some_and(|a| a == "prepare") {
        args.next();
        return prepare(args, game_dir);
    }
    // `ob-server admin …` (#1079): the operator's command line for a running server, through its admin socket.
    if args.peek().is_some_and(|a| a == "admin") {
        args.next();
        let rest: Vec<String> = args.collect();
        let code = ob_server::admin::cli::run(&rest, &mut std::io::stdout(), &mut std::io::stderr());
        std::process::exit(code);
    }
    if let Some(cmd) = args.peek().cloned().filter(|c| ob_server::kit::COMMANDS.contains(&c.as_str())) {
        args.next();
        let rest: Vec<String> = args.collect();
        match ob_server::kit::run(&cmd, &rest) {
            Ok(text) => print!("{text}"),
            Err(e) => {
                eprintln!("ob-server {cmd}: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // `--config FILE` settings come first, the command line after them (so the command line wins).
    let mut args = match ob_server::config::expand(args.collect()) {
        Ok(v) => v.into_iter().peekable(),
        Err(e) => {
            eprintln!("ob-server: {e}");
            std::process::exit(2);
        }
    };
    let mut check_config = false;
    let mut limits = ob_net::Limits::default();
    let mut connections_per_address: Option<usize> = None;
    let mut verified = false;
    let mut store: Option<std::path::PathBuf> = None;
    let mut max_run: Option<u32> = None;
    let mut retain_days: Option<u32> = None;
    let mut trial_opts = TrialOpts::default();
    while let Some(a) = args.next() {
        ob_server::option_words::reading(&a);
        let mut val = || ob_server::option_words::value(args.next()).unwrap_or_else(|| usage());
        match a.as_str() {
            "--port" => port = val().parse().unwrap_or_else(|_| usage()),
            "--bind" => bind = val().parse().unwrap_or_else(|_| usage()),
            "--advertise" => advertise = Some(val().parse().unwrap_or_else(|_| usage())),
            "--identity" => identity = Some(val().into()),
            "--game-dir" => game_dir = Some(val().into()),
            "--no-long-codes" => long_codes = false,
            "--name" => {
                let n = val();
                if !ob_net_proto::query::ServerInfo::name_ok(&n) {
                    eprintln!("ob-server: --name takes 1 to {} characters the game's font draws (no control characters, no space at either end)", ob_net_proto::limits::ROOM_CHARS);
                    std::process::exit(2);
                }
                cfg.name = Some(n);
            }
            "--no-query" => cfg.server_query = false,
            "--rendezvous" => rendezvous = true,
            "--verified" => verified = true,
            "--store" => store = Some(val().into()),
            "--max-run" => {
                let n: u32 = val().parse().unwrap_or_else(|_| usage());
                if n == 0 || n > ob_net_proto::verified::MAX_RUN_BYTES {
                    usage()
                }
                max_run = Some(n);
            }
            "--worker" => trial_opts.worker = Some(val().into()),
            "--workers" => trial_opts.workers = Some(val().parse().ok().filter(|n| *n > 0).unwrap_or_else(|| usage())),
            "--queue" => trial_opts.queue = Some(val().parse().ok().filter(|n| *n > 0).unwrap_or_else(|| usage())),
            "--daily-seed" => trial_opts.seed = Some(parse_seed(&val()).unwrap_or_else(|| usage())),
            "--weak-sandbox" => trial_opts.weak_sandbox = true,
            "--retain-days" => retain_days = Some(val().parse().unwrap_or_else(|_| usage())),
            "--relay" => relay = true,
            "--max-channels" => relay_cfg.max_channels = val().parse().unwrap_or_else(|_| usage()),
            "--channels-per-address" => relay_cfg.max_per_address = val().parse().unwrap_or_else(|_| usage()),
            "--max-rooms" => max_rooms = Some(val().parse().unwrap_or_else(|_| usage())),
            "--max-players" => {
                cfg.max_players = val().parse().unwrap_or_else(|_| usage());
                max_players_given = true;
            }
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
            "--no-chat" => cfg.chat = false,
            // A test server (#783): the builds it takes, and the notice file a wipe leaves for the players.
            "--accept-build" => {
                use ob_net_proto::Validate;
                let b = val();
                if b.is_empty() || (ob_net_proto::ClientMsg::Hello { version: 0, build: b.clone() }).validate().is_err() {
                    usage()
                }
                let shown = ob_net_proto::ServerMsg::Refused(ob_net_proto::RefuseReason::Other(format!("This test server takes only build {b}: install that build.")));
                if shown.validate().is_err() {
                    eprintln!("ob-server: --accept-build {b}: the name is too long, or holds characters a game cannot show");
                    std::process::exit(2);
                }
                cfg.accept_builds.push(b);
            }
            "--reset-notice-file" => cfg.reset_notice_file = Some(val().into()),
            "--no-challenges" => cfg.challenges = false,
            "--game-rooms" => cfg.game_rooms = true,
            "--max-games" => cfg.max_rooms = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--rooms-per-address" => cfg.game_limits.per_addr = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--player-bandwidth" => {
                let kib: u32 = val().parse().unwrap_or_else(|_| usage());
                let bytes = kib.saturating_mul(1024);
                if bytes < ob_server::MIN_PLAYER_BYTES_PER_SEC {
                    eprintln!("ob-server: --player-bandwidth must be at least {} (KiB per second)", ob_server::MIN_PLAYER_BYTES_PER_SEC / 1024);
                    std::process::exit(2);
                }
                cfg.player_bytes_per_sec = bytes;
                cfg.player_burst_bytes = bytes.saturating_mul(2);
            }
            "--max-message" => {
                let n: usize = val().parse().unwrap_or_else(|_| usage());
                if !(ob_server::MIN_MESSAGE_CAP..=ob_net_proto::MAX_CONTROL).contains(&n) {
                    eprintln!("ob-server: --max-message must be from {} to {} bytes", ob_server::MIN_MESSAGE_CAP, ob_net_proto::MAX_CONTROL);
                    std::process::exit(2);
                }
                cfg.max_message = n;
            }
            "--idle-timeout" => {
                let secs: u64 = val().parse().unwrap_or_else(|_| usage());
                if secs != 0 && secs < 10 {
                    eprintln!("ob-server: --idle-timeout must be 0 (never) or at least 10 seconds (a game pings twice a second)");
                    std::process::exit(2);
                }
                cfg.idle_timeout_us = secs * 1_000_000;
            }
            "--world" => cfg.world = true,
            "--hub" => cfg.hub = true,
            "--world-capacity" => {
                cfg.world_capacity = val().parse().ok().filter(|n| (1..=usize::from(u16::MAX)).contains(n)).unwrap_or_else(|| usage())
            }
            "--pose-batch-ms" => cfg.pose_batch_us = val().parse::<u64>().ok().filter(|n| *n <= 200).unwrap_or_else(|| usage()) * 1000,
            "--world-pose-cap" => cfg.interest.max_per_s = val().parse().ok().unwrap_or_else(|| usage()),
            "--world-instances" => {
                cfg.world_instances = val().parse().ok().filter(|n| (1..=usize::from(u16::MAX)).contains(n)).unwrap_or_else(|| usage())
            }
            "--traffic" => {
                cfg.traffic = match val().as_str() {
                    "shared" => ob_net_proto::TrafficMode::Shared,
                    "ghost" => ob_net_proto::TrafficMode::Ghost,
                    "local" => ob_net_proto::TrafficMode::Local,
                    _ => usage(),
                }
            }
            "--chat-ban" => {
                let fp = val().to_ascii_lowercase();
                // The fingerprint as the operator kit and the logs write it: four groups of four hex digits.
                if !ob_server::config::fingerprint_ok(&fp) {
                    usage()
                }
                cfg.chat_bans.push(fp);
            }
            "--chat-ban-file" => match ob_server::config::read_ban_file_lines(std::path::Path::new(&val())) {
                Ok(list) => {
                    cfg.chat_bans.extend(list.iter().map(|(fp, _)| fp.clone()));
                    cfg.chat_ban_lines.extend(list);
                }
                Err(e) => {
                    eprintln!("ob-server: {e}");
                    std::process::exit(2);
                }
            },
            "--chat-burst" => cfg.chat_burst = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--chat-window-secs" => cfg.chat_window_us = val().parse::<u64>().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()).saturating_mul(1_000_000),
            "--world-chat-rate" => cfg.world_chat_per_sec = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--report-log" => cfg.reports.log = Some(val().into()),
            "--report-url" => match ob_server::report::ReportUrl::parse(&val()) {
                Ok(u) => cfg.reports.url = Some(u),
                Err(e) => {
                    eprintln!("ob-server: {e}");
                    std::process::exit(2);
                }
            },
            "--report-lines" => {
                cfg.reports.lines =
                    val().parse().ok().filter(|n| (1..=ob_server::report::MAX_LINES).contains(n)).unwrap_or_else(|| usage())
            }
            "--tries-per-address" => limits.failures_per_address = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--lockout-minutes" => {
                limits.address_memory = std::time::Duration::from_secs(val().parse::<u64>().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()).saturating_mul(60))
            }
            "--connections-per-address" => connections_per_address = Some(val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage())),
            "--handshake-burst" => limits.handshake_burst = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--handshakes-per-minute" => limits.handshakes_per_minute = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--game-code-misses" => cfg.game_limits.misses_before_lockout = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--game-lockout-minutes" => {
                cfg.game_limits.lockout_us = val().parse::<u64>().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()).saturating_mul(60_000_000)
            }
            "--check-config" => check_config = true,
            "--config" => usage(),
            "--ban" => {
                let fp = val().to_ascii_lowercase();
                if !ob_server::trust_fingerprint_ok(&fp) {
                    usage()
                }
                cfg.bans.push(fp);
            }
            "--ban-file" => {
                let path: std::path::PathBuf = val().into();
                // Read once now, so a mistake stops the start with its line instead of a log line later.
                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| ob_server::Moderation::parse(&t)) {
                    Ok(_) => cfg.ban_file = Some(path),
                    Err(e) => {
                        eprintln!("ob-server: ban file {}: {e}", path.display());
                        std::process::exit(1);
                    }
                }
            }
            "--admin-state" => admin_state = Some(val()),
            "--admin-audit" => admin_audit = Some(val().into()),
            "--admin-socket" => admin_socket = Some(val()),
            "--admin-group" => admin_group = Some(val()),
            "--admin-watch-group" => admin_watch_group = Some(val()),
            "--admin-keys" => admin_keys = Some(val().into()),
            "--admin-remote" => admin_remote = true,
            "--admin-from" => match ob_server::admin::remote::Cidr::parse_list(&val()) {
                Ok(v) => admin_from.extend(v),
                Err(e) => {
                    eprintln!("ob-server: {e}");
                    std::process::exit(2);
                }
            },
            "--admin-sessions" => admin_sessions = val().parse().ok().filter(|n| (1..=64).contains(n)).unwrap_or_else(|| usage()),
            "--admin-undo-minutes" => {
                admin.undo_secs = val().parse::<u32>().ok().filter(|n| (1..=1440).contains(n)).unwrap_or_else(|| usage()) * 60
            }
            "--admin-audit-retain-months" => admin.audit_retain_months = val().parse().unwrap_or_else(|_| usage()),
            "--admin-actions-per-minute" => admin.actions_per_minute = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--admin-actions-per-hour" => admin.actions_per_hour = val().parse().ok().filter(|n| *n >= 1).unwrap_or_else(|| usage()),
            "--name-filter" => {
                let path = val();
                match std::fs::read_to_string(&path) {
                    Ok(t) => cfg.name_filter = ob_server::parse_name_filter(&t),
                    Err(e) => {
                        eprintln!("ob-server: name filter {path}: {e}");
                        std::process::exit(1);
                    }
                }
            }
            "--world-key-wait" => {
                cfg.world_key_wait_us = val().parse::<u64>().ok().filter(|s| *s <= 600).unwrap_or_else(|| usage()) * 1_000_000
            }
            _ => usage(),
        }
    }
    ob_server::option_words::read_all();
    if check_config && (verified || rendezvous || relay) {
        usage()
    }
    if verified {
        let Some(store) = store else { usage() };
        if rendezvous || relay {
            usage()
        }
        run_verified(SocketAddr::new(bind, port), identity, &store, max_run, retain_days, game_dir.as_deref(), trial_opts);
        return;
    }
    // A lobby or world server with `--store` also offers verified play on its own address (#991): challenges and
    // rankings, with time trials and the daily run when `--game-dir` is given too.
    let beside = store.is_some() && !rendezvous && !relay;
    if !beside && (store.is_some() || max_run.is_some() || retain_days.is_some() || trial_opts != TrialOpts::default()) {
        usage()
    }
    if beside && game_dir.is_none() && trial_opts != TrialOpts::default() {
        usage()
    }
    if rendezvous || relay {
        run_rendezvous(SocketAddr::new(bind, port), identity, max_rooms, relay.then_some(relay_cfg));
        return;
    }
    match &game_dir {
        Some(dir) => match ob_server::operator::read_copy(dir) {
            Ok(data) => {
                for line in ob_server::operator::prepared_report(&data) {
                    println!("{line}");
                }
                cfg.tracks = Some(ob_server::operator::track_table(&data));
                let cars = ob_server::operator::car_table(&data);
                println!("cars: {} a player may drive; each pose is held to its car's top speed", cars.0.len());
                cfg.cars = Some(cars);
            }
            Err(e) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
        },
        None => println!(
            "no game data ({}): minimum lap times and route progress are not checked; give --game-dir to turn them on",
            ob_operator::CopyError::NotSet
        ),
    }
    if let Some(warn) = cfg.fit_world_players(max_players_given) {
        eprintln!("ob-server: {warn}");
    }
    admin.state = match admin_state.as_deref() {
        Some("off") => None,
        Some(p) => Some(p.into()),
        None => identity.as_ref().map(|i| i.with_file_name("moderation.json")),
    };
    let audit_base = admin_audit.or_else(|| admin.state.as_ref().map(|s| s.with_file_name("admin-audit.jsonl")));
    // The local admin socket (#1079): its place and the groups it trusts. A group that does not exist stops the start.
    let socket = match admin_socket_config(admin_socket.as_deref(), admin_group.as_deref(), admin_watch_group.as_deref(), admin_sessions, port) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ob-server: {e}");
            std::process::exit(1);
        }
    };
    // The key way (#1079): on only with both a keys file and admin-remote; a keys file that does not read stops the start.
    let remote = match (admin_remote, admin_keys) {
        (false, None) if admin_from.is_empty() => None,
        (true, Some(path)) => match ob_server::admin::keys::KeyFile::open(&path) {
            Ok(keys) => Some(ob_server::admin::remote::RemoteConfig { keys, from: std::mem::take(&mut admin_from) }),
            Err(e) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
        },
        (true, None) => {
            eprintln!("ob-server: admin-remote needs admin-keys = FILE (the operator keys allowed in)");
            std::process::exit(2);
        }
        (false, _) => {
            println!("admin: admin-keys or admin-from is set but admin-remote is not on: the key way stays off");
            None
        }
    };
    if check_config {
        for line in ob_server::config::report(&cfg, &limits, connections_per_address.unwrap_or(8)) {
            println!("{line}");
        }
        println!("{}", ob_server::config::verified_line(store.as_deref(), game_dir.is_some()));
        for line in ob_server::config::admin_lines(&admin, audit_base.as_deref(), socket.as_ref()) {
            println!("{line}");
        }
        println!("{}", ob_server::config::admin_retain_line(admin.audit_retain_months));
        println!("{}", ob_server::config::admin_remote_line(remote.as_ref()));
        let pin = match identity.as_deref().map(ob_net::ServerIdentity::read) {
            Some(Ok(Some(id))) => Some(id.fingerprint()),
            Some(Err(e)) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
            _ => None,
        };
        println!("{}", ob_server::config::admin_pin_line(pin.as_ref()));
        println!("config: ok");
        return;
    }
    let mut server = Server::new(SocketAddr::new(bind, port));
    server.limits = limits;
    if let Some(n) = connections_per_address {
        server.max_per_ip = n;
    }
    server.config = cfg;
    server.accept_long_codes = long_codes;
    // The audit log every action writes first (default admin-audit.jsonl beside the state file); without one every
    // action is refused, and the server says so once here.
    let retain = admin.audit_retain_months;
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let audit = match audit_base.as_deref().map(ob_server::admin::audit::AuditLog::open) {
        Some(Ok(log)) => Some(log.with_retain(retain, now_ms)),
        Some(Err(e)) => {
            eprintln!("ob-server: {e}");
            std::process::exit(1);
        }
        None => {
            println!("admin: no audit log (give --identity or --admin-state): moderation actions are refused");
            None
        }
    };
    // A state file that does not read stops the start (never a silent empty list).
    match ob_server::admin::Admin::open(admin) {
        Ok(a) => {
            let a = match audit {
                Some(log) => a.with_audit(Box::new(log)),
                None => a,
            };
            let a = match store.as_ref().filter(|_| beside) {
                Some(s) => a.with_rankings(Box::new(ob_server::admin::StoreRankings { path: s.clone() })),
                None => a,
            };
            server.admin = Some(a);
            if let Some(r) = remote {
                println!("{}", ob_server::config::admin_remote_line(Some(&r)));
                server.admin_remote = Some(r);
            }
            match &socket {
                Some(s) => server.admin_socket = Some(s.clone()),
                None => println!("admin: no admin socket (set admin-socket = PATH, or run under systemd or a desktop session)"),
            }
        }
        Err(e) => {
            eprintln!("ob-server: {e}");
            std::process::exit(1);
        }
    }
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
    // Verified play beside the lobby (#991): the same certificate, so the players' keys are bound to the one they see.
    let verified = store.as_deref().filter(|_| beside).map(|store| {
        let identity = server.identity.get_or_insert_with(|| {
            ob_net::ServerIdentity::generate().unwrap_or_else(|e| {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            })
        });
        let mut vs = ob_server::verified::VerifiedServer::new(SocketAddr::new(bind, port));
        vs.identity = Some(identity.clone());
        let mut db = open_store(&mut vs, store, max_run, retain_days);
        if let Some(dir) = &game_dir {
            vs.trials = Some(trials(dir, &mut db, std::mem::take(&mut trial_opts), false));
        } else {
            println!("challenges and rankings: runs are kept, no trials are offered (give --game-dir to offer time trials)");
        }
        let retain = vs.config.retain_days;
        match vs.start_beside(db) {
            Ok((h, door)) => {
                server.verified = Some(door);
                (h, retain)
            }
            Err(e) => {
                eprintln!("ob-server: could not start verified play: {e}");
                std::process::exit(1);
            }
        }
    });
    let handle = match server.start() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("ob-server: could not start: {e}");
            std::process::exit(1);
        }
    };
    if let (Some((_, retain)), Some(store)) = (&verified, &store) {
        println!("challenges and rankings: on, on this address (verified play: the same certificate, the same port)");
        print_store(store, *retain);
    }
    let ip = advertise.unwrap_or(if bind.is_unspecified() { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { bind });
    println!("ob-server listening on {}", handle.local_addr());
    println!("{}", players_type_line(advertise, handle.local_addr()));
    println!("join code: {}", handle.join_code(ip).to_text());
    println!("room code (same network): {}", handle.room_code().to_text());
    println!("{}", ob_server::config::admin_pin_line(Some(&handle.fingerprint())));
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
        let (mut last_traffic, mut secs) = ((0u64, 0u64), 0u32);
        loop {
            tokio::select! {
                _ = &mut stop => break,
                _ = every.tick() => {
                    // What the server relays (#763): a line every 10 s while anybody is on.
                    secs += 1;
                    if secs % 10 == 0 {
                        let now = handle.traffic();
                        if handle.players() > 0 || now != last_traffic {
                            println!(
                                "traffic: {} players in {} rooms, {} B/s in, {} B/s out",
                                handle.players(),
                                handle.rooms(),
                                (now.0 - last_traffic.0) / 10,
                                (now.1 - last_traffic.1) / 10
                            );
                        }
                        last_traffic = now;
                    }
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
    if let Some((v, _)) = verified {
        v.stop();
    }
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
    println!("{}", players_type_line(None, handle.local_addr()).replace("players type this (the game's Servers screen)", "players type this (meeting server field)"));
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

/// The trial options of a verified-play server.
#[derive(Default, PartialEq)]
struct TrialOpts {
    worker: Option<std::path::PathBuf>,
    workers: Option<usize>,
    queue: Option<usize>,
    seed: Option<[u8; 32]>,
    weak_sandbox: bool,
}

fn parse_seed(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The trials of a verified-play server with game data: the catalog from the operator's copy, the verify worker pool.
/// `report`: print what was found in the copy (a lobby server beside it has printed that already).
fn trials(
    dir: &std::path::Path,
    db: &mut ob_server::run_store::RunStore,
    o: TrialOpts,
    report: bool,
) -> ob_server::verified::Trials {
    use ob_verify_worker::pool::{Pool, PoolConfig, WorkerCommand, WorkerLimits};
    let data = match ob_server::operator::read_copy(dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("ob-server: {e}");
            std::process::exit(1);
        }
    };
    if report {
        for line in ob_server::operator::prepared_report(&data) {
            println!("{line}");
        }
    }
    let seed = match o.seed {
        Some(s) => db.set_daily_seed(&s).map(|_| s),
        None => db.daily_seed(),
    };
    let seed = seed.unwrap_or_else(|e| {
        eprintln!("ob-server: {e}");
        std::process::exit(1);
    });
    let catalog = ob_server::trials::Catalog::from_operator(&data, seed);
    drop(data);
    let program = o.worker.unwrap_or_else(|| {
        let me = std::env::current_exe().unwrap_or_default();
        me.with_file_name(if cfg!(windows) { "ob-verify-worker.exe" } else { "ob-verify-worker" })
    });
    if !program.is_file() {
        eprintln!("ob-server: the verify worker {} is missing (give --worker PATH)", program.display());
        std::process::exit(1);
    }
    let mut args = vec!["--data".into(), dir.as_os_str().to_owned()];
    if !o.weak_sandbox {
        args.push("--require-sandbox".into());
    }
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let workers = o.workers.unwrap_or((cores / 2).max(1));
    let queue = o.queue.unwrap_or(64);
    let pool = Pool::new(PoolConfig {
        command: WorkerCommand { program: program.clone(), args },
        limits: WorkerLimits::default(),
        workers,
        queue,
    });
    let daily = ob_server::trials::day_of(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
    );
    println!(
        "trials: {} time trials ({} routes, {} classes); today's daily run: {}",
        catalog.time_trials().len(),
        catalog.routes.len(),
        catalog.classes.len(),
        catalog.daily(daily).map_or("none".into(), |d| format!("{} ({}, class {})", d.id, d.route, d.class))
    );
    println!("verify worker: {} ({workers} at once, {queue} waiting)", program.display());
    ob_server::verified::Trials {
        catalog,
        config: ob_server::trials::TrialsConfig::default(),
        verifier: std::sync::Arc::new(pool),
    }
}

/// The verified-play store, opened with the run limits (the first start says what is kept and whose duty it is).
fn open_store(
    vs: &mut ob_server::verified::VerifiedServer,
    store: &std::path::Path,
    max_run: Option<u32>,
    retain_days: Option<u32>,
) -> ob_server::run_store::RunStore {
    if let Some(n) = max_run {
        vs.config.max_run = n;
    }
    if let Some(n) = retain_days {
        vs.config.retain_days = n;
    }
    let first_start = !store.exists();
    let db = match ob_server::run_store::RunStore::open(store, vs.config.store) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("ob-server: {}: {e}", store.display());
            std::process::exit(1);
        }
    };
    if first_start {
        print!("{}", ob_server::kit::first_run_text(store, vs.config.retain_days));
    }
    db
}

/// The line that says what players type: the address without the game's default port (`203.0.113.5`, or
/// `203.0.113.5:27040` on another port). `ip` is the address players reach the server at when it is known; else the
/// listening address's own, and a placeholder when that is a wildcard.
fn players_type_line(ip: Option<IpAddr>, listening: std::net::SocketAddr) -> String {
    let ip = ip.filter(|i| !i.is_unspecified()).or(Some(listening.ip()).filter(|i| !i.is_unspecified()));
    let typed = match ip {
        Some(ip) => ob_net::display_server_addr(&std::net::SocketAddr::new(ip, listening.port()).to_string()),
        None if listening.port() == ob_net::DEFAULT_PORT => "YOUR_PUBLIC_IP".to_string(),
        None => format!("YOUR_PUBLIC_IP:{}", listening.port()),
    };
    format!("players type this (the game's Servers screen): {typed}")
}

fn print_store(store: &std::path::Path, retain_days: u32) {
    println!("store: {} (players, runs and results; no addresses)", store.display());
    match retain_days {
        0 => println!("retention: off (nothing is deleted unless you delete it)"),
        n => println!("retention: players not seen for {n} days are deleted with their runs"),
    }
}

/// The verified-play server: prints its address and certificate fingerprint, runs until stopped.
fn run_verified(
    bind: SocketAddr,
    identity: Option<std::path::PathBuf>,
    store: &std::path::Path,
    max_run: Option<u32>,
    retain_days: Option<u32>,
    game_dir: Option<&std::path::Path>,
    trial_opts: TrialOpts,
) {
    let mut vs = ob_server::verified::VerifiedServer::new(bind);
    match identity {
        Some(p) => match ob_net::ServerIdentity::load_or_create(&p) {
            Ok(i) => vs.identity = Some(i),
            Err(e) => {
                eprintln!("ob-server: {e}");
                std::process::exit(1);
            }
        },
        None => println!("(no --identity: a new certificate each start, so every player gets a new key each start)"),
    }
    let mut db = open_store(&mut vs, store, max_run, retain_days);
    match game_dir {
        Some(dir) => vs.trials = Some(trials(dir, &mut db, trial_opts, true)),
        None => {
            if trial_opts != TrialOpts::default() {
                usage()
            }
            println!("no game data: runs are kept, no trials are offered (give --game-dir to offer time trials)");
        }
    }
    let vs_retain = vs.config.retain_days;
    let handle = match vs.start(db) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("ob-server: could not start: {e}");
            std::process::exit(1);
        }
    };
    println!("ob-server verified-play server listening on {}", handle.local_addr());
    println!("{}", players_type_line(None, handle.local_addr()));
    // In groups of four, as the launcher shows it, so a player can compare it by eye.
    println!("certificate fingerprint: {}", ob_net::grouped_hex(&handle.fingerprint()));
    print_store(store, vs_retain);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(wait_for_stop());
    println!("stopping");
    handle.stop();
}

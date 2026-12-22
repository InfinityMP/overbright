//! The server's config file and ban file (#782, docs/running-a-lobby-server.md).
//!
//! `ob-server --config FILE` reads settings from a plain text file instead of (or beside) the command line. Every line
//! is `name = value` (or `name` alone for a switch), where `name` is a command-line option without the two dashes;
//! blank lines and lines starting with `#` are ignored. A switch may be written `name = on` or `name = off`. A name
//! that may repeat (`chat-ban`) is written on as many lines as needed. The file's settings are applied first and the
//! command line after them, so an option typed on the command line wins over the file.
//!
//! `--chat-ban-file FILE` reads the ban list: one key fingerprint per line, `#` comments, and anything after the
//! fingerprint on a line is the operator's own note. It is read by the same parser as the server's ban file
//! (`--ban-file`, [`crate::trust::Moderation::parse`]), which also takes `kick` lines; a chat ban list holds bans only.
use crate::ServerConfig;
use ob_net::Limits;
use std::path::Path;

/// The options that take a value, as the config file names them.
pub const VALUE_KEYS: &[&str] = &[
    "port",
    "bind",
    "advertise",
    "identity",
    "game-dir",
    "name",
    "max-players",
    "room-capacity",
    "countdown",
    "max-games",
    "world-capacity",
    "world-instances",
    "world-pose-cap",
    "pose-batch-ms",
    "traffic",
    "chat-ban",
    "chat-ban-file",
    "chat-burst",
    "chat-window-secs",
    "world-chat-rate",
    "report-log",
    "report-url",
    "report-lines",
    "tries-per-address",
    "lockout-minutes",
    "connections-per-address",
    "handshake-burst",
    "handshakes-per-minute",
    "game-code-misses",
    "game-lockout-minutes",
    "rooms-per-address",
    "player-bandwidth",
    "max-message",
    "idle-timeout",
    "accept-build",
    "reset-notice-file",
    "world-key-wait",
    "ban",
    "ban-file",
    "name-filter",
    // The admin's state and limits (#1079).
    "admin-state",
    "admin-audit",
    "admin-audit-retain-months",
    "admin-undo-minutes",
    "admin-actions-per-minute",
    "admin-actions-per-hour",
    // The local admin socket (#1079).
    "admin-socket",
    "admin-group",
    "admin-watch-group",
    "admin-sessions",
    // The admin protocol's key way (#1079): remote operators with keys on this server's port (admin-remote = on).
    "admin-keys",
    "admin-from",
    // Challenges and rankings on the same address (#991): verified play's store and its trial settings.
    "store",
    "max-run",
    "retain-days",
    "worker",
    "workers",
    "queue",
    "daily-seed",
];

/// The switches (an option with no value).
pub const SWITCH_KEYS: &[&str] =
    &["no-long-codes", "no-query", "no-chat", "no-challenges", "game-rooms", "world", "hub", "weak-sandbox", "admin-remote"];

/// True for a fingerprint as the logs and the operator kit write it: four groups of four hex digits (one rule for
/// every list of keys, [`crate::trust::fingerprint_ok`]).
pub use crate::trust::fingerprint_ok;

/// The command-line arguments a config file stands for (`--name value` pairs and switches), or what is wrong with it.
pub fn args_from_config(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = match line.split_once('=') {
            Some((k, v)) => (k.trim(), Some(v.trim())),
            None => (line, None),
        };
        let value = value.map(|v| v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v));
        if SWITCH_KEYS.contains(&key) {
            match value {
                None | Some("on" | "true" | "yes") => out.push(format!("--{key}")),
                Some("off" | "false" | "no") => {}
                Some(_) => return Err(format!("line {n}: '{key}' is a switch: write it alone, or '{key} = on' or '{key} = off'")),
            }
        } else if VALUE_KEYS.contains(&key) {
            match value {
                Some(v) if !v.is_empty() => {
                    out.push(format!("--{key}"));
                    out.push(v.to_string());
                }
                _ => return Err(format!("line {n}: '{key}' needs a value ('{key} = ...')")),
            }
        } else {
            return Err(format!("line {n}: unknown setting '{key}' (the names are the command-line options without the dashes: ob-server --help)"));
        }
    }
    Ok(out)
}

/// Finds `--config FILE` (any number of times, applied in order) in the command line and returns the arguments with the
/// files' settings first and the rest of the command line after, so the command line wins.
pub fn expand(cli: Vec<String>) -> Result<Vec<String>, String> {
    let mut from_files = Vec::new();
    let mut rest = Vec::new();
    let mut it = cli.into_iter();
    while let Some(a) = it.next() {
        if a == "--config" {
            let path = it.next().ok_or("--config needs a file")?;
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read the config file {path}: {e}"))?;
            from_files.extend(args_from_config(&text).map_err(|e| format!("{path}: {e}"))?);
        } else {
            rest.push(a);
        }
    }
    from_files.extend(rest);
    Ok(from_files)
}

/// The fingerprints in a ban file, or what is wrong with it (the line, never a guess).
pub fn read_ban_file(path: &Path) -> Result<Vec<String>, String> {
    Ok(read_ban_file_lines(path)?.into_iter().map(|(fp, _)| fp).collect())
}

/// [`read_ban_file`] with the line each fingerprint is on (the admin's lists name it, #1079).
pub fn read_ban_file_lines(path: &Path) -> Result<Vec<(String, u32)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read the ban file {}: {e}", path.display()))?;
    let bans = ban_list(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines = crate::trust::Moderation::parse(&text).map(|m| m.ban_lines).unwrap_or_default();
    Ok(bans.into_iter().zip(lines).collect())
}

/// The fingerprints of a chat ban list, read by the server's one ban-file parser ([`crate::trust::Moderation::parse`]):
/// a chat ban list holds bans only, so a `kick` line there is a mistake.
pub fn ban_list(text: &str) -> Result<Vec<String>, String> {
    let m = crate::trust::Moderation::parse(text)?;
    if !m.kicks.is_empty() {
        return Err("a 'kick' line belongs in the server's ban file (ban-file), not in the chat ban list".to_string());
    }
    Ok(m.bans)
}

/// The `--check-config` line for challenges and rankings (#991): off without a store; with one, where it is and whether
/// the trials are on (they need the game data).
pub fn verified_line(store: Option<&Path>, game_data: bool) -> String {
    match store {
        None => "challenges and rankings: off (give store = FILE to offer them on this address)".to_string(),
        Some(f) if game_data => {
            format!("challenges and rankings: on, store {}; time trials and the daily run: on", f.display())
        }
        Some(f) => format!(
            "challenges and rankings: on, store {}; time trials and the daily run: off (they need game-dir)",
            f.display()
        ),
    }
}

/// The `--check-config` line of the admin protocol's key way (#1079): off, or on with its keys file and addresses.
pub fn admin_remote_line(remote: Option<&crate::admin::remote::RemoteConfig>) -> String {
    match remote {
        None => "admin key way: off (the admin ALPN is not offered; set admin-keys = FILE and admin-remote = on)".to_string(),
        Some(r) => {
            let from = if r.from.is_empty() {
                "from any address".to_string()
            } else {
                format!("from {}", r.from.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", "))
            };
            format!("admin key way: on, {} key(s) in {}, {from}", r.keys.keys.len(), r.keys.path.display())
        }
    }
}

/// The certificate pin an operator gives `ob-server admin --remote HOST:PORT --pin …` (#1079), in the grouped form
/// `ob_admin::client::parse_pin` reads. `None`: the server's certificate is not known yet.
pub fn admin_pin_line(fingerprint: Option<&[u8; ob_net::FINGERPRINT_LEN]>) -> String {
    match fingerprint {
        Some(fp) => format!(
            "admin pin: {} (the certificate's fingerprint: operators on the key way give it to ob-server admin --pin)",
            ob_net::grouped_hex(fp)
        ),
        None => "admin pin: not known yet (no identity file there: a new certificate is made at each start, and the start prints its pin; give identity = FILE to keep one)".to_string(),
    }
}

/// The `--check-config` line of the audit retention (#1079).
pub fn admin_retain_line(months: u32) -> String {
    match months {
        0 => "admin audit retention: keeps every month's file (admin-audit-retain-months = 0)".to_string(),
        n => format!("admin audit retention: month files older than {n} month(s) are removed (admin-audit-retain-months = {n}; 0 keeps them all)"),
    }
}

/// The `--check-config` lines of the admin (#1079): its state file, its audit log, its limits and its local socket.
pub fn admin_lines(
    admin: &crate::admin::AdminConfig,
    audit: Option<&Path>,
    socket: Option<&crate::admin::socket::SocketConfig>,
) -> Vec<String> {
    let mut v = vec![
        match &admin.state {
            Some(p) => format!("admin state: {}", p.display()),
            None => "admin state: kept in memory (give identity or admin-state to keep it)".to_string(),
        },
        match audit {
            Some(p) => format!("admin audit log: {} (one file a month)", p.display()),
            None => "admin audit log: none: moderation actions are refused (give identity or admin-state)".to_string(),
        },
        format!(
            "admin actions: undo within {} minute(s); {} a minute per operator after a burst of {}; {} an hour in all",
            admin.undo_secs / 60,
            admin.actions_per_minute,
            ob_net_proto::admin::limits::ACTION_BURST,
            admin.actions_per_hour
        ),
    ];
    match socket {
        Some(s) if cfg!(unix) => v.extend(s.describe()),
        Some(s) => v.push(format!("admin socket: {}: not on this system yet (a named pipe comes later)", s.path.display())),
        None => v.push("admin socket: off (set admin-socket = PATH, or run under systemd or a desktop session)".to_string()),
    }
    v
}

/// What a server started with these settings will do, in plain lines (`ob-server --check-config`).
pub fn report(cfg: &ServerConfig, limits: &Limits, connections_per_address: usize) -> Vec<String> {
    let on = |b: bool| if b { "on" } else { "off" };
    let g = &cfg.game_limits;
    let mut v = vec![
        format!("players: at most {} at once, {} in a room", cfg.max_players, cfg.room_capacity),
        format!("server-info query: {}; typed chat: {}; player challenges: {}", on(cfg.server_query), on(cfg.chat), on(cfg.challenges)),
        format!("chat: {} lines per {} s per player; {} key(s) banned from chat", cfg.chat_burst, cfg.chat_window_us / 1_000_000, cfg.chat_bans.len()),
        format!("world chat: {} line(s) a second per instance", cfg.world_chat_per_sec),
        cfg.reports.describe(),
        format!(
            "join code tries: {} per address ({} minute lockout), {} connections open per address, {} handshakes in a burst then {} a minute",
            limits.failures_per_address,
            limits.address_memory.as_secs() / 60,
            connections_per_address,
            limits.handshake_burst,
            limits.handshakes_per_minute
        ),
    ];
    if !cfg.accept_builds.is_empty() {
        v.push(format!("test server: takes only build {}; other builds are refused with those words", cfg.accept_builds.join(" or ")));
    }
    if let Some(f) = &cfg.reset_notice_file {
        v.push(format!("test server: the reset notice is read from {} when the server stops", f.display()));
    }
    v.push(if cfg.game_rooms {
        format!(
            "game rooms: on, {} at most, {} per address; {} wrong game codes lock an address out for {} minutes",
            cfg.max_rooms,
            g.per_addr,
            g.misses_before_lockout,
            g.lockout_us / 60_000_000
        )
    } else {
        "game rooms: off".to_string()
    });
    v.push(if cfg.world {
        format!("shared world: on, {} players per instance, {} instances at most", cfg.world_capacity, cfg.world_instances)
    } else {
        "shared world: off".to_string()
    });
    v.push(format!(
        "moderation: {} key(s) banned on the command line{}; name filter: {}; world key wait: {} s",
        cfg.bans.len(),
        cfg.ban_file.as_ref().map(|f| format!(", ban file {}", f.display())).unwrap_or_default(),
        if cfg.name_filter.is_empty() { "off".to_string() } else { format!("{} word(s)", cfg.name_filter.len()) },
        cfg.world_key_wait_us / 1_000_000
    ));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_lines_become_options() {
        let t = "# a comment\n\nport = 27050\nname = \"My server\"\ngame-rooms\nworld = off\nno-chat = on\nchat-ban = 0123-4567-89ab-cdef\nchat-ban = 0123-4567-89ab-cdee\n";
        let a = args_from_config(t).unwrap();
        assert_eq!(
            a,
            ["--port", "27050", "--name", "My server", "--game-rooms", "--no-chat", "--chat-ban", "0123-4567-89ab-cdef", "--chat-ban", "0123-4567-89ab-cdee"]
        );
    }

    #[test]
    fn no_challenges_is_a_config_switch() {
        assert_eq!(args_from_config("no-challenges\n").unwrap(), ["--no-challenges"]);
        assert_eq!(args_from_config("no-challenges = on\n").unwrap(), ["--no-challenges"]);
        assert!(args_from_config("no-challenges = off\n").unwrap().is_empty());
    }

    #[test]
    fn config_mistakes_name_the_line() {
        assert!(args_from_config("port\n").unwrap_err().starts_with("line 1: 'port' needs a value"));
        assert!(args_from_config("\nprot = 1\n").unwrap_err().starts_with("line 2: unknown setting 'prot'"));
        assert!(args_from_config("world = maybe\n").unwrap_err().contains("is a switch"));
        // No nesting, no commands, no verified-play settings: this file is for lobby and world servers.
        assert!(args_from_config("config = x\n").is_err());
        assert!(args_from_config("verified\n").is_err());
    }

    #[test]
    fn ban_files_hold_fingerprints_and_notes() {
        let t = "# bans\n0123-4567-89AB-cdef  cheating in the 3 May race\n\n0123-4567-89ab-cdef\nfedc-ba98-7654-3210\n";
        assert_eq!(ban_list(t).unwrap(), ["0123-4567-89ab-cdef", "fedc-ba98-7654-3210"]);
        assert!(ban_list("ok\n").unwrap_err().starts_with("line 1: 'ok' is not a key fingerprint"));
        // One parser for every ban list: the server's ban file takes kicks, a chat ban list does not.
        assert!(ban_list("kick 0123-4567-89ab-cdef\n").unwrap_err().contains("ban-file"));
    }

    #[test]
    fn the_sample_file_names_every_setting_and_parses() {
        let sample = include_str!("../../../deploy/server/ob-server-lobby.conf");
        for k in VALUE_KEYS.iter().chain(SWITCH_KEYS) {
            assert!(sample.lines().any(|l| l.trim_start_matches('#').trim().split(['=', ' ']).next() == Some(k)), "the sample file does not show '{k}'");
        }
        args_from_config(sample).unwrap();
    }

    #[test]
    fn the_report_says_whether_challenges_and_rankings_are_on() {
        assert!(verified_line(None, true).starts_with("challenges and rankings: off"));
        let on = verified_line(Some(Path::new("/var/lib/r.sqlite")), true);
        assert!(on.contains("on, store /var/lib/r.sqlite") && on.ends_with("daily run: on"), "{on}");
        assert!(verified_line(Some(Path::new("/r")), false).ends_with("off (they need game-dir)"));
        // A config file may turn them on: the store and the trial settings are settings like any other.
        let args = args_from_config("store = /r\nretain-days = 30\nweak-sandbox\n").unwrap();
        assert_eq!(args, ["--store", "/r", "--retain-days", "30", "--weak-sandbox"]);
    }

    #[test]
    fn the_admin_lines_say_where_and_who() {
        let mut a = crate::admin::AdminConfig::default();
        let off = admin_lines(&a, None, None);
        assert_eq!(off[0], "admin state: kept in memory (give identity or admin-state to keep it)");
        assert!(off[1].contains("actions are refused"));
        assert!(off[2].starts_with("admin actions: undo within 10 minute(s); 10 a minute"));
        assert!(off[3].starts_with("admin socket: off"));
        a.state = Some("/var/lib/ob-server/moderation.json".into());
        let mut s = crate::admin::socket::SocketConfig::new("/run/ob-server/admin.sock".into());
        s.group = Some(crate::admin::socket::Group { name: "obmods".into(), gid: 900 });
        let on = admin_lines(&a, Some(Path::new("/var/lib/ob-server/admin-audit.jsonl")), Some(&s));
        assert_eq!(on[0], "admin state: /var/lib/ob-server/moderation.json");
        assert!(on.iter().any(|l| l == "admin socket: /run/ob-server/admin.sock"), "{on:?}");
        assert!(on.iter().any(|l| l.contains("group obmods (moderate); at most 8 sessions")), "{on:?}");
        assert!(on.iter().any(|l| l == "admin socket: folder 750, socket 660"), "{on:?}");
    }

    #[test]
    fn the_report_says_what_runs() {
        let mut cfg = ServerConfig::default();
        cfg.world = true;
        let lines = report(&cfg, &Limits::default(), 8);
        assert!(lines.iter().any(|l| l.starts_with("shared world: on, 64 players")));
        assert!(lines.iter().any(|l| l == "game rooms: off"));
        assert!(lines.iter().any(|l| l == "chat reports: off (no chat line is kept)"));
        assert!(lines.iter().any(|l| l.contains("3 per address (10 minute lockout)")));
        assert!(lines.iter().any(|l| l == "moderation: 0 key(s) banned on the command line; name filter: off; world key wait: 10 s"));
    }
}

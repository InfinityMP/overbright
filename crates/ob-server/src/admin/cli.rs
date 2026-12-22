//! `ob-server admin …` (#1079, docs/developing/admin-protocol.md; design §6): the operator's command line for a running
//! server, beside the kit's commands, so an operator has one program and one help text. It speaks the admin protocol
//! through the `ob-admin` client: the local socket, or an `ssh -L` tunnel to a server's socket.
//!
//! Exit codes: 0 done, 2 refused (the refusal's words on stderr), 1 could not connect, broke, or a wrong command line.
//! `--json` prints the answer as one JSON line on stdout (`ob_admin::json`), a refusal too (as `{"Refused":…}`).

use ob_admin::target::{
    Known, Typed, hex, key_words, parse_duration, parse_target, resolve, session_words, span_words, time_words,
};
use ob_admin::{Client, Error, Way, json};
use ob_net_proto::admin::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const USAGE: &str = "\
ob-server admin [--socket PATH | --ssh USER@HOST [--remote-socket PATH] | --remote HOST[:PORT] --pin CODE [--key FILE]]
                [--json] COMMAND
  status                                   the health numbers and warnings
  sessions | players [--in SESSION] [--find TEXT]      SESSION: \"Room 1\", room:N, game:N, world:N or hub
  player FP|KEY|conn:N|NAME
  kick   FP|KEY|conn:N|NAME   --why CATEGORY --reason TEXT
  mute   FP|KEY|conn:N|NAME --for 1h --why CATEGORY --reason TEXT
  unmute FP|KEY|conn:N|NAME   [--why CATEGORY] --reason TEXT
  ban    FP|KEY|NAME [--scope server|chat|rankings] (--for 7d | --permanent) --why CATEGORY --reason TEXT
  unban  FP|KEY [--scope …]   [--why CATEGORY] --reason TEXT
  undo   ACTION               [--why CATEGORY] --reason TEXT
  bans [--scope …] | mutes | reports | cases [--all] | case N [--note TEXT] [--close]
  audit [--target FP|KEY] [--last N] | audit verify | audit verify --from-journal --audit FILE < JOURNAL
  watch                                    live updates until Ctrl+C (one line each)
  keys                                     (owner) the operator keys in force
  key new [--out FILE] [--name NAME] [--role watch|moderate] [--note TEXT]
                                           make an operator key; prints the line for the server's keys file
  state repair --state FILE [--audit FILE] (owner, server stopped) rebuild the state file from the audit log
  record FILE                              save a fixture for Studio's pictures and tests

  CATEGORY: cheating, abuse, griefing, spam, name, other. Durations: 90s, 10m, 1h, 7d, 2w.
  A key is 64 hex digits; a fingerprint (0123-4567-89ab-cdef) must name exactly one key the server knows; a NAME must be
  that of exactly one player who is on (quote one with spaces).
  The socket by default: $XDG_RUNTIME_DIR/ob-server-PORT/admin.sock (--port N names it; else 27020's, else the one other
  server there), else the service's /run/ob-server/admin.sock. --ssh starts `ssh -N -L` itself; ssh does the authentication.
  --remote signs in with an operator key over the server's own port (HOST alone means the game port, 27020; its admin-remote must be on and the key in its
  admin-keys): --pin is the server's fingerprint (the 'admin pin:' line of its start and --check-config); --key the key file, by default the
  only one in ~/.config/overbright/operator-keys.
  Exit codes: 0 done, 2 refused, 1 could not connect.
";

/// The operator key when `--key` is not given: the only key file in the default folder.
fn only_key() -> Result<PathBuf, String> {
    let dir = ob_admin::keys::default_dir().ok_or("give --key FILE (no folder for operator keys: HOME is not set)")?;
    let keys: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "key")).collect())
        .unwrap_or_default();
    match keys.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("give --key FILE (no operator key in {}; make one with `ob-server admin key new`)", dir.display())),
        _ => Err(format!("give --key FILE ({} operator keys in {})", keys.len(), dir.display())),
    }
}

/// The words a client says in its hello.
fn client_words() -> String {
    format!("ob-server-admin {}", env!("CARGO_PKG_VERSION"))
}

#[derive(Default)]
struct Args {
    socket: Option<PathBuf>,
    ssh: Option<String>,
    remote_socket: Option<String>,
    remote: Option<String>,
    port: Option<u16>,
    json: bool,
    words: Vec<String>,
    opts: std::collections::HashMap<String, String>,
    flags: std::collections::HashSet<String>,
}

const VALUED: &[&str] = &[
    "--in", "--find", "--why", "--reason", "--for", "--scope", "--note", "--target", "--last", "--out", "--name",
    "--role", "--state", "--audit", "--pin", "--key",
];
const FLAGS: &[&str] = &["--permanent", "--all", "--close", "--from-journal", "--keyed"];

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = || it.next().cloned().ok_or_else(|| format!("{x} needs a value"));
        match x.as_str() {
            "--socket" => a.socket = Some(val()?.into()),
            "--ssh" => a.ssh = Some(val()?),
            "--remote-socket" => a.remote_socket = Some(val()?),
            "--remote" => a.remote = Some(val()?),
            "--port" => a.port = Some(val()?.parse().map_err(|_| "--port needs a port number".to_string())?),
            "--json" => a.json = true,
            "-h" | "--help" => a.words.insert(0, "help".into()),
            s if VALUED.contains(&s) => {
                let v = val()?;
                a.opts.insert(s.to_string(), v);
            }
            s if FLAGS.contains(&s) => {
                a.flags.insert(s.to_string());
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => a.words.push(x.clone()),
        }
    }
    Ok(a)
}

impl Args {
    fn opt(&self, k: &str) -> Option<&str> {
        self.opts.get(k).map(String::as_str)
    }
    fn flag(&self, k: &str) -> bool {
        self.flags.contains(k)
    }
    fn word(&self, i: usize) -> Option<&str> {
        self.words.get(i).map(String::as_str)
    }

    fn way(&self) -> Result<Way, String> {
        if let Some(addr) = &self.remote {
            if self.socket.is_some() || self.ssh.is_some() {
                return Err("--remote with --socket or --ssh: give one way".into());
            }
            let pin = self.opt("--pin").ok_or("--remote needs --pin CODE (the server's fingerprint)")?;
            let pin = ob_admin::client::parse_pin(pin).map_err(|e| format!("--pin: {e}"))?;
            let key = match self.opt("--key") {
                Some(k) => PathBuf::from(k),
                None => only_key()?,
            };
            return Ok(Way::Remote(ob_admin::RemoteWay { addr: addr.clone(), pin, key }));
        }
        if self.opt("--pin").is_some() && self.word(0) != Some("key") {
            return Err("--pin goes with --remote".into());
        }
        if let Some(d) = &self.ssh {
            if self.socket.is_some() {
                return Err("--socket and --ssh: give one".into());
            }
            let mut w = ob_admin::ssh::SshWay::new(d);
            if let Some(r) = &self.remote_socket {
                w.remote_socket = r.clone();
            }
            return Ok(Way::Ssh(w));
        }
        if let Some(p) = &self.socket {
            return Ok(Way::Socket(p.clone()));
        }
        ob_admin::find::socket(self.port).map(Way::Socket)
    }

    fn reason(&self, default_cat: Option<Category>) -> Result<Reason, String> {
        let cat = match (self.opt("--why"), default_cat) {
            (Some(w), _) => Category::from_word(&w.to_ascii_lowercase())
                .ok_or_else(|| format!("--why {w}: one of cheating, abuse, griefing, spam, name, other"))?,
            (None, Some(c)) => c,
            (None, None) => {
                return Err("--why CATEGORY is needed (cheating, abuse, griefing, spam, name, other)".into());
            }
        };
        let text = self.opt("--reason").ok_or("--reason TEXT is needed (every action has a reason)")?;
        Reason::new(cat, text)
            .map_err(|_| format!("--reason: {} to {} characters", limits::REASON_MIN_CHARS, limits::REASON_CHARS))
    }

    fn scope(&self) -> Result<Option<Scope>, String> {
        self.opt("--scope")
            .map(|s| {
                Scope::from_word(&s.to_ascii_lowercase())
                    .ok_or_else(|| format!("--scope {s}: server, chat or rankings"))
            })
            .transpose()
    }
}

fn parse_session(s: &str) -> Result<SessionId, String> {
    let bad = || format!("'{s}': a session is room:N, game:N, world:N or hub");
    if s == "hub" {
        return Ok(SessionId::Hub);
    }
    let (k, n) = s.split_once(':').ok_or_else(bad)?;
    match k {
        "room" => Ok(SessionId::Room(n.parse().map_err(|_| bad())?)),
        "game" => Ok(SessionId::Game(n.parse().map_err(|_| bad())?)),
        "world" => Ok(SessionId::World(n.parse().map_err(|_| bad())?)),
        _ => Err(bad()),
    }
}

/// What a command failed with.
enum Fail {
    /// A wrong command line (exit 1, the words and a hint).
    Usage(String),
    /// From the session (connect: 1, refused: 2).
    Admin(Error),
    /// Something else (exit 1).
    Other(String),
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail::Admin(e)
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Usage(e)
    }
}

impl From<&str> for Fail {
    fn from(e: &str) -> Self {
        Fail::Usage(e.to_string())
    }
}

/// Runs `ob-server admin ARGS`; returns the exit code. Output goes to `out`, errors to `err`.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            let _ = writeln!(err, "ob-server admin: {e}\n\n{USAGE}");
            return 1;
        }
    };
    match command(&a, out) {
        Ok(()) => 0,
        Err(Fail::Usage(e)) => {
            let _ = writeln!(err, "ob-server admin: {e}");
            1
        }
        Err(Fail::Other(e)) => {
            let _ = writeln!(err, "ob-server admin: {e}");
            1
        }
        Err(Fail::Admin(e)) => {
            if a.json {
                if let Error::Refused(why) = &e {
                    let _ = writeln!(out, "{}", json::line(&AdminDown::Refused { id: None, why: why.clone() }));
                }
            }
            let _ = writeln!(err, "ob-server admin: {}", e.words());
            if let Some(what) = e.advice() {
                let _ = writeln!(err, "{what}");
            }
            e.exit_code()
        }
    }
}

fn connect(a: &Args) -> Result<Client, Fail> {
    let way = a.way()?;
    Ok(Client::connect(&way, &client_words())?)
}

/// What the server knows of keys and connections, for a fingerprint or a `conn:N` (read only when one is given).
fn known(c: &mut Client, t: &Typed) -> Result<Known, Error> {
    let mut k = Known::default();
    if matches!(t, Typed::Key(_)) {
        return Ok(k);
    }
    k.players = c.players(&PlayerFilter::default())?;
    if matches!(t, Typed::Fp(_)) {
        for b in c.bans(None)? {
            if let Some(key) = b.key {
                k.add_key(key, &b.fp);
            }
        }
        for m in c.mutes()? {
            if let (Some(Target::Key(key)), Some(fp)) = (m.target, &m.fp) {
                k.add_key(key, fp);
            }
        }
        for cs in c.cases(false)? {
            k.add_key(cs.key, &cs.fp);
        }
    }
    Ok(k)
}

fn target_of(c: &mut Client, a: &Args, i: usize) -> Result<Target, Fail> {
    let w = a.word(i).ok_or("a target is needed: a fingerprint, a key, conn:N or a player's name")?;
    let t = parse_target(w)?;
    let k = known(c, &t)?;
    Ok(resolve(&t, &k)?)
}

fn key_of(t: Target) -> Result<[u8; 32], Fail> {
    match t {
        Target::Key(k) => Ok(k),
        Target::Conn { .. } => Err(Fail::Usage("this needs a key (a fingerprint or 64 hex digits), not conn:N".into())),
    }
}

fn command(a: &Args, out: &mut dyn Write) -> Result<(), Fail> {
    let w = |out: &mut dyn Write, s: String| -> Result<(), Fail> {
        writeln!(out, "{s}").map_err(|e| Fail::Other(e.to_string()))
    };
    let cmd = a.word(0).unwrap_or("help");
    match cmd {
        "help" => w(out, USAGE.trim_end().into()),
        "key" if a.word(1) == Some("new") => key_new(a, out),
        "state" if a.word(1) == Some("repair") => state_repair(a, out),
        "audit" if a.word(1) == Some("verify") && a.flag("--from-journal") => verify_from_journal(a, out),
        "status" => {
            let mut c = connect(a)?;
            let h = c.status()?;
            if a.json {
                return w(out, json::line(&AdminDown::Status { id: 0, health: h }));
            }
            let wl = c.welcome().clone();
            w(out, health_words(&h, &wl))
        }
        "sessions" => {
            let mut c = connect(a)?;
            let rows = c.sessions()?;
            if a.json {
                return w(out, json::line(&AdminDown::Sessions { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            let ids: Vec<SessionId> = rows.iter().map(|r| r.id).collect();
            for r in &rows {
                s.push_str(&session_line(r, &session_words(&r.id, ids.iter().copied())));
                s.push('\n');
            }
            s.push_str(&format!("{} sessions", rows.len()));
            w(out, s)
        }
        "players" => {
            // `room:N` and the like are read before anything connects; a name is looked up among the sessions.
            let named = |s: &str| ["room ", "game ", "world ", "server "].iter().any(|k| s.to_lowercase().starts_with(k));
            let typed = a.opt("--in").filter(|s| !named(s)).map(parse_session).transpose()?;
            let mut c = connect(a)?;
            let ids: Vec<SessionId> = c.sessions()?.iter().map(|r| r.id).collect();
            let label = |id: &SessionId| session_words(id, ids.iter().copied());
            let session = match a.opt("--in").filter(|s| named(s)) {
                None => typed,
                Some(n) => Some(
                    ids.iter()
                        .copied()
                        .find(|id| label(id).eq_ignore_ascii_case(n.trim()))
                        .ok_or_else(|| format!("--in: there is no session '{n}' (ob-server admin sessions lists them)"))?,
                ),
            };
            let f = PlayerFilter {
                session,
                text: a.opt("--find").map(|t| admin_text_clean(t, limits::FIND_CHARS)).filter(|t| !t.is_empty()),
                keyed_only: a.flag("--keyed"),
            };
            let rows = c.players(&f)?;
            if a.json {
                return w(out, json::line(&AdminDown::Players { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            for r in &rows {
                s.push_str(&player_line(r, label));
                s.push('\n');
            }
            s.push_str(&format!("{} players", rows.len()));
            w(out, s)
        }
        "player" => {
            let mut c = connect(a)?;
            let t = target_of(&mut c, a, 1)?;
            let d = c.player(t)?;
            if a.json {
                return w(out, json::line(&AdminDown::Player { id: 0, detail: d }));
            }
            let ids: Vec<SessionId> = c.sessions()?.iter().map(|r| r.id).collect();
            let mut s = player_line(&d.row, |id| session_words(id, ids.iter().copied()));
            s.push_str(&format!(
                "\n  key {}\n  car {}, {} reports kept{}",
                d.row.key.map_or("none".into(), |k| hex(&k)),
                d.car,
                d.reports,
                d.case.map_or(String::new(), |c| format!(", case {c}"))
            ));
            for r in &d.actions {
                s.push_str(&format!("\n  {}", audit_line(r)));
            }
            w(out, s)
        }
        "kick" | "mute" | "unmute" | "ban" | "unban" | "undo" => action(a, cmd, out),
        "bans" => {
            let mut c = connect(a)?;
            let rows = c.bans(a.scope()?)?;
            if a.json {
                return w(out, json::line(&AdminDown::Bans { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            for b in &rows {
                s.push_str(&format!(
                    "{}  {:8}  {}  {}\n",
                    b.fp,
                    b.scope.word(),
                    b.until_ms.map_or("permanent".into(), |u| format!("until {}", time_words(u))),
                    source_words(&b.source)
                ));
            }
            s.push_str(&format!("{} bans", rows.len()));
            w(out, s)
        }
        "mutes" => {
            let mut c = connect(a)?;
            let rows = c.mutes()?;
            if a.json {
                return w(out, json::line(&AdminDown::Mutes { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            for m in &rows {
                let who = match (&m.fp, m.target) {
                    (Some(fp), _) => fp.clone(),
                    (None, Some(Target::Conn { conn, .. })) => format!("conn:{conn}"),
                    _ => "?".into(),
                };
                s.push_str(&format!(
                    "{who}  {}  until {}  {}\n",
                    m.name.as_deref().unwrap_or(""),
                    time_words(m.until_ms),
                    source_words(&m.source)
                ));
            }
            s.push_str(&format!("{} mutes", rows.len()));
            w(out, s)
        }
        "reports" => {
            let mut c = connect(a)?;
            // A server that takes no reports says so (refused): the words tell the operator.
            let rows = match c.request(AdminUp::Reports { id: 0, from: 0, n: 1 }) {
                Err(Error::Refused(AdminRefusal::NoReports)) => {
                    return Err(Error::Refused(AdminRefusal::NoReports).into());
                }
                Err(e) => return Err(e.into()),
                Ok(_) => c.reports()?,
            };
            if a.json {
                return w(out, json::line(&AdminDown::Reports { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            for r in &rows {
                s.push_str(&format!("#{}  {}  {}\n", r.seq, time_words(r.time_ms), r.fp));
                for l in &r.lines {
                    s.push_str(&format!("    -{}s  {}\n", l.secs_before, admin_text_clean(&l.text, 200)));
                }
            }
            s.push_str(&format!("{} reports", rows.len()));
            w(out, s)
        }
        "cases" => {
            let mut c = connect(a)?;
            let rows = c.cases(!a.flag("--all"))?;
            if a.json {
                return w(out, json::line(&AdminDown::Cases { id: 0, total: rows.len() as u32, rows }));
            }
            let mut s = String::new();
            for r in &rows {
                s.push_str(&case_line(r));
                s.push('\n');
            }
            s.push_str(&format!(
                "{} cases{}",
                rows.len(),
                if a.flag("--all") { "" } else { " open (--all: closed too)" }
            ));
            w(out, s)
        }
        "case" => {
            let n: u32 = a.word(1).and_then(|n| n.parse().ok()).ok_or("case N: a case number")?;
            let mut c = connect(a)?;
            if a.opt("--note").is_some() || a.flag("--close") {
                let text = a.opt("--note").unwrap_or("Closed.");
                let text = admin_text_clean(text, limits::NOTE_CHARS);
                if text.is_empty() {
                    return Err(Fail::Usage("--note: an empty note".into()));
                }
                let d = c.act(AdminUp::CaseNote { id: 0, case: n, text, close: a.flag("--close") })?;
                return done(a, out, &d, if a.flag("--close") { "case-close" } else { "case-note" });
            }
            let d = c.case(n)?;
            if a.json {
                return w(
                    out,
                    json::line(&AdminDown::Case { id: 0, row: d.row, reports: d.reports, history: d.history }),
                );
            }
            let mut s = case_line(&d.row);
            for r in &d.reports {
                s.push_str(&format!("\n  report #{} {}", r.seq, time_words(r.time_ms)));
                for l in &r.lines {
                    s.push_str(&format!("\n    -{}s  {}", l.secs_before, admin_text_clean(&l.text, 200)));
                }
            }
            for r in &d.history {
                s.push_str(&format!("\n  {}", audit_line(r)));
            }
            w(out, s)
        }
        "audit" if a.word(1) == Some("verify") => {
            let mut c = connect(a)?;
            let check = c.audit_verify()?;
            if a.json {
                return w(out, json::line(&AdminDown::AuditChecked { id: 0, check }));
            }
            w(out, check_words(&check))
        }
        "audit" => {
            let mut c = connect(a)?;
            let last: usize = a.opt("--last").map_or(Ok(20), |n| n.parse().map_err(|_| "--last needs a number"))?;
            let target = match a.opt("--target") {
                Some(t) => {
                    let t = parse_target(t)?;
                    let k = known(&mut c, &t)?;
                    Some(key_of(resolve(&t, &k)?)?)
                }
                None => None,
            };
            let p = c.audit(last.clamp(1, 10_000), target)?;
            if a.json {
                return w(
                    out,
                    json::line(&AdminDown::Audit { id: 0, rows: p.rows, head_seq: p.head_seq, checked: p.checked }),
                );
            }
            let mut s = String::new();
            for r in &p.rows {
                s.push_str(&audit_line(r));
                s.push('\n');
            }
            s.push_str(&format!("newest line #{}", p.head_seq));
            if let Some(ch) = &p.checked {
                s.push_str(&format!("; {}", check_words(ch)));
            }
            w(out, s)
        }
        "keys" => {
            let mut c = connect(a)?;
            let rows = c.keys()?;
            if a.json {
                return w(out, json::line(&AdminDown::Keys { id: 0, rows }));
            }
            let mut s = String::new();
            for k in &rows {
                s.push_str(&format!(
                    "ed25519:{} {}{}  {}  last used {}\n",
                    hex(&k.key),
                    k.role.word(),
                    k.until_day
                        .map_or(String::new(), |d| format!(" until={}", &time_words(u64::from(d) * 86_400_000)[..10])),
                    k.note,
                    k.last_used_ms.map_or("never".into(), time_words)
                ));
            }
            s.push_str(&format!("{} operator keys", rows.len()));
            w(out, s)
        }
        "watch" => watch(a, out),
        "record" => {
            let file = a.word(1).ok_or("record FILE: where to save the fixture")?;
            let way = a.way()?;
            let mut c = Client::connect(&way, &client_words())?;
            let f = ob_admin::fixture::Fixture::record(&mut c, &way.words())?;
            c.bye();
            std::fs::write(file, f.to_json() + "\n").map_err(|e| Fail::Other(format!("{file}: {e}")))?;
            if a.json {
                return w(out, json::line(&serde_json::json!({ "recorded": file })));
            }
            w(
                out,
                format!(
                    "{file}: {} players, {} sessions, {} bans, {} mutes, {} audit lines, {} cases",
                    f.players.len(),
                    f.sessions.len(),
                    f.bans.len(),
                    f.mutes.len(),
                    f.audit.rows.len(),
                    f.cases.len()
                ),
            )
        }
        other => Err(Fail::Usage(format!("unknown command '{other}'; ob-server admin --help lists them"))),
    }
}

fn action(a: &Args, cmd: &str, out: &mut dyn Write) -> Result<(), Fail> {
    // The command line is checked before anything connects.
    let undo_default = Some(Category::Other);
    let reason = a.reason(if matches!(cmd, "unmute" | "unban" | "undo") { undo_default } else { None })?;
    let for_secs = a.opt("--for").map(parse_duration).transpose()?;
    if cmd == "mute" && for_secs.is_none() {
        return Err(Fail::Usage("mute needs --for (10m, 1h, 1d …)".into()));
    }
    if cmd == "ban" && for_secs.is_some() == a.flag("--permanent") {
        return Err(Fail::Usage("ban needs --for DURATION or --permanent".into()));
    }
    let scope = a.scope()?.unwrap_or(Scope::Server);
    let mut c = connect(a)?;
    let up = match cmd {
        "kick" => AdminUp::Kick { id: 0, target: target_of(&mut c, a, 1)?, reason },
        "mute" => AdminUp::Mute { id: 0, target: target_of(&mut c, a, 1)?, for_secs: for_secs.unwrap_or(0), reason },
        "unmute" => AdminUp::Unmute { id: 0, target: target_of(&mut c, a, 1)?, reason },
        "ban" => AdminUp::Ban { id: 0, target: target_of(&mut c, a, 1)?, scope, for_secs, reason },
        "unban" => AdminUp::Unban { id: 0, key: key_of(target_of(&mut c, a, 1)?)?, scope, reason },
        _ => {
            let action: u64 = a
                .word(1)
                .map(|n| n.trim_start_matches('#'))
                .and_then(|n| n.parse().ok())
                .ok_or("undo ACTION: the action's number (its audit line, as `done` printed it)")?;
            AdminUp::Undo { id: 0, action, reason }
        }
    };
    let d = c.act(up)?;
    done(a, out, &d, cmd)
}

fn done(a: &Args, out: &mut dyn Write, d: &ob_admin::client::Done, what: &str) -> Result<(), Fail> {
    let s = if a.json {
        json::line(&AdminDown::Done { id: 0, action: d.action, undo_until_ms: d.undo_until_ms, affected: d.affected })
    } else {
        let mut s = format!("Done: {what}, audit line #{}", d.action);
        if d.affected > 0 {
            s.push_str(&format!(", {} connection{} removed", d.affected, if d.affected == 1 { "" } else { "s" }));
        }
        if d.undo_until_ms > 0 && !matches!(what, "undo" | "case-note" | "case-close") {
            s.push_str(&format!(
                ".\nUndo until {}: ob-server admin undo {} --reason TEXT",
                time_words(d.undo_until_ms),
                d.action
            ));
        }
        s
    };
    writeln!(out, "{s}").map_err(|e| Fail::Other(e.to_string()))
}

fn watch(a: &Args, out: &mut dyn Write) -> Result<(), Fail> {
    let mut c = connect(a)?;
    c.subscribe(topics::ALL)?;
    let mut last_health = std::time::Instant::now() - Duration::from_secs(60);
    let wl = c.welcome().clone();
    if !a.json {
        let _ = writeln!(out, "watching {} (role {}); Ctrl+C stops", name_or(&wl.server_name), wl.role.word());
    }
    loop {
        let Some(e) = c.next_event(Duration::from_secs(1))? else { continue };
        let line = if a.json {
            Some(json::line(&e))
        } else {
            match &e {
                // Health comes twice a second: a line every 10 s is enough for a person.
                AdminEvent::Health(h) if last_health.elapsed() >= Duration::from_secs(10) => {
                    last_health = std::time::Instant::now();
                    Some(format!(
                        "health: {} / {} players, {} rooms, {} games, in {} B/s out {} B/s{}",
                        h.players,
                        h.max_players,
                        h.rooms,
                        h.games,
                        h.bytes_in_per_s,
                        h.bytes_out_per_s,
                        if h.warnings.is_empty() { String::new() } else { format!(", warnings {:?}", h.warnings) }
                    ))
                }
                AdminEvent::Health(_) => None,
                AdminEvent::Joined(p) => Some(format!("player: {}", player_line(p, session_id))),
                AdminEvent::Left { conn } => Some(format!("left: conn:{conn}")),
                AdminEvent::Session(s) => Some(format!("session: {}", session_line(s, ""))),
                AdminEvent::SessionEnded(id) => Some(format!("session ended: {}", session_id(id))),
                AdminEvent::Action(r) => Some(format!("action: {}", audit_line(r))),
                AdminEvent::Report(r) => Some(format!("report #{} on {} ({} lines)", r.seq, r.fp, r.lines.len())),
                AdminEvent::Missed(n) => Some(format!("missed {n} updates (this terminal was slow)")),
            }
        };
        if let Some(l) = line {
            writeln!(out, "{l}").map_err(|e| Fail::Other(e.to_string()))?;
            out.flush().map_err(|e| Fail::Other(e.to_string()))?;
        }
    }
}

fn key_new(a: &Args, out: &mut dyn Write) -> Result<(), Fail> {
    let role = a.opt("--role").unwrap_or("moderate");
    if !matches!(role, "watch" | "moderate") {
        return Err(Fail::Usage("--role: watch or moderate (owner is the server's local user only)".into()));
    }
    let host = host_name();
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let name = a
        .opt("--name")
        .map(str::to_string)
        .unwrap_or_else(|| if host.is_empty() { "operator".into() } else { host.clone() });
    let note = a.opt("--note").map(str::to_string).unwrap_or_else(|| match (user.is_empty(), host.is_empty()) {
        (false, false) => format!("{user}@{host}"),
        (false, true) => user.clone(),
        _ => name.clone(),
    });
    let (k, path) = ob_admin::keys::make(a.opt("--out").map(Path::new), None, &name).map_err(Fail::Other)?;
    let line = ob_admin::keys::keys_line(&k.public(), role, &note);
    let s = if a.json {
        json::line(&serde_json::json!({ "file": path.display().to_string(), "line": line }))
    } else {
        format!(
            "Made {} (private: keep it on this PC; it is never printed or sent).\n\
             Give this line to the server's owner for its admin keys file:\n{line}",
            path.display()
        )
    };
    writeln!(out, "{s}").map_err(|e| Fail::Other(e.to_string()))
}

fn host_name() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0 as libc::c_char; 256];
        // SAFETY: the buffer and its length are valid; gethostname writes a NUL-terminated name into it.
        if unsafe { libc::gethostname(buf.as_mut_ptr(), buf.len() - 1) } == 0 {
            // SAFETY: gethostname succeeded and the buffer ends in NUL (its last byte is never written).
            let n = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
            return n.to_string_lossy().split('.').next().unwrap_or("").to_string();
        }
        String::new()
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
}

fn local_actor() -> Actor {
    #[cfg(unix)]
    {
        let uid = super::socket::server_uid();
        Actor::Local { uid, user: super::socket::user_words(uid) }
    }
    #[cfg(not(unix))]
    {
        Actor::Local {
            uid: 0,
            user: admin_text_clean(&std::env::var("USERNAME").unwrap_or_default(), limits::USER_CHARS),
        }
    }
}

fn state_repair(a: &Args, out: &mut dyn Write) -> Result<(), Fail> {
    let state = PathBuf::from(a.opt("--state").ok_or("state repair needs --state FILE (the server's admin-state)")?);
    let audit = a.opt("--audit").map(PathBuf::from).unwrap_or_else(|| state.with_file_name("admin-audit.jsonl"));
    // A server still running there holds the state in memory and would write over the repair.
    if let Some(p) = &a.socket {
        if Client::connect(&Way::Socket(p.clone()), &client_words()).is_ok() {
            return Err(Fail::Other(format!("a server answers on {}: stop it first", p.display())));
        }
    }
    let words = super::repair::repair(&state, &audit, local_actor()).map_err(Fail::Other)?;
    write!(out, "{words}").map_err(|e| Fail::Other(e.to_string()))
}

fn verify_from_journal(a: &Args, out: &mut dyn Write) -> Result<(), Fail> {
    use super::audit::{Anchor, Audit, AuditLog};
    let audit = a.opt("--audit").ok_or(
        "audit verify --from-journal needs --audit FILE (the log's admin-audit.jsonl) and the journal on stdin",
    )?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
        .map_err(|e| Fail::Other(format!("the journal on stdin: {e}")))?;
    let anchors = Anchor::parse_all(&text);
    let log = AuditLog::open_read_only(Path::new(audit)).map_err(|e| Fail::Other(e.to_string()))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let v = log.verify(&anchors, now);
    if a.json {
        writeln!(out, "{}", json::line(&AdminDown::AuditChecked { id: 0, check: v.check.clone() }))
            .map_err(|e| Fail::Other(e.to_string()))?;
    } else {
        let mut s = check_words(&v.check);
        s.push_str(&format!("; {} journal anchors read, {} compared with a line", anchors.len(), v.anchors_checked));
        if let Some(p) = &v.problem {
            s.push_str(&format!("\n{p}"));
        }
        writeln!(out, "{s}").map_err(|e| Fail::Other(e.to_string()))?;
    }
    match v.check.broken_at {
        Some(_) => Err(Fail::Other("the audit chain is broken".into())),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Words. Names and texts from the server pass the protocol's validators; they are cleaned again for the terminal.

fn name_or(s: &str) -> String {
    if s.is_empty() { "the server".into() } else { admin_text_clean(s, 40) }
}

fn health_words(h: &Health, w: &ob_admin::Welcome) -> String {
    let mut s = format!(
        "{} (build {}, admin version {}, room protocol {}), you are {}\n",
        name_or(&w.server_name),
        admin_text_clean(&h.build, 40),
        w.version,
        h.room_protocol,
        w.role.word()
    );
    s.push_str(&format!("up {}\n", span_words(h.uptime_s)));
    s.push_str(&format!(
        "players {} / {}, connections {}, rooms {}, games {}, world {} in {} instances, server lobby {}\n",
        h.players, h.max_players, h.connections, h.rooms, h.games, h.world_players, h.world_instances, h.hub_players
    ));
    s.push_str(&format!(
        "traffic in {} B/s, out {} B/s; kicks {}, refusals in the last minute {}, lockouts {}\n",
        h.bytes_in_per_s, h.bytes_out_per_s, h.kicks_total, h.refusals_last_min, h.lockouts_now
    ));
    s.push_str(&format!(
        "hub tick p50 {:.2} ms, p99 {:.2} ms; event queue {}; memory {} MiB; rendezvous {:?}",
        f64::from(h.hub_tick_us_p50) / 1000.0,
        f64::from(h.hub_tick_us_p99) / 1000.0,
        h.event_queue,
        h.rss_mib,
        h.rendezvous
    ));
    if let Some(st) = &h.store {
        s.push_str(&format!(
            "\nstore: {} players, {} runs, {} bytes, {} waiting, {} workers busy",
            st.players, st.runs, st.bytes, st.verify_queue, st.workers_busy
        ));
    }
    if let Some(r) = &h.report_sink {
        s.push_str(&format!("\nreports: {} written, {} dropped", r.written, r.dropped));
    }
    if h.warnings.is_empty() {
        s.push_str("\nno warnings");
    } else {
        for wn in &h.warnings {
            s.push_str(&format!("\nwarning: {}", warning_words(*wn)));
        }
    }
    s
}

fn warning_words(w: HealthWarning) -> &'static str {
    match w {
        HealthWarning::TickOverBudget => "the hub's tick takes longer than its budget",
        HealthWarning::QueueNearFull => "the hub's event queue is near full",
        HealthWarning::StoreWriteFailing => "writing the verified store fails",
        HealthWarning::BanFileUnreadable => "the ban file does not read (the last good list holds)",
        HealthWarning::ReportSinkDropping => "chat reports are being dropped",
        HealthWarning::AdminKeysUnreadable => "the admin keys file does not read (the last good list holds)",
        HealthWarning::AuditWriteFailing => "the audit log cannot be written: actions are refused",
        HealthWarning::StateWriteFailing => "the admin state file cannot be written",
    }
}

fn session_id(id: &SessionId) -> String {
    match id {
        SessionId::Room(n) => format!("room:{n}"),
        SessionId::Game(n) => format!("game:{n}"),
        SessionId::World(n) => format!("world:{n}"),
        SessionId::Hub => "hub".into(),
    }
}

/// `label`: the name Studio shows for it ("Room 1"), or empty.
fn session_line(r: &SessionRow, label: &str) -> String {
    let name = if r.name.is_empty() { String::new() } else { format!("\"{}\"", admin_text_clean(&r.name, 24)) };
    format!(
        "{:16} {:36} {}/{}  {:?}  {}",
        session_id(&r.id),
        format!("{label} {name}").trim(),
        r.players,
        r.capacity,
        r.state,
        span_words(u64::from(r.age_s))
    )
}

fn player_line(r: &PlayerRow, label: impl Fn(&SessionId) -> String) -> String {
    format!(
        "conn:{:<5} {:24} {:19}  {:12} {:?}  ping {} ms  {} kbit/s{}{}",
        r.conn,
        admin_text_clean(&r.name, 24),
        r.fp.as_deref().unwrap_or("no key"),
        r.session.as_ref().map_or("-".into(), label),
        r.activity,
        r.rtt_ms,
        r.kbps_in,
        if r.flags > 0 || r.strikes > 0 { format!("  flags {} strikes {}", r.flags, r.strikes) } else { String::new() },
        r.muted_until.map_or(String::new(), |u| format!("  muted until {}", time_words(u)))
    )
}

fn actor_words(a: &Actor) -> String {
    match a {
        Actor::Local { uid, user } => format!("{} (uid {uid})", admin_text_clean(user, 32)),
        Actor::Key { key, note } => format!("key {} {}", key_words(key), admin_text_clean(note, 60)),
        Actor::Server => "the server".into(),
    }
}

fn audit_line(r: &AuditRow) -> String {
    let mut s = format!("#{} {} {} by {}", r.seq, time_words(r.time_ms), r.act.word(), actor_words(&r.actor));
    if let Some(t) = &r.target {
        let who = match (&t.fp, t.who) {
            (Some(fp), _) => fp.clone(),
            (None, Target::Conn { conn, .. }) => format!("conn:{conn}"),
            (None, Target::Key(k)) => hex(&k),
        };
        s.push_str(&format!(" on {who}"));
        if let Some(n) = &t.name {
            s.push_str(&format!(" ({})", admin_text_clean(n, 24)));
        }
    }
    if let Some(sc) = r.scope {
        s.push_str(&format!(" scope {}", sc.word()));
    }
    if let Some(f) = r.for_secs {
        s.push_str(&format!(" for {}", span_words(u64::from(f))));
    }
    if let Some(re) = &r.reason {
        s.push_str(&format!(" — {}: {}", re.category.word(), re.text));
    }
    if let Some(n) = &r.note {
        s.push_str(&format!(" — {n}"));
    }
    if let Some(c) = r.case {
        s.push_str(&format!(" [case {c}]"));
    }
    if let Some(u) = r.undo_of {
        s.push_str(&format!(" (undoes #{u})"));
    }
    if let Some(u) = r.undone_by {
        s.push_str(&format!(" (undone by #{u})"));
    }
    s
}

fn source_words(s: &Source) -> String {
    match s {
        Source::Admin { action, by, reason, .. } => {
            format!("#{action} by {} — {}: {}", actor_words(by), reason.category.word(), reason.text)
        }
        Source::File { file: FileKind::CommandLine, .. } => "the command line or config".into(),
        Source::File { file: FileKind::BanFile, line } => format!("ban file line {line}"),
        Source::File { file: FileKind::ChatBanFile, line } => format!("chat ban file line {line}"),
    }
}

fn case_line(r: &CaseRow) -> String {
    format!(
        "case {:<4} {:?}  {} {}  {} reports, {} actions, changed {}",
        r.case,
        r.state,
        r.fp,
        if r.last_name.is_empty() { String::new() } else { format!("({})", admin_text_clean(&r.last_name, 24)) },
        r.reports,
        r.actions,
        time_words(r.updated_ms)
    )
}

fn check_words(c: &AuditCheck) -> String {
    match c.broken_at {
        None => format!("chain checked to #{} ({})", c.checked_to, time_words(c.when_ms)),
        Some(b) => format!("the chain breaks at #{b} (checked to #{}, {})", c.checked_to, time_words(c.when_ms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_words(args: &[&str]) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let (mut o, mut e) = (Vec::new(), Vec::new());
        let code = run(&args, &mut o, &mut e);
        (code, String::from_utf8(o).unwrap(), String::from_utf8(e).unwrap())
    }

    #[test]
    fn a_wrong_command_line_is_refused_before_anything_connects() {
        let nowhere = ["--socket", "/nonexistent/ob/admin.sock"];
        let (code, _, e) = run_words(&[nowhere[0], nowhere[1], "kick", "conn:1", "--reason", "spam spam"]);
        assert_eq!(code, 1);
        assert!(e.contains("--why"), "{e}");
        let (code, _, e) = run_words(&[nowhere[0], nowhere[1], "ban", "conn:1", "--why", "spam", "--reason", "x y z"]);
        assert_eq!(code, 1);
        assert!(e.contains("--permanent"), "{e}");
        let (code, _, e) = run_words(&[nowhere[0], nowhere[1], "kick", "x", "--why", "spam", "--reason", "  "]);
        assert_eq!(code, 1);
        assert!(e.contains("--reason"), "{e}");
        let (code, _, e) = run_words(&["--bogus"]);
        assert_eq!(code, 1);
        assert!(e.contains("unknown option"), "{e}");
        let (code, o, _) = run_words(&["--help"]);
        assert_eq!(code, 0);
        assert!(o.contains("key new"), "{o}");
        // No server there: exit 1, words that say so.
        let (code, _, e) = run_words(&[nowhere[0], nowhere[1], "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("there is none") || e.contains("its folder"), "{e}");
        let (code, _, e) = run_words(&["--remote", "h:1", "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("--pin"), "{e}");
        let (code, _, e) = run_words(&["--remote", "h:1", "--pin", "abc", "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("32 hex digits"), "{e}");
        let (code, _, e) = run_words(&["--remote", "h:1", "--ssh", "op@h", "--pin", &"ab".repeat(16), "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("give one way"), "{e}");
        // A key file that is not there is said before anything goes on the network.
        let (code, _, e) =
            run_words(&["--remote", "192.0.2.1:9", "--pin", &"ab".repeat(16), "--key", "/nonexistent/k.key", "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("/nonexistent/k.key"), "{e}");
        let (code, _, e) = run_words(&["--ssh", "-oProxyCommand=x", "status"]);
        assert_eq!(code, 1);
        assert!(e.contains("option of ssh"), "{e}");
    }

    #[test]
    fn sessions_read_as_the_lists_print_them() {
        assert_eq!(parse_session("game:12"), Ok(SessionId::Game(12)));
        assert_eq!(parse_session("world:1"), Ok(SessionId::World(1)));
        assert_eq!(parse_session("hub"), Ok(SessionId::Hub));
        assert!(parse_session("lobby").is_err());
        for id in [SessionId::Room(3), SessionId::Game(4), SessionId::World(1), SessionId::Hub] {
            assert_eq!(parse_session(&session_id(&id)), Ok(id));
        }
    }
}

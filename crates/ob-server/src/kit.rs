//! The operator kit's commands (#735, docs/running-a-server.md): `ob-server players | export | delete | ban | unban |
//! bans | prune | backup --store FILE ...` work on a verified-play server's store, whether or not the server runs (the
//! store is SQLite in WAL mode). Each command returns the text to print, or a plain error.
use crate::run_store::{RunStore, StoreLimits};
use std::path::{Path, PathBuf};

pub const COMMANDS: &[&str] = &["players", "export", "delete", "ban", "unban", "bans", "prune", "backup"];

/// The text a verified-play server prints the first time it starts on a new store file (#735): what it keeps, whose
/// responsibility that is, and where the privacy notice template is. `retain_days` 0 is retention off.
pub fn first_run_text(store: &Path, retain_days: u32) -> String {
    let retention = match retain_days {
        0 => "Retention is off: nothing is deleted unless you delete it.".to_string(),
        n => format!("Retention: players not seen for {n} days are deleted with their runs."),
    };
    format!(
        "== First start: this server made a new store ({store}) ==\n\
         What it keeps, in that file: each player's public key and chosen display name, the run files they submit (their\n\
         recorded driving), the times and verdicts, and your ban list. No e-mail, no account, no password, no game files.\n\
         A player's IP address appears only in this program's log, on refusal lines; keep logs no longer than you tell\n\
         your players (suggested: 7 days).\n\
         {retention}\n\
         You run this server, so you are responsible for this data. Tell your players what you keep, answer requests to\n\
         export or delete it (`ob-server players`, `export`, `delete`; see --help) and keep the server up to date.\n\
         Overbright runs no server and cannot see yours.\n\
         A privacy notice template and the data map are in docs/server-privacy.md of the source; the operator guide is\n\
         docs/running-a-server.md. This text is shown only on the first start.\n",
        store = store.display()
    )
}

struct Args {
    store: Option<PathBuf>,
    out: Option<PathBuf>,
    note: String,
    name: Option<String>,
    retain_days: u32,
    yes: bool,
    positional: Vec<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        store: None,
        out: None,
        note: String::new(),
        name: None,
        retain_days: 365,
        yes: false,
        positional: vec![],
    };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or_else(|| format!("{what} needs a value"));
        match x.as_str() {
            "--store" => a.store = Some(val("--store")?.into()),
            "--out" | "--to" => a.out = Some(val(x)?.into()),
            "--note" => a.note = val("--note")?,
            "--name" => a.name = Some(val("--name")?),
            "--retain-days" => {
                a.retain_days = val("--retain-days")?.parse().map_err(|_| "--retain-days needs a number".to_string())?
            }
            "--yes" => a.yes = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => a.positional.push(x.clone()),
        }
    }
    Ok(a)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn fingerprint(key: &[u8; 32]) -> String {
    ob_net::player_key::fingerprint_of(key)
}

fn day(t: i64) -> String {
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm), UTC.
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn open(a: &Args) -> Result<RunStore, String> {
    let p = a.store.as_deref().ok_or("--store FILE is needed")?;
    if !p.exists() {
        return Err(format!("{}: no such store (nothing is created by this command)", p.display()));
    }
    RunStore::open(p, StoreLimits::default()).map_err(|e| format!("{}: {e}", p.display()))
}

/// The one player the text names: a whole key, a prefix of one or the fingerprint the game shows.
fn one_player(st: &RunStore, text: Option<&String>, allow_unknown_full_key: bool) -> Result<[u8; 32], String> {
    let text =
        text.ok_or("name the player: the fingerprint the game shows (3f2a-9c01-77de-4b10) or the start of the key")?;
    let found = st.find_players(text).map_err(|e| e.to_string())?;
    match found.as_slice() {
        [(k, _)] => Ok(*k),
        [] => {
            let t: String = text.chars().filter(|c| *c != '-').collect();
            if allow_unknown_full_key && t.len() == 64 && t.bytes().all(|c| c.is_ascii_hexdigit()) {
                let mut k = [0u8; 32];
                for (i, b) in k.iter_mut().enumerate() {
                    *b = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
                }
                return Ok(k);
            }
            Err(format!("no player matches {text:?} (use `players` to list them; give at least 8 hex digits)"))
        }
        many => Err(format!("{text:?} matches {} players; give more digits", many.len())),
    }
}

/// Runs one command (`cmd` is one of [`COMMANDS`]).
pub fn run(cmd: &str, args: &[String]) -> Result<String, String> {
    let a = parse(args)?;
    let mut st = open(&a)?;
    let mut out = String::new();
    match cmd {
        "players" => {
            let mut rows = st.list_players().map_err(|e| e.to_string())?;
            if let Some(n) = &a.name {
                let n = n.to_lowercase();
                rows.retain(|r| r.name.to_lowercase().contains(&n));
            }
            for r in &rows {
                out.push_str(&format!(
                    "{}  {}  first {}  last {}  runs {}{}\n",
                    fingerprint(&r.key),
                    r.name,
                    day(r.first_seen),
                    day(r.last_seen),
                    r.runs,
                    if r.banned { "  BANNED" } else { "" }
                ));
            }
            out.push_str(&format!("{} players\n", rows.len()));
        }
        "export" => {
            let key = one_player(&st, a.positional.first(), false)?;
            let dir = a.out.as_deref().ok_or("--out DIR is needed")?;
            let (text, runs) = st.export_player(&key).map_err(|e| e.to_string())?.ok_or("no such player")?;
            write_export(dir, &text, &runs)?;
            out.push_str(&format!(
                "wrote {} ({} run files) for {}\n",
                dir.join("player.txt").display(),
                runs.len(),
                fingerprint(&key)
            ));
        }
        "delete" => {
            let key = one_player(&st, a.positional.first(), false)?;
            let name = st.name(&key).map_err(|e| e.to_string())?.unwrap_or_default();
            if !a.yes {
                return Err(format!(
                    "this deletes {name:?} ({}) and every run only that player submitted, for good; run it again with --yes (export first to keep a copy)",
                    fingerprint(&key)
                ));
            }
            let d = st.delete_player(&key).map_err(|e| e.to_string())?.ok_or("no such player")?;
            st.compact().map_err(|e| e.to_string())?;
            out.push_str(&format!(
                "deleted {name:?} ({}): {} player, {} run files\n",
                fingerprint(&key),
                d.players,
                d.runs
            ));
        }
        "ban" => {
            let key = one_player(&st, a.positional.first(), true)?;
            let new = st.ban(&key, &a.note, now()).map_err(|e| e.to_string())?;
            out.push_str(&format!("{} {}\n", fingerprint(&key), if new { "banned" } else { "was banned already" }));
        }
        "unban" => {
            let key = one_player(&st, a.positional.first(), true)?;
            let was = st.unban(&key).map_err(|e| e.to_string())?;
            out.push_str(&format!(
                "{} {}\n",
                fingerprint(&key),
                if was { "is no longer banned" } else { "was not banned" }
            ));
        }
        "bans" => {
            let bans = st.bans().map_err(|e| e.to_string())?;
            for (k, at, note) in &bans {
                out.push_str(&format!("{}  {}  since {}  {note}\n", hex(k), fingerprint(k), day(*at)));
            }
            out.push_str(&format!("{} banned keys\n", bans.len()));
        }
        "prune" => {
            if a.retain_days == 0 {
                return Err(
                    "--retain-days must be at least 1 (a server started with --retain-days 0 keeps everything)".into(),
                );
            }
            let t = now();
            let d = st.prune(t - i64::from(a.retain_days) * 86_400, t - 7 * 86_400).map_err(|e| e.to_string())?;
            st.compact().map_err(|e| e.to_string())?;
            out.push_str(&format!(
                "removed {} players and {} run files older than {} days\n",
                d.players, d.runs, a.retain_days
            ));
        }
        "backup" => {
            let to = a.out.as_deref().ok_or("--to FILE is needed")?;
            if to.exists() {
                return Err(format!("{} exists; a backup never overwrites", to.display()));
            }
            st.backup(to).map_err(|e| e.to_string())?;
            out.push_str(&format!("wrote a consistent copy to {}\n", to.display()));
        }
        _ => return Err(format!("unknown command {cmd}")),
    }
    Ok(out)
}

fn write_export(dir: &Path, text: &str, runs: &[([u8; 32], Vec<u8>)]) -> Result<(), String> {
    let e = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let runs_dir = dir.join("runs");
    std::fs::create_dir_all(&runs_dir).map_err(|x| e(&runs_dir, x))?;
    std::fs::write(dir.join("player.txt"), text).map_err(|x| e(&dir.join("player.txt"), x))?;
    for (h, body) in runs {
        let p = runs_dir.join(format!("{}.run", hex(h)));
        std::fs::write(&p, body).map_err(|x| e(&p, x))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_run_text_says_what_is_kept_whose_duty_it_is_and_where_the_template_is() {
        let t = super::first_run_text(std::path::Path::new("/data/runs.sqlite"), 365);
        for want in ["/data/runs.sqlite", "public key", "display name", "run files", "no e-mail", "IP address", "log", "7 days", "responsible", "export", "delete", "365 days", "docs/server-privacy.md"] {
            assert!(t.to_lowercase().contains(&want.to_lowercase()), "missing {want:?} in {t}");
        }
        assert!(super::first_run_text(std::path::Path::new("s"), 0).contains("Retention is off"));
    }

    #[test]
    fn dates_are_civil_utc() {
        assert_eq!(super::day(0), "1970-01-01");
        assert_eq!(super::day(1_797_379_200), "2026-12-16");
        assert_eq!(super::day(951_782_400), "2000-02-29");
    }
}

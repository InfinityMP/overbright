//! The command line's words for targets, durations and times (`ob-server admin kick FP|KEY|conn:N`, `--for 7d`).
//!
//! A target is the full key (64 hex digits, always unambiguous), a fingerprint (`0123-4567-89ab-cdef`, 64 bits: it
//! may match more than one key, which is refused with the candidates), `conn:N` (a connection without a key) or the
//! name of a player who is on (exactly one must have it). A fingerprint, a connection and a name are looked up in what the server lists ([`resolve`]): its players, bans, mutes and
//! cases.

use ob_net_proto::admin::*;

/// What a person typed as a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Key([u8; 32]),
    Fp(String),
    Conn(u64),
    /// A player's name.
    Name(String),
}

/// Reads a target: `KEY` (64 hex digits, optionally `ed25519:`), `FP` (`0123-4567-89ab-cdef`, any case), `conn:N`, or a
/// player's name (anything else that a name can be).
pub fn parse_target(s: &str) -> Result<Typed, String> {
    let t = s.trim();
    if let Some(n) = t.strip_prefix("conn:") {
        return n.parse().map(Typed::Conn).map_err(|_| format!("'{s}': conn: needs a connection number"));
    }
    let lower = t.to_ascii_lowercase();
    let hexkey = lower.strip_prefix("ed25519:").unwrap_or(&lower);
    if let Some(k) = parse_hex32(hexkey) {
        return Ok(Typed::Key(k));
    }
    if fingerprint_ok(&lower) {
        return Ok(Typed::Fp(lower));
    }
    // A key or a fingerprint with a digit missing is a slip, not somebody's name.
    let digits = |s: &str| s.len() >= 12 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if t.is_empty() || t.chars().count() > ob_net_proto::limits::NAME_CHARS || digits(hexkey) {
        return Err(format!(
            "'{s}' is not a key (64 hex digits), a fingerprint (0123-4567-89ab-cdef), conn:N or a player's name"
        ));
    }
    Ok(Typed::Name(t.to_string()))
}

/// 64 hex digits as 32 bytes.
pub fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(k)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// An operator key as every log line and list writes it: `ed25519:` and the first eight digits, as its line in the keys
/// file starts.
pub fn key_words(key: &[u8; 32]) -> String {
    format!("ed25519:{}…", hex(&key[..4]))
}

/// What the server knows of keys and connections, for [`resolve`].
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub players: Vec<PlayerRow>,
    /// (key, fingerprint) pairs from bans, mutes and cases.
    pub keys: Vec<([u8; 32], String)>,
}

impl Known {
    /// Every full key the lists name, with its fingerprint.
    pub fn add_key(&mut self, key: [u8; 32], fp: &str) {
        if !self.keys.iter().any(|(k, _)| *k == key) {
            self.keys.push((key, fp.to_ascii_lowercase()));
        }
    }
}

/// The target for a request: a key as typed, a fingerprint looked up (exactly one key must have it), a connection
/// looked up among the players (with its start time; a connection that proved a key is still aimed at by connection,
/// and the server acts on its key).
pub fn resolve(t: &Typed, known: &Known) -> Result<Target, String> {
    match t {
        Typed::Key(k) => Ok(Target::Key(*k)),
        Typed::Conn(c) => known
            .players
            .iter()
            .find(|p| p.conn == *c)
            .map(|p| Target::Conn { conn: p.conn, since_ms: p.since_ms })
            .ok_or_else(|| format!("no player on connection {c} (it may have left)")),
        Typed::Name(n) => {
            let of = |p: &PlayerRow| {
                p.key.map_or(Target::Conn { conn: p.conn, since_ms: p.since_ms }, Target::Key)
            };
            let same: Vec<&PlayerRow> =
                known.players.iter().filter(|p| p.name.to_lowercase() == n.to_lowercase()).collect();
            match same.as_slice() {
                [] => Err(format!(
                    "no player named '{n}' is on the server; a player who has left is named by fingerprint or key"
                )),
                [one] => Ok(of(one)),
                many if many.iter().all(|p| p.key.is_some() && p.key == many[0].key) => Ok(of(many[0])),
                many => Err(format!(
                    "{} players are named '{n}'; name the one you mean: {}",
                    many.len(),
                    many.iter()
                        .map(|p| format!("conn:{} ({})", p.conn, p.fp.as_deref().unwrap_or("no key")))
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            }
        }
        Typed::Fp(fp) => {
            let mut keys: Vec<[u8; 32]> = Vec::new();
            for p in &known.players {
                if let (Some(k), Some(f)) = (p.key, &p.fp) {
                    if f.eq_ignore_ascii_case(fp) && !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
            for (k, f) in &known.keys {
                if f.eq_ignore_ascii_case(fp) && !keys.contains(k) {
                    keys.push(*k);
                }
            }
            match keys.len() {
                0 => Err(format!(
                    "no key with fingerprint {fp} is online, banned, muted or in a case; give the full key (64 hex digits)"
                )),
                1 => Ok(Target::Key(keys[0])),
                _ => Err(format!(
                    "fingerprint {fp} matches more than one key; give the full key, one of: {}",
                    keys.iter().map(|k| hex(k)).collect::<Vec<_>>().join(", ")
                )),
            }
        }
    }
}

/// A plain room's number for people: rooms have no name that may be shown (the id is a hash), so they are counted in the
/// order of their ids: "Room 1", "Room 2", the same in Studio and on the command line.
pub fn room_number(ids: impl IntoIterator<Item = SessionId>, id: &SessionId) -> Option<usize> {
    let SessionId::Room(n) = id else { return None };
    let mut rooms: Vec<u32> =
        ids.into_iter().filter_map(|r| if let SessionId::Room(n) = r { Some(n) } else { None }).collect();
    rooms.sort_unstable();
    rooms.dedup();
    rooms.iter().position(|x| x == n).map(|i| i + 1)
}

/// A session's name for people, as Studio writes it: "Room 1", "Game 3", "World 1", "Server lobby".
pub fn session_words(id: &SessionId, ids: impl IntoIterator<Item = SessionId>) -> String {
    match id {
        SessionId::Room(_) => room_number(ids, id).map_or("Room".into(), |k| format!("Room {k}")),
        SessionId::Game(n) => format!("Game {n}"),
        SessionId::World(n) => format!("World {n}"),
        SessionId::Hub => "Server lobby".into(),
    }
}

/// A duration: `90s`, `10m`, `1h`, `7d`, `2w` (a bare number is seconds).
pub fn parse_duration(s: &str) -> Result<u32, String> {
    let t = s.trim();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u64 = num.parse().map_err(|_| format!("'{s}' is not a duration (90s, 10m, 1h, 7d, 2w)"))?;
    let mul = match unit {
        "" | "s" => 1,
        "m" | "min" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 7 * 86_400,
        _ => return Err(format!("'{s}' is not a duration (90s, 10m, 1h, 7d, 2w)")),
    };
    u32::try_from(n * mul).map_err(|_| format!("'{s}' is too long"))
}

/// A span for a person: `10 min`, `1 h`, `7 days`.
pub fn span_words(secs: u64) -> String {
    match secs {
        s if s >= 86_400 && s % 86_400 == 0 => format!("{} day{}", s / 86_400, if s == 86_400 { "" } else { "s" }),
        s if s >= 3600 && s % 3600 == 0 => format!("{} h", s / 3600),
        s if s >= 60 && s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// Unix ms as `2026-12-20 14:03:11 UTC`.
pub fn time_words(ms: u64) -> String {
    if ms == FOREVER {
        return "until lifted".into();
    }
    let secs = (ms / 1000) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm), UTC.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(conn: u64, key: Option<[u8; 32]>, fp: Option<&str>) -> PlayerRow {
        PlayerRow {
            conn,
            since_ms: 1000 + conn,
            number: 1,
            name: "Racer".into(),
            key,
            fp: fp.map(str::to_string),
            session: None,
            activity: ob_net_proto::Activity::Menus,
            rtt_ms: 0,
            kbps_in: 0,
            flags: 0,
            strikes: 0,
            muted_until: None,
        }
    }

    #[test]
    fn targets_read_as_keys_fingerprints_or_connections() {
        let k = [0xab; 32];
        assert_eq!(parse_target(&hex(&k)), Ok(Typed::Key(k)));
        assert_eq!(parse_target(&format!("ed25519:{}", hex(&k).to_uppercase())), Ok(Typed::Key(k)));
        assert_eq!(parse_target("0123-4567-89AB-cdef"), Ok(Typed::Fp("0123-4567-89ab-cdef".into())));
        assert_eq!(parse_target("conn:12"), Ok(Typed::Conn(12)));
        assert!(parse_target("conn:x").is_err());
        assert_eq!(parse_target("Racer"), Ok(Typed::Name("Racer".into())));
        assert!(parse_target("").is_err());
        assert!(parse_target("0123-4567-89ab").is_err());
    }

    #[test]
    fn a_fingerprint_must_name_exactly_one_key_and_a_connection_carries_its_start() {
        let (a, b) = ([1; 32], [2; 32]);
        let mut known = Known {
            players: vec![row(5, Some(a), Some("0000-0000-0000-0001")), row(6, None, None)],
            ..Known::default()
        };
        assert_eq!(resolve(&Typed::Fp("0000-0000-0000-0001".into()), &known), Ok(Target::Key(a)));
        assert_eq!(resolve(&Typed::Conn(6), &known), Ok(Target::Conn { conn: 6, since_ms: 1006 }));
        assert!(resolve(&Typed::Conn(7), &known).unwrap_err().contains("left"));
        assert!(resolve(&Typed::Fp("0000-0000-0000-0009".into()), &known).unwrap_err().contains("full key"));
        // Two keys behind one fingerprint (64 bits can collide): refused, both named.
        known.add_key(b, "0000-0000-0000-0001");
        let e = resolve(&Typed::Fp("0000-0000-0000-0001".into()), &known).unwrap_err();
        assert!(e.contains(&hex(&a)) && e.contains(&hex(&b)), "{e}");
        assert_eq!(resolve(&Typed::Key(b), &known), Ok(Target::Key(b)));
    }

    #[test]
    fn a_name_must_be_one_players_who_is_on() {
        let named = |mut r: PlayerRow, n: &str| {
            r.name = n.into();
            r
        };
        let known = Known {
            players: vec![
                named(row(5, Some([1; 32]), Some("0000-0000-0000-0001")), "Racer"),
                named(row(6, None, None), "Lena"),
                named(row(7, None, None), "lena"),
                named(row(8, None, None), "Bob"),
            ],
            ..Known::default()
        };
        let of = |n: &str| resolve(&Typed::Name(n.into()), &known);
        assert_eq!(of("racer"), Ok(Target::Key([1; 32])));
        assert_eq!(of("Bob"), Ok(Target::Conn { conn: 8, since_ms: 1008 }));
        let e = of("Lena").unwrap_err();
        assert!(e.contains("conn:6") && e.contains("conn:7"), "{e}");
        assert!(of("Moth").unwrap_err().contains("has left"));
    }

    #[test]
    fn rooms_are_counted_in_the_order_of_their_ids() {
        let ids = [SessionId::Room(900), SessionId::World(1), SessionId::Room(7)];
        assert_eq!(session_words(&ids[0], ids), "Room 2");
        assert_eq!(session_words(&ids[2], ids), "Room 1");
        assert_eq!(session_words(&SessionId::Hub, ids), "Server lobby");
    }

    #[test]
    fn durations_and_times_read_and_print() {
        assert_eq!(parse_duration("90s"), Ok(90));
        assert_eq!(parse_duration("90"), Ok(90));
        assert_eq!(parse_duration("10m"), Ok(600));
        assert_eq!(parse_duration("1h"), Ok(3600));
        assert_eq!(parse_duration("7d"), Ok(604_800));
        assert_eq!(parse_duration("2w"), Ok(1_209_600));
        assert!(parse_duration("1y").is_err());
        assert!(parse_duration("h").is_err());
        assert!(parse_duration("99999999999d").is_err());
        assert_eq!(span_words(600), "10 min");
        assert_eq!(span_words(86_400), "1 day");
        assert_eq!(span_words(604_800), "7 days");
        assert_eq!(time_words(1_766_239_391_000), "2025-12-20 14:03:11 UTC");
        assert_eq!(time_words(FOREVER), "until lifted");
    }
}

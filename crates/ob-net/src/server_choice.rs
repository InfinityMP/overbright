//! Choose profile and server key (#768): what the Online tab remembers between connects to a listed server, and the
//! rules of its two steps after Connect.
//!
//! - **The server's key.** A listed server is known by the SHA-256 of the certificate it showed the first time (the
//!   pin, `online.txt`'s `server ADDR CERT` line, which the launcher writes). On Connect the game asks the server once
//!   and compares ([`key_check`]): the first answer is pinned, the same key goes on, and a different key stops at a
//!   blocking question (Connect anyway or Back). Only Connect anyway keeps the new key ([`Remembered::accept_pin`]).
//! - **The player's key** stays per server key (`crate::player_key::KeyStore`): a server whose key changed gets a new
//!   player key, and runs kept under the old one stay with the old server key, as the launcher's page says.
//! - **The profile.** The career profile a player brings is chosen once per server ([`profile_step`]): skipped when
//!   there is only one profile or the one used last on that server is still there.
//!
//! The file, `online-choices.txt`, sits beside `online.txt` in the game's data folder. It is untrusted text (size
//! capped, bad lines skipped) and is read or written only by the Online tab's server flow, which exists only with
//! online play on; [`choice_file_uses`] counts every read and write for the online-off tests. It holds addresses, key
//! hashes and profile names, no secret, and is still written readable by its owner only (0600 on Unix), like the keys.

use std::path::{Path, PathBuf};

/// The file's name, beside `online.txt`.
pub const FILE: &str = "online-choices.txt";
/// The folder of the player's keys (`crate::player_key::KeyStore`) beside the file; the launcher uses the same one.
pub const KEYS_DIR: &str = "online-keys";
/// The most bytes read: a larger file is not ours and is ignored whole.
pub const FILE_MAX: u64 = 16 * 1024;
/// The most servers remembered (a server list holds six; old addresses fall out first).
pub const MAX_SERVERS: usize = 16;
/// The longest address and profile name taken from the file.
const ADDR_MAX: usize = 64;
const PROFILE_MAX: usize = 64;

static USES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times this process read or wrote the choices file. Zero unless the player used the Online tab's servers.
pub fn choice_file_uses() -> u64 {
    USES.load(std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    static USES_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Like [`choice_file_uses`], but only the uses made on the calling thread (what a test driving one game reads).
pub fn choice_file_uses_here() -> u64 {
    USES_HERE.with(|c| c.get())
}

fn note_use() {
    USES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    USES_HERE.with(|c| c.set(c.get() + 1));
}

/// What the game remembers about the servers the player connected to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remembered {
    /// The server connected to last (`IP:PORT`): the Servers screen preselects it.
    pub last_server: Option<String>,
    /// Per server, the profile brought there last (most recent first).
    pub profiles: Vec<(String, String)>,
    /// Per server, a key the game pinned: `(address, the pin it replaced (None: none), the new pin)`. It applies only
    /// while the launcher still passes the pin it replaced, so a pin the player sets on the launcher's page wins.
    pub pins: Vec<(String, Option<[u8; 32]>, [u8; 32])>,
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn parse_hex32(t: &str) -> Option<[u8; 32]> {
    if t.len() != 64 || !t.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// An address as the file may hold it: one token, short, printable ASCII (the launcher normalised it when it was
/// listed; a damaged one only fails to match).
fn address_ok(a: &str) -> bool {
    !a.is_empty() && a.len() <= ADDR_MAX && a.bytes().all(|b| b.is_ascii_graphic())
}

/// A profile name as the file may hold it: one line, no control characters, short.
fn profile_ok(p: &str) -> bool {
    !p.trim().is_empty() && p.chars().count() <= PROFILE_MAX && !p.chars().any(char::is_control)
}

impl Remembered {
    /// The file in the data folder `dir`.
    pub fn path_in(dir: &Path) -> PathBuf {
        dir.join(FILE)
    }

    /// Reads the file's text (untrusted: a bad line is skipped, a repeated server keeps its first line, at most
    /// [`MAX_SERVERS`] of each kind).
    pub fn parse(t: &str) -> Remembered {
        let mut r = Remembered::default();
        for l in t.lines() {
            let mut it = l.trim().splitn(2, ' ');
            let (Some(k), rest) = (it.next(), it.next().unwrap_or("").trim()) else { continue };
            match k {
                "last" if address_ok(rest) => r.last_server = Some(rest.to_string()),
                "profile" => {
                    if let Some((a, p)) = rest.split_once(' ')
                        && address_ok(a)
                        && profile_ok(p)
                        && r.profiles.len() < MAX_SERVERS
                        && !r.profiles.iter().any(|(x, _)| x == a)
                    {
                        r.profiles.push((a.to_string(), p.trim().to_string()));
                    }
                }
                "pin" => {
                    let w: Vec<&str> = rest.split_whitespace().collect();
                    if let [a, old, new] = w[..]
                        && address_ok(a)
                        && let Some(new) = parse_hex32(new)
                        && (old == "-" || parse_hex32(old).is_some())
                        && r.pins.len() < MAX_SERVERS
                        && !r.pins.iter().any(|(x, ..)| x == a)
                    {
                        r.pins.push((a.to_string(), parse_hex32(old), new));
                    }
                }
                _ => {}
            }
        }
        r
    }

    /// The file's text.
    pub fn text(&self) -> String {
        let mut out = String::from("# Online play (experimental): the servers you connected to from the Online tab.\n");
        if let Some(a) = &self.last_server {
            out.push_str(&format!("last {a}\n"));
        }
        for (a, p) in &self.profiles {
            out.push_str(&format!("profile {a} {p}\n"));
        }
        for (a, old, new) in &self.pins {
            out.push_str(&format!("pin {a} {} {}\n", old.as_ref().map_or_else(|| "-".to_string(), hex32), hex32(new)));
        }
        out
    }

    /// The file in `dir`, or nothing remembered (missing, too large, not a plain file, unreadable).
    pub fn load(dir: &Path) -> Remembered {
        note_use();
        let path = Self::path_in(dir);
        match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= FILE_MAX => {}
            _ => return Remembered::default(),
        }
        match std::fs::read(&path) {
            Ok(b) => Remembered::parse(&String::from_utf8_lossy(&b)),
            Err(_) => Remembered::default(),
        }
    }

    /// Writes the file in `dir` (made if missing): a new file renamed over the old one, readable by its owner only.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        use std::io::Write;
        note_use();
        std::fs::create_dir_all(dir)?;
        let path = Self::path_in(dir);
        let tmp = dir.join(format!("{FILE}.new"));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        #[cfg(unix)]
        {
            // An older leftover may have been made with wider rights: narrow it before writing.
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(self.text().as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &path)
    }

    /// The profile brought to `addr` last.
    pub fn profile_for(&self, addr: &str) -> Option<&str> {
        self.profiles.iter().find(|(a, _)| a == addr).map(|(_, p)| p.as_str())
    }

    /// A connect to `addr` with `profile` went through: both are remembered (that server first, the oldest dropped).
    pub fn remember(&mut self, addr: &str, profile: &str) {
        self.last_server = Some(addr.to_string());
        self.profiles.retain(|(a, _)| a != addr);
        self.profiles.insert(0, (addr.to_string(), profile.to_string()));
        self.profiles.truncate(MAX_SERVERS);
    }

    /// The pin in force for `addr`, given the one the launcher passed: the game's own pin when it replaced exactly that
    /// one, else the launcher's.
    pub fn pin_for(&self, addr: &str, launcher: Option<[u8; 32]>) -> Option<[u8; 32]> {
        match self.pins.iter().find(|(a, ..)| a == addr) {
            Some((_, old, new)) if *old == launcher => Some(*new),
            _ => launcher,
        }
    }

    /// Pins `new` for `addr` in place of the launcher's `launcher` pin (the first contact, or Connect anyway).
    pub fn accept_pin(&mut self, addr: &str, launcher: Option<[u8; 32]>, new: [u8; 32]) {
        self.pins.retain(|(a, ..)| a != addr);
        self.pins.insert(0, (addr.to_string(), launcher, new));
        self.pins.truncate(MAX_SERVERS);
    }
}

/// How the key a server showed compares with its pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCheck {
    /// No pin yet: this key is pinned now (the first contact).
    First,
    /// The pinned key.
    Same,
    /// Another key than the pinned one: the blocking question (Connect anyway or Back).
    Changed { pinned: [u8; 32], seen: [u8; 32] },
}

/// Compares the key `seen` with the pin in force.
pub fn key_check(pinned: Option<[u8; 32]>, seen: [u8; 32]) -> KeyCheck {
    match pinned {
        None => KeyCheck::First,
        Some(p) if p == seen => KeyCheck::Same,
        Some(pinned) => KeyCheck::Changed { pinned, seen },
    }
}

/// A server key's fingerprint as the operator's `ob-server` prints it and the launcher's page shows it.
pub fn server_fingerprint(cert: &[u8; 32]) -> String {
    crate::grouped_hex(&cert[..crate::FINGERPRINT_LEN])
}

/// The Choose profile step after the key check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileStep {
    /// There is no profile to bring: the player makes one first.
    NoProfile,
    /// Skipped: this profile is brought (the only one, or the one used last on this server).
    Skip(String),
    /// The list, with this row selected (the loaded profile's, else the first).
    Choose { selected: usize },
}

/// Which profile step follows for the profiles on disk `names`, the one brought to this server last and the one loaded.
pub fn profile_step(names: &[String], last_here: Option<&str>, loaded: Option<&str>) -> ProfileStep {
    match names {
        [] => ProfileStep::NoProfile,
        [only] => ProfileStep::Skip(only.clone()),
        _ => match last_here.and_then(|l| names.iter().find(|n| n.as_str() == l)) {
            Some(n) => ProfileStep::Skip(n.clone()),
            None => ProfileStep::Choose { selected: loaded.and_then(|l| names.iter().position(|n| n == l)).unwrap_or(0) },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_profile_step_is_skipped_for_one_profile_or_the_one_used_last() {
        assert_eq!(profile_step(&[], Some("ANN"), None), ProfileStep::NoProfile);
        assert_eq!(profile_step(&names(&["ANN"]), None, None), ProfileStep::Skip("ANN".into()));
        assert_eq!(profile_step(&names(&["ANN"]), Some("BOB"), None), ProfileStep::Skip("ANN".into()));
        let two = names(&["ANN", "BOB", "CY"]);
        assert_eq!(profile_step(&two, Some("BOB"), Some("ANN")), ProfileStep::Skip("BOB".into()));
        // The one used last was deleted: the list, at the loaded profile.
        assert_eq!(profile_step(&two, Some("GONE"), Some("CY")), ProfileStep::Choose { selected: 2 });
        assert_eq!(profile_step(&two, None, None), ProfileStep::Choose { selected: 0 });
        assert_eq!(profile_step(&two, None, Some("GONE")), ProfileStep::Choose { selected: 0 });
    }

    #[test]
    fn a_changed_key_is_never_the_same_key() {
        assert_eq!(key_check(None, [1; 32]), KeyCheck::First);
        assert_eq!(key_check(Some([1; 32]), [1; 32]), KeyCheck::Same);
        assert_eq!(key_check(Some([1; 32]), [2; 32]), KeyCheck::Changed { pinned: [1; 32], seen: [2; 32] });
        // One byte past the fingerprint's 16 differs: still a changed key (the whole hash is compared).
        let mut near = [1u8; 32];
        near[31] = 9;
        assert!(matches!(key_check(Some([1; 32]), near), KeyCheck::Changed { .. }));
        assert_eq!(server_fingerprint(&[0x3f; 32]), "3f3f-3f3f-3f3f-3f3f-3f3f-3f3f-3f3f-3f3f");
    }

    #[test]
    fn remembered_choices_round_trip_and_follow_the_launchers_pin() {
        let mut r = Remembered::default();
        r.remember("203.0.113.5:27040", "ANN");
        r.remember("[2001:db8::1]:27040", "BOB");
        r.remember("203.0.113.5:27040", "CY");
        assert_eq!(r.last_server.as_deref(), Some("203.0.113.5:27040"));
        assert_eq!(r.profile_for("203.0.113.5:27040"), Some("CY"));
        assert_eq!(r.profile_for("[2001:db8::1]:27040"), Some("BOB"));
        assert_eq!(r.profiles.len(), 2);
        // The first contact pins; Connect anyway replaces the launcher's pin.
        r.accept_pin("[2001:db8::1]:27040", None, [7; 32]);
        r.accept_pin("203.0.113.5:27040", Some([1; 32]), [2; 32]);
        let back = Remembered::parse(&r.text());
        assert_eq!(back, r);
        assert_eq!(back.pin_for("203.0.113.5:27040", Some([1; 32])), Some([2; 32]));
        assert_eq!(back.pin_for("[2001:db8::1]:27040", None), Some([7; 32]));
        // The player trusted another key on the launcher's page since: that one wins.
        assert_eq!(back.pin_for("203.0.113.5:27040", Some([3; 32])), Some([3; 32]));
        assert_eq!(back.pin_for("198.51.100.1:1", None), None);
    }

    #[test]
    fn the_file_is_untrusted() {
        let good = "ab".repeat(32);
        let t = format!(
            "last 203.0.113.5:27040\nprofile 203.0.113.5:27040 ANN\nprofile 203.0.113.5:27040 BOB\nprofile bad\nprofile 1.2.3.4:5 \u{7}X\n\
             pin 1.2.3.4:5 - {good}\npin 1.2.3.4:5 - {good}\npin 6.7.8.9:1 zz {good}\npin 6.7.8.9:1 - short\nnonsense\npin a b\n"
        );
        let r = Remembered::parse(&t);
        assert_eq!(r.profile_for("203.0.113.5:27040"), Some("ANN"), "the first line of a server counts");
        assert_eq!(r.profiles.len(), 1);
        assert_eq!(r.pins, vec![("1.2.3.4:5".to_string(), None, [0xab; 32])]);
        let many: String = (0..100).map(|i| format!("profile 10.0.0.{i}:1 P{i}\n")).collect();
        assert_eq!(Remembered::parse(&many).profiles.len(), MAX_SERVERS);
        let mut r = Remembered::default();
        for i in 0..40 {
            r.remember(&format!("10.0.0.{i}:1"), "P");
        }
        assert_eq!(r.profiles.len(), MAX_SERVERS);
        assert_eq!(r.profiles[0].0, "10.0.0.39:1");
    }

    #[test]
    fn the_file_is_written_for_its_owner_only_and_a_large_one_is_ignored() {
        let d = std::env::temp_dir().join(format!("ob-server-choice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(Remembered::load(&d), Remembered::default());
        assert!(!d.exists(), "reading makes nothing");
        let mut r = Remembered::default();
        r.remember("203.0.113.5:27040", "ANN");
        r.save(&d).unwrap();
        assert_eq!(Remembered::load(&d), r);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(Remembered::path_in(&d)).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{mode:o}");
        }
        std::fs::write(Remembered::path_in(&d), "x".repeat(FILE_MAX as usize + 1)).unwrap();
        assert_eq!(Remembered::load(&d), Remembered::default());
        let _ = std::fs::remove_dir_all(&d);
    }
}

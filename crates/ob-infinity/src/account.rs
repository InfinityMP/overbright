//! The account this device is signed in with, read from the file every Infinity game and the Infinity Launcher share
//! (`accounts.dat`). Read only: signing in and out is the Launcher's.
//!
//! The file is `key=value` lines (`v=1` first). On Windows it is protected for this Windows user (DPAPI); elsewhere it is
//! plain text only its owner may read, and a file others can read is not taken.
use crate::canonical;
use std::path::{Path, PathBuf};

/// Another folder for the file (the Launcher reads the same variable, and a game it starts inherits it).
pub const DIR_VAR: &str = "INFINITY_ACCOUNTS_DIR";
const FILE: &str = "accounts.dat";
/// The most the file may hold.
const MAX: u64 = 64 * 1024;

/// What signs the player in: a PIN or this device's key. Never shown, not even by `{:?}`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(s.into())
    }
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The signed-in player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The gamertag, as registered.
    pub name: String,
    pub secret: Secret,
}

/// What the store says about one Identity Provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    SignedIn(Account),
    /// No file, no account for that Identity Provider, or signed out.
    SignedOut,
    /// There is a file, but it cannot be read (why, in plain words).
    Unreadable(String),
}

/// Where the file is.
pub fn path() -> Option<PathBuf> {
    path_from(&|k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
}

fn path_from(var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if let Some(d) = var(DIR_VAR) {
        return Some(d.join(FILE));
    }
    if cfg!(windows) {
        return Some(var("APPDATA")?.join("Infinity").join(FILE));
    }
    let base = var("XDG_CONFIG_HOME").filter(|p| p.is_absolute()).or_else(|| Some(var("HOME")?.join(".config")))?;
    Some(base.join("infinity").join(FILE))
}

/// The account for the Identity Provider at `identity`.
pub fn load(identity: &str) -> Lookup {
    path().map_or(Lookup::SignedOut, |p| load_from(&p, identity))
}

/// [`load`] from the file at `path`.
pub fn load_from(path: &Path, identity: &str) -> Lookup {
    // Another program replaces the file by a rename: one that cannot be read at this moment is tried once more.
    let text = read(path).or_else(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        read(path)
    });
    match text {
        Ok(Some(t)) => parse(&t, identity),
        Ok(None) => Lookup::SignedOut,
        Err(why) => Lookup::Unreadable(why),
    }
}

/// The file's text; `None` when there is no file.
fn read(path: &Path) -> Result<Option<String>, String> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() || meta.len() > MAX {
        return Err("the account file is not a plain file of the expected size".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
            return Err("the account file can be read by other users of this computer".into());
        }
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let plain = unprotect(&bytes)?;
    String::from_utf8(plain).map(Some).map_err(|_| "the account file is damaged".into())
}

#[cfg(not(windows))]
fn unprotect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    Ok(bytes.to_vec())
}

#[cfg(windows)]
#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}

#[cfg(windows)]
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut core::ffi::c_void,
        prompt: *mut core::ffi::c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    #[cfg(test)]
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *mut core::ffi::c_void,
        prompt: *mut core::ffi::c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(p: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

#[cfg(windows)]
const ENTROPY: &[u8] = b"infinity/accounts/v1";
/// CRYPTPROTECT_UI_FORBIDDEN.
#[cfg(windows)]
const NO_UI: u32 = 1;

#[cfg(windows)]
fn blob(b: &[u8]) -> Blob {
    Blob { len: b.len() as u32, data: b.as_ptr() as *mut u8 }
}

/// Takes over a blob the system allocated: a copy of its bytes, the original wiped and freed.
#[cfg(windows)]
fn take(out: Blob) -> Vec<u8> {
    if out.data.is_null() {
        return Vec::new();
    }
    // SAFETY: a successful DPAPI call returned `len` bytes at `data`, owned by the caller and freed with LocalFree.
    unsafe {
        let s = std::slice::from_raw_parts_mut(out.data, out.len as usize);
        let v = s.to_vec();
        s.fill(0);
        LocalFree(out.data.cast());
        v
    }
}

#[cfg(windows)]
fn unprotect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::null_mut;
    let (input, entropy) = (blob(bytes), blob(ENTROPY));
    let mut out = Blob { len: 0, data: null_mut() };
    // SAFETY: both input blobs outlive the call and are only read; `out` is a valid place for the result.
    let ok = unsafe { CryptUnprotectData(&input, null_mut(), &entropy, null_mut(), null_mut(), NO_UI, &mut out) };
    if ok == 0 { Err("the account file belongs to another Windows user".into()) } else { Ok(take(out)) }
}

/// The store's key for an Identity Provider: FNV-1a 64 of its address, as 16 hex digits.
fn store_key(identity: &str) -> String {
    let h = canonical(identity)
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

fn name_ok(n: &str) -> bool {
    (3..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Six digits, or a device key (`d.`, 8 hex digits, `.`, 32 hex digits).
fn secret_ok(s: &str) -> bool {
    let hex = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_hexdigit());
    (s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()))
        || s.strip_prefix("d.").and_then(|r| r.split_once('.')).is_some_and(|(id, key)| hex(id, 8) && hex(key, 32))
}

fn parse(text: &str, identity: &str) -> Lookup {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines =
        text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| l.split_once('='));
    if !matches!(lines.next(), Some(("v", v)) if v.parse::<u32>().is_ok_and(|v| v >= 1)) {
        return Lookup::Unreadable("the account file is damaged".into());
    }
    let prefix = format!("acct.{}.", store_key(identity));
    let (mut name, mut secret) = (None, None);
    for (k, v) in lines {
        match k.strip_prefix(prefix.as_str()) {
            Some("name") => name = Some(v),
            Some("pin") => secret = Some(v),
            _ => {}
        }
    }
    match (name.filter(|n| name_ok(n)), secret.filter(|s| secret_ok(s))) {
        (Some(n), Some(s)) => Lookup::SignedIn(Account { name: n.into(), secret: Secret::new(s) }),
        _ => Lookup::SignedOut,
    }
}

/// Tests (this crate's and the game's): writes a made-up account file into `dir`, protected as the Launcher does.
#[cfg(test)]
pub(crate) fn write_test_store(dir: &Path, identity: &str, name: &str, pin: &str) {
    let k = store_key(identity);
    let text = format!("v=1\nrev=1\nacct.{k}.origin={identity}\nacct.{k}.name={name}\nacct.{k}.pin={pin}\n");
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(FILE);
    #[cfg(windows)]
    {
        use std::ptr::{null, null_mut};
        let (input, entropy) = (blob(text.as_bytes()), blob(ENTROPY));
        let mut out = Blob { len: 0, data: null_mut() };
        // SAFETY: as in `unprotect`.
        assert_ne!(unsafe { CryptProtectData(&input, null(), &entropy, null_mut(), null_mut(), NO_UI, &mut out) }, 0);
        std::fs::write(&p, take(out)).unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IDENTITY, IDENTITY_ALIAS};

    #[test]
    fn the_key_is_fnv1a_of_the_address() {
        // FNV-1a 64 of the empty text is the offset itself; of "a", the published test vector.
        assert_eq!(store_key(""), "cbf29ce484222325");
        assert_eq!(store_key("a"), "af63dc4c8601ec8c");
        assert_eq!(store_key(IDENTITY), store_key(IDENTITY_ALIAS));
        assert_ne!(store_key(IDENTITY), store_key("http://127.0.0.1:7999"));
    }

    #[test]
    fn accounts_are_read_by_identity_provider() {
        let k = store_key(IDENTITY);
        let t = format!(
            "\u{feff}v=1\r\n# note\r\nrev=4\r\nacct.{k}.name=Ann_1\r\nacct.{k}.pin=123456\r\nacct.0000000000000000.name=Bob\r\n"
        );
        let Lookup::SignedIn(a) = parse(&t, IDENTITY_ALIAS) else { panic!() };
        assert_eq!((a.name.as_str(), a.secret.expose()), ("Ann_1", "123456"));
        assert_eq!(format!("{a:?}"), "Account { name: \"Ann_1\", secret: Secret(..) }", "the secret is never printed");
        assert_eq!(parse(&t, "https://other.example"), Lookup::SignedOut);
        assert_eq!(parse(&format!("v=2\nacct.{k}.name=Ann\n"), IDENTITY), Lookup::SignedOut, "signed out: no pin");
        assert_eq!(parse(&format!("v=1\nacct.{k}.name=A b\nacct.{k}.pin=123456\n"), IDENTITY), Lookup::SignedOut);
        assert!(matches!(parse("name=x\n", IDENTITY), Lookup::Unreadable(_)));
    }

    #[test]
    fn secrets_are_pins_or_device_keys() {
        assert!(secret_ok("000000") && secret_ok(&format!("d.{}.{}", "0a".repeat(4), "1b".repeat(16))));
        for bad in ["", "12345", "12345a", "d.12.34", "x.00000000.00000000000000000000000000000000"] {
            assert!(!secret_ok(bad), "{bad}");
        }
    }

    #[test]
    fn the_file_is_found_and_opened() {
        let dir = std::env::temp_dir().join(format!("ob-infinity-store-{}", std::process::id()));
        assert_eq!(load_from(&dir.join(FILE), IDENTITY), Lookup::SignedOut, "no file");
        write_test_store(&dir, IDENTITY, "Ann", "123456");
        assert!(matches!(load_from(&dir.join(FILE), IDENTITY), Lookup::SignedIn(a) if a.name == "Ann"));
        #[cfg(windows)]
        {
            std::fs::write(dir.join(FILE), b"v=1\n").unwrap();
            assert!(matches!(load_from(&dir.join(FILE), IDENTITY), Lookup::Unreadable(_)), "not protected");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join(FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(matches!(load_from(&dir.join(FILE), IDENTITY), Lookup::Unreadable(_)), "others can read it");
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let only = |k: &'static str, v: &'static str| move |q: &str| (q == k).then(|| PathBuf::from(v));
        assert_eq!(path_from(&only(DIR_VAR, "x")), Some(Path::new("x").join(FILE)));
        assert_eq!(path_from(&|_| None), None);
    }
}

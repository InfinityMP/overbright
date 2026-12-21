//! Operator keys (docs/developing/admin-protocol.md "Operator keys over the game's port"): an operator's own Ed25519
//! key for the key way into a server (the way itself comes in a later part of #1079; `ob-server admin key new` makes
//! keys now so operators can hand their public line to a server's owner).
//!
//! - **The file** holds `OBOK1` and the key's PKCS#8 bytes (as the player's keys hold `OBPK1` and theirs). It is made
//!   with mode 0600 in a folder made 0700, never overwritten, and its private bytes are never printed or sent.
//!   On Windows the file goes to the user's own profile folder (`%APPDATA%`), which only that user may read.
//! - **The line** for the server's keys file: `ed25519:<64 hex> ROLE NOTE` ([`keys_line`]).

use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"OBOK1";

/// An operator's key pair. `Debug` shows the public key only.
pub struct OperatorKey {
    pair: Ed25519KeyPair,
}

impl std::fmt::Debug for OperatorKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OperatorKey(ed25519:{})", crate::target::hex(&self.public()))
    }
}

impl OperatorKey {
    pub fn public(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(self.pair.public_key().as_ref());
        out
    }

    /// Signs `msg` (the admin sign-in's bytes, `ob_net_proto::admin::sign_in_message`).
    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let mut out = [0u8; 64];
        out.copy_from_slice(self.pair.sign(msg).as_ref());
        out
    }

    /// Reads a key file.
    pub fn load(path: &Path) -> Result<OperatorKey, String> {
        let mut bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let r = match bytes.strip_prefix(MAGIC) {
            Some(p) => {
                Ed25519KeyPair::from_pkcs8(p).map_err(|_| format!("{}: not a usable operator key", path.display()))
            }
            None => Err(format!("{}: not an operator key file", path.display())),
        };
        bytes.fill(0);
        r.map(|pair| OperatorKey { pair })
    }
}

/// The line for a server's keys file.
pub fn keys_line(public: &[u8; 32], role: &str, note: &str) -> String {
    let note = ob_net_proto::admin::admin_text_clean(note, ob_net_proto::admin::limits::KEY_NOTE_CHARS);
    format!("ed25519:{} {role} {note}", crate::target::hex(public)).trim_end().to_string()
}

/// The folder operator keys go to by default: `$XDG_CONFIG_HOME/overbright/operator-keys` (`~/.config/…`), on
/// Windows `%APPDATA%\overbright\operator-keys`.
pub fn default_dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join("overbright").join("operator-keys"))
}

/// A new key written to `out` (a new file; an existing one is never overwritten), or with no `out` to
/// `dir/NAME.key` with the first free NAME of `name`, `name-2`, …. Returns the key and the file.
pub fn make(out: Option<&Path>, dir: Option<&Path>, name: &str) -> Result<(OperatorKey, PathBuf), String> {
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => {
            let d = dir
                .map(Path::to_path_buf)
                .or_else(default_dir)
                .ok_or("no folder for operator keys (HOME is not set); give --out FILE")?;
            let stem: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
                .take(40)
                .collect();
            let stem = if stem.is_empty() { "operator".to_string() } else { stem };
            (1..1000)
                .map(|i| if i == 1 { d.join(format!("{stem}.key")) } else { d.join(format!("{stem}-{i}.key")) })
                .find(|p| std::fs::symlink_metadata(p).is_err())
                .ok_or("no free key file name")?
        }
    };
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if std::fs::symlink_metadata(d).is_err() {
            let mut b = std::fs::DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b.create(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
    }
    let rng = ring::rand::SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "no system randomness".to_string())?;
    let pair = Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "the new key is unusable".to_string())?;
    let mut file = MAGIC.to_vec();
    file.extend_from_slice(doc.as_ref());
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let written = o.open(&path).and_then(|mut f| {
        f.write_all(&file)?;
        f.sync_all()
    });
    file.fill(0);
    written.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!("{}: a file of that name is already there (it is never overwritten)", path.display())
        } else {
            format!("{}: {e}", path.display())
        }
    })?;
    Ok((OperatorKey { pair }, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        // Beside the test program in the target folder (never /tmp, which is memory shared by every run).
        let exe = std::env::current_exe().unwrap();
        let d = exe.parent().unwrap().join(format!("ob-admin-keys-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn a_new_key_is_private_never_overwritten_and_reads_back() {
        let d = scratch("new").join("keys");
        let (k, p) = make(None, Some(&d), "lead laptop").unwrap();
        assert_eq!(p, d.join("lead-laptop.key"));
        let (k2, p2) = make(None, Some(&d), "lead laptop").unwrap();
        assert_eq!(p2, d.join("lead-laptop-2.key"));
        assert_ne!(k.public(), k2.public());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert!(make(Some(&p), None, "x").unwrap_err().contains("never overwritten"));
        let back = OperatorKey::load(&p).unwrap();
        assert_eq!(back.public(), k.public());
        // A signature verifies with the public key (the sign-in's check on the server).
        let msg = ob_net_proto::admin::sign_in_message(&[1; 32], &[2; 32], &[3; 32], &k.public());
        let sig = back.sign(&msg);
        let pk = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, k.public());
        assert!(pk.verify(&msg, &sig).is_ok());
        // The line holds the public key only.
        let line = keys_line(&k.public(), "moderate", "lead\tlaptop");
        assert_eq!(line, format!("ed25519:{} moderate lead laptop", crate::target::hex(&k.public())));
        assert!(!format!("{back:?}").contains("OBOK1"));
        std::fs::write(d.join("bad.key"), b"OBPK1xxxx").unwrap();
        assert!(OperatorKey::load(&d.join("bad.key")).is_err());
    }
}

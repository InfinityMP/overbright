//! The player's key for verified play (0.12): one Ed25519 key per server, made on the player's PC. No account, no
//! password, no e-mail: the server knows a player by the public key, and the player proves it by signing (the sign-in
//! of [`crate::verified`]).
//!
//! - Ed25519 from `ring`, the library rustls already uses here: no second crypto stack.
//! - [`KeyStore`]: a folder in the player's own data folder (the caller names it) with one file per server, named by
//!   the server certificate's fingerprint. On Unix the folder is made readable by its owner only (0700) and each key
//!   file is written 0600; a key file that others can read is set back to 0600 when it is loaded. On Windows the
//!   files inherit the per-user data folder's access list (only that user and administrators).
//! - Nothing here touches a file until [`KeyStore::key_for`] or [`KeyStore::existing`] is called, and only verified
//!   play calls them ([`key_store_uses`] counts every call: the Online-off tests read it).

use crate::NetError;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

static STORE_USES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times this process read or made a key file ([`KeyStore::key_for`], [`KeyStore::existing`]). Zero unless
/// the player turned verified play on.
pub fn key_store_uses() -> u64 {
    STORE_USES.load(std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    static STORE_USES_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Like [`key_store_uses`], but only the uses made on the calling thread (what a test driving one game reads).
pub fn key_store_uses_here() -> u64 {
    STORE_USES_HERE.with(|c| c.get())
}

fn note_store_use() {
    STORE_USES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    STORE_USES_HERE.with(|c| c.set(c.get() + 1));
}

const MAGIC: &[u8] = b"OBPK1";

/// A player's key pair (the private half never leaves this value; `Debug` shows the fingerprint only).
pub struct PlayerKey {
    pair: Ed25519KeyPair,
}

impl std::fmt::Debug for PlayerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PlayerKey({})", self.fingerprint())
    }
}

impl PlayerKey {
    /// A new key from the system's randomness. Returns the key and its PKCS#8 bytes (what a key file holds).
    fn generate_with_bytes() -> Result<(Self, Vec<u8>), NetError> {
        let rng = ring::rand::SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| NetError::Tls("no system randomness".into()))?;
        let bytes = doc.as_ref().to_vec();
        let pair = Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| NetError::Tls("new key unusable".into()))?;
        Ok((Self { pair }, bytes))
    }

    /// A new key that lives only in memory (tests, bots).
    pub fn generate() -> Result<Self, NetError> {
        let (k, mut bytes) = Self::generate_with_bytes()?;
        bytes.fill(0);
        Ok(k)
    }

    /// The public key: what the server knows the player by.
    pub fn public(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(self.pair.public_key().as_ref());
        out
    }

    /// Signs `msg` (Ed25519, 64 bytes).
    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let mut out = [0u8; 64];
        out.copy_from_slice(self.pair.sign(msg).as_ref());
        out
    }

    /// The short fingerprint a player reads out to an operator ([`fingerprint_of`]).
    pub fn fingerprint(&self) -> String {
        fingerprint_of(&self.public())
    }
}

/// The short fingerprint of a public key: the first 8 bytes of its SHA-256 as four groups of hex digits
/// (`3f2a-9c01-77de-4b10`). Enough to tell players apart by eye; the server compares whole keys.
pub fn fingerprint_of(public: &[u8; 32]) -> String {
    let h = Sha256::digest(public);
    h[..8].chunks(2).map(|c| format!("{:02x}{:02x}", c[0], c[1])).collect::<Vec<_>>().join("-")
}

/// Whether `sig` is `public`'s Ed25519 signature of `msg`. A key that is not a valid curve point fails too.
pub fn verify(public: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    UnparsedPublicKey::new(&ED25519, public).verify(msg, sig).is_ok()
}

/// The TLS exporter label of a room connection's chat-key binding (room protocol version 4, `ClientMsg::ChatKey`).
pub const ROOM_KEY_LABEL: &[u8] = b"EXPORTER-overbright-room-chat-key";
/// What a chat key signs: this, then the connection's 32-byte binding.
const ROOM_KEY_DOMAIN: &[u8] = b"overbright room chat key v4\0";

/// The connection's chat-key binding: 32 bytes of the TLS exporter for [`ROOM_KEY_LABEL`] (no context). Both ends of
/// one QUIC connection get the same bytes; nobody else, and no other connection, does. `None`: the exporter failed.
pub fn room_binding(conn: &quinn::Connection) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, ROOM_KEY_LABEL, &[]).ok()?;
    Some(out)
}

fn room_key_message(binding: &[u8; 32]) -> Vec<u8> {
    [ROOM_KEY_DOMAIN, &binding[..]].concat()
}

/// The proof that `key` chats on the connection with `binding` ([`room_binding`]): what `ClientMsg::ChatKey` carries.
pub fn prove_room_key(key: &PlayerKey, binding: &[u8; 32]) -> ob_net_proto::KeyProof {
    ob_net_proto::KeyProof::new(key.public(), key.sign(&room_key_message(binding)))
}

/// Whether `proof` was made for the connection with `binding` (the server's check of `ClientMsg::ChatKey`).
pub fn room_key_proven(proof: &ob_net_proto::KeyProof, binding: &[u8; 32]) -> bool {
    verify(&proof.key, &room_key_message(binding), &proof.signature())
}

/// The folder of the player's keys, one per server.
#[derive(Clone, Debug)]
pub struct KeyStore {
    dir: PathBuf,
}

impl KeyStore {
    /// The store in `dir` (the game passes a folder inside its own data folder). Touches nothing yet.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The key file of the server whose certificate has the SHA-256 `server_cert_hash`.
    pub fn path_for(&self, server_cert_hash: &[u8; 32]) -> PathBuf {
        let name: String = server_cert_hash[..16].iter().map(|b| format!("{b:02x}")).collect();
        self.dir.join(format!("{name}.key"))
    }

    /// The key for that server, made and written now if there is none.
    pub fn key_for(&self, server_cert_hash: &[u8; 32]) -> Result<PlayerKey, NetError> {
        note_store_use();
        let path = self.path_for(server_cert_hash);
        if let Some(k) = load(&path)? {
            return Ok(k);
        }
        make_private_dir(&self.dir)?;
        let (k, mut bytes) = PlayerKey::generate_with_bytes()?;
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&bytes);
        bytes.fill(0);
        let written = write_new_private(&path, &file);
        file.fill(0);
        match written {
            Ok(()) => Ok(k),
            // Another process made it first: use that one.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                load(&path)?.ok_or_else(|| NetError::Tls(format!("{}: key file vanished", path.display())))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Writes a copy of that server's key into the folder `dest` (made if missing) as `overbright-key-<fingerprint>.key`
    /// and returns its path. The copy is readable by its owner only (0600 on Unix) and an existing file is never
    /// overwritten. `Ok(None)`: there is no key for that server.
    pub fn export(&self, server_cert_hash: &[u8; 32], dest: &Path) -> Result<Option<PathBuf>, NetError> {
        note_store_use();
        let path = self.path_for(server_cert_hash);
        let Some(key) = load(&path)? else { return Ok(None) };
        let mut bytes = std::fs::read(&path)?;
        make_private_dir(dest)?;
        let out = dest.join(format!("overbright-key-{}.key", key.fingerprint()));
        let written = write_new_private(&out, &bytes);
        bytes.fill(0);
        written.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                NetError::Tls(format!("{}: a file of that name is already there", out.display()))
            } else {
                e.into()
            }
        })?;
        Ok(Some(out))
    }

    /// Deletes that server's key file. `Ok(false)`: there was none. The key cannot be got back.
    pub fn delete(&self, server_cert_hash: &[u8; 32]) -> Result<bool, NetError> {
        note_store_use();
        match std::fs::remove_file(self.path_for(server_cert_hash)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// The key for that server if one was made before; makes none.
    pub fn existing(&self, server_cert_hash: &[u8; 32]) -> Result<Option<PlayerKey>, NetError> {
        note_store_use();
        load(&self.path_for(server_cert_hash))
    }
}

fn load(path: &Path) -> Result<Option<PlayerKey>, NetError> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() {
        return Err(NetError::Tls(format!("{}: not a plain key file", path.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            log::warn!("{}: others could read this key file; it is now readable by you only", path.display());
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    let mut bytes = std::fs::read(path)?;
    let pair = bytes.strip_prefix(MAGIC).and_then(|b| Ed25519KeyPair::from_pkcs8(b).ok());
    bytes.fill(0);
    // A damaged key file is never replaced on its own: it is the player's identity on that server.
    pair.map(|pair| Some(PlayerKey { pair }))
        .ok_or_else(|| NetError::Tls(format!("{}: damaged key file (left as it is)", path.display())))
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

fn write_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ob-player-key-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_signature_verifies_for_its_key_and_message_only() {
        let k = PlayerKey::generate().unwrap();
        let other = PlayerKey::generate().unwrap();
        let sig = k.sign(b"hello");
        assert!(verify(&k.public(), b"hello", &sig));
        assert!(!verify(&k.public(), b"hellp", &sig));
        assert!(!verify(&other.public(), b"hello", &sig));
        let mut bad = sig;
        bad[10] ^= 1;
        assert!(!verify(&k.public(), b"hello", &bad));
        assert!(!verify(&[0xFF; 32], b"hello", &sig), "not a curve point");
        assert_eq!(k.fingerprint().len(), 19);
        assert!(!format!("{k:?}").contains(&format!("{:?}", k.public())));
    }

    #[test]
    fn one_key_per_server_kept_private_and_reused() {
        let d = dir("store");
        let store = KeyStore::new(d.join("keys"));
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let before = key_store_uses();
        assert!(store.existing(&a).unwrap().is_none());
        assert!(!d.join("keys").exists(), "looking makes nothing");
        let ka = store.key_for(&a).unwrap();
        let kb = store.key_for(&b).unwrap();
        assert_ne!(ka.public(), kb.public(), "one key per server");
        assert_eq!(store.key_for(&a).unwrap().public(), ka.public(), "kept");
        assert_eq!(store.existing(&a).unwrap().unwrap().public(), ka.public());
        assert!(key_store_uses() >= before + 5);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&d.join("keys")), 0o700);
            let p = store.path_for(&a);
            assert_eq!(mode(&p), 0o600);
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(store.key_for(&a).unwrap().public(), ka.public());
            assert_eq!(mode(&p), 0o600, "a key file others could read is closed again");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_key_is_exported_privately_and_deleted() {
        let d = dir("export");
        let store = KeyStore::new(d.join("keys"));
        let s = [5u8; 32];
        assert!(store.export(&s, &d.join("out")).unwrap().is_none(), "no key, nothing written");
        assert!(!d.join("out").exists());
        assert!(!store.delete(&s).unwrap());
        let k = store.key_for(&s).unwrap();
        let out = store.export(&s, &d.join("out")).unwrap().unwrap();
        assert!(out.to_string_lossy().contains(&k.fingerprint()));
        assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(store.path_for(&s)).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&out).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(store.export(&s, &d.join("out")).is_err(), "never overwrites");
        assert!(store.delete(&s).unwrap());
        assert!(store.existing(&s).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_key_file_is_an_error_and_is_not_replaced() {
        let d = dir("damaged");
        let store = KeyStore::new(&d);
        let s = [3u8; 32];
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(store.path_for(&s), b"OBPK1 not a key").unwrap();
        assert!(store.key_for(&s).is_err());
        assert_eq!(std::fs::read(store.path_for(&s)).unwrap(), b"OBPK1 not a key");
        let _ = std::fs::remove_dir_all(&d);
    }
}

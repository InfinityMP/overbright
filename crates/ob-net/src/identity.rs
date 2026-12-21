//! The server's key and self-signed certificate.

use crate::{NetError, tls};

/// The server's identity: a private key and a self-signed certificate. The certificate's fingerprint goes into the
/// join code; clients accept that certificate and no other.
#[derive(Clone)]
pub struct ServerIdentity {
    pub(crate) key_der: Vec<u8>,
    pub(crate) cert_der: Vec<u8>,
}

impl std::fmt::Debug for ServerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ServerIdentity({})", hex(&self.fingerprint()))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl ServerIdentity {
    /// A new key and certificate (the join code changes with them).
    pub fn generate() -> Result<Self, NetError> {
        let ck = rcgen::generate_simple_self_signed(vec![tls::SERVER_NAME.to_string()])
            .map_err(|e| NetError::Tls(e.to_string()))?;
        Ok(Self { key_der: ck.signing_key.serialize_der(), cert_der: ck.cert.der().to_vec() })
    }

    /// The identity kept in `path`, or a new one written there (readable by its owner only on Unix) when the file is not
    /// there. A server that keeps its identity keeps its join code.
    pub fn load_or_create(path: &std::path::Path) -> Result<Self, NetError> {
        match Self::read(path)? {
            Some(id) => Ok(id),
            None => {
                let id = Self::generate()?;
                write_private(path, &id.to_bytes())?;
                Ok(id)
            }
        }
    }

    /// The identity kept in `path`, if the file is there; nothing is made (`ob-server --check-config`). `Ok(None)`: no
    /// such file.
    pub fn read(path: &std::path::Path) -> Result<Option<Self>, NetError> {
        match std::fs::read(path) {
            Ok(bytes) => Self::from_bytes(&bytes)
                .map(Some)
                .ok_or_else(|| NetError::Tls(format!("{}: not an identity file", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"OBID1".to_vec();
        out.extend_from_slice(&(self.key_der.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.key_der);
        out.extend_from_slice(&self.cert_der);
        out
    }

    fn from_bytes(b: &[u8]) -> Option<Self> {
        let rest = b.strip_prefix(b"OBID1")?;
        let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let rest = &rest[4..];
        let id = Self { key_der: rest.get(..n)?.to_vec(), cert_der: rest.get(n..)?.to_vec() };
        (!id.cert_der.is_empty()).then_some(id)
    }

    /// The certificate's fingerprint (the first [`tls::FINGERPRINT_LEN`] bytes of its SHA-256).
    pub fn fingerprint(&self) -> [u8; tls::FINGERPRINT_LEN] {
        tls::fingerprint_of(&self.cert_der)
    }

    /// The certificate's whole SHA-256, which a short code's proof covers ([`crate::pake`]).
    pub fn cert_hash(&self) -> [u8; 32] {
        tls::cert_hash(&self.cert_der)
    }
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(bytes)
}

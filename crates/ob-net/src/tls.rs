//! TLS: the server's certificate, and the client that accepts exactly one fingerprint (a long code) or any certificate
//! (a short code, whose host is proven by the secret instead: [`crate::pake`]).

use crate::{NetError, identity::ServerIdentity};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring as ring_provider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The name the certificate carries and the client asks for (the name itself proves nothing; the pin does).
pub(crate) const SERVER_NAME: &str = "overbright";

/// Bytes of the SHA-256 the join code carries (128 bits: out of reach of a forged certificate).
pub const FINGERPRINT_LEN: usize = 16;

/// `bytes` as lowercase hex in groups of four digits joined by `-` (`3f2a-9c01-...`), the way the launcher and
/// `ob-server` show a fingerprint so it can be read out and compared by eye.
pub fn grouped_hex(bytes: &[u8]) -> String {
    bytes.chunks(2).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>()).collect::<Vec<_>>().join("-")
}

/// The fingerprint of a DER certificate.
pub fn fingerprint_of(cert_der: &[u8]) -> [u8; FINGERPRINT_LEN] {
    let h = Sha256::digest(cert_der);
    let mut out = [0u8; FINGERPRINT_LEN];
    out.copy_from_slice(&h[..FINGERPRINT_LEN]);
    out
}

/// The whole SHA-256 of a DER certificate: what the secret's proof covers ([`crate::pake`]).
pub(crate) fn cert_hash(cert_der: &[u8]) -> [u8; 32] {
    Sha256::digest(cert_der).into()
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring_provider::default_provider())
}

/// Which protocol a server endpoint answers (each answers its own ALPN names and no other's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Service {
    /// A game's server: the room protocol, with a pinned certificate or the room code's secret.
    Game,
    /// A meeting server ([`crate::rendezvous`]).
    Meeting,
    /// A verified-play server ([`crate::verified`]).
    Verified,
    /// A game's server that also answers verified play on the same socket (#991), the admin protocol's key way
    /// (#1079, only when its operator turned it on), or both: the game's ALPN set and theirs; the server tells the
    /// connections apart by the ALPN the handshake chose.
    GameWith { verified: bool, admin: bool },
}

pub(crate) fn server_crypto(id: &ServerIdentity, service: Service) -> Result<quinn::crypto::rustls::QuicServerConfig, NetError> {
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.key_der.clone()));
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(id.cert_der.clone())], key)
        .map_err(|e| NetError::Tls(e.to_string()))?;
    // A meeting server speaks only its own protocol; a game's server never answers it.
    cfg.alpn_protocols = match service {
        Service::Meeting => vec![crate::rendezvous::RV_ALPN.to_vec()],
        Service::Verified => vec![ob_net_proto::verified::VERIFIED_ALPN.to_vec()],
        Service::Game => vec![ob_net_proto::ALPN.to_vec(), crate::pake::PAKE_ALPN.to_vec()],
        Service::GameWith { verified, admin } => {
            let mut v = vec![ob_net_proto::ALPN.to_vec(), crate::pake::PAKE_ALPN.to_vec()];
            if verified {
                v.push(ob_net_proto::verified::VERIFIED_ALPN.to_vec());
            }
            if admin {
                v.push(ob_net_proto::admin::ADMIN_ALPN.to_vec());
            }
            v
        }
    };
    quinn::crypto::rustls::QuicServerConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))
}

#[derive(Debug)]
struct PinVerifier {
    /// None: any certificate (the short code's host is proven afterwards). Some: the certificate's SHA-256 must start
    /// with these bytes (a long code's [`FINGERPRINT_LEN`], or the whole hash).
    pin: Option<Vec<u8>>,
    provider: Arc<CryptoProvider>,
    /// A refused certificate's SHA-256, kept for the words of the error (the admin client's pin check).
    seen: Option<Arc<std::sync::Mutex<Option<[u8; 32]>>>>,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if self.pin.as_ref().is_none_or(|p| !p.is_empty() && cert_hash(end_entity.as_ref()).starts_with(p)) {
            Ok(ServerCertVerified::assertion())
        } else {
            if let Some(s) = &self.seen {
                *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(cert_hash(end_entity.as_ref()));
            }
            Err(Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// The client for a long code: accepts the pinned certificate only. For a short code (`None`): any certificate and the
/// secret-authenticated ALPN; the exchange of [`crate::pake`] must follow before anything is trusted.
pub(crate) fn client_config(pin: Option<[u8; FINGERPRINT_LEN]>) -> Result<quinn::ClientConfig, NetError> {
    let p = provider();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier { pin: pin.map(|p| p.to_vec()), provider: p, seen: None }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![if pin.is_some() { ob_net_proto::ALPN.to_vec() } else { crate::pake::PAKE_ALPN.to_vec() }];
    let q = quinn::crypto::rustls::QuicClientConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))?;
    let mut c = quinn::ClientConfig::new(Arc::new(q));
    c.transport_config(Arc::new(crate::transport_config()));
    Ok(c)
}

/// The client of the meeting-server protocol: any certificate (the meeting server holds no secret and is never
/// trusted with one: whoever a lookup names is proven by the room's secret afterwards).
pub(crate) fn rendezvous_client_config() -> Result<quinn::ClientConfig, NetError> {
    let p = provider();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier { pin: None, provider: p, seen: None }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![crate::rendezvous::RV_ALPN.to_vec()];
    let q = quinn::crypto::rustls::QuicClientConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))?;
    let mut c = quinn::ClientConfig::new(Arc::new(q));
    c.transport_config(Arc::new(crate::transport_config()));
    Ok(c)
}

/// The client of the Online tab's key question (#775): a lobby and world server's own protocol (a game's server), any
/// certificate or only `pin`; the handshake is all that is asked of the server (its certificate is what the player pins).
pub(crate) fn game_key_client_config(pin: Option<[u8; FINGERPRINT_LEN]>) -> Result<quinn::ClientConfig, NetError> {
    let p = provider();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier { pin: pin.map(|p| p.to_vec()), provider: p, seen: None }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![ob_net_proto::ALPN.to_vec()];
    let q = quinn::crypto::rustls::QuicClientConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))?;
    let mut c = quinn::ClientConfig::new(Arc::new(q));
    c.transport_config(Arc::new(crate::transport_config()));
    Ok(c)
}

/// The client of a verified-play server: with `pin`, that certificate only; without, any certificate. Either way the
/// player's key is chosen by the certificate the server showed ([`crate::player_key::KeyStore`]), and the sign-in's
/// signature covers that certificate and this TLS session, so a server in the middle gains nothing it can use
/// elsewhere ([`crate::verified`]).
pub(crate) fn verified_client_config(
    pin: Option<[u8; FINGERPRINT_LEN]>,
    idle: std::time::Duration,
) -> Result<quinn::ClientConfig, NetError> {
    let p = provider();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier { pin: pin.map(|p| p.to_vec()), provider: p, seen: None }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![ob_net_proto::verified::VERIFIED_ALPN.to_vec()];
    let q = quinn::crypto::rustls::QuicClientConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))?;
    let mut c = quinn::ClientConfig::new(Arc::new(q));
    c.transport_config(Arc::new(crate::transport_config_idle(idle)));
    Ok(c)
}

/// The client of the admin protocol's key way (#1079): the server's certificate only when its SHA-256 starts with `pin`
/// (16 bytes, the long code's fingerprint, or all 32), and the admin ALPN only.
/// The admin client's TLS config for a pin, and where the verifier leaves the SHA-256 of a certificate it refused.
pub(crate) type SeenCert = Arc<std::sync::Mutex<Option<[u8; 32]>>>;

pub(crate) fn admin_client_config(pin: &[u8]) -> Result<(quinn::ClientConfig, SeenCert), NetError> {
    if pin.len() != FINGERPRINT_LEN && pin.len() != 32 {
        return Err(NetError::Tls("a pin is the server's 16-byte fingerprint or its 32-byte certificate hash".into()));
    }
    let p = provider();
    let seen: SeenCert = Arc::default();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| NetError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier {
            pin: Some(pin.to_vec()),
            provider: p,
            seen: Some(seen.clone()),
        }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![ob_net_proto::admin::ADMIN_ALPN.to_vec()];
    let q = quinn::crypto::rustls::QuicClientConfig::try_from(cfg).map_err(|e| NetError::Tls(e.to_string()))?;
    let mut c = quinn::ClientConfig::new(Arc::new(q));
    c.transport_config(Arc::new(crate::transport_config()));
    Ok((c, seen))
}

#[cfg(test)]
mod grouped_tests {
    use super::grouped_hex;

    #[test]
    fn fingerprints_are_grouped_by_four_digits() {
        assert_eq!(grouped_hex(&[0x3f, 0x2a, 0x9c, 0x01, 0x77, 0xde]), "3f2a-9c01-77de");
        assert_eq!(grouped_hex(&[0xab]), "ab");
        assert_eq!(grouped_hex(&[]), "");
    }
}

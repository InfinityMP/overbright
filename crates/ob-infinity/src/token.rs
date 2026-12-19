//! Identity tokens (`nplnid1.<payload>.<signature>`): the Identity Provider's signed word that a player signed in,
//! addressed to one place. A lobby's host checks the token each joiner brings with the Identity Provider's public keys,
//! so a name in the lobby is that player's gamertag and nobody else's.
//!
//! The address a token is for is the lobby's room part as a host name under `.invalid` (a name that never resolves):
//! the host of one lobby cannot use a joiner's token in another.
use crate::canonical;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard};

const PREFIX: &str = "nplnid1";
/// The longest token there is.
pub const MAX_LEN: usize = 1024;
/// How far the host's clock may be from the Identity Provider's.
const SKEW_SECS: u64 = 60;
const SUFFIX: &str = ".overbright.invalid";

/// The address of the lobby with this room part (the first block of its code): what its players' tokens are for.
pub fn audience(room_part: &str) -> String {
    format!("https://{}{SUFFIX}", room_part.to_ascii_lowercase())
}

/// A lobby's address with its whole code, for the host's friends to join by.
pub fn server_of(code: &str) -> String {
    audience(code)
}

/// The room code in an address [`server_of`] made; `None` for any other (a room part alone, another game's server).
pub fn code_of(server: &str) -> Option<String> {
    let code = server.strip_prefix("https://")?.strip_suffix(SUFFIX)?.to_ascii_uppercase();
    code_shaped(&code).then_some(code)
}

/// Whether `code` has a room code's shape (`XXXX-XXXX-XXX`); whether it is one, its reader checks.
pub fn code_shaped(code: &str) -> bool {
    let b: Vec<usize> = code.split('-').map(str::len).collect();
    b == [4, 4, 3] && code.bytes().all(|c| c == b'-' || c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The Identity Provider's public keys, as last fetched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Keys(Vec<(String, [u8; 32])>);

/// The keys, shared by the service that fetches them and the host that checks with them.
#[derive(Clone, Debug)]
pub struct Keyring {
    issuer: String,
    keys: Arc<Mutex<Keys>>,
    /// A token named a key not among them: they are fetched again.
    missed: Arc<std::sync::atomic::AtomicBool>,
}

impl Keyring {
    /// For tokens of the Identity Provider at `identity`; no keys yet.
    pub fn new(identity: &str) -> Keyring {
        Keyring { issuer: canonical(identity), keys: Arc::default(), missed: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_empty(&self) -> bool {
        self.lock().0.is_empty()
    }

    /// Whether an unknown key was named since the last call.
    pub fn take_missed(&self) -> bool {
        self.missed.swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    /// Takes the answer of `GET /identity/v1/keys`. `Err`: no usable key in it (the old ones stay).
    pub fn fill(&self, answer: &Value) -> Result<(), String> {
        let keys: Vec<(String, [u8; 32])> = answer["keys"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| {
                let key = B64.decode(k["publicKey"].as_str()?.trim()).ok()?.try_into().ok()?;
                Some((k["kid"].as_str()?.to_string(), key))
            })
            .take(16)
            .collect();
        if keys.is_empty() {
            return Err("the Identity Provider named no key".into());
        }
        *self.lock() = Keys(keys);
        Ok(())
    }

    /// The gamertag `token` was signed for, when it is for `audience` and good at `now` (Unix seconds). `Err`: why not,
    /// in words for the joiner. Never waits on the network.
    pub fn check(&self, token: &str, audience: &str, now: u64) -> Result<String, &'static str> {
        const BAD: &str = "that Infinity sign-in is not valid";
        if token.len() > MAX_LEN {
            return Err(BAD);
        }
        let mut parts = token.split('.');
        let (Some(PREFIX), Some(payload), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(BAD);
        };
        let claims: Value = B64.decode(payload).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(BAD)?;
        let text = |k: &str| claims[k].as_str().unwrap_or_default();
        if claims["v"].as_u64() != Some(1) {
            return Err(BAD);
        }
        let key = self.lock().0.iter().find(|(kid, _)| kid == text("kid")).map(|(_, k)| *k);
        let Some(key) = key else {
            self.missed.store(true, std::sync::atomic::Ordering::Relaxed);
            return Err("the host cannot check Infinity sign-ins right now: try again in a moment");
        };
        let sig = B64.decode(sig).map_err(|_| BAD)?;
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
            .verify(format!("{PREFIX}.{payload}").as_bytes(), &sig)
            .map_err(|_| BAD)?;
        if canonical(text("iss")) != self.issuer {
            return Err("that account is from another Identity Provider");
        }
        if text("aud") != audience {
            return Err("that Infinity sign-in is for another lobby");
        }
        let (Some(iat), Some(exp)) = (claims["iat"].as_u64(), claims["exp"].as_u64()) else { return Err(BAD) };
        if now > exp.saturating_add(SKEW_SECS) || iat > now.saturating_add(SKEW_SECS) {
            return Err("that Infinity sign-in has run out: join again (and check both computers' clocks)");
        }
        match text("name") {
            "" => Err(BAD),
            n => Ok(n.to_string()),
        }
    }
}

/// Tests (this crate's and, through the feature-free path, the game's): an Identity Provider's signer.
#[doc(hidden)]
pub mod test_issuer {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub struct Issuer {
        pub iss: String,
        key: Ed25519KeyPair,
    }

    impl Issuer {
        pub fn new(iss: &str, seed: u8) -> Issuer {
            Issuer { iss: iss.into(), key: Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).expect("a 32-byte seed") }
        }
        pub fn keys(&self) -> Value {
            serde_json::json!({"issuer": self.iss, "keys": [{"kid": "id1", "publicKey": B64.encode(self.key.public_key().as_ref())}]})
        }
        pub fn sign(&self, name: &str, aud: &str, now: u64) -> String {
            let claims = serde_json::json!({"v": 1, "iss": self.iss, "kid": "id1", "sub": name.to_lowercase(), "uid": "u1",
                "name": name, "aud": aud, "iat": now, "exp": now + 600});
            let input = format!("{PREFIX}.{}", B64.encode(claims.to_string()));
            let sig = self.key.sign(input.as_bytes());
            format!("{input}.{}", B64.encode(sig.as_ref()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{test_issuer::Issuer, *};
    use crate::{IDENTITY, IDENTITY_ALIAS};

    #[test]
    fn a_token_is_good_for_its_lobby_while_fresh() {
        let i = Issuer::new(IDENTITY, 1);
        let ring = Keyring::new(IDENTITY);
        let aud = audience("R7KQ");
        assert_eq!(aud, "https://r7kq.overbright.invalid");
        let t = i.sign("Ann", &aud, 1000);
        assert!(ring.check(&t, &aud, 1000).is_err() && ring.take_missed() && !ring.take_missed(), "no keys yet");
        ring.fill(&i.keys()).unwrap();
        assert_eq!(ring.check(&t, &aud, 1000).as_deref(), Ok("Ann"));
        assert_eq!(ring.check(&t, &aud, 1660).as_deref(), Ok("Ann"));
        assert!(ring.check(&t, &aud, 1661).is_err() && ring.check(&t, &aud, 939).is_err());
        assert!(ring.check(&t, &audience("AAAA"), 1000).is_err(), "another lobby");
        // The official Identity Provider's two names are one; any other is not.
        assert_eq!(
            ring.check(&Issuer::new(IDENTITY_ALIAS, 1).sign("Ann", &aud, 1000), &aud, 1000).as_deref(),
            Ok("Ann")
        );
        assert!(ring.check(&Issuer::new("https://evil.example", 1).sign("Ann", &aud, 1000), &aud, 1000).is_err());
        assert!(ring.check(&Issuer::new(IDENTITY, 2).sign("Ann", &aud, 1000), &aud, 1000).is_err(), "another key");
        // Any changed byte ends it.
        let mut bytes = t.clone().into_bytes();
        bytes[20] ^= 1;
        assert!(ring.check(&String::from_utf8(bytes).unwrap(), &aud, 1000).is_err());
        for bad in ["", "nplnid1", "nplnid1..", "nplnid1.e30.x", "x.y.z.w"] {
            assert!(ring.check(bad, &aud, 1000).is_err(), "{bad}");
        }
        assert!(ring.fill(&serde_json::json!({})).is_err() && !ring.is_empty(), "the old keys stay");
    }

    #[test]
    fn a_lobby_s_address_carries_its_code() {
        let code = "R7KQ-2XMB-T4A";
        assert_eq!(code_of(&server_of(code)).as_deref(), Some(code));
        for no in [
            audience("R7KQ"),
            "https://play.example.net".into(),
            "https://a-b.overbright.invalid".into(),
            String::new(),
        ] {
            assert_eq!(code_of(&no), None, "{no}");
        }
        assert!(!code_shaped("r7kq-2xmb-t4a") && !code_shaped("R7KQ2XMBT4A"));
    }
}

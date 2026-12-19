//! Beholder, the Infinity directory: the list of this game's public lobbies, and the announcement of the one this game
//! hosts. A listing belongs to the key that signed it (a new key each time the game runs); only its key can renew or
//! withdraw it.
use crate::http::{Http, Method, QUICK, Reply};
use crate::{GAME, clean, token::code_shaped};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::time::Duration;

/// The meta keys (docs: the game's entry in Beholder's games.toml).
const CODE: &str = "code";
const RACING: &str = "racing";

/// A listed lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lobby {
    pub name: String,
    pub players: u32,
    pub capacity: u32,
    /// The room code to join with.
    pub code: String,
    pub racing: bool,
    /// The host's version of the game.
    pub version: String,
}

/// What a host announces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hosted {
    pub name: String,
    pub players: u32,
    pub capacity: u32,
    pub code: String,
    pub racing: bool,
    /// Where the host is seen from outside and on its own network. Beholder never shows them.
    pub addresses: Vec<SocketAddr>,
}

pub struct Beholder {
    http: Http,
    base: String,
    version: String,
    key: Ed25519KeyPair,
    /// The time of the last signed message (they never go back).
    last: u64,
}

fn failure(r: &Reply) -> String {
    match r.code().as_str() {
        "STALE" => "this computer's clock is wrong".into(),
        "RATE_LIMITED" => "too many requests".into(),
        "UNKNOWN_GAME" => "the Infinity lobby list does not know this game yet".into(),
        "TOO_MANY_LISTINGS" => "this network already lists as many lobbies as it may".into(),
        "DIRECTORY_FULL" => "the Infinity lobby list is full".into(),
        "BANNED" => "the Infinity lobby list refuses this host".into(),
        other => format!("the Infinity lobby list said no ({other})"),
    }
}

const UNREACHABLE: &str = "the Infinity lobby list cannot be reached";

/// What Beholder takes as an address others could send to.
fn usable(a: &SocketAddr) -> bool {
    let ip = a.ip();
    a.port() != 0 && !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast()
}

impl Beholder {
    pub fn new(http: Http, address: &str, version: &str) -> Result<Beholder, String> {
        let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|_| "no randomness")?;
        let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "no key")?;
        Ok(Beholder { http, base: address.trim().trim_end_matches('/').into(), version: version.into(), key, last: 0 })
    }

    fn public_key(&self) -> String {
        B64.encode(self.key.public_key().as_ref())
    }

    /// This game's own listing id.
    fn own_id(&self) -> String {
        B64URL.encode(self.key.public_key().as_ref())
    }

    fn signed(&mut self, action: &str, mut body: Value, now: u64, wait: Duration) -> Result<Reply, String> {
        self.last = self.last.max(now);
        body["publicKey"] = json!(self.public_key());
        body["issuedAt"] = json!(self.last);
        let body = body.to_string();
        let message = format!("beholder-v2\n{action}\n{GAME}\n\n{body}");
        let sig = B64.encode(self.key.sign(message.as_bytes()).as_ref());
        let url = format!("{}/v2/{GAME}/{action}", self.base);
        self.http.send(Method::Post, &url, &[("Beholder-Signature", &sig)], Some(body.as_bytes()), wait).map_err(|e| {
            log::warn!("infinity: {action}: {e}");
            UNREACHABLE.into()
        })
    }

    /// Lists the lobby, or renews its listing.
    pub fn announce(&mut self, h: &Hosted, now: u64) -> Result<(), String> {
        let candidates: Vec<String> =
            h.addresses.iter().filter(|a| usable(a)).take(4).map(SocketAddr::to_string).collect();
        if candidates.is_empty() {
            return Err("this computer has no network address".into());
        }
        let body = json!({
            "name": clean(&h.name, 48),
            "region": "",
            "version": self.version,
            "players": h.players.min(h.capacity),
            "capacity": h.capacity,
            "meta": {CODE: h.code, RACING: h.racing},
            "candidates": candidates,
            "nat": "unknown",
        });
        let r = self.signed("announce", body, now, QUICK)?;
        if r.ok() { Ok(()) } else { Err(failure(&r)) }
    }

    /// Takes the listing away at once.
    pub fn withdraw(&mut self, now: u64) {
        let _ = self.signed("withdraw", json!({}), now, Duration::from_secs(2));
    }

    /// The public lobbies, without this game's own.
    pub fn list(&self) -> Result<Vec<Lobby>, String> {
        let url = format!("{}/v2/{GAME}/listings", self.base);
        let r = self.http.send(Method::Get, &url, &[], None, QUICK).map_err(|e| {
            log::warn!("infinity: lobby list: {e}");
            UNREACHABLE.to_string()
        })?;
        if !r.ok() {
            return Err(failure(&r));
        }
        Ok(lobbies(&r.body, &self.own_id()))
    }
}

/// The lobbies of a listing answer that can be joined (anybody may announce: nothing in it is trusted).
fn lobbies(answer: &Value, own: &str) -> Vec<Lobby> {
    answer["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["id"] != own)
        .filter_map(|i| {
            let code = i["meta"][CODE].as_str().filter(|c| code_shaped(c))?.to_string();
            let number = |k: &str| i[k].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
            let name = clean(i["name"].as_str().unwrap_or_default(), 32);
            Some(Lobby {
                name: if name.is_empty() { "Lobby".into() } else { name },
                players: number("players"),
                capacity: number("capacity"),
                code,
                racing: i["meta"][RACING].as_bool().unwrap_or(false),
                version: clean(i["version"].as_str().unwrap_or_default(), 32),
            })
        })
        .take(64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::tests::serve;
    use std::sync::Arc;

    fn hosted() -> Hosted {
        Hosted {
            name: "Ann's lobby".into(),
            players: 2,
            capacity: 8,
            code: "R7KQ-2XMB-T4A".into(),
            racing: false,
            addresses: vec!["127.0.0.1:1".parse().unwrap(), "203.0.113.5:27020".parse().unwrap()],
        }
    }

    #[test]
    fn announcements_are_signed_over_their_exact_body() {
        let (url, seen) = serve(Arc::new(|_| (200, json!({"id": "x"}), "")));
        let mut b = Beholder::new(Http::default(), &format!("{url}/"), "0.12.0").unwrap();
        b.announce(&hosted(), 1000).unwrap();
        b.withdraw(900);
        let seen = seen.lock().unwrap();
        let lines: Vec<&str> = seen.iter().map(|s| s.line.as_str()).collect();
        assert_eq!(lines, ["POST /v2/overbright/announce", "POST /v2/overbright/withdraw"]);
        for (s, action) in seen.iter().zip(["announce", "withdraw"]) {
            let head = s.head.lines().find(|l| l.to_ascii_lowercase().starts_with("beholder-signature:")).unwrap();
            let sig = B64.decode(head.split_once(':').unwrap().1.trim()).unwrap();
            let mut m = format!("beholder-v2\n{action}\noverbright\n\n").into_bytes();
            m.extend_from_slice(&s.body);
            ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, b.key.public_key().as_ref())
                .verify(&m, &sig)
                .unwrap();
        }
        let a: Value = serde_json::from_slice(&seen[0].body).unwrap();
        assert_eq!(a["candidates"], json!(["203.0.113.5:27020"]), "no loopback");
        assert_eq!((a["meta"]["code"].as_str(), a["players"].as_u64()), (Some("R7KQ-2XMB-T4A"), Some(2)));
        let w: Value = serde_json::from_slice(&seen[1].body).unwrap();
        assert_eq!(w["issuedAt"], 1000, "never earlier than the last one");
        assert_eq!(w.as_object().unwrap().len(), 2, "unknown fields are refused there");
    }

    #[test]
    fn a_listing_is_read_with_care() {
        let item = |id: &str, name: &str, code: Value| json!({"id": id, "name": name, "version": "0.12.0", "players": 1, "capacity": 8, "meta": {"code": code}});
        let a = json!({"items": [
            item("me", "Mine", json!("R7KQ-2XMB-T4A")),
            item("a", "Ann\u{1b}[2J's lobby", json!("R7KQ-2XMB-T4A")),
            item("b", "No code", Value::Null),
            item("c", "Odd code", json!("rm -rf /")),
        ]});
        let l = lobbies(&a, "me");
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].name.as_str(), l[0].players, l[0].capacity), ("Ann[2J's lobby", 1, 8));
        assert!(lobbies(&Value::Null, "me").is_empty());
    }

    #[test]
    fn refusals_have_words() {
        let (url, _) = serve(Arc::new(|_| (404, json!({"error": {"code": "UNKNOWN_GAME"}}), "")));
        let mut b = Beholder::new(Http::default(), &url, "0.12.0").unwrap();
        assert!(b.list().unwrap_err().contains("does not know this game"));
        assert!(b.announce(&hosted(), 1).is_err());
        let mut h = hosted();
        h.addresses.truncate(1);
        assert!(b.announce(&h, 1).unwrap_err().contains("no network address"));
    }
}

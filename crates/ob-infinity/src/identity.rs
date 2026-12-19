//! The session at the Identity Provider: signed in with the shared account, once, and again only when the Identity
//! Provider says the session is over or the player changed the account in the Launcher.
//!
//! Manners: a refused sign-in is not repeated for a minute (a wrong PIN for fifteen: tries are counted), a service that
//! does not answer is asked again after 5 s, doubling to 2 minutes, and `Retry-After` is honoured.
use crate::account::{self, Account, Lookup};
use crate::http::{Http, Method, QUICK, Reply};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const API: &str = "/identity/v1";
/// The longest `Retry-After` followed.
const MAX_WAIT: Duration = Duration::from_secs(900);

/// Why a call did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Nobody is signed in on this device.
    SignedOut,
    /// The Identity Provider could not be reached.
    Unreachable { retry: Duration },
    /// It said no: its code, and how long to leave it alone.
    Refused { code: String, retry: Duration },
}

impl Trouble {
    /// For the player.
    pub fn words(&self) -> String {
        match self {
            Trouble::SignedOut => "Sign in to Infinity in the Infinity Launcher first.".into(),
            Trouble::Unreachable { .. } => "Infinity cannot be reached right now.".into(),
            Trouble::Refused { code, .. } => match code.as_str() {
                "PIN_WRONG" | "PROFILE_NOT_FOUND" | "PRESENCE_NOT_FOUND" => {
                    "Your Infinity sign-in is no longer valid. Sign in again in the Infinity Launcher.".into()
                }
                "BANNED" => "This Infinity account is banned.".into(),
                "DISCORD_REQUIRED" => {
                    "Your gamertag must be tied to Discord to play online. The Infinity Launcher shows how.".into()
                }
                "PRIVACY_REQUIRED" => "Accept the Infinity privacy policy in the Infinity Launcher first.".into(),
                "RATE_LIMITED" => "Too many tries. Wait a little and try again.".into(),
                "ACCOUNT_UNREADABLE" => {
                    "The Infinity sign-in on this device cannot be read. Sign in again in the Infinity Launcher.".into()
                }
                other => format!("Infinity said no ({other})."),
            },
        }
    }

    /// How long to wait before asking again.
    pub fn retry(&self) -> Duration {
        match self {
            Trouble::SignedOut => Duration::from_secs(3),
            Trouble::Unreachable { retry } | Trouble::Refused { retry, .. } => *retry,
        }
    }
}

/// A session: `number` grows with every sign-in (what was told to the old one must be told again).
#[derive(Clone, PartialEq, Eq)]
pub struct Signed {
    token: String,
    pub name: String,
    pub number: u64,
}

#[derive(Default)]
struct Inner {
    signed: Option<Signed>,
    /// The account `signed` or `hold` is about.
    account: Option<Account>,
    /// No sign-in before this, and why.
    hold: Option<(Instant, Trouble)>,
    count: u64,
    /// Failed tries to reach the service in a row.
    misses: u32,
}

pub struct Session {
    http: Http,
    base: String,
    /// Reads the shared store (tests: another reader).
    read: Box<dyn Fn() -> Lookup + Send + Sync>,
    inner: Mutex<Inner>,
}

/// Fills `ring` with the public keys of the Identity Provider at `identity`.
pub fn fetch_keys(http: &Http, identity: &str, ring: &crate::token::Keyring) -> Result<(), String> {
    let r = http.send(Method::Get, &format!("{}{API}/keys", crate::canonical(identity)), &[], None, QUICK)?;
    if r.ok() { ring.fill(&r.body) } else { Err(r.code()) }
}

/// What a refusal asks for: `Retry-After`, else a minute (a quarter of an hour for a wrong PIN).
fn refused(r: &Reply) -> Trouble {
    let code = r.code();
    let usual = Duration::from_secs(if code == "PIN_WRONG" { 900 } else { 60 });
    Trouble::Refused { retry: r.retry_after.unwrap_or(usual).clamp(Duration::from_secs(1), MAX_WAIT), code }
}

impl Session {
    pub fn new(http: Http, identity: &str) -> Session {
        let base = crate::canonical(identity);
        let at = base.clone();
        Session::with_reader(http, &base, Box::new(move || account::load(&at)))
    }

    pub(crate) fn with_reader(http: Http, base: &str, read: Box<dyn Fn() -> Lookup + Send + Sync>) -> Session {
        Session { http, base: base.into(), read, inner: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn url(&self, path: &str) -> String {
        format!("{}{API}{path}", self.base)
    }

    fn end_token(&self, s: &Signed) {
        let auth = format!("Bearer {}", s.token);
        let _ = self.http.send(
            Method::Delete,
            &self.url("/presence"),
            &[("Authorization", &auth)],
            None,
            Duration::from_secs(2),
        );
    }

    /// The session, signed in now when there is none.
    pub fn signed(&self) -> Result<Signed, Trouble> {
        let mut i = self.lock();
        let account = match (self.read)() {
            Lookup::SignedIn(a) => a,
            Lookup::SignedOut => {
                i.account = None;
                i.hold = None;
                if let Some(old) = i.signed.take() {
                    self.end_token(&old);
                }
                return Err(Trouble::SignedOut);
            }
            Lookup::Unreadable(why) => {
                log::warn!("infinity: {why}");
                return Err(Trouble::Refused { code: "ACCOUNT_UNREADABLE".into(), retry: Duration::from_secs(10) });
            }
        };
        if i.account.as_ref() != Some(&account) {
            // Another player, or a new key for the same one.
            i.hold = None;
            if let Some(old) = i.signed.take() {
                self.end_token(&old);
            }
            i.account = Some(account.clone());
        }
        if let Some(s) = &i.signed {
            return Ok(s.clone());
        }
        if let Some((until, why)) = &i.hold
            && Instant::now() < *until
        {
            return Err(why.clone());
        }
        let body = json!({"name": account.name, "pin": account.secret.expose()}).to_string();
        let answer = match self.http.send(Method::Post, &self.url("/presence"), &[], Some(body.as_bytes()), QUICK) {
            Ok(r) if r.ok() && r.body["token"].is_string() => r.body,
            Ok(r) => {
                let t = refused(&r);
                log::warn!("infinity: sign-in refused: {}", r.code());
                i.hold = Some((Instant::now() + t.retry(), t.clone()));
                return Err(t);
            }
            Err(e) => {
                let t = self.miss(&mut i, &e);
                i.hold = Some((Instant::now() + t.retry(), t.clone()));
                return Err(t);
            }
        };
        i.misses = 0;
        i.hold = None;
        i.count += 1;
        let s = Signed {
            token: answer["token"].as_str().unwrap_or_default().into(),
            name: answer["name"].as_str().unwrap_or(&account.name).into(),
            number: i.count,
        };
        log::info!("infinity: signed in");
        i.signed = Some(s.clone());
        Ok(s)
    }

    fn miss(&self, i: &mut Inner, why: &str) -> Trouble {
        log::warn!("infinity: the Identity Provider does not answer: {why}");
        let retry = Duration::from_secs((5u64 << i.misses.min(5)).min(120));
        i.misses += 1;
        Trouble::Unreachable { retry }
    }

    /// A request of the signed-in player; signs in (again) when needed. The answer, when it worked.
    pub fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        wait: Duration,
    ) -> Result<(Value, Signed), Trouble> {
        let bytes = body.map(Value::to_string);
        let mut again = true;
        loop {
            let s = self.signed()?;
            let auth = format!("Bearer {}", s.token);
            let r = match self.http.send(
                method,
                &self.url(path),
                &[("Authorization", &auth)],
                bytes.as_deref().map(str::as_bytes),
                wait,
            ) {
                Ok(r) => r,
                Err(e) => return Err(self.miss(&mut self.lock(), &e)),
            };
            if r.ok() {
                self.lock().misses = 0;
                return Ok((r.body, s));
            }
            if r.status == 401 {
                // The session is over: one new sign-in, unless another thread made it already.
                let mut i = self.lock();
                if i.signed.as_ref() == Some(&s) {
                    i.signed = None;
                    if !again {
                        let t = refused(&r);
                        i.hold = Some((Instant::now() + t.retry(), t.clone()));
                        return Err(t);
                    }
                }
                if again {
                    again = false;
                    continue;
                }
            }
            return Err(refused(&r));
        }
    }

    /// A token that tells the lobby at `audience` who this player is, and the player's gamertag.
    pub fn token_for(&self, audience: &str) -> Result<(String, String), Trouble> {
        let (a, _) = self.call(Method::Post, "/tokens", Some(&json!({"aud": audience})), QUICK)?;
        match (a["token"].as_str(), a["name"].as_str()) {
            (Some(t), Some(n)) => Ok((t.into(), n.into())),
            _ => Err(Trouble::Refused { code: "NO_TOKEN".into(), retry: Duration::from_secs(60) }),
        }
    }

    /// The Identity Provider's public keys (no sign-in needed).
    pub fn fetch_keys(&self, ring: &crate::token::Keyring) -> Result<(), String> {
        fetch_keys(&self.http, &self.base, ring)
    }

    /// The game ends: offline at once, instead of when the session runs out.
    pub fn end(&self) {
        let old = self.lock().signed.take();
        if let Some(s) = old {
            self.end_token(&s);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::account::Secret;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Arc;

    /// What a made-up service saw: the method and path, the headers (lower case), the body.
    #[derive(Clone, Debug)]
    pub(crate) struct Seen {
        pub line: String,
        pub head: String,
        pub body: Vec<u8>,
    }

    type Answer = dyn Fn(&Seen) -> (u16, Value, &'static str) + Send + Sync;

    /// A made-up service on this computer: `answer` gives the status, the JSON and more header lines.
    pub(crate) fn serve(answer: Arc<Answer>) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let (answer, log) = (answer.clone(), log.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let mut c = c;
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let mut head = String::new();
                        loop {
                            let mut h = String::new();
                            if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                                break;
                            }
                            head.push_str(&h);
                        }
                        let len = head
                            .lines()
                            .filter_map(|h| h.split_once(':'))
                            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .map_or(0, |(_, v)| v.trim().parse().unwrap());
                        let mut body = vec![0; len];
                        r.read_exact(&mut body).unwrap();
                        let s = Seen { line: line.trim().trim_end_matches(" HTTP/1.1").into(), head, body };
                        let (status, json, more) = answer(&s);
                        log.lock().unwrap().push(s);
                        let body = if status == 204 { String::new() } else { json.to_string() };
                        let _ = write!(c, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{more}\r\n{body}", body.len());
                    }
                });
            }
        });
        (url, seen)
    }

    pub(crate) fn ann() -> Lookup {
        Lookup::SignedIn(Account { name: "ann".into(), secret: Secret::new("123456") })
    }

    fn count(seen: &Mutex<Vec<Seen>>, line: &str) -> usize {
        seen.lock().unwrap().iter().filter(|s| s.line == line).count()
    }

    #[test]
    fn one_sign_in_serves_every_call_until_a_401() {
        let expired = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let gone = expired.clone();
        let (url, seen) = serve(Arc::new(move |s| match s.line.as_str() {
            "POST /identity/v1/presence" => (200, json!({"token": "t", "name": "Ann"}), ""),
            _ if gone.swap(false, std::sync::atomic::Ordering::SeqCst) => {
                (401, json!({"error": {"code": "PRESENCE_NOT_FOUND"}}), "")
            }
            _ => (200, json!({"token": "nplnid1.a.b", "name": "Ann"}), ""),
        }));
        let s = Session::with_reader(Http::default(), &url, Box::new(ann));
        assert_eq!(s.token_for("https://x.overbright.invalid").unwrap(), ("nplnid1.a.b".into(), "Ann".into()));
        s.token_for("https://x.overbright.invalid").unwrap();
        assert_eq!(count(&seen, "POST /identity/v1/presence"), 1);
        expired.store(true, std::sync::atomic::Ordering::SeqCst);
        s.token_for("https://x.overbright.invalid").unwrap();
        assert_eq!(count(&seen, "POST /identity/v1/presence"), 2, "signed in again once");
        assert_eq!(s.signed().unwrap().number, 2);
        s.end();
        assert_eq!(count(&seen, "DELETE /identity/v1/presence"), 1);
    }

    #[test]
    fn a_refused_sign_in_is_left_alone_until_the_account_changes() {
        let (url, seen) = serve(Arc::new(|_| (401, json!({"error": {"code": "PIN_WRONG"}}), "")));
        let who = Arc::new(Mutex::new(ann()));
        let reader = who.clone();
        let s = Session::with_reader(Http::default(), &url, Box::new(move || reader.lock().unwrap().clone()));
        for _ in 0..3 {
            let t = s.signed().err().unwrap();
            assert_eq!(t, Trouble::Refused { code: "PIN_WRONG".into(), retry: Duration::from_secs(900) });
            assert!(t.words().contains("Infinity Launcher"));
        }
        assert_eq!(seen.lock().unwrap().len(), 1, "asked once");
        *who.lock().unwrap() = Lookup::SignedIn(Account { name: "ann".into(), secret: Secret::new("654321") });
        let _ = s.signed();
        assert_eq!(seen.lock().unwrap().len(), 2, "a new PIN is tried");
        *who.lock().unwrap() = Lookup::SignedOut;
        assert_eq!(s.signed().err(), Some(Trouble::SignedOut));
    }

    #[test]
    fn waits_are_honoured() {
        let (url, _) = serve(Arc::new(|_| (429, json!({"error": {"code": "RATE_LIMITED"}}), "Retry-After: 7\r\n")));
        let s = Session::with_reader(Http::default(), &url, Box::new(ann));
        assert_eq!(s.signed().err().unwrap().retry(), Duration::from_secs(7));
        // Nobody listens: 5 s, then longer.
        let s = Session::with_reader(Http::default(), "http://127.0.0.1:9", Box::new(ann));
        assert_eq!(s.signed().err(), Some(Trouble::Unreachable { retry: Duration::from_secs(5) }));
        let waits: Vec<u64> = (0..7).map(|_| s.miss(&mut s.lock(), "x").retry().as_secs()).collect();
        assert_eq!(waits, [10, 20, 40, 80, 120, 120, 120]);
    }
}

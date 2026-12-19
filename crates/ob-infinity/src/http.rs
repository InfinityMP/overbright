//! HTTPS with JSON bodies: the operating system's certificates, HTTPS only (but for a service on this computer, which is
//! how the tests and a developer run one), no cookies, no redirects.
use serde_json::Value;
use std::time::Duration;

/// The most of an answer that is read.
const MAX_BODY: u64 = 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(8);
/// How long a plain request may take.
pub const QUICK: Duration = Duration::from_secs(12);

/// An answer, whatever its status.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    /// The body as JSON (`Null`: none, or not JSON).
    pub body: Value,
    /// The `Retry-After` header.
    pub retry_after: Option<Duration>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// The services' error code (`{"error": {"code"}}` or `{"code"}`), or the status as text.
    pub fn code(&self) -> String {
        let b = &self.body;
        [&b["error"]["code"], &b["code"], &b["error"]]
            .into_iter()
            .find_map(Value::as_str)
            .map_or_else(|| format!("HTTP {}", self.status), |c| crate::clean(c, 60))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

/// One keep-alive client for every service.
#[derive(Clone)]
pub struct Http {
    tls: ureq::Agent,
    /// Services on this computer, by plain HTTP.
    local: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Http { tls: agent(true), local: agent(false) }
    }
}

fn agent(https_only: bool) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        // The program and its version; nothing about the player or the computer.
        .user_agent(format!("overbright/{}", env!("CARGO_PKG_VERSION")))
        .https_only(https_only)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT))
        .build()
        .into()
}

/// Whether `url` names this computer (the only place plain HTTP may go).
pub fn is_local(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

impl Http {
    /// Sends a request. `Err`: the service could not be reached (why, for the log).
    pub fn send(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        wait: Duration,
    ) -> Result<Reply, String> {
        let agent = if is_local(url) { &self.local } else { &self.tls };
        let fail = |e: ureq::Error| e.to_string();
        let sent = match method {
            Method::Get | Method::Delete => {
                let mut r = if method == Method::Get { agent.get(url) } else { agent.delete(url) };
                for (k, v) in headers {
                    r = r.header(*k, *v);
                }
                r.config().timeout_global(Some(wait)).build().call()
            }
            Method::Post | Method::Put => {
                let mut r = if method == Method::Post { agent.post(url) } else { agent.put(url) };
                for (k, v) in headers {
                    r = r.header(*k, *v);
                }
                r.header("Content-Type", "application/json")
                    .config()
                    .timeout_global(Some(wait))
                    .build()
                    .send(body.unwrap_or(b"{}"))
            }
        };
        let mut r = sent.map_err(fail)?;
        let retry_after = r
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok())
            .map(Duration::from_secs);
        let bytes = r.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(fail)?;
        Ok(Reply {
            status: r.status().as_u16(),
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            retry_after,
        })
    }
}

/// `text` as one path segment of an address.
pub fn segment(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plain_http_stays_on_this_computer() {
        for yes in ["http://127.0.0.1:7999/x", "http://localhost", "http://[::1]:80/"] {
            assert!(is_local(yes), "{yes}");
        }
        for no in [
            "https://127.0.0.1",
            "http://127.0.0.1.example.com",
            "http://localhost@evil.example/",
            "http://id.anarqz.dev",
        ] {
            assert!(!is_local(no), "{no}");
        }
        assert!(
            Http::default().send(Method::Get, "http://id.example.invalid/", &[], None, QUICK).is_err(),
            "HTTPS only"
        );
    }

    #[test]
    fn errors_are_named() {
        let r = |status, body| Reply { status, body, retry_after: None }.code();
        assert_eq!(r(401, json!({"error": {"code": "WRONG_PIN"}})), "WRONG_PIN");
        assert_eq!(r(403, json!({"code": "BANNED"})), "BANNED");
        assert_eq!(r(502, Value::Null), "HTTP 502");
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
    }
}

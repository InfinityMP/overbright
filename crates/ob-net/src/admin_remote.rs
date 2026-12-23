//! The admin protocol's key way (#1079, docs/developing/admin-protocol.md "Operator keys over the game's port"): the
//! transport of a remote operator's session. The server offers the ALPN [`ADMIN_ALPN`] only when its operator turned
//! the way on; the client pins the server's certificate and proves an operator key by signing
//! [`ob_net_proto::admin::sign_in_message`], which covers this TLS session's exported secret ([`export_admin`]) and
//! the certificate's hash, so a proof is good on this one connection to this one server.
//!
//! - [`export_admin`], [`check_proof`]: both ends' halves of the binding (the server's check is here so the bytes are
//!   built in one place).
//! - [`AdminLink`]: a blocking client stream for programs without an async runtime (`ob-admin`, Studio): a QUIC
//!   connection and its one bidirectional stream, driven by a small runtime thread of its own.

use crate::{NetError, tls};
use ob_net_proto::admin::{ADMIN_ALPN, SIGN_IN_EXPORT_LABEL, Signature, sign_in_message};
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

/// The 32 bytes both ends of `conn` export for the admin sign-in ([`SIGN_IN_EXPORT_LABEL`], empty context): unique to
/// this TLS session.
pub fn export_admin(conn: &quinn::Connection) -> Result<[u8; 32], NetError> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, SIGN_IN_EXPORT_LABEL, b"")
        .map_err(|_| NetError::Tls("no session key".into()))?;
    Ok(out)
}

/// The server's check of a remote operator's proof: `sig` is `key`'s Ed25519 signature over the sign-in bytes of this
/// connection's export, this server's certificate hash and the challenge it sent.
pub fn check_proof(
    export: &[u8; 32],
    server_cert_hash: &[u8; 32],
    challenge: &[u8; 32],
    key: &[u8; 32],
    sig: &Signature,
) -> bool {
    crate::player_key::verify(key, &sign_in_message(export, server_cert_hash, challenge, key), &sig.to_bytes())
}

/// Whether a connection's handshake chose the admin ALPN.
pub fn is_admin(conn: &quinn::Connection) -> bool {
    crate::chosen_alpn(conn).as_deref() == Some(ADMIN_ALPN)
}

/// A remote admin session's stream, blocking: what `ob-admin`'s client reads and writes its frames on.
///
/// A current-thread runtime runs on a thread of its own (it drives the connection: acknowledgements, keep-alives,
/// timers) until the link is dropped; reads and writes are run on it from the caller's thread.
pub struct AdminLink {
    handle: tokio::runtime::Handle,
    endpoint: quinn::Endpoint,
    conn: quinn::Connection,
    send: Mutex<quinn::SendStream>,
    recv: Mutex<quinn::RecvStream>,
    export: [u8; 32],
    cert_hash: [u8; 32],
    read_timeout: Mutex<Option<Duration>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for AdminLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminLink").field("remote", &self.conn.remote_address()).finish_non_exhaustive()
    }
}

/// Why [`AdminLink::connect`] failed, in words for a person.
fn connect_error(e: &quinn::ConnectionError, pin: &[u8], seen: &tls::SeenCert) -> NetError {
    let not_pinned = || {
        let shown = seen.lock().unwrap_or_else(|e| e.into_inner());
        NetError::WrongPin(match shown.as_ref() {
            Some(h) => format!(
                "the server's certificate is not the pinned one: pinned {}, the server showed {}",
                tls::grouped_hex(pin),
                tls::grouped_hex(&h[..pin.len().min(h.len())])
            ),
            None => format!("the server's certificate is not the pinned one (pinned {})", tls::grouped_hex(pin)),
        })
    };
    const NO_APPLICATION_PROTOCOL: u8 = 120;
    match e {
        quinn::ConnectionError::ConnectionClosed(c)
            if c.error_code == quinn::TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL) =>
        {
            NetError::Connect(
                "the server does not take operator keys (its admin-remote is off, or this address is not in its \
                 admin-from, or it is locked for a minute after many failed sign-ins)"
                    .into(),
            )
        }
        quinn::ConnectionError::TransportError(t) if t.code.to_string().contains("certificate") => {
            not_pinned()
        }
        e => {
            let w = e.to_string();
            if w.to_ascii_lowercase().contains("certificate") {
                not_pinned()
            } else {
                NetError::Connect(w)
            }
        }
    }
}

impl AdminLink {
    /// Connects to the server at `addr` on the admin ALPN, accepting only a certificate whose SHA-256 starts with
    /// `pin` (the long code's 16 bytes, or all 32), and opens the session's stream. Blocks at most about `wait`.
    pub fn connect(addr: SocketAddr, pin: &[u8], wait: Duration) -> Result<AdminLink, NetError> {
        let (cfg, seen) = tls::admin_client_config(pin)?;
        let pin_owned = pin.to_vec();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let handle = rt.handle().clone();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let thread = std::thread::Builder::new().name("ob-admin-link".into()).spawn(move || {
            rt.block_on(async move {
                let _ = stop_rx.await;
            });
        })?;
        let stop = |t: std::thread::JoinHandle<()>, s: tokio::sync::oneshot::Sender<()>| {
            let _ = s.send(());
            let _ = t.join();
        };
        let opened = handle.block_on(async move {
            let bind: SocketAddr =
                if addr.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
            let mut endpoint = quinn::Endpoint::client(bind)?;
            endpoint.set_default_client_config(cfg);
            let connecting = endpoint.connect(addr, tls::SERVER_NAME).map_err(|e| NetError::Connect(e.to_string()))?;
            let conn = match tokio::time::timeout(wait, connecting).await {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => return Err(connect_error(&e, &pin_owned, &seen)),
                Err(_) => return Err(NetError::Connect("the server did not answer in time".into())),
            };
            let cert = crate::pake::peer_cert(&conn).ok_or_else(|| NetError::Tls("no certificate".into()))?;
            let export = export_admin(&conn)?;
            let (send, recv) = match tokio::time::timeout(wait, conn.open_bi()).await {
                Ok(Ok(s)) => s,
                _ => return Err(NetError::Connect("the server opened no admin stream".into())),
            };
            Ok((endpoint, conn, send, recv, export, tls::cert_hash(&cert)))
        });
        match opened {
            Ok((endpoint, conn, send, recv, export, cert_hash)) => Ok(AdminLink {
                handle,
                endpoint,
                conn,
                send: Mutex::new(send),
                recv: Mutex::new(recv),
                export,
                cert_hash,
                read_timeout: Mutex::new(None),
                stop: Some(stop_tx),
                thread: Some(thread),
            }),
            Err(e) => {
                stop(thread, stop_tx);
                Err(e)
            }
        }
    }

    /// This TLS session's exported secret for the sign-in ([`export_admin`]).
    pub fn export(&self) -> [u8; 32] {
        self.export
    }

    /// The SHA-256 of the certificate the server showed (it matched the pin).
    pub fn server_cert_hash(&self) -> [u8; 32] {
        self.cert_hash
    }

    /// The server's address.
    pub fn remote_address(&self) -> SocketAddr {
        self.conn.remote_address()
    }

    /// A read waits at most this long (None: forever).
    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        *self.read_timeout.lock().unwrap_or_else(|e| e.into_inner()) = t;
        Ok(())
    }
}

impl Read for AdminLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let wait = *self.read_timeout.lock().unwrap_or_else(|e| e.into_inner());
        let recv = self.recv.get_mut().unwrap_or_else(|e| e.into_inner());
        self.handle.block_on(async {
            let r = match wait {
                Some(w) => match tokio::time::timeout(w, recv.read(buf)).await {
                    Ok(r) => r,
                    Err(_) => return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time")),
                },
                None => recv.read(buf).await,
            };
            match r {
                Ok(Some(n)) => Ok(n),
                Ok(None) => Ok(0),
                // The server closed the connection (a revoked key, its stop): the stream's end for the reader.
                Err(quinn::ReadError::ConnectionLost(_)) | Err(quinn::ReadError::Reset(_)) => Ok(0),
                Err(e) => Err(io::Error::other(e.to_string())),
            }
        })
    }
}

impl Write for AdminLink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let send = self.send.get_mut().unwrap_or_else(|e| e.into_inner());
        self.handle.block_on(async {
            match tokio::time::timeout(Duration::from_secs(30), send.write(buf)).await {
                Ok(Ok(n)) => Ok(n),
                Ok(Err(e)) => Err(io::Error::new(io::ErrorKind::BrokenPipe, e.to_string())),
                Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "the server does not read")),
            }
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for AdminLink {
    fn drop(&mut self) {
        let send = self.send.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = send.finish();
        self.conn.close(0u32.into(), b"bye");
        let ep = self.endpoint.clone();
        self.handle.block_on(async move {
            let _ = tokio::time::timeout(Duration::from_millis(300), ep.wait_idle()).await;
        });
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

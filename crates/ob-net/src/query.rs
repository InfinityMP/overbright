//! The server-info query (#758) on the transport: the server's socket layer that answers a question before QUIC
//! sees it, and the asking side. The wire format and the size rule are in [`ob_net_proto::query`].
//!
//! - **One socket**: the question arrives on the port the server's QUIC endpoint listens on, so "reachable" means
//!   reachable where players connect. [`QuerySocket`] takes every datagram whose first byte is the query's out before
//!   QUIC (and the relay layer above) reads it; QUIC never sets that byte pattern.
//! - **Rules of the layer**: a [`QueryHook`] decides the answer (the server rate-limits and fills in the numbers); the
//!   layer itself refuses to send an answer longer than the datagram it answers, whatever the hook returns.
//! - **Asking**: [`ask`] sends the padded question, resends it a few times and takes the first well-formed answer from
//!   the address asked that repeats its nonce. It opens no QUIC connection and joins nothing.

use crate::NetError;
use ob_net_proto::query::{decode_answer, encode_question, is_query_byte, Answer, Question};
use ob_net_proto::PROTOCOL_VERSION;
use quinn::{
    AsyncUdpSocket, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::{SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

/// Decides the answer to a query datagram from an address: `None` is silence.
pub type QueryHook = Arc<dyn Fn(SocketAddr, &[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// The layer that answers queries (see the module doc).
pub struct QuerySocket {
    inner: Arc<dyn AsyncUdpSocket>,
    hook: QueryHook,
}

impl fmt::Debug for QuerySocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QuerySocket")
    }
}

impl QuerySocket {
    pub fn new(inner: Arc<dyn AsyncUdpSocket>, hook: QueryHook) -> Arc<dyn AsyncUdpSocket> {
        Arc::new(QuerySocket { inner, hook })
    }

    /// One query datagram: the hook's answer goes back from the address it came to, never longer than the question.
    fn on_query(&self, m: &RecvMeta, data: &[u8]) {
        // A received buffer may hold several datagrams (segmentation offload): each is one.
        let stride = if m.stride == 0 { data.len().max(1) } else { m.stride };
        for d in data.chunks(stride) {
            if !d.first().is_some_and(|b| is_query_byte(*b)) {
                continue;
            }
            let Some(a) = (self.hook)(m.addr, d) else { continue };
            if a.is_empty() || a.len() > d.len() {
                log::warn!("online: an answer to a server query was longer than its question and was not sent");
                continue;
            }
            let _ = self.inner.try_send(&Transmit { destination: m.addr, ecn: None, contents: &a, segment_size: None, src_ip: m.dst_ip });
        }
    }
}

impl AsyncUdpSocket for QuerySocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.inner.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        self.inner.try_send(t)
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        loop {
            let n = match self.inner.poll_recv(cx, bufs, meta) {
                Poll::Ready(Ok(n)) => n,
                other => return other,
            };
            let flags: Vec<bool> = (0..n).map(|i| meta[i].len > 0 && is_query_byte(bufs[i][0])).collect();
            if !flags.iter().any(|f| *f) {
                return Poll::Ready(Ok(n));
            }
            // Answer the queries and move the rest (QUIC) to the front.
            let mut kept = 0;
            for i in 0..n {
                if flags[i] {
                    let len = meta[i].len.min(bufs[i].len());
                    let m = meta[i];
                    self.on_query(&m, &bufs[i][..len]);
                } else {
                    if kept != i {
                        let len = meta[i].len.min(bufs[i].len());
                        let tmp = bufs[i][..len].to_vec();
                        bufs[kept][..len].copy_from_slice(&tmp);
                        meta[kept] = meta[i];
                    }
                    kept += 1;
                }
            }
            if kept > 0 {
                return Poll::Ready(Ok(kept));
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.inner.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}

/// Why a query got no answer.
#[derive(Debug)]
pub enum QueryFailure {
    /// Nothing valid came back in time: the server is not there, does not take the query (an older build, or the
    /// operator turned it off), or the question was rate-limited.
    NoAnswer,
    Io(io::Error),
}

impl fmt::Display for QueryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QueryFailure::NoAnswer => f.write_str("the server did not answer"),
            QueryFailure::Io(e) => write!(f, "network error: {e}"),
        }
    }
}

impl std::error::Error for QueryFailure {}

impl From<NetError> for QueryFailure {
    fn from(e: NetError) -> Self {
        match e {
            NetError::Io(e) => QueryFailure::Io(e),
            _ => QueryFailure::NoAnswer,
        }
    }
}

/// How often a question is sent within the wait.
const TRIES: u32 = 3;

/// Asks the server at `addr` who it is, waiting up to `wait` in all (the question goes out up to three times). Blocking;
/// call it from a thread of its own. Returns the answer and the time from the first question to it.
pub fn ask(addr: SocketAddr, wait: Duration) -> Result<(Answer, Duration), QueryFailure> {
    crate::note_attempt();
    let local: SocketAddr = if addr.is_ipv6() { "[::]:0".parse().expect("literal") } else { "0.0.0.0:0".parse().expect("literal") };
    let s = UdpSocket::bind(local).map_err(QueryFailure::Io)?;
    let mut nonce = [0u8; 8];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let q = encode_question(&Question { version: PROTOCOL_VERSION, nonce });
    let start = Instant::now();
    let end = start + wait;
    let step = wait / TRIES;
    let mut buf = [0u8; 512];
    for t in 0..TRIES {
        s.send_to(&q, addr).map_err(QueryFailure::Io)?;
        let until = (start + step * (t + 1)).min(end);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            s.set_read_timeout(Some(left.max(Duration::from_millis(1)))).map_err(QueryFailure::Io)?;
            let Ok((n, from)) = s.recv_from(&mut buf) else { break };
            if from.ip().to_canonical() != addr.ip().to_canonical() || from.port() != addr.port() {
                continue;
            }
            if let Ok(a) = decode_answer(&buf[..n]) {
                if a.nonce == nonce {
                    return Ok((a, start.elapsed()));
                }
            }
        }
    }
    Err(QueryFailure::NoAnswer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> Arc<dyn AsyncUdpSocket> {
        crate::plain_socket::PlainSocket::wrap(UdpSocket::bind("127.0.0.1:0").unwrap()).unwrap()
    }

    /// The layer answers what the hook answers, never an answer longer than the question (a hook that tries is not
    /// sent), and passes everything else (QUIC's packets) up unchanged.
    #[test]
    fn the_layer_answers_queries_refuses_long_answers_and_passes_the_rest_on() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let hook: QueryHook = Arc::new(|_from, d| match d.get(1) {
                Some(b'S') => Some(vec![REPLY; d.len()]),
                Some(b'L') => Some(vec![REPLY; d.len() + 1]),
                _ => None,
            });
            const REPLY: u8 = 0x31;
            let s = QuerySocket::new(plain(), hook);
            let to = s.local_addr().unwrap();
            let reader = {
                let s = s.clone();
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 256];
                    let mut meta = [RecvMeta::default()];
                    while got.len() < 2 {
                        let n = std::future::poll_fn(|cx| {
                            let mut bufs = [IoSliceMut::new(&mut buf)];
                            s.poll_recv(cx, &mut bufs, &mut meta)
                        })
                        .await
                        .unwrap();
                        assert_eq!(n, 1);
                        got.push(buf[..meta[0].len].to_vec());
                    }
                    got
                })
            };
            let c = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let mut buf = [0u8; 256];
            let wait = |ms| Duration::from_millis(ms);
            c.send_to(&[0x30, b'S', 1, 2, 3, 4, 5], to).await.unwrap();
            let (n, _) = tokio::time::timeout(wait(2000), c.recv_from(&mut buf)).await.expect("answered").unwrap();
            assert_eq!(n, 7);
            c.send_to(&[0x30, b'L', 1, 2, 3], to).await.unwrap();
            assert!(tokio::time::timeout(wait(300), c.recv_from(&mut buf)).await.is_err(), "an answer longer than its question was sent");
            c.send_to(&[0x30, b'?', 1], to).await.unwrap();
            assert!(tokio::time::timeout(wait(300), c.recv_from(&mut buf)).await.is_err());
            // QUIC-looking datagrams (and an answer-range byte the hook ignores) reach the reader, in order.
            c.send_to(&[0xC0, 1], to).await.unwrap();
            c.send_to(&[0x30, b'S', 9], to).await.unwrap();
            c.send_to(&[0x45, 2, 3], to).await.unwrap();
            let got = tokio::time::timeout(Duration::from_secs(3), reader).await.unwrap().unwrap();
            assert_eq!(got, vec![vec![0xC0, 1], vec![0x45, 2, 3]]);
        });
    }
}

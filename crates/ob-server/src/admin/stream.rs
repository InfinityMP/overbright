//! An open admin session on any byte stream (#1079): the local socket's ([`super::session`], Unix) and a remote
//! operator's QUIC stream ([`super::remote`]) share it once the session is open.
//!
//! Requests are taken within the session's request budget ([`limits::REQUEST_BURST`], then
//! [`limits::REQUESTS_PER_SEC`]; over it `RateLimited`, never queued) and answered in order by the hub's loop; live
//! updates come through a queue of their own ([`super::live`]) and are written between answers. `Bye`, the end of
//! the stream, or the session's `close` signal (a revoked operator key) ends it.

use super::live::{AdminEv, is_action};
use super::moderation::Tokens;
use ob_net_proto::admin::*;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, msg: &AdminDown) -> bool {
    match encode(msg) {
        Ok(f) => w.write_all(&f).await.is_ok() && w.flush().await.is_ok(),
        Err(e) => {
            log::warn!("admin: an answer does not encode: {e:?}");
            false
        }
    }
}

/// Reads the next message of at most `cap` bytes (None: the stream ended, or broke the protocol; a value out of
/// range counts as breaking it here: before a session is open nothing is answered).
pub(crate) async fn next_up<R: AsyncRead + Unpin>(
    r: &mut R,
    frames: &mut ob_net_proto::codec::FrameReader,
    buf: &mut [u8],
    cap: usize,
) -> Option<AdminUp> {
    match next_frame(r, frames, buf, cap).await? {
        UpFrame::Msg(m) => Some(m),
        UpFrame::Refuse { .. } => None,
    }
}

/// Reads the next frame of an open session: a request, or a request whose values are out of range (the caller
/// answers it with a refusal and goes on). None: the stream ended or the frame is not a message.
pub(crate) async fn next_frame<R: AsyncRead + Unpin>(
    r: &mut R,
    frames: &mut ob_net_proto::codec::FrameReader,
    buf: &mut [u8],
    cap: usize,
) -> Option<UpFrame> {
    loop {
        match frames.next_frame() {
            Ok(Some(p)) => return decode_up_open(&p, cap).ok(),
            Ok(None) => {}
            Err(_) => return None,
        }
        match r.read(buf).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => frames.push(&buf[..n]),
        }
    }
}

/// The open session `sid` (the hub has its `Open` and the welcome is written): requests until the end, then the
/// hub's `Close`. With `close`, a `true` there ends the session with `Refused { id: None, why: BadProof }` (the key
/// is no longer in force).
pub(crate) async fn run<R, W>(
    mut r: R,
    mut w: W,
    mut frames: ob_net_proto::codec::FrameReader,
    sid: u64,
    hub: mpsc::Sender<AdminEv>,
    mut ev_rx: mpsc::Receiver<AdminEvent>,
    mut close: Option<watch::Receiver<bool>>,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let refuse = |id, why| AdminDown::Refused { id, why };
    let mut buf = vec![0u8; 8192];
    // The writer: answers in request order, updates between them. It ends when the reader ends.
    let (ans_tx, mut ans_rx) = mpsc::channel::<AdminDown>(4);
    let writer = tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                a = ans_rx.recv() => match a {
                    Some(a) => if !write_frame(&mut w, &a).await { break },
                    None => break,
                },
                e = ev_rx.recv() => match e {
                    Some(e) => if !write_frame(&mut w, &AdminDown::Event(e)).await { break },
                    None => break,
                },
            }
        }
        let _ = w.shutdown().await;
    });
    let start = Instant::now();
    let us = || start.elapsed().as_micros() as u64;
    let mut budget = Tokens::new(limits::REQUEST_BURST, limits::REQUESTS_PER_SEC * 60, us());
    let mut reads = 0u32;
    loop {
        let closed = async {
            match close.as_mut() {
                Some(c) => {
                    while !*c.borrow_and_update() {
                        if c.changed().await.is_err() {
                            std::future::pending::<()>().await;
                        }
                    }
                }
                None => std::future::pending::<()>().await,
            }
        };
        let frame = tokio::select! {
            biased;
            () = closed => {
                let _ = ans_tx.send(refuse(None, AdminRefusal::BadProof)).await;
                break;
            }
            f = next_frame(&mut r, &mut frames, &mut buf, limits::MAX_FRAME) => match f {
                Some(f) => f,
                None => break,
            },
        };
        let req = match frame {
            UpFrame::Msg(req) => req,
            // A value out of range (a mute of 40 days): answered with words, the session goes on. It counts against
            // the request budget like any request.
            UpFrame::Refuse { id, why } => {
                let a = match budget.ready(us()) {
                    Err(secs) => refuse(id, AdminRefusal::RateLimited { limit: Limit::Requests, secs }),
                    Ok(()) => {
                        budget.take(us());
                        refuse(id, why)
                    }
                };
                if ans_tx.send(a).await.is_err() {
                    break;
                }
                continue;
            }
        };
        let answer = match req {
            AdminUp::Bye => break,
            AdminUp::Hello { .. } | AdminUp::Prove { .. } => refuse(None, AdminRefusal::OutOfOrder),
            req => match budget.ready(us()) {
                Err(secs) => refuse(request_id(&req), AdminRefusal::RateLimited { limit: Limit::Requests, secs }),
                Ok(()) => {
                    budget.take(us());
                    if !is_action(&req) {
                        reads = reads.saturating_add(1);
                    }
                    let (tx, rx) = oneshot::channel();
                    if hub.send(AdminEv::Request { sid, req, reply: tx }).await.is_err() {
                        break;
                    }
                    match rx.await {
                        Ok(a) => a,
                        Err(_) => break,
                    }
                }
            },
        };
        if ans_tx.send(answer).await.is_err() {
            break;
        }
    }
    drop(ans_tx);
    // Let the writer hand over what is queued (a revoked key's refusal), unless the peer does not read; then the
    // hub's `session-close` line, whose write to disk must not hold the last answer up.
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    let _ = hub.send(AdminEv::Close { sid, reads }).await;
}

pub(crate) fn request_id(req: &AdminUp) -> Option<u32> {
    up_id(req)
}

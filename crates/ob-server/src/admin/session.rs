//! The admin socket's listener and one task per session (#1079 L4; Unix only).
//!
//! A connection is checked with the kernel's peer credentials before a byte is read ([`super::socket::role_for`]);
//! a peer without a role is closed and logged. Then the session: `Hello` within [`HELLO_SECS`] (another version is
//! refused with `Version`, a full server with `Busy`), the `Welcome` with the peer's role, then requests, each within
//! the session's request budget ([`limits::REQUEST_BURST`], then [`limits::REQUESTS_PER_SEC`]; over it `RateLimited`,
//! never queued), answered in order. Live updates come from the hub's loop through a queue of their own
//! ([`super::live`]); a session that does not read loses them (`Missed`) and never holds the hub up. `Bye` or the end
//! of the stream closes the session.

use super::AdminCaller;
use super::live::{AdminEv, EVENT_QUEUE, is_action};
use super::moderation::Tokens;
use super::socket::{HELLO_SECS, Peer, SocketConfig, groups_of, role_for, server_uid, user_words};
use ob_net_proto::admin::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot};

/// Accepts admin connections until the task is aborted (the server's stop).
pub async fn listen(listener: std::os::unix::net::UnixListener, cfg: SocketConfig, hub: mpsc::Sender<AdminEv>) {
    let listener = match tokio::net::UnixListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("admin: the admin socket {} cannot be served: {e}", cfg.path.display());
            return;
        }
    };
    let me = server_uid();
    let (group, watch) = (cfg.group.as_ref().map(|g| g.gid), cfg.watch_group.as_ref().map(|g| g.gid));
    let cap = cfg.sessions;
    let open = Arc::new(AtomicUsize::new(0));
    let next = AtomicU64::new(1);
    log::info!("admin: the admin socket is open at {}", cfg.path.display());
    loop {
        let stream = match listener.accept().await {
            Ok((s, _)) => s,
            Err(e) => {
                log::warn!("admin: the admin socket stopped accepting: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Ok(cred) = stream.peer_cred() else {
            log::warn!("admin: refused a local connection whose user the system does not say");
            continue;
        };
        let (uid, gid) = (cred.uid(), cred.gid());
        let groups = if group.is_some() || watch.is_some() { groups_of(uid, gid) } else { vec![gid] };
        let Some(role) = role_for(&Peer { uid, groups }, me, group, watch) else {
            log::warn!("admin: refused local user {uid}");
            drop(stream);
            continue;
        };
        let caller = AdminCaller { role, actor: Actor::Local { uid, user: user_words(uid) } };
        let busy = open.fetch_add(1, Ordering::SeqCst) >= cap;
        let (open2, hub2, sid) = (open.clone(), hub.clone(), next.fetch_add(1, Ordering::Relaxed));
        tokio::spawn(async move {
            session(stream, sid, caller, busy, hub2).await;
            open2.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

async fn write_frame(w: &mut tokio::net::unix::OwnedWriteHalf, msg: &AdminDown) -> bool {
    match encode(msg) {
        Ok(f) => w.write_all(&f).await.is_ok(),
        Err(e) => {
            log::warn!("admin: an answer does not encode: {e:?}");
            false
        }
    }
}

/// Reads the next message (None: the stream ended, or broke the protocol).
async fn next_up(
    r: &mut tokio::net::unix::OwnedReadHalf,
    frames: &mut ob_net_proto::codec::FrameReader,
    buf: &mut [u8],
) -> Option<AdminUp> {
    loop {
        match frames.next_frame() {
            Ok(Some(p)) => return decode_up(&p, limits::MAX_FRAME).ok(),
            Ok(None) => {}
            Err(_) => return None,
        }
        match r.read(buf).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => frames.push(&buf[..n]),
        }
    }
}

async fn session(stream: UnixStream, sid: u64, caller: AdminCaller, busy: bool, hub: mpsc::Sender<AdminEv>) {
    let (mut r, mut w) = stream.into_split();
    let mut frames = frame_reader(limits::MAX_FRAME);
    let mut buf = vec![0u8; 8192];
    let hello = tokio::time::timeout(Duration::from_secs(HELLO_SECS), next_up(&mut r, &mut frames, &mut buf)).await;
    let refuse = |id, why| AdminDown::Refused { id, why };
    match hello {
        Ok(Some(AdminUp::Hello { version, .. })) if version != ADMIN_VERSION => {
            let _ = write_frame(&mut w, &refuse(None, AdminRefusal::Version { server: ADMIN_VERSION })).await;
            return;
        }
        Ok(Some(AdminUp::Hello { .. })) => {}
        Ok(Some(other)) => {
            let id = request_id(&other);
            let _ = write_frame(&mut w, &refuse(id, AdminRefusal::OutOfOrder)).await;
            return;
        }
        _ => return,
    }
    if busy {
        let _ = write_frame(&mut w, &refuse(None, AdminRefusal::Busy)).await;
        return;
    }
    let (ev_tx, mut ev_rx) = mpsc::channel::<AdminEvent>(EVENT_QUEUE);
    let (tx, rx) = oneshot::channel();
    if hub.send(AdminEv::Open { sid, caller, events: ev_tx, reply: tx }).await.is_err() {
        return;
    }
    let Ok(welcome) = rx.await else { return };
    if !write_frame(&mut w, &welcome).await {
        let _ = hub.send(AdminEv::Close { sid, reads: 0 }).await;
        return;
    }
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
    while let Some(req) = next_up(&mut r, &mut frames, &mut buf).await {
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
    let _ = hub.send(AdminEv::Close { sid, reads }).await;
    // Let the writer hand over what is queued, unless the peer does not read.
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

fn request_id(req: &AdminUp) -> Option<u32> {
    use AdminUp::*;
    match req {
        Hello { .. } | Prove { .. } | Bye => None,
        Status { id } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => Some(*id),
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribe { id, .. } => Some(*id),
        Kick { id, .. } | Mute { id, .. } | Unmute { id, .. } | Ban { id, .. } | Unban { id, .. } => Some(*id),
        Undo { id, .. } | CaseNote { id, .. } | Keys { id } | AuditVerify { id } | Case { id, .. } => Some(*id),
    }
}

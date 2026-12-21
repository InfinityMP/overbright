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
use super::live::{AdminEv, EVENT_QUEUE};
use super::stream::{next_up, request_id, write_frame};
use super::socket::{HELLO_SECS, Peer, SocketConfig, groups_of, role_for, server_uid, user_words};
use ob_net_proto::admin::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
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

async fn session(stream: UnixStream, sid: u64, caller: AdminCaller, busy: bool, hub: mpsc::Sender<AdminEv>) {
    let (mut r, mut w) = stream.into_split();
    let mut frames = frame_reader(limits::MAX_FRAME);
    let mut buf = vec![0u8; 8192];
    let hello =
        tokio::time::timeout(Duration::from_secs(HELLO_SECS), next_up(&mut r, &mut frames, &mut buf, limits::MAX_FRAME)).await;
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
    let (ev_tx, ev_rx) = mpsc::channel::<AdminEvent>(EVENT_QUEUE);
    let (tx, rx) = oneshot::channel();
    if hub.send(AdminEv::Open { sid, caller, events: ev_tx, reply: tx }).await.is_err() {
        return;
    }
    let Ok(welcome) = rx.await else { return };
    if !write_frame(&mut w, &welcome).await {
        let _ = hub.send(AdminEv::Close { sid, reads: 0 }).await;
        return;
    }
    super::stream::run(r, w, frames, sid, hub, ev_rx, None).await;
}

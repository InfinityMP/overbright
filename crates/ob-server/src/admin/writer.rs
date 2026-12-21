//! The admin's disk writer (#1079): audit lines, the audit log's daily anchor and the state file are written on a
//! thread of their own, never in the server's loop. A slow or busy disk (one `fdatasync` can take seconds) then holds
//! up only the admin who waits for an answer; the players' traffic goes on.
//!
//! - **One queue, in order.** The hub hands each job over in the order it decided them; the thread does them one by one
//!   and reports each line's and state file's result back in the same order ([`Written`]). Lines therefore keep their
//!   order and their chain: the log itself gives each line its `seq` and `prev` as it writes it.
//! - **Write-ahead still holds.** The hub applies an action only when its line comes back written; a line that fails
//!   refuses the action (`AuditFailing`) and nothing changes. While a job is out, the server's loop takes no further
//!   admin request (they wait in their channel), so an action is decided and applied with no other admin change in
//!   between, and the hub's reads of the log never wait on the thread.
//! - The thread ends when the hub's [`Writer`] is dropped (after the jobs already queued).

use super::audit::{Audit, AuditError};
use ob_net_proto::admin::AuditRow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// The audit log, shared by the hub (reads) and the writer thread (appends, the daily anchor).
pub(crate) type SharedAudit = Arc<Mutex<Box<dyn Audit>>>;

/// The log, locked (a panic on another thread leaves it usable: every write is whole or cut back).
pub(crate) fn lock(a: &SharedAudit) -> MutexGuard<'_, Box<dyn Audit>> {
    a.lock().unwrap_or_else(|e| e.into_inner())
}

/// A line write at least this slow is logged (a slow or busy disk).
const SLOW_WRITE: std::time::Duration = std::time::Duration::from_secs(2);

enum Job {
    Line(AuditRow),
    Tick(u64),
    State(PathBuf, String),
}

/// A job's result, in the order the jobs were handed over.
pub enum Written {
    /// An audit line: as written (its `seq` set), or why not.
    Line(Result<AuditRow, AuditError>),
    /// The state file: written, or why not.
    State(Result<(), String>),
}

/// The hub's end of the writer thread.
pub(crate) struct Writer {
    tx: std::sync::mpsc::Sender<Job>,
}

impl Writer {
    /// Starts the thread; its results arrive on the returned channel.
    pub(crate) fn start(audit: Option<SharedAudit>) -> (Writer, tokio::sync::mpsc::UnboundedReceiver<Written>) {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let (done_tx, done_rx) = tokio::sync::mpsc::unbounded_channel();
        let spawned = std::thread::Builder::new().name("ob-admin-writer".into()).spawn(move || {
            for job in rx {
                let w = match job {
                    Job::Line(row) => match &audit {
                        Some(a) => {
                            let t = std::time::Instant::now();
                            let r = lock(a).append(row);
                            if t.elapsed() >= SLOW_WRITE {
                                // The admin waited this long; the players did not.
                                log::warn!(
                                    "admin audit: a line took {:.1} s to reach the disk",
                                    t.elapsed().as_secs_f32()
                                );
                            }
                            Written::Line(r)
                        }
                        None => Written::Line(Err(AuditError::Io {
                            path: PathBuf::new(),
                            kind: std::io::ErrorKind::NotFound,
                            words: "the server has no audit log".into(),
                        })),
                    },
                    Job::Tick(ms) => {
                        if let Some(a) = &audit {
                            lock(a).tick(ms);
                        }
                        continue;
                    }
                    Job::State(path, text) => {
                        Written::State(super::moderation::write_state_text(&path, &text).map_err(|e| e.to_string()))
                    }
                };
                if done_tx.send(w).is_err() {
                    return;
                }
            }
        });
        if let Err(e) = spawned {
            // Without the thread every job fails at once (the receiver sees the channel closed): logged here.
            log::error!("admin: the writer thread cannot start ({e}); actions are refused");
        }
        (Writer { tx }, done_rx)
    }

    /// Queues a line. False: the thread is gone (the caller treats the line as failed).
    pub(crate) fn line(&self, row: AuditRow) -> bool {
        self.tx.send(Job::Line(row)).is_ok()
    }

    /// Queues the daily anchor check (no result comes back).
    pub(crate) fn tick(&self, unix_ms: u64) {
        let _ = self.tx.send(Job::Tick(unix_ms));
    }

    /// Queues a state file write. False: the thread is gone.
    pub(crate) fn state(&self, path: PathBuf, text: String) -> bool {
        self.tx.send(Job::State(path, text)).is_ok()
    }
}

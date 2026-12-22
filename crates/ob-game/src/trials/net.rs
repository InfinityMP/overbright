//! The verified-play client on a thread of its own: the game sends a job, polls for its answer, and never waits on a
//! socket. A job connects to the server (with its pinned certificate), signs in with the player's key for that server,
//! does its one thing and says goodbye. Nothing here runs until the first job is sent, and the game sends none unless
//! the player opened Time Trials.
//!
//! An attempt is witnessed (#732): the job that fetched its token keeps its connection, asks the server to witness the
//! attempt and streams the run's input lines as the game records them ([`Feed`], a channel the game never waits on),
//! then submits the finished run on the same connection. A link that fails on the way only costs the mark: the run is
//! submitted as before (a new connection) and the verdict carries the reason it was not witnessed.
use super::config::{Config, Server};
use ob_net::player_key::KeyStore;
use ob_net::verified::{Feed, Streamed, VpConnection, VpError, connect_idle, stream_witness};
use ob_net_proto::verified::{BoardRow, CarClass, RunState, TrialInfo};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub(super) const WAIT: Duration = Duration::from_secs(8);
/// How long a submitted run is awaited for its verdict.
const VERDICT_WAIT: Duration = Duration::from_secs(240);

pub(crate) enum Job {
    /// Whether the server takes verified play: connected and let go, with no key, no name and no sign-in.
    Offer,
    /// The trials, the day and the classes.
    List,
    /// An attempt token for a trial; with a feed, the attempt is then witnessed: its input lines come through the feed
    /// and its run with [`Feed::Finish`] (the job ends with the verdict).
    Attempt(String, Option<Receiver<Feed>>),
    /// A run file's bytes (after its token's attempt): stored, then awaited until it has a verdict.
    Submit(Vec<u8>),
    /// A trial's board.
    Board(String),
    /// A board run's ghost.
    Ghost([u8; 32]),
}

pub(crate) enum Done {
    /// It does.
    Offered,
    Listed {
        day: u32,
        trials: Vec<TrialInfo>,
        classes: Vec<CarClass>,
    },
    Attempt {
        trial: String,
        token: [u8; 32],
    },
    Verdict {
        hash: [u8; 32],
        state: RunState,
        /// Why the run is not witnessed (None: it was streamed live and kept pace, or nobody asked).
        unwitnessed: Option<String>,
    },
    /// A witnessed attempt was left before its finish (nothing to show).
    Abandoned,
    Board {
        trial: String,
        rows: Vec<BoardRow>,
        me: [u8; 8],
    },
    Ghost {
        hash: [u8; 32],
        text: Vec<u8>,
    },
    /// A job that failed, in plain words.
    Failed {
        job: &'static str,
        why: String,
    },
}

pub struct Worker {
    tx: Sender<Job>,
    rx: Receiver<Done>,
}

impl Worker {
    pub(crate) fn start(cfg: Config) -> Worker {
        let (tx, jobs) = channel::<Job>();
        let (done, rx) = channel::<Done>();
        let _ = std::thread::Builder::new().name("verified play".into()).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            while let Ok(job) = jobs.recv() {
                if let Job::Attempt(trial, Some(feed)) = job {
                    if rt.block_on(witnessed(&cfg, trial, feed, &done)).is_err() {
                        return;
                    }
                    continue;
                }
                let name = match &job {
                    Job::Offer => "offer",
                    Job::List => "list",
                    Job::Attempt(..) => "attempt",
                    Job::Submit(_) => "submit",
                    Job::Board(_) => "board",
                    Job::Ghost(_) => "ghost",
                };
                let out = rt.block_on(run(&cfg, job)).unwrap_or_else(|why| Done::Failed { job: name, why });
                if done.send(out).is_err() {
                    return;
                }
            }
        });
        Worker { tx, rx }
    }

    pub(crate) fn send(&self, j: Job) {
        let _ = self.tx.send(j);
    }

    pub(crate) fn poll(&self) -> Option<Done> {
        self.rx.try_recv().ok()
    }
}

fn words(e: VpError, s: &Server) -> String {
    // A server that does not answer verified play (a lobby or world server without challenges, #991): the plain
    // sentence, not a failed connection.
    if matches!(e, VpError::NotOffered) {
        return ob_menus::frontend::online_text::get("boards.none").to_string();
    }
    ob_net::verified::failure_words(&e, s.addr)
}

/// The connection to the server, not signed in: nothing of the player's was sent.
async fn reach(cfg: &Config) -> Result<VpConnection, String> {
    let s = cfg.servers.first().ok_or("no server")?;
    let pin = s.cert.map(|c| {
        let mut p = [0u8; ob_net::FINGERPRINT_LEN];
        p.copy_from_slice(&c[..ob_net::FINGERPRINT_LEN]);
        p
    });
    let (wait, idle) = match cfg.patience {
        Some(p) => (p, p),
        None => (WAIT, ob_net::IDLE_TIMEOUT),
    };
    connect_idle(s.addr, pin, None, wait, idle).await.map_err(|e| words(e, s))
}

async fn session(cfg: &Config) -> Result<(VpConnection, std::sync::Arc<ob_net::player_key::PlayerKey>), String> {
    let s = cfg.servers.first().ok_or("no server")?;
    let mut c = reach(cfg).await?;
    let key = match &cfg.key {
        Some(k) => k.0.clone(),
        None => std::sync::Arc::new(
            KeyStore::new(cfg.keys.clone()).key_for(&c.server_cert_hash()).map_err(|e| e.to_string())?,
        ),
    };
    c.sign_in(&key, &cfg.name).await.map_err(|e| words(e, s))?;
    Ok((c, key))
}

/// Submits a run and waits for its verdict.
async fn submit(
    c: &mut VpConnection,
    key: &ob_net::player_key::PlayerKey,
    bytes: &[u8],
    unwitnessed: Option<String>,
) -> Result<Done, VpError> {
    let receipt = c.submit_run(key, bytes).await?;
    let t = std::time::Instant::now();
    loop {
        match c.run_status(&receipt.hash).await? {
            RunState::Queued if t.elapsed() < VERDICT_WAIT => tokio::time::sleep(Duration::from_millis(400)).await,
            RunState::Queued => {
                return Ok(Done::Verdict {
                    hash: receipt.hash,
                    state: RunState::Refused { note: "the server is slow to check runs; look at the board later".into() },
                    unwitnessed,
                });
            }
            state => return Ok(Done::Verdict { hash: receipt.hash, state, unwitnessed }),
        }
    }
}

/// A witnessed attempt: the token, then the live stream on the same connection, then the run and its verdict. Err:
/// the game is gone.
async fn witnessed(
    cfg: &Config,
    trial: String,
    feed: Receiver<Feed>,
    done: &Sender<Done>,
) -> Result<(), std::sync::mpsc::SendError<Done>> {
    let (mut c, key) = match session(cfg).await {
        Ok(s) => s,
        Err(why) => return done.send(Done::Failed { job: "attempt", why }),
    };
    let s = cfg.servers[0].clone();
    let token = match c.start_attempt(&trial).await {
        Ok((token, _)) => token,
        Err(e) => {
            c.close().await;
            return done.send(Done::Failed { job: "attempt", why: words(e, &s) });
        }
    };
    done.send(Done::Attempt { trial, token })?;
    // A server that will not witness (or a link that fails now) leaves a plain verified attempt.
    let watch = c.witness(&token).await;
    let streamed = match &watch {
        Ok(_) => stream_witness(&mut c, &feed).await,
        Err(_) => drain(&feed).await,
    };
    let (run, why) = match (streamed, watch) {
        (Streamed::Abandoned, _) => {
            c.close().await;
            return done.send(Done::Abandoned);
        }
        (Streamed::Finished { run, witness }, Ok(_)) => (run, witness.err()),
        (Streamed::Finished { run, .. }, Err(e)) => {
            (run, Some(format!("the server did not watch it ({})", words(e, &s))))
        }
    };
    // The same connection; when the link failed, a new one.
    let mut out = submit(&mut c, &key, &run, why.clone()).await;
    c.close().await;
    if matches!(out, Err(VpError::Net(_) | VpError::Protocol(_))) {
        out = match session(cfg).await {
            Ok((mut c2, key)) => {
                let r = submit(&mut c2, &key, &run, why).await;
                c2.close().await;
                r
            }
            Err(why) => return done.send(Done::Failed { job: "submit", why }),
        };
    }
    let out = out.map_err(|e| words(e, &s));
    done.send(out.unwrap_or_else(|why| Done::Failed { job: "submit", why }))
}

/// Reads the feed to its end without a stream (the server would not witness).
async fn drain(feed: &Receiver<Feed>) -> Streamed {
    use std::sync::mpsc::TryRecvError;
    loop {
        match feed.try_recv() {
            Ok(Feed::Line(_)) => {}
            Ok(Feed::Finish(run)) => return Streamed::Finished { run, witness: Ok(()) },
            Err(TryRecvError::Disconnected) => return Streamed::Abandoned,
            Err(TryRecvError::Empty) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

async fn run(cfg: &Config, job: Job) -> Result<Done, String> {
    if matches!(job, Job::Offer) {
        reach(cfg).await?.close().await;
        return Ok(Done::Offered);
    }
    let (mut c, key) = session(cfg).await?;
    let s = cfg.servers[0].clone();
    let r = async {
        Ok(match job {
            Job::Offer => Done::Offered,
            Job::List => {
                let (day, trials) = c.trials().await?;
                let classes = c.classes().await?;
                Done::Listed { day, trials, classes }
            }
            Job::Attempt(trial, _) => {
                let (token, _) = c.start_attempt(&trial).await?;
                Done::Attempt { trial, token }
            }
            Job::Submit(bytes) => submit(&mut c, &key, &bytes, None).await?,
            Job::Board(trial) => {
                let rows = c.board(&trial).await?;
                let mut me = [0u8; 8];
                me.copy_from_slice(&key.public()[..8]);
                Done::Board { trial, rows, me }
            }
            Job::Ghost(hash) => Done::Ghost { hash, text: c.ghost(&hash).await? },
        })
    }
    .await;
    c.close().await;
    r.map_err(|e: VpError| words(e, &s))
}

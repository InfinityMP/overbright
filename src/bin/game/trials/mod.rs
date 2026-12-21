//! Verified time trials in the game (#734, docs/developing/trials.md, docs/playing/online.md): with Online and verified
//! play on and a server listed, Quick Race gets a "Time Trials" entry that lists the server's trials and the daily run,
//! starts an attempt, records it as the server re-simulates it, uploads it and shows the verdict, a board and ghosts.
//! With either off nothing here runs: no entry, no socket, no key file (`Game::trials` is None).
pub(crate) mod config;
mod flow;
pub(crate) mod net;
pub(crate) mod notice;
pub(crate) mod start;
#[cfg(test)]
pub(crate) use flow::board_cells;

use net::Worker;
use ob_net_proto::verified::{BoardRow, CarClass, TrialInfo};
use start::Attempt;
use std::path::PathBuf;

/// Where the player opened the server's trials: Quick Race's Time Trials entry (the launcher's verified play), the
/// Online Main Menu's Challenges (#780) or its Rankings. It decides where Back goes and how a board looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Entry {
    #[default]
    QuickRace,
    Challenges,
    Rankings,
}

/// What the server listed.
pub(crate) struct Listing {
    pub(crate) trials: Vec<TrialInfo>,
    pub(crate) classes: Vec<CarClass>,
}

/// What the game is waiting for the server to answer (a dialog is up meanwhile).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    List,
    Board,
    Ghost,
    Attempt,
}

/// A board as fetched.
pub(crate) struct Board {
    pub(crate) trial: String,
    pub(crate) rows: Vec<BoardRow>,
    /// The first 8 bytes of the player's key: which row is theirs.
    pub(crate) me: [u8; 8],
}

/// The attempt being driven and its run file.
pub(crate) struct Run {
    pub(crate) attempt: Attempt,
    pub(crate) path: PathBuf,
    /// The live stream of its inputs (#732): the finished run goes this way too. None: submitted on its own.
    pub(crate) feed: Option<std::sync::mpsc::Sender<ob_net::verified::Feed>>,
}

pub(crate) struct Trials {
    pub(crate) cfg: config::Config,
    /// Where the trials were opened from.
    pub(crate) entry: Entry,
    /// The server is the one of the Online Main Menu (not the launcher's verified-play list): Quick Race does not
    /// offer Time Trials for it.
    pub(crate) from_online: bool,
    /// Started with the first job: nothing runs before the player opens Time Trials.
    pub(crate) worker: Option<Worker>,
    pub(crate) listing: Option<Listing>,
    pub(crate) wait: Option<Wait>,
    /// The picked trial's index in the listing.
    pub(crate) picked: Option<usize>,
    pub(crate) board: Option<Board>,
    /// The ghost to race (its run's hash and the downloaded text).
    pub(crate) ghost: Option<([u8; 32], Vec<u8>)>,
    /// The hash of the board row whose ghost is being fetched.
    pub(crate) ghost_asked: Option<[u8; 32]>,
    /// The trial and car an attempt token was asked for.
    pub(crate) asked: Option<(TrialInfo, String)>,
    /// The witness stream's end the asked attempt will feed (dropped when the attempt does not start).
    pub(crate) feed: Option<std::sync::mpsc::Sender<ob_net::verified::Feed>>,
    pub(crate) run: Option<Run>,
    /// The attempt last driven (Restart asks for a new token for the same trial and car).
    pub(crate) last: Option<(TrialInfo, String)>,
    /// A verdict not shown yet.
    pub(crate) verdict: Option<String>,
    /// Waiting for the server's verdict on a submitted run.
    pub(crate) submitting: bool,
    /// The privacy notice's state (shown once before the first connection; `notice.rs`).
    pub(crate) notice: notice::Notice,
    /// A fixed seed for the attempts' generator (the tests'); None: a new one each attempt.
    pub(crate) seed: Option<u64>,
}

impl Trials {
    pub(crate) fn new(cfg: config::Config) -> Trials {
        Trials {
            cfg,
            entry: Entry::QuickRace,
            from_online: false,
            worker: None,
            listing: None,
            wait: None,
            picked: None,
            board: None,
            ghost: None,
            ghost_asked: None,
            asked: None,
            feed: None,
            run: None,
            last: None,
            verdict: None,
            submitting: false,
            notice: notice::Notice::Unchecked,
            seed: None,
        }
    }

    pub(crate) fn send(&mut self, job: net::Job) {
        let cfg = &self.cfg;
        self.worker.get_or_insert_with(|| Worker::start(cfg.clone())).send(job);
    }
}

/// `ms` as `m:ss.mmm`.
pub(crate) fn fmt_ms(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

//! The time trials' screens and flow: the strips (trials, the picked trial's choices, cars, a board), the wait and
//! notice dialogs, the attempt, the upload after the finish and the verdict. All built from the Quick Race strip and the
//! game's dialog, so they look and navigate (pad, keyboard, mouse) like the rest of the menus.
use super::net::{Done, Job};
use super::{Board, Entry, Listing, Run, Trials, Wait, fmt_ms, start::Attempt};
use crate::*;
use ob_net_proto::verified::{Mark, RunState, TrialInfo};

fn hex8(b: &[u8]) -> String {
    b.iter().take(8).map(|x| format!("{x:02x}")).collect()
}

/// The wait dialog's text for the trials' list (the privacy notice's "I agree" leads to it).
pub(super) const WAIT_LIST: &str = "Asking the server for its trials...";

impl Game {
    /// The set-up from the environment (the launcher's verified play): nothing at all unless it names a server.
    pub fn trials_start(&mut self) {
        self.trials = super::config::Config::from_env().map(Trials::new);
    }

    /// Whether Quick Race lists Time Trials (not for the server the Online Main Menu opened, #780).
    pub(crate) fn trials_offered(&self) -> bool {
        self.trials.as_ref().is_some_and(|t| !t.from_online)
    }

    /// The screen the trials' first strip goes back to: Quick Race's modes or the Online Main Menu.
    pub(crate) fn trials_home(&self) -> MenuKind {
        match self.trials.as_ref().map(|t| t.entry) {
            Some(Entry::Challenges | Entry::Rankings) => MenuKind::OnlineMain,
            _ => MenuKind::QrMode,
        }
    }

    /// The strip that lists the server's trials: the Challenges' or the Rankings'.
    fn trials_list_kind(&self) -> MenuKind {
        if self.trials.as_ref().is_some_and(|t| t.entry == Entry::Rankings) { MenuKind::RankTrials } else { MenuKind::Trials }
    }

    /// Where a board's Back, and a failed board, go: the trial's choices, or the Rankings' strip.
    fn trial_board_back(&self) -> MenuKind {
        if self.trials.as_ref().is_some_and(|t| t.entry == Entry::Rankings) { MenuKind::RankTrials } else { MenuKind::TrialActions }
    }

    /// The Online Main Menu's Challenges and Rankings (#780): the trials of the server the player is on. The trials'
    /// own client is set up for that server (its address, pinned key and the key the Online tab made), unless the
    /// launcher's verified play already talks to it.
    fn trials_online_entry(&mut self, entry: Entry) {
        let Some(home) = self.fe.online_main.as_ref() else { return };
        let Some(link) = home.link.as_ref() else { return };
        let mut want = super::config::Config::for_link(link.addr, link.cert, &home.profile, link.key.clone());
        // A client set up by a test keeps the waits it was given (the player's own never has any).
        want.patience = self.trials.as_ref().and_then(|t| t.cfg.patience);
        let same = self.trials.as_ref().is_some_and(|t| {
            t.cfg == want || (!t.from_online && t.cfg.servers.first().is_some_and(|s| s.addr == link.addr))
        });
        if !same {
            let mut t = Trials::new(want);
            t.from_online = true;
            self.trials = Some(t);
        }
        self.trials.as_mut().unwrap().entry = entry;
        self.trials_open();
    }

    /// The first screen of the trials: the privacy notice before anything of the player's is sent, then the list.
    fn trials_open(&mut self) {
        // The first time, the privacy notice stands before everything that talks to a server or touches a key.
        if !self.trials.as_mut().unwrap().notice_agreed() {
            // On the server the player is already connected to (the Online Main Menu) the question is only worth asking
            // when it has challenges: that is found out first, with nothing of the player's sent.
            if self.trials.as_ref().is_some_and(|t| t.entry != Entry::QuickRace) {
                let back = self.icon_menu(self.trials_home());
                self.mode = self.trial_wait(WAIT_LIST, back);
                let tr = self.trials.as_mut().unwrap();
                tr.wait = Some(Wait::Offer);
                tr.send(Job::Offer);
                return;
            }
            self.trials_notice();
            return;
        }
        let have = self.trials.as_ref().is_some_and(|t| t.listing.is_some());
        if have {
            self.mode = self.icon_menu(self.trials_list_kind());
        } else {
            self.trials_ask_list();
        }
    }

    fn trial_title(&self, t: &TrialInfo) -> String {
        let name = ob_menus::frontend::quick_race::track_name(
            &self.game_data.assets,
            &self.game_data.career,
            t.track,
            t.backward,
        );
        let laps = if t.laps > 1 { format!(", {} laps", t.laps) } else { String::new() };
        if t.daily {
            format!("Daily run: {name}{laps}, class {}", t.class)
        } else {
            format!("{name}{laps}, class {}", t.class)
        }
    }

    fn picked_trial(&self) -> Option<TrialInfo> {
        let t = self.trials.as_ref()?;
        t.listing.as_ref()?.trials.get(t.picked?).cloned()
    }

    /// A one-button dialog whose button leads to `next`.
    fn trial_dialog(&self, text: &str, next: Mode) -> Mode {
        let ok = self.label(0x0639, "OK");
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, text), text, &[&ok], self.now());
        dialog_over(Mode::Menu(Menu::Dialog(d, vec![next])), true, None)
    }

    /// The dialog up while the server answers; its button gives up and goes to `back`.
    pub(super) fn trial_wait(&self, text: &str, back: Mode) -> Mode {
        let cancel = self.label(0x0639, "Cancel");
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, text), text, &[&cancel], self.now());
        Mode::Menu(Menu::Dialog(d, vec![back]))
    }

    fn in_wait_dialog(&self) -> bool {
        matches!(self.mode, Mode::Menu(Menu::Dialog(..)))
    }

    /// The strips, in the Quick Race mode screen's package.
    pub(crate) fn trials_menu(&self, kind: MenuKind) -> Mode {
        let Some(tr) = self.trials.as_ref() else { return self.icon_menu(self.trials_home()) };
        let now = self.now();
        let picked = self.picked_trial();
        let title = picked.as_ref().map(|t| self.trial_title(t));
        let mut select = 0;
        let (options, extra) = match kind {
            MenuKind::Trials => {
                let Some(l) = tr.listing.as_ref() else { return self.icon_menu(self.trials_home()) };
                let texts: Vec<String> = l.trials.iter().map(|t| self.trial_title(t)).collect();
                select = tr.picked.filter(|&i| i < texts.len()).unwrap_or(0);
                screens::trial_strip(&texts, screens::TRIAL_ICON, Action::Trial)
            }
            MenuKind::RankTrials => {
                let Some(l) = tr.listing.as_ref() else { return self.icon_menu(self.trials_home()) };
                let texts: Vec<String> = l.trials.iter().map(|t| self.trial_title(t)).collect();
                select = tr.picked.filter(|&i| i < texts.len()).unwrap_or(0);
                screens::trial_strip(&texts, screens::RANKING_ICON, Action::RankTrial)
            }
            MenuKind::TrialActions => {
                let texts = vec!["Race this trial".to_string(), "Board and ghosts".to_string()];
                screens::trial_strip(&texts, screens::TRIAL_ICON, |i| {
                    if i == 0 { Action::TrialRace } else { Action::TrialBoard }
                })
            }
            MenuKind::TrialCars => {
                let (Some(l), Some(t)) = (tr.listing.as_ref(), picked.as_ref()) else {
                    return self.icon_menu(self.trials_home());
                };
                let texts = self.trial_cars(l, t);
                screens::trial_strip(&texts, screens::TRIAL_ICON, Action::TrialCar)
            }
            _ => return self.icon_menu(self.trials_home()),
        };
        if options.is_empty() {
            return self.icon_menu(self.trials_home());
        }
        // The screen's header: the picked trial for its choices and cars; from the Online Main Menu the strip of trials
        // is headed with the item that opened it (Quick Race's own header would name the wrong screen).
        let header = match kind {
            MenuKind::Trials if tr.entry != Entry::QuickRace => Some("Challenges".to_string()),
            MenuKind::RankTrials => Some(self.label(ob_menus::frontend::screens::RANKINGS_LABEL, "Rankings")),
            MenuKind::Trials => None,
            _ => title,
        };
        let mut m = IconMenu::new(kind.package(), header.as_deref(), options, now);
        m.extra = extra;
        m.selected = select.min(m.options.len() - 1);
        Mode::Menu(Menu::Icons(m, kind))
    }

    /// The board screen: the rows as place and name, time and how it was checked; the row of the ghost last fetched
    /// selected, else the player's own.
    pub fn trial_board_mode(&self) -> Mode {
        let Some(tr) = self.trials.as_ref() else { return self.icon_menu(MenuKind::QrMode) };
        let Some(b) = tr.board.as_ref() else { return self.icon_menu(self.trial_board_back()) };
        let title = self.picked_trial().map_or_else(String::new, |t| self.trial_title(&t));
        let rows = b.rows.iter().map(|r| board_cells(r, &b.me)).collect();
        let select = tr
            .ghost_asked
            .and_then(|h| b.rows.iter().position(|r| r.run == h))
            .or_else(|| b.rows.iter().position(|r| r.key == b.me))
            .unwrap_or(0);
        let board = screens::TrialBoard::new(title, rows, select, self.now());
        // From the Online Main Menu's Rankings the board is the original's rankings screen, labelled as this server's.
        let board = if tr.entry == Entry::Rankings {
            board.rankings(ob_menus::frontend::online_text::get("boards.label").to_string())
        } else {
            board
        };
        Mode::Menu(Menu::TrialBoard(board))
    }

    /// A key on the board: Back to the trial's choices, Accept fetches the row's ghost.
    pub(crate) fn trial_board_key(&mut self, key: Key) -> Result<()> {
        let Mode::Menu(Menu::TrialBoard(b)) = &mut self.mode else { return Ok(()) };
        match b.key(key) {
            Some(screens::BoardKey::Back) => self.mode = self.icon_menu(self.trial_board_back()),
            Some(screens::BoardKey::Pick(i)) => self.trials_action(Action::TrialRow(i)).map(|_| ())?,
            None => {}
        }
        Ok(())
    }

    /// The cars of the trial's class that this game has.
    fn trial_cars(&self, l: &Listing, t: &TrialInfo) -> Vec<String> {
        l.classes
            .iter()
            .filter(|c| c.class == t.class)
            .flat_map(|c| c.cars.iter())
            .filter(|n| self.game_data.car_types.iter().any(|c| c.name.eq_ignore_ascii_case(n)))
            .cloned()
            .collect()
    }

    /// The Time Trials entry and its screens: true when `action` was one of theirs (or Restart in a trial).
    pub fn trials_action(&mut self, action: Action) -> Result<bool> {
        match action {
            Action::OnlineChallenges => {
                self.trials_online_entry(Entry::Challenges);
                return Ok(true);
            }
            Action::OnlineRankings => {
                self.trials_online_entry(Entry::Rankings);
                return Ok(true);
            }
            _ => {}
        }
        if self.trials.is_none() {
            return Ok(false);
        }
        match action {
            Action::TimeTrials => {
                self.trials.as_mut().unwrap().entry = Entry::QuickRace;
                self.trials_open();
            }
            Action::RankTrial(i) => {
                let t = self.trials.as_mut().unwrap();
                t.picked = Some(i);
                t.ghost = None;
                t.board = None;
                return self.trials_action(Action::TrialBoard);
            }
            Action::Trial(i) => {
                let t = self.trials.as_mut().unwrap();
                t.picked = Some(i);
                t.ghost = None;
                t.board = None;
                self.mode = self.icon_menu(MenuKind::TrialActions);
            }
            Action::TrialRace => {
                self.trials.as_mut().unwrap().ghost = None;
                self.mode = self.icon_menu(MenuKind::TrialCars);
            }
            Action::TrialBoard => {
                let Some(t) = self.picked_trial() else { return Ok(true) };
                let back = self.icon_menu(self.trial_board_back());
                self.mode = self.trial_wait("Asking the server for the board...", back);
                let tr = self.trials.as_mut().unwrap();
                tr.wait = Some(Wait::Board);
                tr.ghost_asked = None;
                tr.send(Job::Board(t.id));
            }
            Action::TrialRow(i) => {
                let Some(row) =
                    self.trials.as_ref().and_then(|t| t.board.as_ref()).and_then(|b| b.rows.get(i)).cloned()
                else {
                    return Ok(true);
                };
                let back = self.trial_board_mode();
                self.mode = self.trial_wait("Fetching the ghost...", back);
                let tr = self.trials.as_mut().unwrap();
                tr.wait = Some(Wait::Ghost);
                tr.ghost_asked = Some(row.run);
                tr.send(Job::Ghost(row.run));
            }
            Action::TrialCar(j) => {
                let (Some(l), Some(t)) = (self.trials.as_ref().and_then(|t| t.listing.as_ref()), self.picked_trial())
                else {
                    return Ok(true);
                };
                let Some(car) = self.trial_cars(l, &t).get(j).cloned() else { return Ok(true) };
                self.trials_ask_attempt(t, car);
            }
            Action::Restart if self.session_rules.is_on() && self.trials.as_ref().is_some_and(|t| t.last.is_some()) => {
                let (t, car) = self.trials.as_ref().and_then(|t| t.last.clone()).unwrap();
                self.trials_end_recording();
                self.trials_ask_attempt(t, car);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn trials_ask_list(&mut self) {
        let back = self.icon_menu(self.trials_home());
        self.mode = self.trial_wait(WAIT_LIST, back);
        self.trials_ask_list_sent();
    }

    /// The list is asked for (the wait dialog is up).
    pub(super) fn trials_ask_list_sent(&mut self) {
        let tr = self.trials.as_mut().unwrap();
        tr.wait = Some(Wait::List);
        tr.send(Job::List);
    }

    fn trials_ask_attempt(&mut self, t: TrialInfo, car: String) {
        if let Some(why) = self.trial_refusal(&t) {
            let back = self.icon_menu(MenuKind::TrialActions);
            self.mode = self.trial_dialog(&why, back);
            return;
        }
        let back = self.icon_menu(MenuKind::TrialCars);
        self.mode = self.trial_wait("Getting your attempt from the server...", back);
        let tr = self.trials.as_mut().unwrap();
        tr.wait = Some(Wait::Attempt);
        // Witnessed: the attempt's job keeps its connection and streams the inputs the recording hands it.
        let (feed, lines) = std::sync::mpsc::channel();
        tr.feed = Some(feed);
        tr.send(Job::Attempt(t.id.clone(), Some(lines)));
        tr.asked = Some((t, car));
    }

    /// The recording of a trial left or restarted: closed, its file not kept.
    fn trials_end_recording(&mut self) {
        let path = self.trials.as_mut().and_then(|t| t.run.take()).map(|r| r.path);
        if self.recorder.is_some() {
            self.end_recording("quit");
        }
        if let Some(p) = path {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Once per update tick, and nothing at all without a server listed: the server's answers, the run's end, the
    /// verdict.
    pub fn trials_after_tick(&mut self) {
        if self.trials.is_none() {
            return;
        }
        self.trials_notice_tick();
        while let Some(done) = self.trials.as_ref().and_then(|t| t.worker.as_ref()).and_then(|w| w.poll()) {
            self.trials_done(done);
        }
        self.trials_run_state();
        self.trials_show_verdict();
    }

    fn trials_done(&mut self, done: Done) {
        let waiting = self.trials.as_ref().and_then(|t| t.wait);
        let dialog = self.in_wait_dialog();
        match done {
            Done::Offered => {
                if waiting == Some(Wait::Offer) {
                    self.trials.as_mut().unwrap().wait = None;
                    if dialog {
                        self.trials_notice();
                    }
                }
            }
            Done::Listed { trials, classes, .. } => {
                let t = self.trials.as_mut().unwrap();
                t.listing = Some(Listing { trials, classes });
                if waiting == Some(Wait::List) {
                    t.wait = None;
                    if dialog {
                        let empty = t.listing.as_ref().is_none_or(|l| l.trials.is_empty());
                        // From the Online Main Menu: the server the player is on has no challenges (#991).
                        let online = t.entry != Entry::QuickRace;
                        self.mode = if empty {
                            let back = self.icon_menu(self.trials_home());
                            self.trial_dialog(
                                if online {
                                    ob_menus::frontend::online_text::get("boards.none")
                                } else {
                                    "This server offers no time trials."
                                },
                                back,
                            )
                        } else {
                            self.icon_menu(self.trials_list_kind())
                        };
                    }
                }
            }
            Done::Board { trial, rows, me } => {
                let t = self.trials.as_mut().unwrap();
                let empty = rows.is_empty();
                t.board = Some(Board { trial, rows, me });
                if waiting == Some(Wait::Board) {
                    t.wait = None;
                    if dialog {
                        self.mode = if empty {
                            let back = self.icon_menu(self.trial_board_back());
                            self.trial_dialog("Nobody has a verified time on this trial yet.", back)
                        } else {
                            self.trial_board_mode()
                        };
                    }
                }
            }
            Done::Ghost { hash, text } => {
                let t = self.trials.as_mut().unwrap();
                if waiting == Some(Wait::Ghost) && t.ghost_asked == Some(hash) {
                    t.wait = None;
                    t.ghost = Some((hash, text));
                    if dialog {
                        self.mode = self.icon_menu(MenuKind::TrialCars);
                    }
                }
            }
            Done::Attempt { trial, token } => {
                // The feed goes with the attempt that starts now, or is dropped (the stream then ends).
                let feed = self.trials.as_mut().and_then(|t| t.feed.take());
                let asked = self.trials.as_ref().and_then(|t| t.asked.clone());
                let (Some((t, car)), Wait::Attempt, true) = (asked, waiting.unwrap_or(Wait::List), dialog) else {
                    return;
                };
                if t.id != trial {
                    return;
                }
                self.trials.as_mut().unwrap().wait = None;
                let seed = self.trials.as_ref().and_then(|t| t.seed).unwrap_or_else(|| {
                    let n = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(1, |d| d.as_nanos() as u64);
                    n ^ u64::from_le_bytes(token[..8].try_into().unwrap())
                });
                let attempt = Attempt { trial: t.clone(), token, car: car.clone(), seed };
                if let Err(e) = self.trials_begin(attempt, feed) {
                    log::warn!("time trial: {e:#}");
                    let back = self.icon_menu(MenuKind::TrialCars);
                    self.mode = self.trial_dialog(&format!("The trial could not start: {e}"), back);
                }
            }
            Done::Abandoned => {}
            Done::Verdict { state, unwitnessed, .. } => {
                let t = self.trials.as_mut().unwrap();
                t.submitting = false;
                t.board = None;
                t.verdict = Some(match state {
                    RunState::Verified { ms, mark } => {
                        let how = match (mark, unwitnessed) {
                            (Mark::Witnessed, _) => {
                                "witnessed and verified: your inputs reached the server live, in time, and it re-drove them to the \
                                 same run"
                                    .to_string()
                            }
                            (Mark::Verified, None) => {
                                "verified: the server re-drove your inputs and got the same run".to_string()
                            }
                            (Mark::Verified, Some(why)) => format!(
                                "verified: the server re-drove your inputs and got the same run. Not witnessed: {why}"
                            ),
                        };
                        format!("Your time {} is on the board, {how}.", fmt_ms(ms))
                    }
                    RunState::Refused { note } => format!("The server did not accept this run: {note}."),
                    RunState::Unknown => "The server does not know this run.".into(),
                    RunState::Queued => "The server is still checking this run; look at the board later.".into(),
                });
            }
            Done::Failed { job, why } => {
                let t = self.trials.as_mut().unwrap();
                t.wait = None;
                if job == "submit" {
                    t.submitting = false;
                    t.verdict = Some(format!("Your run could not be sent: {why}"));
                } else if dialog {
                    let back = self.icon_menu(if matches!(job, "list" | "offer") { self.trials_home() } else { self.trial_board_back() });
                    self.mode = self.trial_dialog(&why, back);
                }
            }
        }
    }

    /// Starts the race `a` asks for, with its recording and the chosen ghost.
    fn trials_begin(&mut self, a: Attempt, feed: Option<std::sync::mpsc::Sender<ob_net::verified::Feed>>) -> Result<()> {
        // Started from the Online Main Menu (game mode 8) the attempt is set up as Quick Race's is (the main menu's mode
        // 2), so the run is the one the server re-simulates.
        if self.trials.as_ref().is_some_and(|t| t.entry != Entry::QuickRace) {
            self.race_flow.game_mode = 2;
        }
        self.start_trial(&a)?;
        let dir = ob_core::platform::dirs::app().join("trials");
        std::fs::create_dir_all(&dir).context("the trials folder")?;
        let path = dir.join(format!("attempt-{}.obrun", hex8(&a.token)));
        self.start_trial_recording(&a, &path)?;
        // Each input line the recording writes goes to the live stream too (a send that never waits).
        if let (Some(f), Some(rec)) = (feed.clone(), self.recorder.as_mut()) {
            rec.out.input_tap = Some(Box::new(move |l: &str| {
                let _ = f.send(ob_net::verified::Feed::Line(l.to_string()));
            }));
        }
        self.ghost = None;
        let ghost = self.trials.as_ref().and_then(|t| t.ghost.clone());
        if let Some((_, bytes)) = ghost {
            match std::str::from_utf8(&bytes).map_err(|e| anyhow::anyhow!("{e}")).and_then(|text| {
                crate::enh::ghost::GhostCar::from_text(
                    &self.game_data.root,
                    text,
                    Some(&a.trial.route),
                    Some(a.trial.track),
                )
            }) {
                Ok(g) => self.ghost = Some(g),
                Err(e) => log::warn!("time trial: the ghost cannot be shown: {e:#}"),
            }
        }
        let t = self.trials.as_mut().unwrap();
        t.last = Some((a.trial.clone(), a.car.clone()));
        t.run = Some(Run { attempt: a, path, feed });
        Ok(())
    }

    /// Whether the player has left the trial's screens for the rest of the game.
    fn trial_left(&self) -> bool {
        match &self.mode {
            Mode::Explore => true,
            Mode::Menu(Menu::Icons(_, k)) => matches!(
                k,
                MenuKind::Main
                    | MenuKind::QrMode
                    | MenuKind::Career
                    | MenuKind::Options
                    | MenuKind::Profile
                    | MenuKind::SavedRaces
                    | MenuKind::OnlineMain
                    | MenuKind::Trials
                    | MenuKind::RankTrials
                    | MenuKind::TrialActions
                    | MenuKind::TrialCars
            ),
            Mode::Menu(Menu::TrialBoard(_)) => true,
            _ => false,
        }
    }

    fn trials_run_state(&mut self) {
        let Some(t) = self.trials.as_ref() else { return };
        if t.run.is_some() && self.recorder.is_none() {
            // The recording ended: at the finish its last line says so.
            let run = self.trials.as_mut().unwrap().run.take().unwrap();
            let bytes = std::fs::read(&run.path).unwrap_or_default();
            let _ = std::fs::remove_file(&run.path);
            let finished =
                bytes.trim_ascii_end().rsplit(|&b| b == b'\n').next().is_some_and(|l| l.starts_with(b"END finish"));
            if finished {
                let t = self.trials.as_mut().unwrap();
                t.submitting = true;
                // The witnessed attempt's job submits it; without one (or with the job gone), a job of its own.
                let bytes = match run.feed {
                    Some(f) => f.send(ob_net::verified::Feed::Finish(bytes)).err().map(|e| match e.0 {
                        ob_net::verified::Feed::Finish(b) => b,
                        ob_net::verified::Feed::Line(_) => Vec::new(),
                    }),
                    None => Some(bytes),
                };
                if let Some(bytes) = bytes {
                    t.send(Job::Submit(bytes));
                }
            }
        }
        // Left the trial (Quit to the menus): the rules, the ghost and the attempt go.
        let t = self.trials.as_ref().unwrap();
        if (t.run.is_some() || t.last.is_some()) && self.trial_left() {
            self.trials_end_recording();
            self.trials.as_mut().unwrap().last = None;
            self.session_rules = ob_world::SessionRules::OFF;
            self.ghost = None;
            // A trial of the Online Main Menu's server ends there, not at the main menu (its state stayed).
            if self.trials.as_ref().is_some_and(|t| t.entry != Entry::QuickRace)
                && self.fe.online_main.is_some()
                && matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main)))
            {
                self.race_flow.game_mode = 8;
                self.mode = self.icon_menu(MenuKind::OnlineMain);
            }
        }
    }

    fn trials_show_verdict(&mut self) {
        let Some(text) = self.trials.as_ref().and_then(|t| t.verdict.clone()) else { return };
        if !matches!(self.mode, Mode::Menu(_)) || self.in_wait_dialog() {
            return;
        }
        self.trials.as_mut().unwrap().verdict = None;
        let old = std::mem::replace(&mut self.mode, Mode::Explore);
        self.mode = self.trial_dialog(&text, old);
    }
}

/// A board row's cells: the place and name (`(you)` for the player's own), the time and how it was checked.
pub fn board_cells(r: &ob_net_proto::verified::BoardRow, me: &[u8; 8]) -> screens::BoardText {
    let mark = match r.mark {
        Mark::Verified => "verified",
        Mark::Witnessed => "witnessed",
    };
    let you = if r.key == *me { " (you)" } else { "" };
    screens::BoardText { place: r.place.to_string(), name: format!("{}{you}", r.name), checked: mark.into(), time: fmt_ms(r.ms) }
}

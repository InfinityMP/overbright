//! The privacy notice (#735): shown once, in the game's own dialog, the first time verified play is about to talk to a
//! server (the player opened Time Trials with Online and verified play on). It says what is sent, what a server keeps
//! and how to have it deleted. Nothing here runs without a server listed (`Game::trials` is None then), and nothing is
//! read from the disk before the player opens Time Trials. Accepting writes a small file beside the keys' folder; the
//! notice is versioned, so a later text that changes what is sent shows again.
use super::Trials;
use crate::*;
use std::path::{Path, PathBuf};

/// The notice's version: the file's name carries it. Bump it when the text's meaning changes (what is sent or kept).
/// 2: a trial's controls are sent live while it is driven (witnessed runs, #732).
pub(crate) const NOTICE_VERSION: u32 = 2;

/// What the first dialog and the second say. Plain words, short lines (the dialog shows about six).
pub(crate) const SENT: &str = "Verified play sends the server your name, a key made on this PC for that server, the runs you submit and, while you drive a trial, its controls as you drive. It sends no e-mail, no account and no game files.";
pub(crate) const KEPT: &str = "The server keeps your key, name and runs; its operator can also see your address while you connect. Ask the operator to export or delete them, with the fingerprint of your key from the launcher's Online page.";

/// Where the player's yes is kept: a file beside the keys' folder, so the folder holds keys only.
pub(crate) fn seen_path(keys: &Path) -> PathBuf {
    keys.with_file_name(format!("online-notice-{NOTICE_VERSION}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// Not looked at yet this session.
    Unchecked,
    /// The player has agreed (now or earlier): nothing is shown.
    Agreed,
    /// The dialogs are up; the agreement is written when the player takes the last one's yes.
    Asking,
}

impl Trials {
    /// Whether the notice was agreed to on this PC before (reads one file, once).
    pub(crate) fn notice_agreed(&mut self) -> bool {
        if self.notice == Notice::Unchecked && seen_path(&self.cfg.keys).is_file() {
            self.notice = Notice::Agreed;
        }
        self.notice == Notice::Agreed
    }

    /// The player agreed: kept for next time (a disk that refuses only means the notice shows again next session).
    pub(crate) fn notice_agree(&mut self) {
        self.notice = Notice::Agreed;
        let p = seen_path(&self.cfg.keys);
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&p, format!("{NOTICE_VERSION}\n")) {
            log::warn!("verified play: the privacy notice's answer could not be kept ({}: {e})", p.display());
        }
    }
}

impl Game {
    /// The first dialog (what is sent). Continue shows the second, Not now goes back to the Quick Race strip.
    pub(crate) fn trials_notice(&mut self) {
        self.trials.as_mut().unwrap().notice = Notice::Asking;
        self.mode = self.notice_first();
    }

    pub(crate) fn notice_first(&self) -> Mode {
        self.notice_page(SENT, "Continue", "Not now", self.notice_second(), self.icon_menu(self.trials_home()))
    }

    /// The second dialog (what a server keeps): I agree asks the server, Not now goes back.
    pub(crate) fn notice_second(&self) -> Mode {
        self.notice_page(KEPT, "I agree", "Not now", self.trials_notice_accept_mode(), self.icon_menu(self.trials_home()))
    }

    pub(crate) fn notice_page(&self, text: &str, yes: &str, no: &str, on_yes: Mode, on_no: Mode) -> Mode {
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, text), text, &[yes, no], self.now());
        dialog_over(Mode::Menu(Menu::Dialog(d, vec![on_yes, on_no])), true, None)
    }

    /// What "I agree" shows: the wait for the list. `trials_after_tick` sees it come up (`notice == Asking`), writes the
    /// agreement and asks the server, so the answer and its side effects happen when the player took the button.
    fn trials_notice_accept_mode(&self) -> Mode {
        let back = self.icon_menu(self.trials_home());
        self.trial_wait(super::flow::WAIT_LIST, back)
    }

    /// Once per tick while the notice is up: the agreement was taken (the wait dialog is up), so keep it and ask; or the
    /// player left, so the notice starts over next time.
    pub(crate) fn trials_notice_tick(&mut self) {
        if self.trials.as_ref().is_none_or(|t| t.notice != Notice::Asking) {
            return;
        }
        match &self.mode {
            Mode::Menu(Menu::Dialog(d, _)) if d.text == SENT || d.text == KEPT => {}
            Mode::Menu(Menu::Dialog(d, _)) if d.text == super::flow::WAIT_LIST => {
                self.trials.as_mut().unwrap().notice_agree();
                self.trials_ask_list_sent();
            }
            _ => self.trials.as_mut().unwrap().notice = Notice::Unchecked,
        }
    }
}

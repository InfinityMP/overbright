//! Report (#761): the game's side of a chat report to the server's operator (`ClientMsg::ChatReport`, the server's side
//! is `ob_server::report`).
//!
//! - **Where.** The Game Room's player options (a **Report Player** row on another player's row), the Server Lobby's
//!   players page (Accept on another player's row) and the shared world's pause menu (**Report Player**, then the players
//!   of the instance, nearest first, in the strip the challenge list uses). Keyboard, pad and mouse reach each as they
//!   reach the screen's other rows.
//! - **Only when the server takes reports.** Each place offers Report only when the server's hello has the `REPORT`
//!   feature bit (its operator named a place for reports) and this game took it; never for the player's own row.
//! - **One question first.** The original's dialog (the leave question's look, Cancel focused) says exactly what is
//!   sent and to whom: the player's key and their last few chat lines, to the server's operator. Report sends the one
//!   message; Cancel, Back or a dialog closed any other way sends nothing.
//! - **Nothing comes back.** The server never answers a report (a refused one is dropped without a word); the game says
//!   "Report sent" in the chat's own note line once the message is on its way.
//! - **Online off** is native: no session, none of this reachable.
//!
//! **Inferred** (the original's online service had a "Feedback" row in the Host / Client Options panel, 0x6353F07E, for
//! its own servers; its flow is not traced): the whole Report flow, its rows and words.

use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{ChatKind, Dialog};

/// Which connection a report goes out on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReportVia {
    /// The session's (a game room or a world instance).
    Session,
    /// The Server Lobby's.
    Hub,
}

/// The Report question that is up: the player and the dialog's words (a later dialog with other words never sends it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportAsk {
    pub(crate) player: u32,
    pub(crate) via: ReportVia,
    pub(crate) text: String,
}

/// The question's words for `name`.
pub(crate) fn report_words(name: &str) -> String {
    tx::fill("report.ask", &[("name", name)])
}

impl Game {
    /// The session (a game room or a world instance) takes reports: the server offers `REPORT` and this game took it.
    pub(crate) fn report_on_session(&self) -> bool {
        self.online_play.net.as_ref().is_some_and(|n| n.reports_on())
    }

    /// The pause menu offers Report Player: a session that takes reports with somebody else in it.
    pub(crate) fn report_offered(&self) -> bool {
        self.report_on_session() && !self.report_candidates().is_empty()
    }

    /// The players the pause menu's Report Player lists: the room's or instance's others, nearest first (as Challenge).
    pub(crate) fn report_candidates(&self) -> Vec<u32> {
        let Some(n) = self.online_play.net.as_ref() else { return Vec::new() };
        let here = self.sim.drive.as_ref().map(|d| d.state.position);
        crate::online_challenge::nearest_first(&n.challengeable(), here, |id| {
            self.online.cars.get(&id).filter(|c| !c.hidden).map(|c| c.state.position)
        })
    }

    /// The strip of players to report, in the Quick Race mode screen's package as the challenge list.
    pub(crate) fn report_players_menu(&self) -> Mode {
        let ids = self.report_candidates();
        if ids.is_empty() || !self.report_on_session() {
            return self.icon_menu(MenuKind::ExplorePause);
        }
        let names: Vec<String> = match self.online_play.net.as_ref() {
            Some(n) => ids.iter().map(|&id| n.name_of(id)).collect(),
            None => Vec::new(),
        };
        let (options, extra) = screens::report_players_menu(&names);
        let title = tx::get("report.row").to_string();
        let mut m = IconMenu::new(MenuKind::ReportPlayers.package(), Some(&title), options, self.now());
        m.extra = extra;
        Mode::Menu(Menu::Icons(m, MenuKind::ReportPlayers))
    }

    /// The nth listed player of the pause menu's strip: the question, over the strip (Cancel goes back to it).
    pub(crate) fn online_report_pick(&mut self, i: usize) {
        let Some(&id) = self.report_candidates().get(i) else {
            self.mode = self.icon_menu(MenuKind::ExplorePause);
            return;
        };
        let name = self.online_play.net.as_ref().map(|n| n.name_of(id)).unwrap_or_default();
        let back = self.report_players_menu();
        self.online_report_ask(id, &name, ReportVia::Session, back);
    }

    /// The Report question for `player` (`name`) over `back`, which both answers return to. Report (the first button)
    /// sends; Cancel is focused, and it and Back send nothing.
    pub(crate) fn online_report_ask(&mut self, player: u32, name: &str, via: ReportVia, back: Mode) {
        let name = if name.trim().is_empty() { tx::get("report.someone").to_string() } else { name.trim().to_string() };
        let text = report_words(&name);
        let mut d = Dialog::new(
            screens::dialog_package(&self.game_data.assets, &text),
            &text,
            &[tx::get("report.send"), tx::get("report.cancel")],
            self.now(),
        );
        d.selected = 1;
        self.online_play.report_ask = Some(ReportAsk { player, via, text });
        self.mode = crate::menus::dialogs::dialog_over(Mode::Menu(Menu::Dialog(d, vec![back])), true, None);
    }

    /// A dialog was answered (`button`, its words `text`): the Report question's Report sends the report, once. Any other
    /// answer, or another dialog, sends nothing and forgets the question.
    pub(crate) fn online_report_answered(&mut self, text: &str, button: usize) {
        let Some(ask) = self.online_play.report_ask.take() else { return };
        if ask.text != text || button != 0 {
            return;
        }
        let sent = match ask.via {
            ReportVia::Session => self.online_play.net.as_ref().is_some_and(|n| n.report(ask.player)),
            ReportVia::Hub => self.online_play.hub.as_ref().is_some_and(|h| h.report(ask.player)),
        };
        if sent {
            self.lan_room_chat_line(ChatKind::Note, "", tx::get("report.sent"));
            if !self.chat_screen() {
                self.online_play.note(tx::get("report.sent"));
            }
        }
    }
}

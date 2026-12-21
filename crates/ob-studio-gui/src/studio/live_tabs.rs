//! The Live page's Players, Cases and Audit tabs and what their rows do (part B of #1079): the rows and chips of each
//! tab, the action panel opened under a row, and the requests an action makes. The page's own state is
//! [`super::live::State`]; the panel's logic is [`super::live_panel`]; the words are in `words.rs`.
//!
//! Every action is a request on the session's channel: the window never waits. The answer is read each frame
//! ([`State::poll_pending`]): a refusal comes as the server's own words ([`ob_admin::Error::words`]), a success as a
//! line of **Just done** with an Undo chip that counts down while the undo window is open.

use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};

use ob_admin::Error;
use ob_admin::client::CaseDetail;
use ob_look::lamp::Mark;
use ob_net_proto::admin::{AdminDown, AdminUp, AuditRow, Category, FOREVER, PlayerRow, Reason, Role, Target};

use super::lists::{Cell, Item, Line};
use super::live::{Act, Applied, Id, Pending, State, Tab};
use super::live_panel::{Kind, Panel, Who, category_name, scope_name};
use super::words;

/// What a player's chip does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PAct {
    Kick,
    Mute,
    Unmute,
    Ban,
    Case,
}

/// What an open case's chip does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CAct {
    Kick,
    Mute,
    Ban,
    Note,
    Close,
}

fn peek(rx: &Receiver<Result<AdminDown, Error>>) -> Option<Result<AdminDown, Error>> {
    match rx.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(Error::Closed)),
    }
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

impl State {
    // --- who may do what -------------------------------------------------------------------------------------------

    pub(super) fn role(&self) -> Option<Role> {
        self.snap.as_ref().and_then(|s| s.welcome.as_ref()).map(|w| w.role)
    }

    /// Moderators and the owner act; a watcher only looks.
    pub(super) fn can_act(&self) -> bool {
        matches!(self.role(), Some(Role::Moderate | Role::Owner))
    }

    fn is_owner(&self) -> bool {
        self.role() == Some(Role::Owner)
    }

    fn has_store(&self) -> bool {
        self.snap.as_ref().and_then(|s| s.health.as_ref()).is_some_and(|h| h.store.is_some())
    }

    fn undo_secs(&self) -> u32 {
        self.snap.as_ref().and_then(|s| s.welcome.as_ref()).map_or(600, |w| w.undo_secs)
    }

    /// Which Find text the tab uses.
    pub(super) fn tab_find(&self) -> usize {
        match self.tab_now() {
            Tab::Overview | Tab::Players => 0,
            Tab::Cases => 1,
            Tab::Audit => 2,
        }
    }

    /// The tab row's last chip is the Find field when the page is wide (below that Find has a row of its own).
    pub fn field_chip(&self, id: Id) -> Option<usize> {
        (id == Id::Tab && self.wide && self.tab_now() != Tab::Overview).then_some(Tab::ALL.len())
    }

    fn find_text(&self) -> &str {
        self.find[self.tab_find()].trim()
    }

    fn find_row(&self) -> Item {
        let t = self.find[self.tab_find()].clone();
        let hint = if self.tab_now() == Tab::Audit { words::LIVE_FIND_AUDIT_HINT } else { words::LIVE_FIND_HINT };
        Item::Row {
            line: Some(Line::Live(Id::Find)),
            mark: Mark::Info,
            name: words::t(words::FIND).into(),
            value: if t.is_empty() { words::t(hint).into() } else { t },
            tag: None,
        }
    }

    // --- the lists ---------------------------------------------------------------------------------------------------

    fn players(&self) -> Vec<&PlayerRow> {
        let Some(s) = &self.snap else { return vec![] };
        let f = self.find[0].trim();
        s.players
            .iter()
            .filter(|p| f.is_empty() || contains_ci(&p.name, f) || p.fp.as_deref().is_some_and(|fp| contains_ci(fp, f)))
            .collect()
    }

    fn muted(&self, p: &PlayerRow) -> bool {
        p.muted_until.is_some_and(|u| u == FOREVER || u > self.now_ms())
    }

    fn player_acts(&self, p: &PlayerRow) -> Vec<PAct> {
        let mut v = vec![];
        if self.can_act() {
            v.push(PAct::Kick);
            v.push(if self.muted(p) { PAct::Unmute } else { PAct::Mute });
            if p.key.is_some() {
                v.push(PAct::Ban);
            }
        }
        if p.key.is_some() {
            v.push(PAct::Case);
        }
        v
    }

    fn who_of(p: &PlayerRow) -> Who {
        Who {
            target: p.key.map_or(Target::Conn { conn: p.conn, since_ms: p.since_ms }, Target::Key),
            name: p.name.clone(),
            fp: p.fp.clone().unwrap_or_default(),
        }
    }

    fn cases(&self) -> Vec<&ob_net_proto::admin::CaseRow> {
        let Some(s) = &self.snap else { return vec![] };
        let f = self.find[1].trim();
        s.cases.iter().filter(|c| f.is_empty() || contains_ci(&c.last_name, f) || contains_ci(&c.fp, f)).collect()
    }

    fn case_acts(&self) -> Vec<CAct> {
        let mut v = vec![];
        if self.can_act() {
            v.extend([CAct::Kick, CAct::Mute, CAct::Ban, CAct::Note]);
            if self.detail.as_ref().is_some_and(|d| d.row.state == ob_net_proto::admin::CaseState::Open) {
                v.push(CAct::Close);
            }
        }
        v
    }

    /// The audit lines the Audit tab shows (indexes into the snapshot's newest lines), by the Find text.
    fn audit_rows(&self) -> Vec<usize> {
        let Some(s) = &self.snap else { return vec![] };
        let f = self.find[2].trim();
        (0..s.recent.len())
            .filter(|i| {
                let r = &s.recent[*i];
                f.is_empty()
                    || contains_ci(&Self::who(r), f)
                    || contains_ci(&Self::actor_words(&r.actor), f)
                    || contains_ci(r.act.word(), f)
            })
            .collect()
    }

    fn visible_done(&self) -> Vec<usize> {
        let now = self.now_ms();
        (0..self.done.len()).filter(|i| self.done[*i].until_ms > now).collect()
    }

    pub(super) fn done_left(&self, k: usize) -> Option<u64> {
        let i = *self.visible_done().get(k)?;
        Some(self.done[i].until_ms - self.now_ms())
    }

    // --- chips -------------------------------------------------------------------------------------------------------

    pub(super) fn tab_chips(&self, id: Id) -> Vec<&'static str> {
        vec![""; self.tab_chip_labels(id).len()]
    }

    pub(super) fn tab_chip_labels(&self, id: Id) -> Vec<String> {
        let t = words::t;
        match id {
            Id::Done(k) => self.done_left(k).map(words::live_undo_chip).into_iter().collect(),
            Id::Player(i) => match self.players().get(i) {
                Some(p) => self
                    .player_acts(p)
                    .into_iter()
                    .map(|a| {
                        t(match a {
                            PAct::Kick => words::LIVE_KICK,
                            PAct::Mute => words::LIVE_MUTE,
                            PAct::Unmute => words::LIVE_UNMUTE,
                            PAct::Ban => words::LIVE_BAN,
                            PAct::Case => words::LIVE_CASE,
                        })
                        .to_string()
                    })
                    .collect(),
                None => vec![],
            },
            Id::PanelWhy => Category::ALL.iter().map(|c| category_name(*c).to_string()).collect(),
            Id::PanelFor => match (&self.panel, self.role()) {
                (Some(p), Some(r)) => Panel::durations(p.kind, r).into_iter().map(Panel::duration_chip).collect(),
                _ => vec![],
            },
            Id::PanelWhere => match &self.panel {
                Some(p) => {
                    Panel::scopes(p.kind, self.has_store()).into_iter().map(|s| scope_name(s).to_string()).collect()
                }
                None => vec![],
            },
            Id::PanelGo => vec![t(words::APPLY).to_string(), t(words::CANCEL).to_string()],
            Id::CaseAct => self
                .case_acts()
                .into_iter()
                .map(|a| {
                    t(match a {
                        CAct::Kick => words::LIVE_KICK,
                        CAct::Mute => words::LIVE_MUTE,
                        CAct::Ban => words::LIVE_BAN,
                        CAct::Note => words::LIVE_ADD_NOTE,
                        CAct::Close => words::LIVE_CLOSE_CASE,
                    })
                    .to_string()
                })
                .collect(),
            Id::Chain if self.is_owner() => vec![t(words::LIVE_AUDIT_CHECK).to_string()],
            _ => vec![],
        }
    }

    /// Apply looks unavailable while the reason is short.
    pub fn chip_off(&self, id: Id, k: usize) -> bool {
        id == Id::PanelGo && k == 0 && self.panel.as_ref().is_some_and(|p| p.reason_checked().is_err())
    }

    /// The chip of the row's own action that opened the panel, when this row is the panel's.
    pub(super) fn panel_kind_chip(&self, id: Id) -> Option<usize> {
        let p = self.panel.as_ref()?;
        match id {
            Id::Player(i) => {
                let r = self.players().get(i).copied()?;
                if Self::who_of(r).target != p.who.target {
                    return None;
                }
            }
            Id::CaseAct if p.case.is_some() => {}
            _ => return None,
        }
        self.chip_labels(id).iter().position(|n| n == p.kind.name())
    }

    pub(super) fn panel_choice(&self, id: Id) -> usize {
        let Some(p) = &self.panel else { return 0 };
        match id {
            Id::PanelWhy => p.category,
            Id::PanelFor => p.dur,
            Id::PanelWhere => p.scope,
            _ => 0,
        }
    }

    // --- the rows ----------------------------------------------------------------------------------------------------

    /// The ids and the items of a tab other than the Overview (below the header and the tab chips).
    pub(super) fn tab_body(&self, tab: Tab) -> (Vec<Id>, Vec<Item>) {
        match tab {
            Tab::Overview => (vec![], vec![]),
            Tab::Players => self.players_body(),
            Tab::Cases => self.cases_body(),
            Tab::Audit => self.audit_body(),
        }
    }

    fn players_body(&self) -> (Vec<Id>, Vec<Item>) {
        let (mut ids, mut items) = (vec![], vec![]);
        if !self.wide {
            ids.push(Id::Find);
            items.push(self.find_row());
        }
        // What was just done: the undo chip is where the player's row used to be.
        let vis = self.visible_done();
        if !vis.is_empty() {
            items.push(Item::Head(words::t(words::LIVE_JUST_DONE).into()));
        }
        for (k, i) in vis.iter().enumerate() {
            let d = &self.done[*i];
            ids.push(Id::Done(k));
            items.push(Item::Row {
                line: Some(Line::Live(Id::Done(k))),
                mark: Mark::Warn,
                name: d.result.clone(),
                value: d.who.clone(),
                tag: None,
            });
            items.push(Item::Chips(Line::Live(Id::Done(k))));
        }
        let players = self.players();
        if players.is_empty() {
            let none = if self.find[0].trim().is_empty() { words::LIVE_NO_PLAYERS } else { words::LIVE_NO_MATCH };
            items.push(Item::Text { text: words::t(none).into(), dim: true, mark: None });
        } else {
            items.push(Item::Cells { line: None, mark: Mark::Info, head: true, cells: Self::heads() });
        }
        let panel_at =
            self.panel.as_ref().and_then(|p| players.iter().position(|r| Self::who_of(r).target == p.who.target));
        // A panel whose player has left stays where it was opened: above the list.
        if self.panel.is_some() && panel_at.is_none() {
            let (pi, pit) = self.panel_body();
            ids.extend(pi);
            items.extend(pit);
        }
        for (i, p) in players.iter().enumerate() {
            ids.push(Id::Player(i));
            let muted = self.muted(p);
            items.push(Item::Cells {
                line: Some(Line::Live(Id::Player(i))),
                mark: if p.strikes > 0 { Mark::Warn } else { Mark::Info },
                head: false,
                cells: Self::cells(p, muted),
            });
            if self.at == Some(Id::Player(i)) || panel_at == Some(i) {
                items.push(Item::Chips(Line::Live(Id::Player(i))));
            }
            if panel_at == Some(i) {
                let (pi, pit) = self.panel_body();
                ids.extend(pi);
                items.extend(pit);
            }
        }
        (ids, items)
    }

    fn heads() -> Vec<Cell> {
        let t = words::t;
        let h =
            |text: &str, w: f32, drop: u8, flex: bool| Cell { text: text.to_uppercase(), w, drop, lamp: None, flex };
        vec![
            h(t(words::NAME), 140.0, 0, true),
            h(t(words::KEYS_KEY), 170.0, 0, true),
            h(t(words::LIVE_WHERE), 112.0, 0, false),
            h(t(words::LIVE_COL_DOING), 100.0, 3, false),
            h(t(words::LIVE_COL_PING), 62.0, 2, false),
            h(t(words::LIVE_COL_FLAGS), 62.0, 1, false),
            h(t(words::LIVE_SCOPE_CHAT), 52.0, 0, false),
        ]
    }

    fn cells(p: &PlayerRow, muted: bool) -> Vec<Cell> {
        let t = words::t;
        let c = |text: String, w: f32, drop: u8, flex: bool| Cell { text, w, drop, lamp: None, flex };
        vec![
            c(p.name.clone(), 140.0, 0, true),
            c(p.fp.clone().unwrap_or_else(|| words::live_no_key().to_string()), 170.0, 0, true),
            c(p.session.map(|s| words::live_session_name(&s, "")).unwrap_or_default(), 112.0, 0, false),
            c(words::live_activity(p.activity).to_string(), 100.0, 3, false),
            c(words::live_ping(p.rtt_ms), 62.0, 2, false),
            c(words::live_flags(p.flags, p.strikes), 62.0, 1, false),
            Cell {
                text: String::new(),
                w: 52.0,
                drop: 0,
                lamp: Some(if muted { Mark::Warn } else { Mark::Ok }),
                flex: false,
            },
        ]
    }

    fn panel_body(&self) -> (Vec<Id>, Vec<Item>) {
        let t = words::t;
        let (mut ids, mut items) = (vec![], vec![]);
        let (Some(p), Some(role)) = (&self.panel, self.role()) else { return (ids, items) };
        items.push(Item::Row {
            line: None,
            mark: Mark::Warn,
            name: p.kind.name().to_string(),
            value: p.who.words(),
            tag: None,
        });
        ids.push(Id::PanelWhy);
        items.push(Item::Pick { line: Line::Live(Id::PanelWhy), label: t(words::LIVE_WHY).into() });
        ids.push(Id::PanelReason);
        items.push(Item::Row {
            line: Some(Line::Live(Id::PanelReason)),
            mark: Mark::Info,
            name: t(words::LIVE_REASON).into(),
            value: if p.reason.is_empty() { t(words::LIVE_REASON_HINT).into() } else { p.reason.clone() },
            tag: None,
        });
        if !Panel::durations(p.kind, role).is_empty() {
            ids.push(Id::PanelFor);
            items.push(Item::Pick { line: Line::Live(Id::PanelFor), label: t(words::LIVE_FOR).into() });
        }
        if !Panel::scopes(p.kind, self.has_store()).is_empty() {
            ids.push(Id::PanelWhere);
            items.push(Item::Pick { line: Line::Live(Id::PanelWhere), label: t(words::LIVE_WHERE).into() });
        }
        ids.push(Id::PanelGo);
        items.push(Item::Pick { line: Line::Live(Id::PanelGo), label: String::new() });
        match p.reason_checked() {
            Ok(_) => items.push(Item::Text { text: words::live_panel_effect(self.undo_secs()), dim: true, mark: None }),
            Err(why) => items.push(Item::Text { text: t(why).into(), dim: false, mark: Some(Mark::Warn) }),
        }
        (ids, items)
    }

    fn cases_body(&self) -> (Vec<Id>, Vec<Item>) {
        let (mut ids, mut items) = (vec![], vec![]);
        if !self.wide {
            ids.push(Id::Find);
            items.push(self.find_row());
        }
        let cases = self.cases();
        if cases.is_empty() {
            let none = if self.find[1].trim().is_empty() { words::LIVE_NO_CASES } else { words::LIVE_NO_MATCH_CASES };
            items.push(Item::Text { text: words::t(none).into(), dim: true, mark: None });
        }
        let now = self.now_ms();
        for (i, c) in cases.iter().enumerate() {
            let open = c.state == ob_net_proto::admin::CaseState::Open;
            let name = if c.last_name.is_empty() { c.fp.clone() } else { c.last_name.clone() };
            ids.push(Id::Case(i));
            items.push(Item::Row {
                line: Some(Line::Live(Id::Case(i))),
                mark: if open { Mark::Warn } else { Mark::Info },
                name,
                value: words::live_case_value(&c.fp, c.reports, c.actions, &words::live_clock(c.updated_ms, now)),
                tag: Some(words::t(if open { words::OPEN } else { words::LIVE_CASE_CLOSED }).into()),
            });
            if self.open_case == Some(c.case) {
                let (ci, cit) = self.case_open_body(c);
                ids.extend(ci);
                items.extend(cit);
            }
        }
        (ids, items)
    }

    fn case_open_body(&self, c: &ob_net_proto::admin::CaseRow) -> (Vec<Id>, Vec<Item>) {
        let t = words::t;
        let (mut ids, mut items) = (vec![], vec![]);
        let now = self.now_ms();
        match self.detail.as_ref().filter(|d| d.row.case == c.case) {
            None => {
                items.push(Item::Text { text: t(words::LIVE_CASE_LOADING).into(), dim: true, mark: Some(Mark::Busy) })
            }
            Some(d) => {
                items.push(Item::Head(t(words::LIVE_CASE_REPORTS).into()));
                if d.reports.is_empty() {
                    items.push(Item::Text { text: t(words::LIVE_CASE_NO_REPORTS).into(), dim: true, mark: None });
                }
                let mut shown = 0;
                for r in &d.reports {
                    for l in &r.lines {
                        if shown >= 8 {
                            break;
                        }
                        shown += 1;
                        items.push(Item::Text {
                            text: words::live_report_line(&words::live_clock(r.time_ms, now), l.secs_before, &l.text),
                            dim: true,
                            mark: None,
                        });
                    }
                }
                items.push(Item::Head(t(words::LIVE_CASE_HISTORY).into()));
                if d.history.is_empty() {
                    items.push(Item::Text { text: t(words::LIVE_CASE_NO_HISTORY).into(), dim: true, mark: None });
                }
                for r in d.history.iter().take(10) {
                    items.push(Item::Text {
                        text: self.history_line(r, now),
                        dim: false,
                        mark: Some(Self::act_mark(r.act)),
                    });
                }
            }
        }
        if self.can_act() {
            ids.push(Id::CaseNote);
            items.push(Item::Row {
                line: Some(Line::Live(Id::CaseNote)),
                mark: Mark::Info,
                name: t(words::LIVE_NOTE).into(),
                value: if self.note_text.is_empty() { t(words::LIVE_NOTE_HINT).into() } else { self.note_text.clone() },
                tag: None,
            });
            ids.push(Id::CaseAct);
            items.push(Item::Chips(Line::Live(Id::CaseAct)));
        }
        if self.panel.as_ref().is_some_and(|p| p.case == Some(c.case)) {
            let (pi, pit) = self.panel_body();
            ids.extend(pi);
            items.extend(pit);
        }
        (ids, items)
    }

    fn history_line(&self, r: &AuditRow, now: u64) -> String {
        let what = words::live_act(r.act.word(), r.for_secs);
        let why = match (&r.note, &r.reason) {
            (Some(n), _) => n.clone(),
            (None, Some(x)) => format!("{}: {}", x.category.word(), x.text),
            (None, None) => String::new(),
        };
        let by = Self::actor_words(&r.actor);
        let head = format!("{} {what}", words::live_clock(r.time_ms, now));
        if why.is_empty() { format!("{head} · by {by}") } else { format!("{head} · {why} · by {by}") }
    }

    fn audit_body(&self) -> (Vec<Id>, Vec<Item>) {
        let (mut ids, mut items) = (vec![], vec![]);
        if !self.wide {
            ids.push(Id::Find);
            items.push(self.find_row());
        }
        let Some(s) = &self.snap else { return (ids, items) };
        let chain = self.check.clone().or_else(|| s.audit_checked.clone());
        let now = self.now_ms();
        let (mark, value) = match &chain {
            None => (Mark::Info, words::t(words::LIVE_AUDIT_NOT_CHECKED).to_string()),
            Some(c) => match c.broken_at {
                None => (Mark::Ok, words::live_chain_ok(c.checked_to, &words::live_clock(c.when_ms, now))),
                Some(at) => (Mark::Error, words::live_chain_broken(at, c.checked_to)),
            },
        };
        ids.push(Id::Chain);
        items.push(Item::Row {
            line: Some(Line::Live(Id::Chain)),
            mark,
            name: words::t(words::LIVE_AUDIT_CHAIN).into(),
            value,
            tag: None,
        });
        if self.is_owner() {
            items.push(Item::Chips(Line::Live(Id::Chain)));
        } else {
            items.push(Item::Text { text: words::t(words::LIVE_AUDIT_OWNER_ONLY).into(), dim: true, mark: None });
        }
        let rows = self.audit_rows();
        if rows.is_empty() {
            items.push(Item::Text { text: words::t(words::LIVE_NO_LINES).into(), dim: true, mark: None });
        }
        for i in rows {
            let (aid, ait) = self.action_items(i, &s.recent[i], now);
            ids.push(aid);
            items.extend(ait);
        }
        (ids, items)
    }

    /// An audit line as the Overview and the Audit tab show it: a row, and the Undo chip while its window is open.
    pub(super) fn action_items(&self, i: usize, r: &AuditRow, now: u64) -> (Id, Vec<Item>) {
        let name = format!("{} {}", words::live_clock(r.time_ms, now), words::live_act(r.act.word(), r.for_secs));
        let why = r.reason.as_ref().map(|x| (x.category.word(), x.text.as_str()));
        let mut v = vec![Item::Row {
            line: Some(Line::Live(Id::Action(i))),
            mark: Self::act_mark(r.act),
            name,
            value: words::live_action_value(&Self::who(r), why, &Self::actor_words(&r.actor), r.undone_by.is_some()),
            tag: None,
        }];
        if self.undo_left(i).is_some() {
            v.push(Item::Chips(Line::Live(Id::Action(i))));
        }
        (Id::Action(i), v)
    }

    // --- taking a row ------------------------------------------------------------------------------------------------

    pub(super) fn activate_tab(&mut self, id: Id, chip: usize) -> Act {
        match id {
            Id::Find => Act::Text(self.find[self.tab_find()].clone()),
            Id::Done(k) => {
                let Some(i) = self.visible_done().get(k).copied() else { return Act::Note(None) };
                let (action, who) = (self.done[i].action, self.done[i].who.clone());
                Act::Note(self.send_undo(action, who))
            }
            Id::Player(i) => {
                let acts = self.players().get(i).map(|p| (self.player_acts(p), Self::who_of(p), p.key));
                let Some((acts, who, key)) = acts else { return Act::Note(None) };
                match acts.get(chip) {
                    Some(PAct::Kick) => self.open_panel(Kind::Kick, who, None),
                    Some(PAct::Mute) => self.open_panel(Kind::Mute, who, None),
                    Some(PAct::Unmute) => self.open_panel(Kind::Unmute, who, None),
                    Some(PAct::Ban) => self.open_panel(Kind::Ban, who, None),
                    Some(PAct::Case) => return Act::Note(self.go_case(key)),
                    None => {}
                }
                Act::Note(None)
            }
            Id::PanelWhy => {
                if let Some(p) = &mut self.panel {
                    p.set_category(chip);
                }
                Act::Note(None)
            }
            Id::PanelFor => {
                if let Some(p) = &mut self.panel {
                    p.dur = chip;
                }
                Act::Note(None)
            }
            Id::PanelWhere => {
                if let Some(p) = &mut self.panel {
                    p.scope = chip;
                }
                Act::Note(None)
            }
            Id::PanelReason => Act::Text(self.panel.as_ref().map(|p| p.reason.clone()).unwrap_or_default()),
            Id::PanelGo if chip == 0 => Act::Note(self.apply()),
            Id::PanelGo => {
                self.close_panel();
                Act::Note(None)
            }
            Id::Case(i) => {
                let Some(case) = self.cases().get(i).map(|c| c.case) else { return Act::Note(None) };
                if self.open_case == Some(case) {
                    self.open_case = None;
                    self.panel = None;
                } else {
                    self.open_case = Some(case);
                    self.detail = None;
                    self.refresh_detail();
                }
                Act::Note(None)
            }
            Id::CaseNote => Act::Text(self.note_text.clone()),
            Id::CaseAct => Act::Note(self.case_act(chip)),
            Id::Chain => Act::Note(self.verify()),
            _ => Act::Note(None),
        }
    }

    /// Keeps a typed text: the Find field of the tab, the panel's reason, a case's note.
    pub fn commit_text(&mut self, id: Id, text: &str) -> Option<(Mark, String)> {
        match id {
            Id::Find | Id::Tab => {
                let i = self.tab_find();
                self.find[i] = text.trim().to_string();
            }
            Id::PanelReason => {
                if let Some(p) = &mut self.panel {
                    p.set_reason(text);
                }
            }
            Id::CaseNote => self.note_text = text.trim().to_string(),
            _ => {}
        }
        None
    }

    fn case_act(&mut self, chip: usize) -> Option<(Mark, String)> {
        let acts = self.case_acts();
        let act = *acts.get(chip)?;
        let d = self.detail.clone()?;
        let who = Who { target: Target::Key(d.row.key), name: d.row.last_name.clone(), fp: d.row.fp.clone() };
        match act {
            CAct::Kick => self.open_panel(Kind::Kick, who, Some(d.row.case)),
            CAct::Mute => self.open_panel(Kind::Mute, who, Some(d.row.case)),
            CAct::Ban => self.open_panel(Kind::Ban, who, Some(d.row.case)),
            CAct::Note | CAct::Close => {
                let close = act == CAct::Close;
                let text = if self.note_text.trim().is_empty() && close {
                    words::t(words::LIVE_CASE_CLOSED_NOTE).to_string()
                } else {
                    self.note_text.trim().to_string()
                };
                if text.is_empty() {
                    return Some((Mark::Warn, words::t(words::LIVE_NOTE_NEEDED).into()));
                }
                let rx = match self.try_send(AdminUp::CaseNote { id: 0, case: d.row.case, text, close }) {
                    Ok(rx) => rx,
                    Err(n) => return Some(n),
                };
                let result =
                    words::t(if close { words::LIVE_CASE_CLOSED_DONE } else { words::LIVE_NOTE_ADDED }).to_string();
                self.pending.push(Pending::Act {
                    rx,
                    result,
                    who: who.words(),
                    case: Some(d.row.case),
                    undoable: false,
                });
                self.note_text.clear();
            }
        }
        None
    }

    /// The Case chip of a player's row: the Cases tab with that player's case open.
    fn go_case(&mut self, key: Option<[u8; 32]>) -> Option<(Mark, String)> {
        let Some(key) = key else { return Some((Mark::Info, words::t(words::LIVE_CASE_NEEDS_KEY).into())) };
        let found = self.snap.as_ref().and_then(|s| s.cases.iter().find(|c| c.key == key)).map(|c| c.case);
        let Some(case) = found else { return Some((Mark::Info, words::t(words::LIVE_CASE_NONE_YET).into())) };
        self.tab = Tab::ALL.iter().position(|t| *t == Tab::Cases).unwrap_or(2);
        self.find[1].clear();
        self.panel = None;
        self.open_case = Some(case);
        self.detail = None;
        self.refresh_detail();
        self.reset = true;
        None
    }

    // --- the panel ---------------------------------------------------------------------------------------------------

    fn open_panel(&mut self, kind: Kind, who: Who, case: Option<u32>) {
        self.panel = Some(Panel::new(kind, who, case));
        self.want = Some(Id::PanelWhy);
    }

    /// Ⓧ: the action panel of the focused row, on the chip chosen (a row that is not an action's takes Kick).
    pub fn open_panel_on(&mut self, id: Id, choice: usize) {
        if !self.can_act() {
            return;
        }
        match id {
            Id::Player(i) => {
                let Some(p) = self.players().get(i).copied() else { return };
                let acts = self.player_acts(p);
                let who = Self::who_of(p);
                let kind = match acts.get(choice).or(acts.first()) {
                    Some(PAct::Mute) => Kind::Mute,
                    Some(PAct::Unmute) => Kind::Unmute,
                    Some(PAct::Ban) => Kind::Ban,
                    _ => Kind::Kick,
                };
                self.open_panel(kind, who, None);
            }
            Id::Case(_) | Id::CaseAct | Id::CaseNote => {
                let Some(d) = self.detail.clone() else { return };
                let who = Who { target: Target::Key(d.row.key), name: d.row.last_name.clone(), fp: d.row.fp.clone() };
                let acts = self.case_acts();
                let kind = match acts.get(choice) {
                    Some(CAct::Mute) => Kind::Mute,
                    Some(CAct::Ban) => Kind::Ban,
                    _ => Kind::Kick,
                };
                self.open_panel(kind, who, Some(d.row.case));
            }
            _ => {}
        }
    }

    /// Closes the panel; the keys go back to the row it was opened on.
    pub(super) fn close_panel(&mut self) {
        let Some(p) = self.panel.take() else { return };
        self.want = if p.case.is_some() {
            Some(Id::CaseAct)
        } else {
            self.players().iter().position(|r| Self::who_of(r).target == p.who.target).map(Id::Player)
        };
    }

    /// Apply: asks the server; the answer comes in [`State::poll_pending`].
    fn apply(&mut self) -> Option<(Mark, String)> {
        let (p, role) = (self.panel.clone()?, self.role()?);
        if self.pending.iter().any(|x| matches!(x, Pending::Act { .. })) {
            return Some((Mark::Info, words::t(words::LIVE_SENDING).into()));
        }
        let up = match p.request(role, self.has_store()) {
            Ok(u) => u,
            Err(why) => return Some((Mark::Warn, words::t(why).into())),
        };
        let rx = match self.try_send(up) {
            Ok(rx) => rx,
            Err(n) => return Some(n),
        };
        let result = words::live_result(p.kind.act_word(), p.for_secs(role));
        // The panel stays until the server has answered: a refusal says why in its own words and the panel is still
        // there to change the duration or the reason.
        self.pending.push(Pending::Act { rx, result, who: p.who.words(), case: p.case, undoable: true });
        Some((Mark::Busy, words::t(words::LIVE_SENDING).into()))
    }

    // --- requests ----------------------------------------------------------------------------------------------------

    fn try_send(&self, up: AdminUp) -> Result<Receiver<Result<AdminDown, Error>>, (Mark, String)> {
        let Some(c) = self.current() else { return Err((Mark::Warn, words::t(words::LIVE_NOT_CONNECTED).into())) };
        if !c.live.answers_requests() {
            return Err((Mark::Info, words::t(words::LIVE_NO_REQUESTS).into()));
        }
        Ok(c.live.request(up))
    }

    fn undo_reason() -> Reason {
        Reason { category: Category::Other, text: words::t(words::LIVE_UNDO_REASON).to_string() }
    }

    fn send_undo(&mut self, action: u64, who: String) -> Option<(Mark, String)> {
        if !self.can_act() {
            return Some((Mark::Warn, words::t(words::LIVE_NOT_ALLOWED_WATCH).into()));
        }
        match self.try_send(AdminUp::Undo { id: 0, action, reason: Self::undo_reason() }) {
            Ok(rx) => {
                self.pending.push(Pending::UndoOf { rx, action, who });
                None
            }
            Err(n) => Some(n),
        }
    }

    /// Undo of line `i` of the audit lines (the Overview's and the Audit tab's chip).
    pub(super) fn undo_action(&mut self, i: usize) -> Option<(Mark, String)> {
        self.undo_left(i)?;
        let r = self.snap.as_ref()?.recent.get(i)?.clone();
        self.send_undo(r.seq, Self::who(&r))
    }

    /// Ⓨ: the newest action still inside its undo window.
    pub fn undo_newest(&mut self) -> Option<(Mark, String)> {
        let now = self.now_ms();
        if let Some(i) = self.done.iter().position(|d| d.until_ms > now) {
            let (a, w) = (self.done[i].action, self.done[i].who.clone());
            return self.send_undo(a, w);
        }
        let i = self
            .snap
            .as_ref()?
            .recent
            .iter()
            .position(|r| r.undone_by.is_none() && r.undo_until_ms.is_some_and(|u| u > now))?;
        self.undo_action(i)
    }

    /// The status bar's "last step to undo", while an action's window is open.
    pub fn undo_status(&self) -> Option<String> {
        if !self.can_act() {
            return None;
        }
        let now = self.now_ms();
        if let Some(d) = self.done.iter().find(|d| d.until_ms > now) {
            return Some(words::live_status_undo(&d.result, &d.who, d.until_ms - now));
        }
        let r = self
            .snap
            .as_ref()?
            .recent
            .iter()
            .find(|r| r.undone_by.is_none() && r.undo_until_ms.is_some_and(|u| u > now))?;
        Some(words::live_status_undo(
            &words::live_result(r.act.word(), r.for_secs),
            &Self::who(r),
            r.undo_until_ms? - now,
        ))
    }

    fn verify(&mut self) -> Option<(Mark, String)> {
        match self.try_send(AdminUp::AuditVerify { id: 0 }) {
            Ok(rx) => {
                self.pending.push(Pending::Verify { rx });
                Some((Mark::Busy, words::t(words::LIVE_AUDIT_CHECKING).into()))
            }
            Err(n) => Some(n),
        }
    }

    /// Reads the open case again when the server's list says it changed (or it was never read).
    pub(super) fn refresh_detail(&mut self) {
        let Some(case) = self.open_case else { return };
        let Some(row) = self.snap.as_ref().and_then(|s| s.cases.iter().find(|c| c.case == case)).cloned() else {
            return;
        };
        if self.current().is_some_and(|c| !c.live.answers_requests()) {
            self.detail = self.fixture_details.iter().find(|d| d.row.case == case).cloned();
            return;
        }
        let fresh = self.detail.as_ref().is_some_and(|d| d.row.case == case && d.row.updated_ms == row.updated_ms);
        let asked = self.pending.iter().any(|p| matches!(p, Pending::Detail { case: c, .. } if *c == case));
        if !fresh
            && !asked
            && let Ok(rx) = self.try_send(AdminUp::Case { id: 0, case })
        {
            self.pending.push(Pending::Detail { rx, case });
        }
    }

    /// Takes in the answers that came. True when something changed.
    pub(super) fn poll_pending(&mut self) -> bool {
        let mut changed = false;
        for p in std::mem::take(&mut self.pending) {
            let answer = match &p {
                Pending::Act { rx, .. }
                | Pending::UndoOf { rx, .. }
                | Pending::Detail { rx, .. }
                | Pending::Verify { rx } => peek(rx),
            };
            let Some(answer) = answer else {
                self.pending.push(p);
                continue;
            };
            changed = true;
            match (p, answer) {
                (
                    Pending::Act { result, who, case, undoable, .. },
                    Ok(AdminDown::Done { action, undo_until_ms, affected, .. }),
                ) => {
                    if undoable {
                        self.close_panel();
                        self.done.insert(
                            0,
                            Applied { action, result: result.clone(), who: who.clone(), until_ms: undo_until_ms },
                        );
                    }
                    self.said = Some((Mark::Ok, words::live_done_note(&result, &who, affected)));
                    if case.is_some() {
                        self.detail = self.detail.take().filter(|d| Some(d.row.case) != case);
                        self.refresh_detail();
                    }
                }
                (Pending::UndoOf { action, who, .. }, Ok(AdminDown::Done { .. })) => {
                    self.done.retain(|d| d.action != action);
                    self.said = Some((Mark::Ok, format!("{} {who}", words::t(words::LIVE_UNDONE_NOTE))));
                }
                (Pending::Detail { case, .. }, Ok(AdminDown::Case { row, reports, history, .. })) => {
                    if self.open_case == Some(case) {
                        self.detail = Some(CaseDetail { row, reports, history });
                    }
                }
                (Pending::Verify { .. }, Ok(AdminDown::AuditChecked { check, .. })) => {
                    self.said = Some((
                        if check.broken_at.is_some() { Mark::Error } else { Mark::Ok },
                        match check.broken_at {
                            Some(at) => words::live_chain_broken(at, check.checked_to),
                            None => {
                                words::live_chain_ok(check.checked_to, &words::live_clock(check.when_ms, self.now_ms()))
                            }
                        },
                    ));
                    self.check = Some(check);
                }
                (_, Err(e)) => self.said = Some((Mark::Error, e.words())),
                (_, Ok(other)) => self.said = Some((Mark::Error, Error::Protocol(format!("{other:?}")).words())),
            }
        }
        changed
    }

    // --- operator keys -----------------------------------------------------------------------------------------------

    /// Make an operator key: a new file in the key folder, and the line for the server's keys file on the clipboard.
    pub fn make_key(&mut self) -> Act {
        self.make_key_in(None)
    }

    /// The same in `dir` (the key folder; None: the default one).
    pub fn make_key_in(&mut self, dir: Option<&Path>) -> Act {
        match ob_admin::keys::make(None, dir, "studio") {
            Ok((key, file)) => {
                let line =
                    ob_admin::keys::keys_line(&key.public(), Role::Moderate.word(), words::t(words::LIVE_KEY_NOTE));
                self.last_key_file = Some(file.display().to_string());
                self.said = Some((
                    Mark::Ok,
                    format!(
                        "{} {} {line}",
                        words::live_key_made_at(&file.display().to_string()),
                        words::t(words::LIVE_KEY_PASTE)
                    ),
                ));
                Act::Copy(line)
            }
            Err(why) => Act::Note(Some((Mark::Error, words::live_key_not_made(&why)))),
        }
    }
}

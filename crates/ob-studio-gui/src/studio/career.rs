//! The Career board (Ctrl+W, `ob://<mod>/@career`; docs/modding/studio.md, "Career board"): the career as one column
//! per stage and one card per event, with what opens each event and what it gives. The page reads a
//! [`ob_studio::career_board::Board`] and nothing else, so the career it shows can come from the game's own data
//! today and from the career kind of the open files later without this page changing.
//!
//! Keys: ← → move between stages, ↑ ↓ between cards, Enter on a card opens its list (Rows in Data, then each link),
//! Enter on a link with a target goes to that card, Esc goes back to the cards. The pad: D-pad, A and B. The mouse:
//! click a card, click a line of its list.

use egui::{Align2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_look::lamp::Mark;
use ob_studio::career_board::{Board, CHECK_COLUMN, Card, DATA_KIND, LinkKind};
use ob_studio::career_check::Report;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::words;

/// The least width of a stage's column.
const MIN_COL: f32 = 214.0;
const GAP: f32 = 10.0;
const HEAD_H: f32 = 30.0;
const CARD_H: f32 = 62.0;
const CARD_GAP: f32 = 6.0;
const LINE_H: f32 = 24.0;

/// What the page asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Show this row of the career kind in the Data grid.
    Data { kind: &'static str, row: String },
}

/// What was drawn where (the tests' clip check).
#[derive(Clone, Debug)]
pub struct Drawn {
    pub cards: Vec<Rect>,
    pub lines: Vec<Rect>,
    pub body: Rect,
}

pub struct Page {
    board: Option<Board>,
    /// Why there is no board.
    pub missing: Option<String>,
    pub col: usize,
    pub row: usize,
    /// The focused line of the card's list (0: Rows in Data, then the links); None: the cards have the keys.
    pub list: Option<usize>,
    /// The note under the title (a refused jump).
    pub note: Option<String>,
    first: usize,
    scroll: Vec<f32>,
    pub last: Drawn,
}

impl Drawn {
    fn new() -> Drawn {
        Drawn { cards: vec![], lines: vec![], body: Rect::ZERO }
    }
}

impl Page {
    pub fn new() -> Page {
        Page {
            board: None,
            missing: None,
            col: 0,
            row: 0,
            list: None,
            note: None,
            first: 0,
            scroll: vec![],
            last: Drawn::new(),
        }
    }

    /// The board the page shows (None, with the reason, when the career cannot be read).
    pub fn feed(&mut self, board: Result<Board, String>) {
        match board {
            Ok(b) => (self.board, self.missing) = (Some(b), None),
            Err(e) => (self.board, self.missing) = (None, Some(e)),
        }
        self.clamp();
    }

    /// The reachability check's results: the board's last column. Fed after [`Page::feed`].
    pub fn feed_report(&mut self, report: &Report) {
        let Some(b) = self.board.as_mut() else { return };
        b.stages.retain(|s| s.stage != CHECK_COLUMN);
        let col = ob_studio::career_board::check_column(report, b);
        b.stages.push(col);
        self.clamp();
    }

    /// Whether the focused column is the check's results.
    pub fn on_check(&self) -> bool {
        self.board.as_ref().and_then(|b| b.stages.get(self.col)).is_some_and(|s| s.stage == CHECK_COLUMN)
    }

    pub fn has_board(&self) -> bool {
        self.board.is_some()
    }

    pub fn board(&self) -> Option<&Board> {
        self.board.as_ref()
    }

    fn clamp(&mut self) {
        let Some(b) = &self.board else { return };
        self.col = self.col.min(b.stages.len().saturating_sub(1));
        self.row = self.row.min(b.stages.get(self.col).map_or(0, |s| s.cards.len().saturating_sub(1)));
    }

    /// The focused card.
    pub fn card(&self) -> Option<&Card> {
        self.board.as_ref()?.card(self.col, self.row)
    }

    /// The lines of the focused card's list: Rows in Data, then its links.
    pub fn list_len(&self) -> usize {
        self.card().map_or(0, |c| 1 + c.links.len())
    }

    /// ↑ ↓: a card up or down, or a line of the list.
    /// Whether the focus moved.
    pub fn vertical(&mut self, d: i32) -> bool {
        self.note = None;
        if let Some(l) = self.list {
            let now = (l as i32 + d).clamp(0, (self.list_len() as i32 - 1).max(0)) as usize;
            self.list = Some(now);
            return now != l;
        }
        let n = self.board.as_ref().and_then(|b| b.stages.get(self.col)).map_or(0, |s| s.cards.len());
        let was = self.row;
        self.row = (self.row as i32 + d).clamp(0, (n as i32 - 1).max(0)) as usize;
        self.row != was
    }

    /// ← →: another stage (the same row, or the last card of a shorter stage). Nothing while a list has the keys.
    pub fn horizontal(&mut self, d: i32) {
        self.note = None;
        let Some(b) = &self.board else { return };
        if self.list.is_some() {
            return;
        }
        self.col = (self.col as i32 + d).clamp(0, (b.stages.len() as i32 - 1).max(0)) as usize;
        self.clamp();
    }

    /// Enter / A.
    pub fn activate(&mut self) -> Option<Ask> {
        self.note = None;
        let Some(l) = self.list else {
            if self.card().is_some() {
                self.list = Some(0);
            }
            return None;
        };
        let card = self.card()?.clone();
        if l == 0 {
            if card.row.is_empty() {
                return None;
            }
            return Some(Ask::Data { kind: DATA_KIND, row: card.row });
        }
        if let Some(to) = card.links.get(l - 1).and_then(|k| k.to)
            && let Some((c, r)) = self.board.as_ref()?.find(to)
        {
            (self.col, self.row, self.list) = (c, r, None);
        }
        None
    }

    /// Esc / B: from the list back to the cards. False when the cards had the keys.
    pub fn back(&mut self) -> bool {
        self.note = None;
        self.list.take().is_some()
    }

    /// The place's name for the address bar: the focused event.
    pub fn crumb(&self) -> Option<String> {
        self.card().map(|c| c.name.clone())
    }

    pub fn typing(&self) -> bool {
        false
    }

    fn link_mark(k: LinkKind) -> Mark {
        match k {
            LinkKind::Needs => Mark::Info,
            LinkKind::Unlocks => Mark::Ok,
            LinkKind::Ends => Mark::Warn,
            LinkKind::Goal => Mark::Info,
            LinkKind::Locked => Mark::Error,
            LinkKind::NotChecked => Mark::Info,
        }
    }

    fn link_word(k: LinkKind) -> &'static str {
        words::t(match k {
            LinkKind::Needs => words::CAREER_NEEDS,
            LinkKind::Unlocks => words::CAREER_GIVES,
            LinkKind::Ends => words::CAREER_ENDS,
            LinkKind::Goal => words::CAREER_GOAL,
            LinkKind::Locked => words::SAVES_LOCKED,
            LinkKind::NotChecked => words::CAREER_NOT_CHECKED,
        })
    }

    /// Draw the page into the slab's `inner` rect; what the page asks for.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> Option<Ask> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(inner);
        clip.text(inner.left_top(), Align2::LEFT_TOP, words::t(words::SAVES_CAREER), font(TITLE, 34.0), rgb(t.lime));
        let mut y = inner.top() + 50.0;
        let say = |clip: &egui::Painter, y: &mut f32, text: &str, mark: Option<Mark>| {
            if let Some(m) = mark {
                draw::lamp(clip, pos2(inner.left() + 8.0, *y + 8.0), 11.0, m, time);
            }
            let g = clip.layout(text.to_string(), font("body", 13.0), rgb(t.dim), inner.width() - 30.0);
            let h = g.size().y;
            clip.galley(pos2(inner.left() + if mark.is_some() { 22.0 } else { 0.0 }, *y), g, rgb(t.dim));
            *y += h + 6.0;
        };
        let mut ask = None;
        let mut drawn = Drawn::new();
        let Some(board) = self.board.clone() else {
            let why = self.missing.clone().unwrap_or_else(|| words::t(words::CAREER_NO_GAME).into());
            say(&clip, &mut y, &why, Some(Mark::Warn));
            self.last = drawn;
            return None;
        };
        say(&clip, &mut y, words::t(words::CAREER_NOTE), None);
        if let Some(n) = self.note.clone() {
            say(&clip, &mut y, &n, Some(Mark::Info));
        }
        self.clamp();
        // The list of the focused card sits under the columns; the columns take the rest.
        let list_lines = self.card().map_or(0, |c| 1 + c.links.len().max(1));
        let list_h = (list_lines as f32 * LINE_H + 12.0).min((inner.height() * 0.4).max(72.0));
        let area = Rect::from_min_max(
            pos2(inner.left(), y + 4.0),
            pos2(inner.right(), (inner.bottom() - list_h - 8.0).max(y + 120.0)),
        );
        drawn.body = area;
        // Which columns show: as many as fit, scrolled so the focused one is in view.
        let n = board.stages.len();
        let fit = (((area.width() + GAP) / (MIN_COL + GAP)).floor() as usize).clamp(1, n.max(1));
        if self.col < self.first {
            self.first = self.col;
        }
        if self.col >= self.first + fit {
            self.first = self.col + 1 - fit;
        }
        self.first = self.first.min(n.saturating_sub(fit));
        let col_w = (area.width() - GAP * (fit as f32 - 1.0)) / fit as f32;
        if self.scroll.len() != n {
            self.scroll = vec![0.0; n];
        }
        let mut pick = None;
        for (slot, ci) in (self.first..(self.first + fit).min(n)).enumerate() {
            let stage = &board.stages[ci];
            let x = area.left() + slot as f32 * (col_w + GAP);
            let head = Rect::from_min_size(pos2(x, area.top()), vec2(col_w, HEAD_H));
            let here = ci == self.col;
            clip.text(
                head.left_center(),
                Align2::LEFT_CENTER,
                if stage.stage == CHECK_COLUMN {
                    words::career_check_head(stage.cards.len().saturating_sub(1))
                } else {
                    words::career_stage_head(stage.stage, stage.cards.len())
                },
                font("body", 14.0),
                if here { rgb(t.lime) } else { rgb(t.dim) },
            );
            clip.line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0, draw::rule()));
            let body = Rect::from_min_max(pos2(x, head.bottom() + 4.0), pos2(x + col_w, area.bottom()));
            let mut cc = p.clone();
            cc.set_clip_rect(body);
            let step = CARD_H + CARD_GAP;
            let content = stage.cards.len() as f32 * step;
            if here {
                let top = self.row as f32 * step;
                if top < self.scroll[ci] {
                    self.scroll[ci] = top;
                }
                if top + CARD_H > self.scroll[ci] + body.height() {
                    self.scroll[ci] = top + CARD_H - body.height();
                }
            }
            self.scroll[ci] = self.scroll[ci].clamp(0.0, (content - body.height()).max(0.0));
            for (ri, card) in stage.cards.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(x, body.top() + ri as f32 * step - self.scroll[ci]),
                    vec2(col_w - 8.0, CARD_H),
                );
                if r.bottom() < body.top() || r.top() > body.bottom() {
                    continue;
                }
                let whole = r.top() >= body.top() - 0.5 && r.bottom() <= body.bottom() + 0.5;
                if whole {
                    drawn.cards.push(r);
                }
                let sel = here && ri == self.row;
                cc.rect_filled(r, 6.0, theme::over(t.button_fill, t.slab.over(t.page)));
                cc.rect_stroke(
                    r,
                    6.0,
                    Stroke::new(if sel { 2.0 } else { 1.0 }, if sel && focused { rgb(t.lime) } else { draw::rule() }),
                    StrokeKind::Inside,
                );
                if sel && focused && self.list.is_none() {
                    cc.rect_stroke(r.expand(2.0), 8.0, Stroke::new(1.0, rgb(t.lime)), StrokeKind::Outside);
                }
                let mut tx = r.left() + 8.0;
                let mut c2 = cc.clone();
                c2.set_clip_rect(r.intersect(body));
                c2.text(
                    pos2(tx, r.top() + 6.0),
                    Align2::LEFT_TOP,
                    draw::elide(&p, &card.name, font("body", 13.0), r.width() - 60.0, true),
                    font("body", 13.0),
                    rgb(t.ink),
                );
                let checked = stage.stage == CHECK_COLUMN;
                let line = if checked {
                    card.kind.clone()
                } else {
                    words::career_card_line(&card.kind, &card.track_name, card.laps)
                };
                c2.text(
                    pos2(tx, r.top() + 24.0),
                    Align2::LEFT_TOP,
                    draw::elide(&p, &line, font("body", 12.0), r.width() - 16.0, true),
                    font("body", 12.0),
                    rgb(t.dim),
                );
                let foot = if checked {
                    card.category.clone()
                } else {
                    format!("{} · {}", card.category, words::career_cash(card.reward))
                };
                c2.text(
                    pos2(tx, r.top() + 41.0),
                    Align2::LEFT_TOP,
                    draw::elide(&p, &foot, font("body", 12.0), r.width() - 16.0, true),
                    font("body", 12.0),
                    rgb(t.dim),
                );
                // One lamp per kind of link the event has.
                tx = r.right() - 14.0;
                for k in [LinkKind::Locked, LinkKind::Needs, LinkKind::Unlocks, LinkKind::Ends] {
                    if card.links.iter().any(|l| l.kind == k) {
                        draw::lamp(&c2, pos2(tx, r.top() + 12.0), 9.0, Self::link_mark(k), time);
                        tx -= 14.0;
                    }
                }
                let hit = draw::named(
                    ui.interact(r.intersect(body), egui::Id::new(("career-card", ci, ri)), egui::Sense::click()),
                    words::career_card_named(&card.name, stage.stage),
                );
                if hit.clicked() {
                    pick = Some((ci, ri));
                }
            }
            draw::v_scrollbar(ui, body, egui::Id::new(("career-scroll", ci)), &mut self.scroll[ci], content);
        }
        if fit < n {
            let more = format!("{}–{} / {}", self.first + 1, (self.first + fit).min(n), n);
            clip.text(
                pos2(area.right(), inner.top() + 12.0),
                Align2::RIGHT_CENTER,
                more,
                font("body", 12.0),
                rgb(t.dim),
            );
        }
        // The list of the focused card.
        let lst = Rect::from_min_max(pos2(inner.left(), area.bottom() + 8.0), inner.max);
        clip.line_segment([lst.left_top(), lst.right_top()], Stroke::new(1.0, draw::rule()));
        let mut lc = p.clone();
        lc.set_clip_rect(lst);
        let mut line_pick = None;
        if let Some(card) = self.card().cloned() {
            let mut y = lst.top() + 6.0;
            let rows: Vec<(String, String, Mark)> =
                std::iter::once((words::t(words::CAREER_ROWS_IN_DATA).to_string(), String::new(), Mark::Info))
                    .chain(
                        card.links
                            .iter()
                            .map(|l| (Self::link_word(l.kind).to_string(), l.text.clone(), Self::link_mark(l.kind))),
                    )
                    .collect();
            for (i, (what, text, mark)) in rows.iter().enumerate() {
                let r = Rect::from_min_size(pos2(lst.left(), y), vec2(lst.width().min(760.0), LINE_H));
                y += LINE_H;
                if r.bottom() > lst.bottom() + 0.5 {
                    break;
                }
                drawn.lines.push(r);
                if i > 0 {
                    draw::lamp(&lc, pos2(r.left() + 10.0, r.center().y), 10.0, *mark, time);
                }
                let x = r.left() + if i > 0 { 26.0 } else { 6.0 };
                lc.text(
                    pos2(x, r.center().y),
                    Align2::LEFT_CENTER,
                    what,
                    font("body", 14.0),
                    if i == 0 { rgb(t.lime) } else { rgb(t.dim) },
                );
                lc.text(
                    pos2(x + 78.0, r.center().y),
                    Align2::LEFT_CENTER,
                    draw::elide(&p, text, font("body", 14.0), r.width() - 110.0, true),
                    font("body", 14.0),
                    rgb(t.ink),
                );
                if self.list == Some(i) && focused {
                    lc.rect_stroke(r, 5.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                }
                if draw::named(
                    ui.interact(r, egui::Id::new(("career-line", i)), egui::Sense::click()),
                    format!("{what} {text}"),
                )
                .clicked()
                {
                    line_pick = Some(i);
                }
            }
            if card.links.is_empty() && y + LINE_H <= lst.bottom() + 0.5 {
                lc.text(
                    pos2(lst.left() + 6.0, y + LINE_H / 2.0),
                    Align2::LEFT_CENTER,
                    words::t(words::CAREER_NO_LINKS),
                    font("body", 13.0),
                    rgb(t.dim),
                );
            }
        }
        if let Some((c, r)) = pick {
            (self.col, self.row, self.list) = (c, r, None);
        }
        if let Some(i) = line_pick {
            self.list = Some(i);
            ask = self.activate();
        }
        self.last = drawn;
        ask
    }
}

impl Default for Page {
    fn default() -> Page {
        Page::new()
    }
}

//! The Career board's read interface (docs/modding/studio.md, "Career board"): the career as stages and the events
//! in them, with the links that open them, as plain data the window draws. The window knows only [`CareerSource`]
//! and [`Board`], so the board can be fed from the career data the game reads today ([`GameCareer`]) and, later, from
//! the career kind of a mod's open files (#607) without the page changing: a second source implements the trait and
//! the window takes it in place of the first.
//!
//! Nothing here writes: the board shows the career, and a card's *Rows in Data* hands the window the Data grid's kind
//! and row key ([`DATA_KIND`], [`Card::row`]).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use ob_assets::frontend::career::places::start_name;
use ob_formats::formats::hash::bin_hash;
use ob_menus::frontend::career::{CareerData, Category, Event, Shop};

use crate::career_check::{self, Analysis, LAST_RACE, Report};

/// The kind the Data grid shows a career event's rows under (the career kind of the open files; the grid takes the
/// jump when it has the kind, and says so when it does not yet).
pub const DATA_KIND: &str = "career";

/// The stage number the Check column carries (the reachability check's results are the board's last column).
pub const CHECK_COLUMN: u8 = 255;

/// The Check column from a report: one card per problem (its links say why and jump to the event), then a card for
/// what is not checked.
pub fn check_column(report: &Report, board: &Board) -> StageColumn {
    use crate::career_check::Severity;
    let mut cards = vec![];
    for (i, p) in report.problems.iter().enumerate() {
        let to = p.event.filter(|&e| board.find(e).is_some());
        cards.push(Card {
            id: usize::MAX - i,
            name: p.title.clone(),
            kind: p.place.clone(),
            category: format!(
                "{}{}",
                if p.severity == Severity::Error { "Error" } else { "Warning" },
                p.limit.map_or(String::new(), |n| format!(" · limit {n}"))
            ),
            row: if p.event.is_some() { p.place.clone() } else { String::new() },
            links: vec![Link { kind: LinkKind::Locked, text: p.detail.clone(), to }],
            ..Card::default()
        });
    }
    cards.push(Card {
        id: usize::MAX - report.problems.len(),
        name: if report.problems.is_empty() { "No problems found".into() } else { "Not checked".into() },
        kind: "Reachability check".into(),
        category: "Note".into(),
        links: report.not_checked.iter().map(|t| Link { kind: LinkKind::NotChecked, text: t.clone(), to: None }).collect(),
        ..Card::default()
    });
    StageColumn { stage: CHECK_COLUMN, cards }
}

/// The career as the board shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// The stages in order, each with its events; a stage without events is left out.
    pub stages: Vec<StageColumn>,
}

/// One column of the board: a stage and the events that belong to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageColumn {
    /// The stage number (0: the start of the career, before stage 1).
    pub stage: u8,
    pub cards: Vec<Card>,
}

/// One event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// Its place in the career's event list: what [`Link::to`] names.
    pub id: usize,
    /// The event's name as the career data has it (`S2_CIRCUIT_3`), or `Event N` when it has none.
    pub name: String,
    /// Race type: Circuit, Sprint, Street X, Drag, Drift or Special.
    pub kind: String,
    /// Plain, Sponsor, URL, Scripted or SUV.
    pub category: String,
    pub track: u16,
    pub track_name: String,
    pub laps: u8,
    /// Cash for winning.
    pub reward: u32,
    /// The key of its row in the Data grid's career kind.
    pub row: String,
    pub links: Vec<Link>,
}

/// What a link says about how an event relates to the rest of the career.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// What must be won before the event opens.
    Needs,
    /// What winning the event gives: a car, a magazine or a DVD.
    Unlocks,
    /// The event ends its stage.
    Ends,
    /// A place to reach instead of a race.
    Goal,
    /// What keeps the event from ever opening (the reachability check, [`crate::career_check`]).
    Locked,
    /// A rule the reachability check does not apply (the Check column's last card).
    NotChecked,
}

/// One link of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    pub text: String,
    /// The event it points at (a card of the board), when it points at one.
    pub to: Option<usize>,
}

/// Where the board's career comes from.
pub trait CareerSource {
    /// The career now.
    fn board(&self) -> Board;
    /// What the reachability check finds in the career now.
    fn report(&self) -> Report;
}

/// The career data the game reads (`GLOBAL/GlobalB.lzc`, [`CareerData`]).
pub struct GameCareer {
    data: CareerData,
}

impl GameCareer {
    /// The game's career data of the game folder `root`.
    pub fn load(root: &Path) -> Result<GameCareer> {
        Ok(GameCareer { data: CareerData::load(root).context("the career data")? })
    }

    /// From career data already read.
    pub fn from_data(data: CareerData) -> GameCareer {
        GameCareer { data }
    }
}

fn category_name(e: &Event) -> &'static str {
    match e.category {
        _ if e.suv => "SUV",
        Category::Normal => "Plain",
        Category::Sponsor => "Sponsor",
        Category::Url => "URL",
        Category::Scripted => "Scripted",
        Category::Other(_) => "Other",
    }
}

/// A goal place in words: a shop by its kind and name ("the car lot CC_CAR_LOT_1", the career's shop table, +0x38), a race
/// start by its trigger's name (`EV_12`, the series the Places layer uses), else the hash alone.
fn goal_place(shops: &[Shop], kind: u8, hash: u32) -> String {
    if let Some(s) = shops.iter().find(|s| s.hash == hash) {
        let what = match s.kind {
            0 => "the garage",
            1 => "the graphics shop",
            2 => "the body shop",
            3 => "the performance shop",
            4 => "the car lot",
            5 => "the car specialties shop",
            _ => "the shop",
        };
        return format!("{what} {}", s.name);
    }
    if let Some(n) = start_name(hash) {
        return format!("the race start {n}");
    }
    format!("{} ({hash:#010X})", if kind == 4 { "a shop" } else { "a place" })
}

impl CareerSource for GameCareer {
    fn board(&self) -> Board {
        let d = &self.data;
        let by_unlock: HashMap<u32, usize> = d.events.iter().rev().map(|e| (e.unlock, e.index)).collect();
        let cars: HashMap<u32, &str> = d.makes.keys().map(|n| (bin_hash(n), n.as_str())).collect();
        let mut stages: Vec<StageColumn> = vec![];
        let analysis = Analysis::new(d);
        for e in &d.events {
            let name = if e.name.is_empty() { format!("Event {}", e.index) } else { e.name.clone() };
            let mut links = vec![];
            // What opens it.
            match e.tier {
                3 if e.category == Category::Url => links.push(Link {
                    kind: LinkKind::Needs,
                    text: format!("{} plain wins in stage {}", e.requirement >> 16, e.stage),
                    to: None,
                }),
                4 if e.category == Category::Url => {
                    let wins = |shift: u32| (e.requirement >> shift) & 0xFF;
                    links.push(Link {
                        kind: LinkKind::Needs,
                        text: format!(
                            "{} plain, {} sponsor and {} URL wins in stage {}",
                            wins(8),
                            wins(16),
                            wins(24),
                            e.stage
                        ),
                        to: None,
                    });
                }
                _ => {}
            }
            // Only the last race's requirement is read by the game (0x527D40, as the hash of the event it waits for);
            // requirement kinds 0 to 2 of other events open nothing (docs/formats/career-2.md).
            if e.unlock == LAST_RACE
                && e.requirement != 0
                && let Some(&from) = by_unlock.get(&e.requirement)
                && from != e.index
            {
                let n = &d.events[from].name;
                links.push(Link {
                    kind: LinkKind::Needs,
                    text: format!("win {}", if n.is_empty() { "the event before it" } else { n }),
                    to: Some(from),
                });
            }
            if e.always {
                links.push(Link { kind: LinkKind::Needs, text: "always open".into(), to: None });
            }
            if e.suv {
                links.push(Link { kind: LinkKind::Needs, text: "an SUV".into(), to: None });
            }
            // What it gives.
            for (car, _) in d.unlocks.iter().filter(|(_, ev)| *ev == e.unlock && e.unlock != 0) {
                links.push(Link {
                    kind: LinkKind::Unlocks,
                    text: format!("car {}", cars.get(car).map_or_else(|| format!("{car:#010X}"), |n| n.to_string())),
                    to: None,
                });
            }
            for m in d.milestones.iter().filter(|m| m.offer == 2 && m.offer_at == e.unlock && e.unlock != 0) {
                links.push(Link {
                    kind: LinkKind::Unlocks,
                    text: format!("{} {}", if m.is_dvd() { "DVD" } else { "magazine" }, m.name),
                    to: None,
                });
            }
            if d.stages.iter().any(|s| s.final_event == e.unlock && e.unlock != 0) {
                links.push(Link { kind: LinkKind::Ends, text: format!("ends stage {}", e.stage), to: None });
            }
            for (kind, hash) in &e.goals {
                let text = format!("reach {}", goal_place(&d.shops, *kind, *hash));
                links.push(Link { kind: LinkKind::Goal, text, to: None });
            }
            // Why it is locked, or what opens it, from the same rules as the check.
            for r in analysis.why(e.index).reasons {
                let kind = if r.blocks { LinkKind::Locked } else { LinkKind::Needs };
                // A lock names the rule it breaks (career_check::rule) and its limit when it cites one.
                let text = r.line();
                links.push(Link { kind, text, to: None });
            }
            let card = Card {
                id: e.index,
                row: name.clone(),
                name,
                kind: e.kind.label().to_string(),
                category: category_name(e).to_string(),
                track: e.track,
                track_name: d.track_title(e.track),
                laps: e.laps,
                reward: e.reward,
                links,
            };
            match stages.iter_mut().find(|c| c.stage == e.stage) {
                Some(c) => c.cards.push(card),
                None => stages.push(StageColumn { stage: e.stage, cards: vec![card] }),
            }
        }
        stages.sort_by_key(|c| c.stage);
        Board { stages }
    }

    fn report(&self) -> Report {
        career_check::check(&self.data)
    }
}

impl Board {
    /// How many events the board has.
    pub fn events(&self) -> usize {
        self.stages.iter().map(|s| s.cards.len()).sum()
    }

    /// The column and row of the card of event `id`.
    pub fn find(&self, id: usize) -> Option<(usize, usize)> {
        self.stages.iter().enumerate().find_map(|(c, s)| s.cards.iter().position(|k| k.id == id).map(|r| (c, r)))
    }

    pub fn card(&self, col: usize, row: usize) -> Option<&Card> {
        self.stages.get(col)?.cards.get(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: usize, links: Vec<Link>) -> Card {
        Card {
            id,
            name: format!("S1_CIRCUIT_{id}"),
            kind: "Circuit".into(),
            category: "Plain".into(),
            links,
            ..Card::default()
        }
    }

    fn shop(name: &str, kind: u8) -> Shop {
        Shop {
            name: name.into(),
            hash: bin_hash(name),
            scene_file: String::new(),
            movie: String::new(),
            kind,
            announced: false,
            requirement: (0, 0),
            stage: 0,
            trigger: 0,
        }
    }

    #[test]
    fn a_goal_place_is_named_by_its_shop_or_its_race_start_and_only_then_by_its_hash() {
        let shops = [shop("CC_CAR_LOT_1", 4), shop("CRIB_1", 0)];
        assert_eq!(goal_place(&shops, 4, bin_hash("CC_CAR_LOT_1")), "the car lot CC_CAR_LOT_1");
        assert_eq!(goal_place(&shops, 4, bin_hash("CRIB_1")), "the garage CRIB_1");
        assert_eq!(goal_place(&shops, 13, bin_hash("EV_12")), "the race start EV_12");
        assert_eq!(goal_place(&shops, 4, 0x1234_5678), "a shop (0x12345678)");
        assert_eq!(goal_place(&shops, 9, 0x1234_5678), "a place (0x12345678)");
    }

    #[test]
    fn the_board_finds_a_card_by_its_event() {
        let b = Board {
            stages: vec![
                StageColumn { stage: 1, cards: vec![card(0, vec![]), card(1, vec![])] },
                StageColumn {
                    stage: 2,
                    cards: vec![card(
                        7,
                        vec![Link { kind: LinkKind::Needs, text: "win S1_CIRCUIT_1".into(), to: Some(1) }],
                    )],
                },
            ],
        };
        assert_eq!(b.events(), 3);
        assert_eq!(b.find(7), Some((1, 0)));
        assert_eq!(b.find(1), Some((0, 1)));
        assert_eq!(b.find(9), None);
        assert_eq!(b.card(1, 0).map(|c| c.id), Some(7));
        assert!(b.card(2, 0).is_none());
    }
}

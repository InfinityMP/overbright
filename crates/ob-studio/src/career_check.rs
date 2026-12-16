//! The career reachability check (docs/modding/career.md, "Reachability check"): over the career data the game reads
//! (the original's or a pack's career kind), whether every event can be opened, every stage can end, and the pack keeps
//! the original's fixed capacities. The rules are the traced ones of docs/formats/career-2.md, "Career progression:
//! what opens events, ends stages and unlocks, and the limits a career pack must keep"; each finding cites the number
//! of the limit there (`Problem::limit`, "limit N").
//!
//! Pure data in, plain data out: no window, no files. [`check`] returns the list of problems, [`Analysis::why`] says
//! for one event what opens it or what keeps it locked, and both come from one [`Analysis`] so the list and the
//! answer cannot disagree.
//!
//! Not checked, and said so in [`Report::not_checked`] instead of guessed: the average reputation a sponsor asks for,
//! whether the world has the markers the events name (limits 8 and 9 beyond a marker being named), and stage 0 and the
//! intro's flags. Two things need no check: requirement kinds 0 to 2 of a plain or sponsor event open nothing and block
//! nothing (only the URL step reads the kind, and only the last race reads its requirement, as an event hash), and the
//! six photo shoots a stage record lists (limit 14) are a list nothing reads, so a seventh shoot changes nothing.

use std::collections::HashMap;

use ob_menus::frontend::career::{CareerData, Category, Event, EventKind, StageDef};

/// The last race of the career (`S5_CIRCUIT_36`): opened only by winning the event its requirement names.
pub const LAST_RACE: u32 = 0x04CC_E3E1;
/// Stage records the career object has (limit 7).
pub const STAGE_RECORDS: u8 = 8;
/// Open events per rebuild (limit 1).
pub const OPEN_EVENTS: usize = 64;
/// Candidates the pick of one (stage, slot) holds (limit 2).
pub const SLOT_CANDIDATES: usize = 32;
/// Entries of the visit table (limit 3).
pub const VISIT_ENTRIES: usize = 384;
/// Normal, sponsor and URL wins a stage record files (limit 4).
pub const NORMAL_WINS: usize = 35;
pub const SPONSOR_WINS: usize = 4;
pub const URL_WINS: usize = 10;
/// Events the World Map lists per stage (limit 10).
pub const WORLD_MAP_EVENTS: usize = 71;
/// Cost categories the part unlocks look at (limit 11).
pub const COST_CATEGORIES: usize = 86;
/// Inbox messages (limit 12).
pub const INBOX: usize = 256;
/// World challenges on offer per stage (limit 13).
pub const CHALLENGES: usize = 32;

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Something is dropped, not listed or cannot be reached; the game runs.
    Warning,
    /// The original hangs or crashes, or the career cannot be finished.
    Error,
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The limit's number in the trace's table, when the finding is one of its limits.
    pub limit: Option<u8>,
    pub severity: Severity,
    pub stage: Option<u8>,
    /// The event it is on (its place in the career's event list: [`Event::index`]).
    pub event: Option<usize>,
    /// The event's name or the stage's, as the list names the place.
    pub place: String,
    /// What is wrong, in a few words.
    pub title: String,
    /// Why, with the numbers.
    pub detail: String,
}

/// What the check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub problems: Vec<Problem>,
    /// Rules the check does not apply, each with the reason.
    pub not_checked: Vec<String>,
}

impl Report {
    pub fn errors(&self) -> usize {
        self.problems.iter().filter(|p| p.severity == Severity::Error).count()
    }

    pub fn of_event(&self, event: usize) -> impl Iterator<Item = &Problem> {
        self.problems.iter().filter(move |p| p.event == Some(event))
    }

    /// Problems that cite limit `n`.
    pub fn of_limit(&self, n: u8) -> impl Iterator<Item = &Problem> {
        self.problems.iter().filter(move |p| p.limit == Some(n))
    }
}

/// One line of the answer to "why is this locked".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    /// It keeps the event from opening (otherwise: what has to hold).
    pub blocks: bool,
    pub limit: Option<u8>,
    /// The rule behind the line, by name ([`rule`]); empty when the line only says how the event opens.
    pub rule: &'static str,
    pub text: String,
}

impl Reason {
    /// The line "why is this locked" shows: what it is, the rule it breaks by name, and the limit's number when it
    /// cites one. Lines that only say how the event opens are the text alone.
    pub fn line(&self) -> String {
        match (self.blocks, self.rule.is_empty(), self.limit) {
            (true, false, Some(n)) => format!("{} · rule: {} (limit {n})", self.text, self.rule),
            (true, false, None) => format!("{} · rule: {}", self.text, self.rule),
            (true, true, Some(n)) => format!("{} (limit {n})", self.text),
            _ => self.text.clone(),
        }
    }
}

/// Whether an event can open in a play-through, and what decides it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    pub reachable: bool,
    pub reasons: Vec<Reason>,
}

#[derive(Clone, Debug)]
struct Blocker {
    limit: Option<u8>,
    /// The rule it breaks, by name ([`rule`]).
    rule: &'static str,
    text: String,
}

fn block(limit: Option<u8>, rule: &'static str, text: impl Into<String>) -> Blocker {
    Blocker { limit, rule, text: text.into() }
}

/// The rules a lock cites, named as docs/modding/career.md's "What it finds" table names them. All **traced**
/// or **observed** there; the explanation shows the name beside the numbers.
pub mod rule {
    pub const STAGE_RECORDS: &str = "A career has eight stage records, so a stage number above 7 opens nothing";
    pub const STAGE_DEFINITION: &str = "A stage opens events only through its stage definition";
    pub const LAST_RACE: &str = "The last race opens only by winning the event its requirement names";
    pub const ALWAYS_OPEN: &str = "An always-open event needs the stage's always-open limit above 0";
    pub const PICKED: &str = "An event opens as a plain, sponsor, URL or always-open event, nothing else picks it";
    pub const SUV: &str = "An SUV event needs a car that is an SUV and an SUV limit above 0";
    pub const SLOT_TYPE: &str = "Only circuit, drag, drift, sprint and street X events have a slot to be picked for";
    pub const SPONSOR: &str = "A sponsor event needs an offered sponsor of the stage that lists its race type";
    pub const SLOT_CAP: &str = "A plain event needs a slot limit that is not 0 for its race type";
    pub const WIN_FILE: &str = "A stage files at most 35 plain, 4 sponsor and 10 URL wins";
    pub const URL_WINS: &str = "A URL event opens when its stage has won the plain, sponsor and URL events it asks for";
    pub const MILESTONE: &str = "A URL event needs the milestones of its stage to be offered";
    pub const URL_KIND: &str = "A URL event opens only with requirement kind 3 or 4";
    pub const STAGE_REACHED: &str = "A stage is reached only when the one before it can end";
}

/// The race code a sponsor lists for a type (0x5137C0).
fn sponsor_code(kind: EventKind) -> Option<u8> {
    match kind {
        EventKind::Circuit => Some(1),
        EventKind::Drift => Some(2),
        EventKind::Drag => Some(3),
        EventKind::Sprint => Some(4),
        EventKind::StreetX => Some(5),
        _ => None,
    }
}

/// An event's name for a message.
fn named(e: &Event) -> String {
    if e.name.is_empty() { format!("Event {}", e.index) } else { e.name.clone() }
}

fn type_word(kind: EventKind) -> String {
    kind.label().to_lowercase()
}

/// The reachability analysis of one career.
pub struct Analysis<'a> {
    d: &'a CareerData,
    by_hash: HashMap<u32, usize>,
    /// Per event: it opens when its stage is reached (the stage's own rules hold).
    openable: Vec<bool>,
    /// Per event: what keeps it from opening, from its own rules.
    own: Vec<Vec<Blocker>>,
    /// Per event: what opens it, when it is not obvious from the event's own fields.
    route: Vec<Option<String>>,
    /// Stage n is reached in some play-through (index 0..=7; 6 and 7: the career's end).
    reached: [bool; 8],
    /// Why stage n cannot end (None: it can, or there is no such stage).
    end_blocked: [Option<String>; 8],
}

impl<'a> Analysis<'a> {
    pub fn new(d: &'a CareerData) -> Analysis<'a> {
        let mut by_hash = HashMap::new();
        for e in &d.events {
            if e.unlock != 0 {
                by_hash.entry(e.unlock).or_insert(e.index);
            }
        }
        let n = d.events.len();
        let mut a = Analysis {
            d,
            by_hash,
            openable: vec![false; n],
            own: vec![vec![]; n],
            route: vec![None; n],
            reached: [false; 8],
            end_blocked: Default::default(),
        };
        // The win counts grow with the events that can open, and nothing shrinks them: iterate to the fixed point.
        for _ in 0..(n + 2) {
            let mut next = vec![false; n];
            for (i, slot) in next.iter_mut().enumerate() {
                *slot = a.eval(i, &a.openable).is_ok();
            }
            if next == a.openable {
                break;
            }
            a.openable = next;
        }
        for i in 0..n {
            match a.eval(i, &a.openable) {
                Ok(route) => (a.own[i], a.route[i]) = (vec![], route),
                Err(b) => a.own[i] = b,
            }
        }
        a.chain();
        a
    }

    fn def(&self, stage: u8) -> Option<&'a StageDef> {
        self.d.stages.iter().find(|s| s.stage == stage)
    }

    fn event(&self, hash: u32) -> Option<&'a Event> {
        self.by_hash.get(&hash).map(|&i| &self.d.events[i])
    }

    fn wins(&self, stage: u8, open: &[bool], category: Category, suv_counts: bool, except: usize) -> usize {
        self.d
            .events
            .iter()
            .filter(|e| e.stage == stage && e.category == category && (suv_counts || !e.suv) && e.index != except)
            .filter(|e| open[e.index])
            .count()
    }

    /// Whether the milestone can be offered (the shop or event it waits for exists and opens).
    fn milestone_offered(&self, offer: u8, at: u32, open: &[bool]) -> bool {
        match offer {
            0 => !self.d.shops.is_empty(),
            1 => self.d.shops.iter().any(|s| s.hash == at),
            2 => self.by_hash.get(&at).is_some_and(|&i| open[i]),
            // A value no reader was traced for is not held against the pack.
            _ => true,
        }
    }

    fn missing_milestone(&self, stage: u8, open: &[bool]) -> Option<String> {
        self.d
            .milestones
            .iter()
            .find(|m| m.stage == stage && m.required && !self.milestone_offered(m.offer, m.offer_at, open))
            .map(|m| m.name.clone())
    }

    /// Whether some sponsor of the stage that is offered lists a race of this type, and how many places it gives.
    fn sponsor_places(&self, stage: u8, kind: EventKind, open: &[bool]) -> Result<usize, String> {
        let Some(def) = self.def(stage) else { return Err(format!("stage {stage} has no definition")) };
        let Some(code) = sponsor_code(kind) else { return Err("its race type has no sponsor race code".into()) };
        let normal = self.wins(stage, open, Category::Normal, false, usize::MAX).min(NORMAL_WINS) as i16;
        let (mut listing, mut best, mut short) = (0, 0usize, None);
        for (i, h) in def.sponsors.iter().enumerate() {
            let Some(s) = self.d.sponsors.get(h) else { continue };
            let places = s.races.iter().filter(|&&c| c == code).count();
            if places == 0 {
                continue;
            }
            listing += 1;
            let need = def.sponsor_wins.get(i).copied().unwrap_or(0);
            if normal >= need {
                best = best.max(places);
            } else {
                short = Some((s.name.clone(), need));
            }
        }
        if best > 0 {
            return Ok(best);
        }
        Err(match (listing, short) {
            (0, _) => format!("no sponsor of stage {stage} lists a {} race", type_word(kind)),
            (_, Some((name, need))) => {
                format!(
                    "the sponsor {name} that lists a {} race is offered after {need} normal wins, and only {normal} can be won in stage {stage}",
                    type_word(kind)
                )
            }
            _ => format!("no sponsor of stage {stage} lists a {} race", type_word(kind)),
        })
    }

    /// Whether event `i` can open (assuming its stage is reached), with what opens it when that is not plain from the
    /// event's own fields, or what keeps it shut.
    fn eval(&self, i: usize, open: &[bool]) -> Result<Option<String>, Vec<Blocker>> {
        let e = &self.d.events[i];
        // Stage 0 is the intro's (scripted events and the D-Day flags): not checked.
        if e.stage == 0 {
            return Ok(None);
        }
        if e.stage >= STAGE_RECORDS {
            return Err(vec![block(Some(7), rule::STAGE_RECORDS, format!("its stage {} is past the career's 8 stage records", e.stage))]);
        }
        let Some(def) = self.def(e.stage) else {
            return Err(vec![block(Some(6), rule::STAGE_DEFINITION,
                format!("stage {} has no stage definition, so nothing opens in it", e.stage),
            )]);
        };
        if e.unlock == LAST_RACE {
            return match self.by_hash.get(&e.requirement) {
                None => Err(vec![block(Some(5), rule::LAST_RACE,
                    format!(
                        "it opens only when the event {:#010X} is won, and the career has no such event",
                        e.requirement
                    ),
                )]),
                Some(&p) if p == i => Err(vec![block(Some(5), rule::LAST_RACE, "it follows itself")]),
                Some(&p) if !open[p] => Err(vec![block(Some(5), rule::LAST_RACE,
                    format!("it opens when {} is won, and that event cannot open", named(&self.d.events[p])),
                )]),
                Some(_) => Ok(None),
            };
        }
        let mut blockers = vec![];
        if e.always {
            if def.always_cap == 0 {
                blockers.push(block(None, rule::ALWAYS_OPEN,
                    format!("it is an always-open event and stage {} allows 0 of them at once", e.stage),
                ));
            } else {
                return Ok(None);
            }
        }
        match e.category {
            Category::Url => match self.url_blockers(e, open) {
                None => return Ok(None),
                Some(b) => blockers.extend(b),
            },
            Category::Normal | Category::Sponsor => match self.slot_route(e, def, open) {
                Ok(route) => return Ok(Some(route)),
                Err(b) => blockers.push(b),
            },
            Category::Scripted | Category::Other(_) => {
                if !e.always {
                    blockers.push(block(None, rule::PICKED,
                        "its category is neither plain, sponsor nor URL, and it is not always open: nothing picks it",
                    ));
                }
            }
        }
        Err(blockers)
    }

    fn slot_route(&self, e: &Event, def: &StageDef, open: &[bool]) -> Result<String, Blocker> {
        if e.suv {
            if self.d.suvs.is_empty() {
                return Err(block(None, rule::SUV, "it opens only to an SUV, and no car of the career is an SUV"));
            }
            return match def.caps[5] {
                0 => Err(block(None, rule::SUV, format!("stage {} allows 0 SUV events at once", e.stage))),
                _ => Ok(format!("an SUV event of stage {} (with an SUV driven)", e.stage)),
            };
        }
        let Some(slot) = e.slot() else {
            return Err(block(None, rule::SLOT_TYPE,
                format!(
                    "its race type ({}) is none of the five a slot picks: circuit, drag, drift, sprint or street X",
                    e.kind.label()
                ),
            ));
        };
        if e.category == Category::Sponsor {
            let places = self.sponsor_places(e.stage, e.kind, open).map_err(|t| block(None, rule::SPONSOR, t))?;
            return Ok(format!("a sponsor {} event of stage {} (up to {places} at once)", type_word(e.kind), e.stage));
        }
        match def.caps[slot] {
            0 => Err(block(None, rule::SLOT_CAP, format!("stage {} allows 0 {} events at once", e.stage, type_word(e.kind)))),
            -1 => Ok(format!("a {} event of stage {} (no limit at once)", type_word(e.kind), e.stage)),
            n => Ok(format!("a {} event of stage {} (up to {n} at once)", type_word(e.kind), e.stage)),
        }
    }

    /// None when a URL event's requirement can be met, else why not.
    fn url_blockers(&self, e: &Event, open: &[bool]) -> Option<Vec<Blocker>> {
        let mut out = vec![];
        let normal = self.wins(e.stage, open, Category::Normal, false, e.index).min(NORMAL_WINS);
        match e.tier {
            3 => {
                let need = (e.requirement >> 16) as usize;
                if need > NORMAL_WINS {
                    out.push(block(Some(4), rule::WIN_FILE,
                        format!("it asks for {need} normal wins and a stage files only {NORMAL_WINS}: the requirement is never met"),
                    ));
                } else if normal < need {
                    out.push(block(None, rule::URL_WINS,
                        format!("it asks for {need} normal wins in stage {} and only {normal} can be won", e.stage),
                    ));
                }
            }
            4 => {
                let want = |shift: u32| ((e.requirement >> shift) & 0xFF) as usize;
                let (n, s, u) = (want(8), want(16), want(24));
                let have_s = self.wins(e.stage, open, Category::Sponsor, false, e.index).min(SPONSOR_WINS);
                let have_u = self.wins(e.stage, open, Category::Url, true, e.index).min(URL_WINS);
                for (what, ask, have, cap) in [
                    ("normal", n, normal, NORMAL_WINS),
                    ("sponsor", s, have_s, SPONSOR_WINS),
                    ("URL", u, have_u, URL_WINS),
                ] {
                    if ask > cap {
                        out.push(block(Some(4), rule::WIN_FILE,
                            format!("it asks for {ask} {what} wins and a stage files only {cap}: the requirement is never met"),
                        ));
                    } else if have < ask {
                        out.push(block(None, rule::URL_WINS,
                            format!("it asks for {ask} {what} wins in stage {} and only {have} can be won", e.stage),
                        ));
                    }
                }
                if let Some(m) = self.missing_milestone(e.stage, open) {
                    out.push(block(None, rule::MILESTONE, format!("the milestone {m} it needs cannot be offered")));
                }
            }
            t => out.push(block(None, rule::URL_KIND,
                format!("a URL event with requirement kind {t} opens by no rule (only kinds 3 and 4 do)"),
            )),
        }
        (!out.is_empty()).then_some(out)
    }

    /// The stage chain: which stages can end and so which are reached.
    fn chain(&mut self) {
        let d = self.d;
        let open = self.openable.clone();
        for s in 1..=5u8 {
            let Some(def) = self.def(s) else {
                self.end_blocked[s as usize] = Some(format!("stage {s} has no definition"));
                continue;
            };
            let mut why = None;
            if def.final_event != 0 {
                match self.event(def.final_event) {
                    None => why = Some(format!("its final event {:#010X} is no event of the career", def.final_event)),
                    Some(f) if f.stage != s => {
                        why = Some(format!("its final event {} belongs to stage {}, not stage {s}", named(f), f.stage))
                    }
                    Some(f) if !open[f.index] => why = Some(format!("its final event {} cannot open", named(f))),
                    Some(_) => {}
                }
            } else {
                let locked: Vec<&Event> = d.events.iter().filter(|e| e.stage == s && !open[e.index]).collect();
                if let Some(first) = locked.first() {
                    why = Some(format!(
                        "it ends when every event of the stage is won, and {} cannot open{}",
                        named(first),
                        if locked.len() > 1 { format!(" (and {} more)", locked.len() - 1) } else { String::new() }
                    ));
                }
            }
            if why.is_none()
                && let Some(m) = self.missing_milestone(s, &open)
            {
                why = Some(format!("the milestone {m} it needs cannot be offered"));
            }
            self.end_blocked[s as usize] = why;
        }
        self.reached[1] = d.events.iter().any(|e| e.stage == 1) || self.def(1).is_some();
        for s in 1..=5usize {
            self.reached[s + 1] = self.reached[s] && self.end_blocked[s].is_none();
        }
    }

    /// Whether the stage is reached in some play-through.
    pub fn stage_reached(&self, stage: u8) -> bool {
        stage == 0 || self.reached.get(stage as usize).copied().unwrap_or(false)
    }

    /// Why a stage cannot end (None: it can).
    pub fn stage_end_blocked(&self, stage: u8) -> Option<&str> {
        self.end_blocked.get(stage as usize)?.as_deref()
    }

    /// The first stage that is reached and cannot end, with the reason.
    fn first_stuck(&self) -> Option<(u8, &str)> {
        (1..=5u8)
            .find_map(|s| self.end_blocked[s as usize].as_deref().filter(|_| self.reached[s as usize]).map(|w| (s, w)))
    }

    /// Whether the event can open in some play-through.
    pub fn reachable(&self, event: usize) -> bool {
        self.d.events.get(event).is_some_and(|e| self.openable[event] && self.stage_reached(e.stage))
    }

    /// "Why is this locked" for event `event`: what opens it, or what keeps it shut.
    pub fn why(&self, event: usize) -> Why {
        let Some(e) = self.d.events.get(event) else { return Why { reachable: false, reasons: vec![] } };
        let mut reasons = vec![];
        if e.stage >= 2 {
            let prev = e.stage - 1;
            if self.stage_reached(e.stage) {
                reasons.push(Reason {
                    blocks: false,
                    limit: None,
                    rule: "",
                    text: format!("stage {} is reached when stage {prev} ends", e.stage),
                });
            } else {
                let stuck = self.first_stuck().map_or(String::new(), |(s, w)| format!(": stage {s} cannot end, {w}"));
                reasons.push(Reason {
                    blocks: true,
                    limit: None,
                    rule: rule::STAGE_REACHED,
                    text: format!("stage {} is never reached{stuck}", e.stage),
                });
            }
        }
        for b in &self.own[event] {
            reasons.push(Reason { blocks: true, limit: b.limit, rule: b.rule, text: b.text.clone() });
        }
        if let Some(r) = &self.route[event] {
            reasons.push(Reason { blocks: false, limit: None, rule: "", text: format!("it opens as {r}") });
        }
        Why { reachable: self.reachable(event), reasons }
    }

    /// The findings over events and stages.
    fn problems(&self) -> Vec<Problem> {
        let d = self.d;
        let mut out = vec![];
        for e in &d.events {
            if self.own[e.index].is_empty() {
                continue;
            }
            let limit = self.own[e.index].iter().find_map(|b| b.limit);
            out.push(Problem {
                limit,
                severity: Severity::Error,
                stage: Some(e.stage),
                event: Some(e.index),
                place: named(e),
                title: "The event can never be opened".into(),
                detail: self.own[e.index].iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("; "),
            });
        }
        // Stages: the first reached stage that cannot end blocks the career; later stages follow from it.
        if let Some((s, why)) = self.first_stuck() {
            out.push(Problem {
                limit: None,
                severity: Severity::Error,
                stage: Some(s),
                event: None,
                place: format!("Stage {s}"),
                title: "The stage can never end".into(),
                detail: why.to_string(),
            });
        }
        out
    }
}

/// The recorded name of a stage's place in the list.
fn stage_place(s: u8) -> String {
    format!("Stage {s}")
}

fn limit_problem(
    limit: u8,
    severity: Severity,
    stage: Option<u8>,
    place: String,
    title: &str,
    detail: String,
) -> Problem {
    Problem { limit: Some(limit), severity, stage, event: None, place, title: title.into(), detail }
}

/// Check a career. The findings are ordered by stage, then by the event's place in the career's list.
pub fn check(d: &CareerData) -> Report {
    let a = Analysis::new(d);
    let mut problems = a.problems();
    capacity_problems(d, &a, &mut problems);
    problems.sort_by_key(|p| (p.stage.unwrap_or(255), p.event.unwrap_or(usize::MAX), std::cmp::Reverse(p.severity)));
    let not_checked = vec![
        "The average reputation a sponsor asks for before it is offered".to_string(),
        "World markers (limits 8 and 9): that the world has the marker an event names, and the 64 places of the marker table"
            .to_string(),
        "Stage 0 and the intro's flags".to_string(),
    ];
    Report { problems, not_checked }
}

/// The fixed capacities: limits 1 to 4 (4 on the events), 5 to 7, 9 to 15.
fn capacity_problems(d: &CareerData, a: &Analysis<'_>, out: &mut Vec<Problem>) {
    use Severity::{Error, Warning};
    // Limit 5: the last race exists.
    if !d.events.iter().any(|e| e.unlock == LAST_RACE) {
        out.push(limit_problem(
            5,
            Error,
            Some(5),
            "S5_CIRCUIT_36".into(),
            "The career's last race is missing",
            format!(
                "no event has the hash {LAST_RACE:#010X}: the original crashes when it enters the world in stage 5"
            ),
        ));
    }
    // Limits 6 and 7: stage definitions 0 to 5, no gaps, numbers below 8.
    let mut have: Vec<u8> = d.stages.iter().map(|s| s.stage).collect();
    have.sort_unstable();
    for s in 0..=5u8 {
        if !have.contains(&s) {
            out.push(limit_problem(
                6,
                if s == 5 { Error } else { Warning },
                Some(s),
                stage_place(s),
                "The stage definition is missing",
                format!(
                    "the career has no definition for stage {s}: {}",
                    if s == 5 {
                        "the original reads stage 5's definition on every rebuild and crashes"
                    } else {
                        "a gap leaves the stage without caps and nothing opens in it"
                    }
                ),
            ));
        }
    }
    for s in &have {
        if *s >= STAGE_RECORDS {
            out.push(limit_problem(
                7,
                Error,
                Some(*s),
                stage_place(*s),
                "The stage number is too high",
                format!("the career object has {STAGE_RECORDS} stage records, 0 to 7"),
            ));
        }
    }
    // Limit 15: duplicate hashes share one visit entry.
    let mut seen: HashMap<u32, usize> = HashMap::new();
    for e in &d.events {
        if e.unlock == 0 {
            continue;
        }
        if let Some(&first) = seen.get(&e.unlock) {
            out.push(Problem {
                limit: Some(15),
                severity: Error,
                stage: Some(e.stage),
                event: Some(e.index),
                place: named(e),
                title: "The event's hash is used twice".into(),
                detail: format!(
                    "{:#010X} is also {}'s: the two share one visit entry, so winning one marks both as won",
                    e.unlock,
                    named(&d.events[first])
                ),
            });
        } else {
            seen.insert(e.unlock, e.index);
        }
    }
    // Limit 3: the visit table.
    let visits = d.events.len() + d.milestones.len() + d.shops.len() + d.mag_triggers.len();
    if visits > VISIT_ENTRIES {
        out.push(limit_problem(
            3,
            Error,
            None,
            "The career".into(),
            "The visit table is too small",
            format!(
                "{} events, {} milestones, {} shops and {} world challenges make {visits} entries; the table has {VISIT_ENTRIES}, and the entry past it lands on the world's own state and is erased",
                d.events.len(),
                d.milestones.len(),
                d.shops.len(),
                d.mag_triggers.len()
            ),
        ));
    }
    // Per stage: limits 1, 2, 9, 10, 13.
    for s in 1..STAGE_RECORDS {
        let in_stage: Vec<&Event> = d.events.iter().filter(|e| e.stage == s).collect();
        if in_stage.is_empty() {
            continue;
        }
        stage_slots(d, a, s, &in_stage, out);
        let listed = in_stage
            .iter()
            .chain(d.events.iter().filter(|e| e.stage == 0 && s == 1).collect::<Vec<_>>().iter())
            .filter(|e| e.stage != 0 || e.category != Category::Scripted)
            .filter(|e| d.tracks.is_empty() || d.tracks.contains_key(&e.track))
            .count();
        if listed > WORLD_MAP_EVENTS {
            out.push(limit_problem(
                10,
                Warning,
                Some(s),
                stage_place(s),
                "The World Map cannot list every event",
                format!("{listed} events with a route; the World Map lists {WORLD_MAP_EVENTS} per stage and leaves the rest out"),
            ));
        }
        for e in in_stage
            .iter()
            .filter(|e| !d.tracks.is_empty() && !d.tracks.contains_key(&e.track) && e.category != Category::Scripted)
        {
            out.push(Problem {
                limit: Some(10),
                severity: Warning,
                stage: Some(s),
                event: Some(e.index),
                place: named(e),
                title: "The event's track has no record".into(),
                detail: format!("track {} is not in the track table: the World Map skips the event", e.track),
            });
        }
        let challenges = d.mag_triggers.iter().filter(|t| t.stage == s as i16).count();
        if challenges > CHALLENGES {
            out.push(limit_problem(
                13,
                Warning,
                Some(s),
                stage_place(s),
                "Too many world challenges on offer",
                format!(
                    "{challenges} challenges in the stage; {CHALLENGES} fit on the offer list and the rest are dropped"
                ),
            ));
        }
        // Limit 9: an event that should be startable names a world marker.
        for e in in_stage.iter().filter(|e| a.reachable(e.index) && e.marker == 0 && e.goals.is_empty()) {
            out.push(Problem {
                limit: Some(9),
                severity: Warning,
                stage: Some(s),
                event: Some(e.index),
                place: named(e),
                title: "The event names no world marker".into(),
                detail: "it can open but has no marker (EV_nn) in the world, so it cannot be started".into(),
            });
        }
    }
    if d.messages.len() > INBOX {
        out.push(limit_problem(
            12,
            Warning,
            None,
            "The career".into(),
            "Too many messages",
            format!("{} messages; the inbox keeps {INBOX} and drops the rest", d.messages.len()),
        ));
    }
    if d.costs.categories.len() > COST_CATEGORIES {
        out.push(limit_problem(
            11,
            Warning,
            None,
            "The career".into(),
            "Too many cost categories",
            format!(
                "{} categories; the part unlocks look at {COST_CATEGORIES} and treat the others as always unlocked",
                d.costs.categories.len()
            ),
        ));
    }
}

/// Limits 1 and 2 for one stage.
fn stage_slots(d: &CareerData, a: &Analysis<'_>, s: u8, in_stage: &[&Event], out: &mut Vec<Problem>) {
    use Severity::{Error, Warning};
    let Some(def) = a.def(s) else { return };
    let open = &a.openable;
    // Candidates of each slot: unwon, unopened events the pick may take.
    let mut cands = [0usize; 11];
    for e in in_stage {
        if e.category == Category::Url || e.always || e.unlock == LAST_RACE {
            continue;
        }
        if let Some(slot) = e.slot() {
            cands[slot] += 1;
        }
    }
    let slot_names = ["circuit", "drag", "drift", "sprint", "street X", "SUV"];
    for (slot, &n) in cands.iter().enumerate() {
        if n <= SLOT_CANDIDATES {
            continue;
        }
        let what = if slot == 5 {
            "SUV".to_string()
        } else if slot < 5 {
            slot_names[slot].to_string()
        } else {
            format!("sponsor {}", slot_names[slot - 6])
        };
        out.push(limit_problem(
            2,
            // Observed: 33 candidates loaded, 34 crashed; the array holds 32.
            if n > SLOT_CANDIDATES + 1 { Error } else { Warning },
            Some(s),
            stage_place(s),
            "Too many events in one slot",
            format!(
                "{n} {what} events in the stage; the pick's array holds {SLOT_CANDIDATES} and the original crashes entering the world with 34"
            ),
        ));
    }
    // Open events at the most: slot places, always-open and URL events.
    let mut slots_total = 0usize;
    for (slot, &n) in cands.iter().enumerate() {
        let cap = match slot {
            0..=4 => def.caps[slot],
            5 => {
                if d.suvs.is_empty() {
                    0
                } else {
                    def.caps[5]
                }
            }
            k => {
                let kind =
                    [EventKind::Circuit, EventKind::Drag, EventKind::Drift, EventKind::Sprint, EventKind::StreetX]
                        [k - 6];
                let probe = in_stage.iter().find(|e| e.category == Category::Sponsor && e.kind == kind);
                match probe.map(|e| a.sponsor_places(s, e.kind, open)) {
                    Some(Ok(p)) => p.min(i8::MAX as usize) as i8,
                    _ => 0,
                }
            }
        };
        slots_total += match cap {
            0 => 0,
            -1 => n,
            c => n.min(c as usize),
        };
    }
    let always = in_stage.iter().filter(|e| e.always).count();
    let always = match def.always_cap {
        -1 => always,
        c => always.min(c.max(0) as usize),
    };
    let urls = in_stage.iter().filter(|e| e.category == Category::Url && e.unlock != LAST_RACE).count();
    if slots_total > OPEN_EVENTS {
        out.push(limit_problem(
            1,
            Error,
            Some(s),
            stage_place(s),
            "More events open at once than the open list holds",
            format!(
                "up to {slots_total} slot events open at once and the list holds {OPEN_EVENTS}: the original loops forever filling the slots (observed: the game freezes on the loading screen)"
            ),
        ));
    } else if slots_total + always + urls > OPEN_EVENTS {
        out.push(limit_problem(
            1,
            Warning,
            Some(s),
            stage_place(s),
            "More events open at once than the open list holds",
            format!(
                "up to {slots_total} slot, {always} always-open and {urls} URL events open at once; the list holds {OPEN_EVENTS} and the always-open and URL ones past it are dropped"
            ),
        ));
    }
}

impl<'a> Analysis<'a> {
    /// The career data the analysis reads.
    pub fn data(&self) -> &'a CareerData {
        self.d
    }
}

#[cfg(test)]
mod tests;

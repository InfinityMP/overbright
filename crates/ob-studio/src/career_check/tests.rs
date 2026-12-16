//! The reachability check on small careers built in the test: a native-like shape that must come out clean, and one
//! seeded case for an unreachable event and for each observed limit (docs/modding/career.md).

use super::*;
use ob_menus::frontend::career::{Milestone, Opponent, Sponsor};

fn event(index: usize, stage: u8, kind: EventKind, category: Category) -> Event {
    Event {
        index,
        name: format!("S{stage}_EVENT_{index}"),
        movie: String::new(),
        won_movie: String::new(),
        kind,
        category,
        stage,
        track: 4000,
        variant: 0,
        laps: 2,
        reward: 1000,
        marker: 0x1000 + index as u32,
        unlock: 0x9000_0000 + index as u32,
        tier: 0,
        suv: false,
        requirement: 0,
        always: false,
        traffic: 0,
        throttle: 0,
        races: vec![],
        opponents: Vec::<Opponent>::new(),
        goals: vec![],
        sender: 0,
    }
}

fn stage(n: u8) -> StageDef {
    StageDef { stage: n, caps: [1, 1, 1, 1, 1, 0], always_cap: 0, final_event: 0, ..StageDef::default() }
}

fn career(events: Vec<Event>, stages: Vec<StageDef>) -> CareerData {
    CareerData {
        events,
        tracks: HashMap::new(),
        unlocks: vec![],
        makes: HashMap::new(),
        stages,
        sponsors: HashMap::new(),
        brands: vec![],
        milestones: vec![],
        suvs: Default::default(),
        costs: Default::default(),
        packages: vec![],
        shops: vec![],
        stat_ranges: [0.0; 30],
        tuning: vec![],
        messages: vec![],
        mag_triggers: vec![],
        banks: vec![],
    }
}

/// Stages 0 to 5, each with one circuit; the last race follows a URL race in stage 5. Stage 1 ends when all are won,
/// stages 2 to 5 end with their last URL event.
fn small() -> CareerData {
    let mut events = vec![];
    let mut stages = vec![stage(0)];
    for s in 1..=5u8 {
        let mut st = stage(s);
        let c = event(events.len(), s, EventKind::Circuit, Category::Normal);
        events.push(c);
        if s == 5 {
            let mut u = event(events.len(), s, EventKind::Circuit, Category::Url);
            u.tier = 3;
            u.requirement = 1 << 16;
            let uh = u.unlock;
            events.push(u);
            let mut last = event(events.len(), s, EventKind::Circuit, Category::Normal);
            last.unlock = LAST_RACE;
            last.requirement = uh;
            st.final_event = LAST_RACE;
            events.push(last);
        }
        stages.push(st);
    }
    career(events, stages)
}

fn limits(r: &Report, n: u8) -> Vec<&Problem> {
    r.of_limit(n).collect()
}

#[test]
fn a_career_with_every_event_reachable_has_no_problems() {
    let r = check(&small());
    assert_eq!(r.problems, vec![], "{:#?}", r.problems);
    assert!(!r.not_checked.is_empty());
}

#[test]
fn an_unreachable_event_is_named_with_its_reason_and_blocks_a_stage_without_a_final_event() {
    // A drag event in stage 1 whose cap is 0: nothing ever picks it; stage 1 has no final event, so it also never ends.
    let mut d = small();
    let mut st = stage(1);
    st.caps[1] = 0;
    d.stages[1] = st;
    let drag = event(d.events.len(), 1, EventKind::Drag, Category::Normal);
    let id = drag.index;
    d.events.push(drag);
    let r = check(&d);
    let p = r.of_event(id).next().expect("the drag event");
    assert_eq!(p.severity, Severity::Error);
    assert!(p.detail.contains("0 drag events"), "{}", p.detail);
    let s = r.problems.iter().find(|p| p.event.is_none() && p.stage == Some(1)).expect("stage 1 cannot end");
    assert!(s.detail.contains("S1_EVENT_7"), "{}", s.detail);
    // Everything after stage 1 is shut, and the answer says why.
    let why = Analysis::new(&d).why(2);
    assert!(!why.reachable);
    assert!(why.reasons.iter().any(|x| x.blocks && x.text.contains("never reached")), "{why:?}");
    // A reachable event says what opens it.
    let ok = Analysis::new(&d).why(0);
    assert!(ok.reachable && ok.reasons.iter().any(|x| !x.blocks && x.text.contains("circuit")), "{ok:?}");
}

/// "Why is this locked" names the rule a lock breaks, not only the numbers (#183, moving places): the line is the reason, the
/// rule by name and, where the trace has one, the limit's number.
#[test]
fn a_lock_names_the_rule_it_breaks() {
    use crate::career_check::rule;
    let mut d = small();
    let mut st = stage(1);
    st.caps[1] = 0;
    d.stages[1] = st;
    let drag = event(d.events.len(), 1, EventKind::Drag, Category::Normal);
    let id = drag.index;
    d.events.push(drag);
    let a = Analysis::new(&d);
    let lines: Vec<String> = a.why(id).reasons.iter().filter(|r| r.blocks).map(|r| r.line()).collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("0 drag events at once"), "{}", lines[0]);
    assert!(lines[0].contains(&format!("rule: {}", rule::SLOT_CAP)), "{}", lines[0]);
    // A later stage's event is shut because the stage before it cannot end, and says that rule.
    let later: Vec<String> = a.why(2).reasons.iter().filter(|r| r.blocks).map(|r| r.line()).collect();
    assert!(later.iter().any(|l| l.contains(&format!("rule: {}", rule::STAGE_REACHED))), "{later:?}");
    // A lock that cites a limit shows its number after the rule; a line that says how an event opens has no rule.
    d.stages[1].caps[1] = 1;
    d.stages[2].caps[0] = 5;
    let mut e = event(d.events.len(), 2, EventKind::Circuit, Category::Url);
    e.tier = 3;
    e.requirement = 40 << 16;
    let id = e.index;
    d.events.push(e);
    let a = Analysis::new(&d);
    let limited = a.why(id).reasons.into_iter().find(|r| r.limit == Some(4)).expect("limit 4").line();
    assert!(limited.contains(rule::WIN_FILE) && limited.ends_with("(limit 4)"), "{limited}");
    let opens = a.why(0).reasons.into_iter().find(|r| !r.blocks).unwrap();
    assert_eq!(opens.line(), opens.text);
}

#[test]
fn an_suv_event_needs_an_suv_and_a_cap() {
    let mut d = small();
    let mut e = event(d.events.len(), 1, EventKind::Circuit, Category::Normal);
    e.suv = true;
    let id = e.index;
    d.events.push(e);
    assert!(check(&d).of_event(id).next().unwrap().detail.contains("no car of the career is an SUV"));
    d.suvs.insert("HUMMER".into());
    assert!(check(&d).of_event(id).next().unwrap().detail.contains("0 SUV events"));
    d.stages[1].caps[5] = 1;
    assert!(check(&d).of_event(id).next().is_none());
}

#[test]
fn a_sponsor_event_needs_an_offered_sponsor_that_lists_its_type() {
    let mut d = small();
    let e = event(d.events.len(), 2, EventKind::Sprint, Category::Sponsor);
    let id = e.index;
    d.events.push(e);
    assert!(check(&d).of_event(id).next().unwrap().detail.contains("no sponsor of stage 2"));
    d.sponsors.insert(7, Sponsor { name: "NOS".into(), races: [4, 0, 0, 0], hash: 7, ..Sponsor::default() });
    d.stages[2].sponsors = vec![7];
    d.stages[2].sponsor_wins = [1, 0, 0, 0, 0];
    assert!(check(&d).of_event(id).next().is_none(), "{:?}", check(&d).problems);
    // Offered only after wins the stage cannot give.
    d.stages[2].sponsor_wins = [3, 0, 0, 0, 0];
    assert!(check(&d).of_event(id).next().unwrap().detail.contains("after 3 normal wins"));
    // A sponsor that lists another type does not help.
    d.stages[2].sponsor_wins = [0; 5];
    d.sponsors.get_mut(&7).unwrap().races = [1, 0, 0, 0];
    assert!(check(&d).of_event(id).next().unwrap().detail.contains("no sponsor of stage 2 lists a sprint"));
}

#[test]
fn always_open_events_need_a_non_zero_limit_and_url_events_count_only_their_own_stage() {
    let mut d = small();
    let mut h = event(d.events.len(), 2, EventKind::Circuit, Category::Normal);
    h.always = true;
    let id = h.index;
    d.events.push(h);
    // The stage's circuit slot cap is 1, so the always-open event still opens through the slot route; zero both.
    assert!(check(&d).of_event(id).next().is_none());
    d.stages[2].caps[0] = 0;
    assert!(check(&d).of_event(id).next().is_some());
    d.stages[2].always_cap = 4;
    assert!(check(&d).of_event(id).next().is_none());
    // A URL event asking for 2 normal wins in stage 3: stage 3 has one, stage 2's do not count.
    let mut u = event(d.events.len(), 3, EventKind::Circuit, Category::Url);
    u.tier = 3;
    u.requirement = 2 << 16;
    let uid = u.index;
    d.events.push(u);
    let p = check(&d);
    assert!(p.of_event(uid).next().unwrap().detail.contains("only 1 can be won"), "{:?}", p.problems);
}

#[test]
fn the_last_race_follows_its_url_event_and_must_exist() {
    let mut d = small();
    let last = d.events.iter().position(|e| e.unlock == LAST_RACE).unwrap();
    // Missing (limit 5): the hash is changed.
    d.events[last].unlock = 0x1234;
    let r = check(&d);
    let p = limits(&r, 5);
    assert!(p.iter().any(|p| p.severity == Severity::Error && p.detail.contains("0x04CCE3E1")), "{:?}", r.problems);
    // Present but its URL event is gone: it never opens.
    d.events[last].unlock = LAST_RACE;
    d.events[last].requirement = 0xDEAD;
    assert!(check(&d).of_event(last).next().unwrap().detail.contains("no such event"));
}

#[test]
fn a_stage_must_be_defined_and_numbered_within_the_records() {
    let mut d = small();
    d.stages.retain(|s| s.stage != 3);
    let r = check(&d);
    assert_eq!(limits(&r, 6).iter().filter(|p| p.event.is_none()).count(), 1);
    assert!(r.of_event(2).next().unwrap().detail.contains("no stage definition"));
    let mut d = small();
    d.events.push(event(d.events.len(), 8, EventKind::Circuit, Category::Normal));
    d.stages.push(stage(8));
    assert!(!limits(&check(&d), 7).is_empty());
}

/// Native shape for the limits: a stage with caps of -1 and many events.
fn crowded(circuits: usize, sprints: usize, street: usize) -> CareerData {
    let mut d = small();
    d.stages[1].caps = [-1, 1, 1, -1, -1, 0];
    for (n, kind) in [(circuits, EventKind::Circuit), (sprints, EventKind::Sprint), (street, EventKind::StreetX)] {
        for _ in 0..n {
            let e = event(d.events.len(), 1, kind, Category::Normal);
            d.events.push(e);
        }
    }
    d
}

#[test]
fn limit_1_more_than_64_events_open_at_once_is_an_endless_loop() {
    // Observed: 26 + 26 + 25 with the caps at -1 froze the game; 15 of each opened 49.
    let r = check(&crowded(14, 15, 15));
    assert!(limits(&r, 1).is_empty(), "{:?}", r.problems);
    let r = check(&crowded(25, 25, 24));
    let p = limits(&r, 1);
    assert_eq!(p.len(), 1, "{:?}", r.problems);
    assert_eq!(p[0].severity, Severity::Error);
    assert!(p[0].detail.contains("loops forever"));
}

#[test]
fn limit_1_always_open_and_url_events_past_64_are_only_dropped() {
    let mut d = small();
    d.stages[2].always_cap = -1;
    for _ in 0..70 {
        let mut e = event(d.events.len(), 2, EventKind::Circuit, Category::Normal);
        e.always = true;
        d.events.push(e);
    }
    let r = check(&d);
    let p = limits(&r, 1);
    assert_eq!(p.len(), 1, "{:?}", r.problems);
    assert_eq!(p[0].severity, Severity::Warning);
}

#[test]
fn limit_2_a_slot_holds_32_candidates() {
    // The array holds 32; 33 loaded in the original, 34 crashed.
    let r = check(&crowded(0, 0, 31));
    assert!(limits(&r, 2).is_empty());
    let r = check(&crowded(0, 0, 32));
    assert!(limits(&r, 2).is_empty(), "{:?}", r.problems);
    let r = check(&crowded(0, 0, 33));
    assert_eq!(limits(&r, 2)[0].severity, Severity::Warning);
    let r = check(&crowded(0, 0, 34));
    assert_eq!(limits(&r, 2)[0].severity, Severity::Error);
}

#[test]
fn limit_3_the_visit_table_holds_384_entries() {
    let mut d = small();
    let n = d.events.len();
    for i in 0..(VISIT_ENTRIES - n) {
        d.milestones.push(Milestone {
            name: format!("M{i}"),
            hash: 1,
            stage: 1,
            required: false,
            kind: 1,
            cover: 0,
            spot: 0,
            rating: 0.0,
            offer: 0,
            offer_at: 0,
            cash: 0,
        });
    }
    assert!(limits(&check(&d), 3).is_empty());
    d.milestones.push(d.milestones[0].clone());
    let r = check(&d);
    assert_eq!(limits(&r, 3).len(), 1);
    assert!(limits(&r, 3)[0].detail.contains("385"));
}

#[test]
fn limit_4_a_requirement_past_the_list_a_stage_files_is_never_met() {
    let mut d = small();
    let uh = d.events.iter().find(|e| e.category == Category::Url).unwrap().index;
    d.events[uh].requirement = 36 << 16;
    let r = check(&d);
    assert!(!limits(&r, 4).is_empty(), "{:?}", r.problems);
    d.events[uh].tier = 4;
    d.events[uh].requirement = (11 << 24) | (5 << 16) | 1 << 8;
    let r = check(&d);
    assert_eq!(limits(&r, 4).len(), 1);
    assert!(limits(&r, 4)[0].detail.contains("11 URL wins"));
}

#[test]
fn limit_15_a_hash_used_twice_shares_one_visit_entry() {
    let mut d = small();
    d.events[1].unlock = d.events[0].unlock;
    let r = check(&d);
    assert_eq!(limits(&r, 15).len(), 1);
    assert_eq!(limits(&r, 15)[0].event, Some(1));
}

#[test]
fn limit_9_a_reachable_event_without_a_marker_is_noted() {
    let mut d = small();
    d.events[0].marker = 0;
    let r = check(&d);
    assert_eq!(limits(&r, 9).len(), 1);
    assert_eq!(limits(&r, 9)[0].severity, Severity::Warning);
}

/// The game's own career has no error.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_games_own_career_passes() {
    let root = crate::testkit::game_root();
    let d = CareerData::load(&root).unwrap();
    let r = check(&d);
    let errors: Vec<_> = r.problems.iter().filter(|p| p.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:#?}");
    assert!(r.problems.is_empty(), "{:#?}", r.problems);
}

#[test]
fn requirement_kinds_0_to_2_of_plain_and_sponsor_events_gate_nothing() {
    // The original's data puts "after event X" (kind 0, +0x10 an event hash), "after stage N" (kind 1) and the stage-2
    // sponsor races' groups (kind 2) here; only a URL event's kind and the last race's requirement are read
    // (docs/formats/career-2.md). Whatever they hold, the same events open, and the board names no event to win first.
    let mut d = small();
    let stage5_url = d.events.iter().find(|e| e.stage == 5 && e.category == Category::Url).unwrap().unlock;
    for (i, e) in d.events.iter_mut().enumerate() {
        if e.category == Category::Url || e.unlock == LAST_RACE {
            continue;
        }
        e.tier = (i % 3) as u8;
        e.requirement = if e.tier == 0 { stage5_url } else { 0x7F7F_7F7F };
    }
    let r = check(&d);
    assert_eq!(r.problems, vec![], "{:#?}", r.problems);
    assert!(r.not_checked.iter().all(|t| !t.contains("kinds 0 to 2")), "{:?}", r.not_checked);

    use crate::career_board::{CareerSource, GameCareer, LinkKind};
    let last_race = d.events.iter().find(|e| e.unlock == LAST_RACE).unwrap().index;
    let board = GameCareer::from_data(d).board();
    for c in board.stages.iter().flat_map(|s| &s.cards) {
        let wins: Vec<_> = c.links.iter().filter(|l| l.kind == LinkKind::Needs && l.text.starts_with("win ")).collect();
        let last = c.id == last_race;
        assert_eq!(wins.len(), usize::from(last), "{}: {:?}", c.name, c.links);
    }
}

#[test]
fn more_photo_shoots_in_a_stage_than_its_record_lists_change_nothing() {
    // Limit 14: a stage record lists six photo shoots and nothing reads the list; the original's stages 4 and 5 have
    // 9 and 12 milestones. Twelve in one stage are no finding and nothing the check leaves out.
    let mut d = small();
    for i in 0..12u32 {
        d.milestones.push(Milestone {
            name: format!("STAGE_5_SHOW_{i}_PICTURE"),
            hash: 0x5000 + i,
            stage: 5,
            required: false,
            kind: if i % 2 == 0 { 1 } else { 3 },
            cover: 0,
            spot: 0,
            rating: 0.0,
            offer: 0,
            offer_at: 0,
            cash: 500,
        });
    }
    let r = check(&d);
    assert_eq!(r.problems, vec![], "{:#?}", r.problems);
    assert!(limits(&r, 14).is_empty());
    assert!(r.not_checked.iter().all(|t| !t.contains("limit 14")), "{:?}", r.not_checked);
}

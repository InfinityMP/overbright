//! The career board on the command line (docs/modding/studio.md, "Career board"): `career show` lists the career's
//! stages with each event, what opens it and what it gives, as the Studio Career board shows them. Read-only.

use serde_json::{Value, json};

use super::{Done, Env, FAILED, OK, USAGE, args, fail, game_root};
use crate::career_board::{CareerSource, GameCareer, LinkKind};
use crate::career_check::Severity;

fn kind(k: LinkKind) -> &'static str {
    match k {
        LinkKind::Needs => "needs",
        LinkKind::Unlocks => "gives",
        LinkKind::Ends => "ends",
        LinkKind::Goal => "goal",
        LinkKind::Locked => "locked",
        LinkKind::NotChecked => "not_checked",
    }
}

pub(super) fn show(line: &args::Line, env: &Env) -> Done {
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let board = match GameCareer::load(&root) {
        Ok(g) => g.board(),
        Err(e) => return fail(FAILED, format!("{e:#}")),
    };
    let stage: Option<u8> = match line.args.get("stage").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(s) => match s.parse() {
            Ok(n) => Some(n),
            Err(_) => return fail(USAGE, "--stage: a stage number, 0 to 5"),
        },
        None => None,
    };
    let event = line.args.get("event").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_ascii_uppercase);
    let (mut text, mut stages) = (vec![], vec![]);
    for st in board.stages.iter().filter(|s| stage.is_none_or(|n| n == s.stage)) {
        let cards: Vec<_> = st
            .cards
            .iter()
            .filter(|c| event.as_ref().is_none_or(|e| c.name.to_ascii_uppercase().contains(e)))
            .collect();
        if cards.is_empty() {
            continue;
        }
        text.push(format!("Stage {} ({} events)", st.stage, cards.len()));
        let mut docs = vec![];
        for c in cards {
            text.push(format!("  {} · {} · {} · {} laps · ${}", c.name, c.kind, c.track_name, c.laps, c.reward));
            for l in &c.links {
                text.push(format!("      {}: {}", kind(l.kind), l.text));
            }
            let links: Vec<Value> =
                c.links.iter().map(|l| json!({ "kind": kind(l.kind), "text": l.text, "to": l.to })).collect();
            docs.push(json!({
                "id": c.id, "name": c.name, "type": c.kind, "category": c.category, "track": c.track, "track_name": c.track_name,
                "laps": c.laps, "reward": c.reward, "links": links,
            }));
        }
        stages.push(json!({ "stage": st.stage, "events": docs }));
    }
    if stages.is_empty() {
        return fail(USAGE, "no event matches --stage and --event");
    }
    Done { code: OK, text, doc: json!({ "stages": stages }) }
}

/// `career check`: the reachability check's list, or one event's "why is this locked" with `--event`.
pub(super) fn check(line: &args::Line, env: &Env) -> Done {
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let game = match GameCareer::load(&root) {
        Ok(g) => g,
        Err(e) => return fail(FAILED, format!("{e:#}")),
    };
    if let Some(name) = line.args.get("event").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let board = game.board();
        let wanted = name.to_ascii_uppercase();
        let Some(card) = board.stages.iter().flat_map(|s| &s.cards).find(|c| c.name.to_ascii_uppercase() == wanted) else {
            return fail(USAGE, format!("no event named {name}"));
        };
        let mut text = vec![card.name.clone()];
        let mut lines = vec![];
        for l in card.links.iter().filter(|l| matches!(l.kind, LinkKind::Locked | LinkKind::Needs)) {
            text.push(format!("  {}: {}", kind(l.kind), l.text));
            lines.push(json!({ "kind": kind(l.kind), "text": l.text }));
        }
        let locked = card.links.iter().any(|l| l.kind == LinkKind::Locked);
        return Done { code: OK, text, doc: json!({ "event": card.name, "locked": locked, "lines": lines }) };
    }
    let report = game.report();
    let mut text = vec![];
    let mut docs = vec![];
    for p in &report.problems {
        let sev = if p.severity == Severity::Error { "error" } else { "warning" };
        let limit = p.limit.map_or(String::new(), |n| format!(" (limit {n})"));
        text.push(format!("{sev}: {}: {}{limit}: {}", p.place, p.title, p.detail));
        docs.push(json!({
            "severity": sev, "limit": p.limit, "stage": p.stage, "event": p.event, "place": p.place,
            "title": p.title, "detail": p.detail,
        }));
    }
    if report.problems.is_empty() {
        text.push("No problems.".into());
    }
    for n in &report.not_checked {
        text.push(format!("not checked: {n}"));
    }
    Done { code: OK, text, doc: json!({ "problems": docs, "errors": report.errors(), "not_checked": report.not_checked }) }
}

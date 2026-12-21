//! `ob-server admin state repair` (#1079): the admin's state file rebuilt from the audit log, for when it does not read
//! (the server then refuses to start and names this command).
//!
//! The audit log holds every action with its target, scope, length, actor and reason, and every undo and expiry, in
//! order. Replaying it as the hub took them ([`rebuild`]) gives back the bans and mutes of keys with their undo
//! bookkeeping, and the cases with their numbers, counts and notes' state. What the log cannot give back: cases that
//! only a chat report opened (reports are not audit lines) and their report counts, and mutes of connections without a
//! key (they ended with their connection anyway). Entries that ran out meanwhile end at the next start, as always.
//!
//! The server must be stopped (it holds the state in memory and would write over the repair). The old file is kept
//! beside the new one as `FILE.broken-<unix seconds>`; nothing is deleted. A `state-repair` line goes to the audit log.

use super::audit::{Audit, AuditLog};
use super::moderation::{
    ActionRec, AdminBan, AdminMute, Case, KEPT_ACTIONS, Prior, STATE_VERSION, State, read_state, write_state,
};
use ob_net_proto::admin::*;
use std::path::Path;

fn key_of(r: &AuditRow) -> Option<[u8; 32]> {
    match r.target.as_ref()?.who {
        Target::Key(k) => Some(k),
        Target::Conn { .. } => None,
    }
}

fn touch_case(s: &mut State, case: Option<u32>, key: [u8; 32], name: Option<&str>, t: u64) -> usize {
    if let Some(i) = s.cases.iter().position(|c| c.key == key) {
        let c = &mut s.cases[i];
        c.open = true;
        c.updated_ms = t;
        if let Some(n) = name {
            c.last_name = n.to_string();
        }
        return i;
    }
    let number = case.filter(|n| *n > 0 && !s.cases.iter().any(|c| c.case == *n)).unwrap_or(s.next_case.max(1));
    s.next_case = s.next_case.max(number + 1);
    s.cases.push(Case {
        case: number,
        key,
        last_name: name.unwrap_or_default().to_string(),
        opened_ms: t,
        updated_ms: t,
        open: true,
        reports: 0,
        actions: 0,
        last_action: None,
    });
    s.cases.len() - 1
}

/// The state the hub would hold after taking these audit lines (oldest first), as of the last line.
pub(crate) fn rebuild(rows: &[AuditRow]) -> State {
    let mut s = State { v: STATE_VERSION, next_case: 1, ..State::default() };
    for r in rows {
        let t = r.time_ms;
        let key = key_of(r);
        let name = r.target.as_ref().and_then(|x| x.name.clone());
        if r.act.is_action() {
            if let Some(k) = key {
                let i = touch_case(&mut s, r.case, k, name.as_deref(), t);
                s.cases[i].actions = s.cases[i].actions.saturating_add(1);
                s.cases[i].last_action = Some(r.seq);
            }
        }
        let reason = r.reason.clone().unwrap_or_else(|| Reason::default_for(Category::Other));
        let mut prior = None;
        match (r.act, key) {
            (Act::Ban, Some(k)) => {
                let scope = r.scope.unwrap_or(Scope::Server);
                if let Some(i) = s.bans.iter().position(|b| b.key == k && b.scope == scope) {
                    prior = Some(Prior::Ban(s.bans.remove(i)));
                }
                s.bans.push(AdminBan {
                    key: k,
                    scope,
                    until_ms: r.for_secs.map(|x| t.saturating_add(u64::from(x) * 1000)),
                    action: r.seq,
                    by: r.actor.clone(),
                    reason: reason.clone(),
                    since_ms: t,
                });
            }
            (Act::Unban, Some(k)) => {
                let scope = r.scope.unwrap_or(Scope::Server);
                if let Some(i) = s.bans.iter().position(|b| b.key == k && b.scope == scope) {
                    prior = Some(Prior::Ban(s.bans.remove(i)));
                }
            }
            (Act::Mute, Some(k)) => {
                if let Some(i) = s.mutes.iter().position(|m| m.key == k) {
                    prior = Some(Prior::Mute(s.mutes.remove(i)));
                }
                s.mutes.push(AdminMute {
                    key: k,
                    until_ms: t.saturating_add(u64::from(r.for_secs.unwrap_or(0)) * 1000),
                    action: r.seq,
                    by: r.actor.clone(),
                    reason: reason.clone(),
                    since_ms: t,
                    name: name.clone(),
                });
            }
            (Act::Unmute, Some(k)) => {
                if let Some(i) = s.mutes.iter().position(|m| m.key == k) {
                    prior = Some(Prior::Mute(s.mutes.remove(i)));
                }
            }
            // The entry in force then ran out (the hub writes the line as it takes the entry off).
            (Act::Expire, Some(k)) => match r.scope {
                Some(scope) => s.bans.retain(|b| !(b.key == k && b.scope == scope)),
                None => s.mutes.retain(|m| m.key != k),
            },
            (Act::Undo, _) => {
                let Some(of) = r.undo_of else { continue };
                let Some(rec) = s.actions.iter().find(|x| x.seq == of).cloned() else { continue };
                match rec.act {
                    Act::Ban => {
                        s.bans.retain(|b| b.action != of);
                        if let Some(Prior::Ban(b)) = rec.prior {
                            if b.until_ms.is_none_or(|u| u > t) {
                                s.bans.push(b);
                            }
                        }
                    }
                    Act::Mute => {
                        s.mutes.retain(|m| m.action != of);
                        if let Some(Prior::Mute(m)) = rec.prior {
                            if m.until_ms > t {
                                s.mutes.push(m);
                            }
                        }
                    }
                    Act::Unban => {
                        if let Some(Prior::Ban(b)) = rec.prior {
                            if b.until_ms.is_none_or(|u| u > t)
                                && !s.bans.iter().any(|x| x.key == b.key && x.scope == b.scope)
                            {
                                s.bans.push(b);
                            }
                        }
                    }
                    Act::Unmute => {
                        if let Some(Prior::Mute(m)) = rec.prior {
                            if m.until_ms > t && !s.mutes.iter().any(|x| x.key == m.key) {
                                s.mutes.push(m);
                            }
                        }
                    }
                    _ => {}
                }
                if let Some(x) = s.actions.iter_mut().find(|x| x.seq == of) {
                    x.undone_by = Some(r.seq);
                }
            }
            (Act::CaseNote | Act::CaseClose, _) => {
                if let Some(c) = s.cases.iter_mut().find(|c| Some(c.case) == r.case) {
                    c.updated_ms = t;
                    c.open = r.act == Act::CaseNote && c.open;
                } else if let (Some(k), Some(n)) = (key, r.case) {
                    let i = touch_case(&mut s, Some(n), k, name.as_deref(), t);
                    s.cases[i].open = r.act == Act::CaseNote;
                }
            }
            _ => {}
        }
        if r.act.is_action() && r.act != Act::Undo {
            if let Some(target) = r.target.clone() {
                s.actions.push(ActionRec {
                    seq: r.seq,
                    act: r.act,
                    time_ms: t,
                    undo_until_ms: r.undo_until_ms.unwrap_or(t),
                    target,
                    scope: r.scope,
                    case: r.case,
                    undone_by: None,
                    prior,
                });
                let over = s.actions.len().saturating_sub(KEPT_ACTIONS);
                s.actions.drain(..over);
            }
        }
    }
    s
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Rebuilds `state` from the audit log `audit` (its base name, `admin-audit.jsonl`) and writes it; the old file is
/// kept as `FILE.broken-<secs>`. A `state-repair` line by `actor` goes to the log. Returns the words to print.
pub fn repair(state: &Path, audit: &Path, actor: Actor) -> Result<String, String> {
    let log = AuditLog::open_read_only(audit).map_err(|e| e.to_string())?;
    let rows = log.all().map_err(|e| e.to_string())?;
    drop(log);
    let rebuilt = rebuild(&rows);
    let mut kept = None;
    if std::fs::symlink_metadata(state).is_ok() {
        let old_reads = read_state(state).is_ok();
        let to = state.with_file_name(format!(
            "{}.broken-{}",
            state.file_name().map_or("moderation.json".into(), |n| n.to_string_lossy().into_owned()),
            now_ms() / 1000
        ));
        std::fs::rename(state, &to).map_err(|e| format!("{}: cannot be put aside: {e}", state.display()))?;
        kept = Some((to, old_reads));
    }
    write_state(state, &rebuilt).map_err(|e| format!("{}: {e}", state.display()))?;
    let mut log = AuditLog::open(audit).map_err(|e| e.to_string())?;
    let note = format!(
        "rebuilt from {} audit lines: {} bans, {} mutes, {} cases",
        rows.len(),
        rebuilt.bans.len(),
        rebuilt.mutes.len(),
        rebuilt.cases.len()
    );
    let line = AuditRow {
        seq: 0,
        time_ms: now_ms(),
        actor,
        act: Act::StateRepair,
        target: None,
        scope: None,
        for_secs: None,
        reason: None,
        note: Some(admin_text_clean(&note, limits::NOTE_CHARS)),
        case: None,
        undo_of: None,
        undo_until_ms: None,
        affected: 0,
        undone_by: None,
    };
    let written =
        log.append(line).map_err(|e| format!("the state is rebuilt, but its audit line is not written: {e}"))?;
    let mut words = format!("{}: {note} (audit #{}).\n", state.display(), written.seq);
    if let Some((to, reads)) = kept {
        words.push_str(&format!(
            "The old file is kept as {}{}.\n",
            to.display(),
            if reads { " (it did read; compare before you delete it)" } else { "" }
        ));
    }
    words.push_str("Not rebuilt: cases opened only by a chat report, and report counts. Start the server again.\n");
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seq: u64, act: Act, key: u8, scope: Option<Scope>, for_secs: Option<u32>, undo_of: Option<u64>) -> AuditRow {
        AuditRow {
            seq,
            time_ms: 1_000_000 + seq * 1000,
            actor: Actor::Local { uid: 1000, user: "op".into() },
            act,
            target: Some(AuditTarget { who: Target::Key([key; 32]), fp: None, name: Some(format!("p{key}")) }),
            scope,
            for_secs,
            reason: Some(Reason::default_for(Category::Cheating)),
            note: None,
            case: Some(u32::from(key)),
            undo_of,
            undo_until_ms: Some(1_000_000 + seq * 1000 + 600_000),
            affected: 0,
            undone_by: None,
        }
    }

    #[test]
    fn the_log_replays_into_the_same_bans_mutes_and_cases() {
        let rows = vec![
            row(1, Act::Ban, 1, Some(Scope::Server), Some(86_400), None),
            // A longer ban over it, then undone: the first comes back.
            row(2, Act::Ban, 1, Some(Scope::Server), Some(7 * 86_400), None),
            row(3, Act::Undo, 1, Some(Scope::Server), None, Some(2)),
            row(4, Act::Mute, 2, None, Some(3600), None),
            row(5, Act::Unmute, 2, None, None, None),
            row(6, Act::Ban, 3, Some(Scope::Chat), None, None),
            row(7, Act::Unban, 3, Some(Scope::Chat), None, None),
            row(8, Act::Undo, 3, Some(Scope::Chat), None, Some(7)),
            row(9, Act::Kick, 4, None, Some(600), None),
            row(10, Act::Mute, 5, None, Some(60), None),
            AuditRow {
                actor: Actor::Server,
                reason: None,
                undo_until_ms: None,
                ..row(11, Act::Expire, 5, None, None, None)
            },
            AuditRow {
                act: Act::CaseClose,
                reason: None,
                note: Some("done".into()),
                ..row(12, Act::CaseClose, 4, None, None, None)
            },
        ];
        let s = rebuild(&rows);
        assert_eq!(s.bans.len(), 2, "{:?}", s.bans);
        let b1 = s.bans.iter().find(|b| b.key == [1; 32]).unwrap();
        assert_eq!((b1.action, b1.until_ms), (1, Some(1_001_000 + 86_400_000)));
        let b3 = s.bans.iter().find(|b| b.key == [3; 32]).unwrap();
        assert_eq!((b3.scope, b3.until_ms, b3.action), (Scope::Chat, None, 6));
        assert!(s.mutes.is_empty(), "{:?}", s.mutes);
        assert_eq!(s.actions.iter().find(|a| a.seq == 2).unwrap().undone_by, Some(3));
        assert_eq!(s.actions.iter().find(|a| a.seq == 7).unwrap().undone_by, Some(8));
        // Cases keep the numbers the log names; the closed one is closed; counts follow the actions.
        let c1 = s.cases.iter().find(|c| c.key == [1; 32]).unwrap();
        assert_eq!((c1.case, c1.actions, c1.last_action, c1.open), (1, 3, Some(3), true));
        let c4 = s.cases.iter().find(|c| c.key == [4; 32]).unwrap();
        assert_eq!((c4.case, c4.open, c4.last_name.as_str()), (4, false, "p4"));
        assert_eq!(s.next_case, 6);
    }
}

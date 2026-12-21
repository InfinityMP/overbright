//! The moderation core on the hub with a fake clock (#1079): each action and its undo, expiry on each path, the
//! moderator's ceiling, reason rules, rate limits, keyless targets, a failing audit log, the state file across a
//! restart, the operator's files shown and never edited, and paging of every list.

use super::audit::{Anchor, Audit, AuditError, Verified};
use super::moderation::*;
use super::*;
use crate::hub::{Hub, Out, ServerConfig};
use ob_net::player_key::{PlayerKey, prove_room_key};
use ob_net_proto::admin::*;
use ob_net_proto::*;
use std::sync::{Arc, Mutex};

const MS: u64 = 1000;
const S: u64 = 1_000_000;
/// The wall clock at the hub's time 0.
const T0: u64 = 1_800_000_000_000;

fn binding(c: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&c.to_le_bytes());
    b[31] = 0x76;
    b
}

fn owner() -> AdminCaller {
    AdminCaller { role: Role::Owner, actor: Actor::Local { uid: 1000, user: "ob-server".into() } }
}

fn moderator(uid: u32) -> AdminCaller {
    AdminCaller { role: Role::Moderate, actor: Actor::Local { uid, user: format!("mod{uid}") } }
}

fn watcher() -> AdminCaller {
    AdminCaller { role: Role::Watch, actor: Actor::Local { uid: 2000, user: "watch".into() } }
}

fn why(c: Category) -> Reason {
    Reason::default_for(c)
}

fn key_n(n: u8) -> [u8; 32] {
    let mut k = [n; 32];
    k[0] = 0xA0;
    k
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
    audit: SharedAudit,
    next_id: u32,
}

impl T {
    fn with(cfg: ServerConfig, admin: AdminConfig) -> Self {
        let audit = SharedAudit::default();
        let mut hub = Hub::new(cfg);
        hub.admin_clock(0, T0);
        let a = Admin::open(admin).unwrap().with_audit(Box::new(audit.clone()));
        hub.set_admin(a, 0);
        T { hub, now: 0, log: Vec::new(), audit, next_id: 1 }
    }

    fn new() -> Self {
        Self::with(ServerConfig { world: true, max_players: 512, ..ServerConfig::default() }, AdminConfig::default())
    }

    fn pump(&mut self) {
        self.log.extend(self.hub.drain());
    }

    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.pump();
    }

    /// A world player on connection `c`, with a proven key when given.
    fn enter(&mut self, c: u64, name: &str, key: Option<&PlayerKey>) {
        self.hub.connect(c, self.now);
        self.hub.bind(c, binding(c));
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        let profile = Profile { name: name.into(), car: 1, color: 0 };
        self.ctl(
            c,
            ClientMsg::JoinWorld { profile, resume: None, instance: None, features: features::WORLD | features::CHAT },
        );
        if let Some(k) = key {
            self.ctl(c, ClientMsg::ChatKey(prove_room_key(k, &binding(c))));
        }
    }

    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => {
                mine.push(m.clone());
                false
            }
            _ => true,
        });
        mine
    }

    fn tick(&mut self, at: u64) {
        self.now = self.now.max(at);
        self.hub.tick(self.now);
        self.pump();
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn ask(&mut self, who: &AdminCaller, f: impl FnOnce(u32) -> AdminUp) -> AdminDown {
        self.now += MS;
        let id = self.id();
        let a = self.hub.admin_request(who, f(id), self.now);
        self.pump();
        a
    }

    fn ban(&mut self, who: &AdminCaller, key: [u8; 32], scope: Scope, for_secs: Option<u32>) -> AdminDown {
        self.ask(who, |id| AdminUp::Ban {
            id,
            target: Target::Key(key),
            scope,
            for_secs,
            reason: why(Category::Cheating),
        })
    }

    fn connected(&self, c: u64) -> bool {
        self.hub.conns.contains_key(&c)
    }

    fn since(&self, c: u64) -> u64 {
        self.hub.conns[&c].since_ms
    }
}

/// The audit log in memory, shared with the test so it can read the lines and make writes fail.
#[derive(Clone, Default)]
struct SharedAudit(Arc<Mutex<super::audit::MemoryAudit>>);

impl SharedAudit {
    fn lines(&self) -> Vec<AuditRow> {
        self.0.lock().unwrap().rows.clone()
    }
    fn set_fail(&self, fail: bool) {
        self.0.lock().unwrap().fail = fail;
    }
}

impl Audit for SharedAudit {
    fn append(&mut self, row: AuditRow) -> Result<AuditRow, AuditError> {
        self.0.lock().unwrap().append(row)
    }
    fn failing(&self) -> bool {
        self.0.lock().unwrap().failing()
    }
    fn next_seq(&self) -> u64 {
        self.0.lock().unwrap().next_seq()
    }
    fn head(&self) -> Option<Anchor> {
        self.0.lock().unwrap().head()
    }
    fn page(&self, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Result<Vec<AuditRow>, AuditError> {
        self.0.lock().unwrap().page(before_seq, n, target)
    }
    fn find(&self, seq: u64) -> Result<Option<AuditRow>, AuditError> {
        self.0.lock().unwrap().find(seq)
    }
    fn all(&self) -> Result<Vec<AuditRow>, AuditError> {
        self.0.lock().unwrap().all()
    }
    fn verify(&self, anchors: &[Anchor], now_ms: u64) -> Verified {
        self.0.lock().unwrap().verify(anchors, now_ms)
    }
    fn tick(&mut self, now_ms: u64) {
        self.0.lock().unwrap().tick(now_ms)
    }
}

fn done(a: &AdminDown) -> (u64, u64, u16) {
    match a {
        AdminDown::Done { action, undo_until_ms, affected, .. } => (*action, *undo_until_ms, *affected),
        other => panic!("not done: {other:?}"),
    }
}

fn refused(a: &AdminDown) -> AdminRefusal {
    match a {
        AdminDown::Refused { why, .. } => why.clone(),
        other => panic!("not refused: {other:?}"),
    }
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ob-admin-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_kick_removes_with_the_category_words_bars_the_key_and_its_undo_lifts_the_bar() {
    let mut t = T::new();
    let k = PlayerKey::generate().unwrap();
    t.enter(1, "Racer", Some(&k));
    t.take(1);
    let a =
        t.ask(&moderator(7), |id| AdminUp::Kick { id, target: Target::Key(k.public()), reason: why(Category::Abuse) });
    let (seq, until, affected) = done(&a);
    assert_eq!(affected, 1);
    assert_eq!(until, T0 + t.now / 1000 + u64::from(DEFAULT_UNDO_SECS) * 1000, "the window is the default");
    let words = kick_text(Category::Abuse);
    assert!(
        t.take(1).contains(&ServerMsg::Kicked(KickReason::Other(words.clone()))),
        "the category's words, never the reason"
    );
    assert!(!words.contains(&why(Category::Abuse).text));
    assert!(!t.connected(1));
    // The audit line came first and names the target.
    let lines = t.audit.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].seq, lines[0].act), (seq, Act::Kick));
    assert_eq!(lines[0].target.as_ref().unwrap().name.as_deref(), Some("Racer"));
    // Back within the bar: barred.
    t.enter(2, "Racer", Some(&k));
    assert!(t.take(2).iter().any(|m| matches!(m, ServerMsg::Kicked(KickReason::Barred { .. }))));
    // Undo lifts the bar.
    let u = t.ask(&moderator(7), |id| AdminUp::Undo { id, action: seq, reason: why(Category::Other) });
    let (useq, _, _) = done(&u);
    assert_eq!(t.audit.lines().last().unwrap().undo_of, Some(seq));
    t.enter(3, "Racer", Some(&k));
    assert!(t.connected(3), "the bar is lifted");
    // The audit page shows who undid it; a second undo is refused.
    let page = t.ask(&watcher(), |id| AdminUp::Audit { id, before_seq: None, n: 20, target: None });
    let AdminDown::Audit { rows, head_seq, .. } = page else { panic!() };
    assert_eq!(head_seq, useq);
    assert_eq!(rows.iter().find(|r| r.seq == seq).unwrap().undone_by, Some(useq));
    let again = t.ask(&moderator(7), |id| AdminUp::Undo { id, action: seq, reason: why(Category::Other) });
    assert_eq!(refused(&again), AdminRefusal::AlreadyUndone);
}

#[test]
fn keyless_targets_take_a_kick_and_a_mute_but_a_ban_needs_a_key_and_a_left_target_is_named() {
    let mut t = T::new();
    t.enter(1, "NoKey", None);
    let since = t.since(1);
    let target = Target::Conn { conn: 1, since_ms: since };
    let b = t.ask(&owner(), |id| AdminUp::Ban {
        id,
        target,
        scope: Scope::Server,
        for_secs: Some(3600),
        reason: why(Category::Spam),
    });
    assert_eq!(refused(&b), AdminRefusal::NeedsKey);
    let stale = Target::Conn { conn: 1, since_ms: since + 1 };
    let s = t.ask(&owner(), |id| AdminUp::Kick { id, target: stale, reason: why(Category::Spam) });
    assert_eq!(refused(&s), AdminRefusal::TargetLeft, "a reused number never hits another player");
    let m = t.ask(&owner(), |id| AdminUp::Mute { id, target, for_secs: 600, reason: why(Category::Spam) });
    done(&m);
    let AdminDown::Mutes { total, rows, .. } = t.ask(&watcher(), |id| AdminUp::Mutes { id, from: 0, n: 40 }) else {
        panic!()
    };
    assert_eq!((total, rows[0].target), (1, Some(target)));
    let k = t.ask(&owner(), |id| AdminUp::Kick { id, target, reason: why(Category::Spam) });
    assert_eq!(done(&k).2, 1);
    assert!(!t.connected(1));
    t.tick(t.now + 100 * MS);
    let AdminDown::Mutes { total, .. } = t.ask(&watcher(), |id| AdminUp::Mutes { id, from: 0, n: 40 }) else {
        panic!()
    };
    assert_eq!(total, 0, "a keyless mute ends with its connection");
    // An offline key cannot be kicked.
    let off = t.ask(&owner(), |id| AdminUp::Kick { id, target: Target::Key(key_n(9)), reason: why(Category::Spam) });
    assert_eq!(refused(&off), AdminRefusal::NoSuchTarget);
}

#[test]
fn a_server_ban_removes_at_once_holds_at_every_proof_and_its_undo_lets_the_key_back() {
    let mut t = T::new();
    let k = PlayerKey::generate().unwrap();
    t.enter(1, "Racer", Some(&k));
    t.take(1);
    let a = t.ban(&moderator(7), k.public(), Scope::Server, Some(7 * 86_400));
    let (seq, _, affected) = done(&a);
    assert_eq!(affected, 1);
    assert!(t.take(1).contains(&ServerMsg::Kicked(KickReason::Banned)));
    t.enter(2, "Racer", Some(&k));
    assert!(t.take(2).contains(&ServerMsg::Kicked(KickReason::Banned)), "held at the next proof");
    let u = t.ask(&moderator(7), |id| AdminUp::Undo { id, action: seq, reason: why(Category::Other) });
    done(&u);
    t.enter(3, "Racer", Some(&k));
    assert!(t.connected(3));
    // A chat ban refuses lines and keeps the player on.
    let c = t.ban(&moderator(7), k.public(), Scope::Chat, Some(3600));
    done(&c);
    assert!(t.connected(3));
    t.take(3);
    t.ctl(3, ClientMsg::Chat { text: "hello".into() });
    assert!(t.take(3).contains(&ServerMsg::ChatRefused(ChatRefusal::Banned)));
    // Unban, and the undo of the unban puts it back.
    let un = t.ask(&moderator(7), |id| AdminUp::Unban {
        id,
        key: k.public(),
        scope: Scope::Chat,
        reason: why(Category::Other),
    });
    let (unseq, _, _) = done(&un);
    t.ctl(3, ClientMsg::Chat { text: "hello".into() });
    assert!(!t.take(3).iter().any(|m| matches!(m, ServerMsg::ChatRefused(_))));
    done(&t.ask(&moderator(7), |id| AdminUp::Undo { id, action: unseq, reason: why(Category::Other) }));
    t.ctl(3, ClientMsg::Chat { text: "hello".into() });
    assert!(t.take(3).contains(&ServerMsg::ChatRefused(ChatRefusal::Banned)));
}

#[test]
fn moderators_ban_for_30_days_at_most_and_only_the_owner_bans_for_good() {
    let mut t = T::new();
    let m = moderator(7);
    assert_eq!(refused(&t.ban(&m, key_n(1), Scope::Server, None)), AdminRefusal::TooLong { max_secs: 0 });
    assert_eq!(
        refused(&t.ban(&m, key_n(1), Scope::Server, Some(MODERATOR_MAX_BAN_SECS + 1))),
        AdminRefusal::TooLong { max_secs: MODERATOR_MAX_BAN_SECS }
    );
    done(&t.ban(&m, key_n(1), Scope::Server, Some(MODERATOR_MAX_BAN_SECS)));
    done(&t.ban(&owner(), key_n(2), Scope::Server, None));
    done(&t.ban(&owner(), key_n(3), Scope::Server, Some(ob_net_proto::admin::limits::MAX_BAN_SECS)));
    assert_eq!(refused(&t.ban(&watcher(), key_n(4), Scope::Server, Some(3600))), AdminRefusal::NotAllowed);
    let keys = t.ask(&m, |id| AdminUp::Keys { id });
    assert_eq!(refused(&keys), AdminRefusal::NotAllowed, "the keys list is the owner's");
    assert_eq!(t.audit.lines().len(), 3, "refusals write nothing");
}

#[test]
fn a_reason_is_required_and_cleaned_text_only_and_a_refusal_changes_nothing() {
    let mut t = T::new();
    let bad = Reason { category: Category::Other, text: "ab".into() };
    let a = t.ask(&owner(), |id| AdminUp::Ban {
        id,
        target: Target::Key(key_n(1)),
        scope: Scope::Server,
        for_secs: None,
        reason: bad,
    });
    assert_eq!(refused(&a), AdminRefusal::Invalid { field: ob_net_proto::admin::BadField::Reason });
    let ctl = Reason { category: Category::Other, text: "line\nbreak".into() };
    let b = t.ask(&owner(), |id| AdminUp::Ban {
        id,
        target: Target::Key(key_n(1)),
        scope: Scope::Server,
        for_secs: None,
        reason: ctl,
    });
    assert_eq!(refused(&b), AdminRefusal::Invalid { field: ob_net_proto::admin::BadField::Reason });
    assert!(Reason::new(Category::Other, "  ").is_err(), "an empty reason is never accepted");
    assert!(t.audit.lines().is_empty());
    assert!(t.hub.admin.state.bans.is_empty());
}

#[test]
fn when_the_audit_log_fails_an_action_is_refused_and_nothing_changes() {
    let mut t = T::new();
    let k = PlayerKey::generate().unwrap();
    t.enter(1, "Racer", Some(&k));
    t.audit.set_fail(true);
    for a in [
        t.ban(&owner(), k.public(), Scope::Server, None),
        t.ask(&owner(), |id| AdminUp::Kick { id, target: Target::Key(k.public()), reason: why(Category::Spam) }),
        t.ask(&owner(), |id| AdminUp::Mute {
            id,
            target: Target::Key(k.public()),
            for_secs: 600,
            reason: why(Category::Spam),
        }),
    ] {
        assert_eq!(refused(&a), AdminRefusal::AuditFailing);
    }
    assert!(t.connected(1), "nobody was removed");
    assert!(t.hub.admin.state.bans.is_empty() && t.hub.admin.state.mutes.is_empty());
    assert!(t.hub.admin.state.cases.is_empty(), "no case opened");
    assert!(t.hub.moderation.barred.is_empty());
    let AdminDown::Status { health, .. } = t.ask(&watcher(), |id| AdminUp::Status { id }) else { panic!() };
    assert!(health.warnings.contains(&HealthWarning::AuditWriteFailing));
    // Back again: the warning goes with the next good line.
    t.audit.set_fail(false);
    done(&t.ban(&owner(), k.public(), Scope::Server, None));
    let AdminDown::Status { health, .. } = t.ask(&watcher(), |id| AdminUp::Status { id }) else { panic!() };
    assert!(health.warnings.is_empty());
    // A server without an audit log takes no action at all.
    let mut bare = Hub::new(ServerConfig::default());
    let a = bare.admin_request(
        &owner(),
        AdminUp::Ban {
            id: 1,
            target: Target::Key(key_n(1)),
            scope: Scope::Server,
            for_secs: None,
            reason: why(Category::Spam),
        },
        0,
    );
    assert_eq!(refused(&a), AdminRefusal::AuditFailing);
}

#[test]
fn a_mute_refuses_chat_everywhere_and_unmute_and_undo_reverse_it() {
    let mut t = T::new();
    let k = PlayerKey::generate().unwrap();
    t.enter(1, "Racer", Some(&k));
    t.take(1);
    let m = t.ask(&moderator(7), |id| AdminUp::Mute {
        id,
        target: Target::Key(k.public()),
        for_secs: 600,
        reason: why(Category::Abuse),
    });
    let (mseq, _, _) = done(&m);
    t.ctl(1, ClientMsg::Chat { text: "hello".into() });
    assert!(t.take(1).contains(&ServerMsg::ChatRefused(ChatRefusal::Muted)));
    let AdminDown::Players { rows, .. } =
        t.ask(&watcher(), |id| AdminUp::Players { id, from: 0, n: 10, filter: PlayerFilter::default() })
    else {
        panic!()
    };
    assert_eq!(rows[0].muted_until, Some(T0 + (t.now - 2 * MS) / 1000 + 600_000));
    done(&t.ask(&moderator(7), |id| AdminUp::Undo { id, action: mseq, reason: why(Category::Other) }));
    t.ctl(1, ClientMsg::Chat { text: "hello".into() });
    assert!(!t.take(1).iter().any(|m| matches!(m, ServerMsg::ChatRefused(_))));
    // Mute, unmute, and the unmute's undo puts the mute back.
    done(&t.ask(&moderator(7), |id| AdminUp::Mute {
        id,
        target: Target::Key(k.public()),
        for_secs: 600,
        reason: why(Category::Abuse),
    }));
    let um = t.ask(&moderator(7), |id| AdminUp::Unmute {
        id,
        target: Target::Key(k.public()),
        reason: why(Category::Other),
    });
    let (useq, _, _) = done(&um);
    assert!(t.hub.admin.state.mutes.is_empty());
    done(&t.ask(&moderator(7), |id| AdminUp::Undo { id, action: useq, reason: why(Category::Other) }));
    t.ctl(1, ClientMsg::Chat { text: "hello".into() });
    assert!(t.take(1).contains(&ServerMsg::ChatRefused(ChatRefusal::Muted)));
    let none =
        t.ask(&moderator(7), |id| AdminUp::Unmute { id, target: Target::Key(key_n(5)), reason: why(Category::Other) });
    assert_eq!(refused(&none), AdminRefusal::NoSuchTarget);
}

#[test]
fn the_undo_window_is_the_moderators_and_the_owner_undoes_later() {
    let mut t = T::new();
    let (a, _, _) = done(&t.ban(&moderator(7), key_n(1), Scope::Server, Some(86_400)));
    let (b, _, _) = done(&t.ban(&moderator(7), key_n(2), Scope::Server, Some(86_400)));
    t.tick(t.now + u64::from(DEFAULT_UNDO_SECS) * S + S);
    let late = t.ask(&moderator(7), |id| AdminUp::Undo { id, action: a, reason: why(Category::Other) });
    assert_eq!(refused(&late), AdminRefusal::UndoExpired);
    // After the window a moderator lifts it with the plain opposite.
    done(&t.ask(&moderator(7), |id| AdminUp::Unban {
        id,
        key: key_n(1),
        scope: Scope::Server,
        reason: why(Category::Other),
    }));
    done(&t.ask(&owner(), |id| AdminUp::Undo { id, action: b, reason: why(Category::Other) }));
    assert!(t.hub.admin.state.bans.is_empty());
    let nope = t.ask(&owner(), |id| AdminUp::Undo { id, action: 999, reason: why(Category::Other) });
    assert_eq!(refused(&nope), AdminRefusal::NoSuchAction);
}

#[test]
fn timed_bans_and_mutes_expire_on_the_tick_at_the_start_and_on_a_reload() {
    // On the tick.
    let mut t = T::new();
    let k = PlayerKey::generate().unwrap();
    let (seq, _, _) = done(&t.ban(&owner(), k.public(), Scope::Server, Some(60)));
    done(&t.ask(&owner(), |id| AdminUp::Mute {
        id,
        target: Target::Key(key_n(3)),
        for_secs: 60,
        reason: why(Category::Spam),
    }));
    t.tick(t.now + 59 * S);
    assert_eq!(t.hub.admin.state.bans.len(), 1);
    t.tick(t.now + 2 * S);
    assert!(t.hub.admin.state.bans.is_empty() && t.hub.admin.state.mutes.is_empty());
    let exp: Vec<AuditRow> = t.audit.lines().into_iter().filter(|r| r.act == Act::Expire).collect();
    assert_eq!(exp.len(), 2);
    assert_eq!((exp[0].target.as_ref().unwrap().who, exp[0].actor.clone()), (Target::Key(k.public()), Actor::Server));
    assert_eq!(exp[0].undo_of, None, "an expiry is not an undo");
    let AdminDown::Audit { rows, .. } =
        t.ask(&watcher(), |id| AdminUp::Audit { id, before_seq: None, n: 20, target: None })
    else {
        panic!()
    };
    assert_eq!(rows.iter().find(|r| r.seq == seq).unwrap().undone_by, None);
    t.enter(1, "Racer", Some(&k));
    assert!(t.connected(1), "the ban ended");

    // At the start: a state file written before a stop, read after the ban's end.
    let dir = tmp("expiry");
    let path = dir.join("moderation.json");
    let cfg = AdminConfig { state: Some(path.clone()), ..AdminConfig::default() };
    let mut t = T::with(ServerConfig::default(), cfg.clone());
    done(&t.ban(&owner(), key_n(1), Scope::Server, Some(60)));
    done(&t.ban(&owner(), key_n(2), Scope::Server, None));
    let mut hub = Hub::new(ServerConfig::default());
    hub.admin_clock(0, T0 + 3_600_000);
    let audit = SharedAudit::default();
    hub.set_admin(Admin::open(cfg).unwrap().with_audit(Box::new(audit.clone())), 0);
    assert_eq!(hub.admin.state.bans.len(), 1, "the timed ban ran out while the server was off");
    assert_eq!(hub.admin.state.bans[0].key, key_n(2));
    assert_eq!(audit.lines()[0].act, Act::Expire);
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(on_disk.contains(&format!("a0{}", "01".repeat(31))), "written before the stop: {on_disk}");
    assert!(on_disk.contains("\"v\":1"));

    // On a reload of the operator's ban file.
    let mut t = T::new();
    done(&t.ban(&owner(), key_n(1), Scope::Chat, Some(60)));
    t.now += 61 * S;
    t.hub.set_moderation(&crate::trust::Moderation::default(), t.now);
    assert!(t.hub.admin.state.bans.is_empty());
}

#[test]
fn the_state_file_survives_a_restart_and_a_bad_one_stops_the_start() {
    let dir = tmp("restart");
    let path = dir.join("moderation.json");
    let cfg = AdminConfig { state: Some(path.clone()), ..AdminConfig::default() };
    let k = PlayerKey::generate().unwrap();
    {
        let mut t = T::with(ServerConfig { world: true, max_players: 64, ..ServerConfig::default() }, cfg.clone());
        done(&t.ban(&owner(), k.public(), Scope::Server, None));
        done(&t.ask(&owner(), |id| AdminUp::Mute {
            id,
            target: Target::Key(key_n(2)),
            for_secs: 3600,
            reason: why(Category::Spam),
        }));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let mut t = T::with(ServerConfig { world: true, max_players: 64, ..ServerConfig::default() }, cfg.clone());
    t.enter(1, "Racer", Some(&k));
    assert!(t.take(1).contains(&ServerMsg::Kicked(KickReason::Banned)), "the ban holds after the restart");
    let AdminDown::Bans { total, rows, .. } = t.ask(&watcher(), |id| AdminUp::Bans { id, from: 0, n: 40, scope: None })
    else {
        panic!()
    };
    assert_eq!(total, 1);
    assert!(matches!(rows[0].source, Source::Admin { .. }));
    assert_eq!(t.hub.admin.state.mutes.len(), 1);
    assert_eq!(t.hub.admin.state.cases.len(), 2, "the cases are kept too");
    // The undo bookkeeping too: the ban made before the restart is undone after it.
    let seq = t.hub.admin.state.bans[0].action;
    done(&t.ask(&owner(), |id| AdminUp::Undo { id, action: seq, reason: why(Category::Other) }));

    std::fs::write(&path, "{\"v\":1,\"bans\":[").unwrap();
    let e = Admin::open(cfg).err().unwrap();
    assert!(e.contains(&path.display().to_string()), "{e}");
}

#[test]
fn the_operators_own_bans_are_shown_with_their_file_and_line_and_never_edited() {
    let dir = tmp("files");
    let fa = crate::admin::moderation::fp(&key_n(1));
    let fb = crate::admin::moderation::fp(&key_n(2));
    let fc = crate::admin::moderation::fp(&key_n(3));
    let fd = crate::admin::moderation::fp(&key_n(4));
    let ban_file = dir.join("bans");
    let text = format!("# bans\n\n{fa} spam\nkick {fd}\n{fb}\n");
    std::fs::write(&ban_file, &text).unwrap();
    let cfg = ServerConfig {
        bans: vec![fc.clone()],
        chat_bans: vec![fd.clone(), fa.clone()],
        chat_ban_lines: vec![(fd.clone(), 4)],
        ..ServerConfig::default()
    };
    let mut t = T::with(cfg, AdminConfig { state: Some(dir.join("moderation.json")), ..AdminConfig::default() });
    let m = crate::trust::Moderation::parse(&text).unwrap();
    t.hub.set_moderation(&m, t.now);
    let AdminDown::Bans { total, rows, .. } = t.ask(&watcher(), |id| AdminUp::Bans { id, from: 0, n: 40, scope: None })
    else {
        panic!()
    };
    assert_eq!(total, 5);
    let src = |fp: &str, s: Scope| rows.iter().find(|r| r.fp == fp && r.scope == s).unwrap().source.clone();
    assert_eq!(src(&fa, Scope::Server), Source::File { file: FileKind::BanFile, line: 3 });
    assert_eq!(src(&fb, Scope::Server), Source::File { file: FileKind::BanFile, line: 5 });
    assert_eq!(src(&fc, Scope::Server), Source::File { file: FileKind::CommandLine, line: 0 });
    assert_eq!(src(&fd, Scope::Chat), Source::File { file: FileKind::ChatBanFile, line: 4 });
    assert_eq!(src(&fa, Scope::Chat), Source::File { file: FileKind::CommandLine, line: 0 });
    for r in &rows {
        assert!(r.validate().is_ok());
    }
    let un =
        |t: &mut T, k, scope| t.ask(&owner(), |id| AdminUp::Unban { id, key: k, scope, reason: why(Category::Other) });
    assert_eq!(
        refused(&un(&mut t, key_n(1), Scope::Server)),
        AdminRefusal::InFile { file: FileKind::BanFile, line: 3 }
    );
    assert_eq!(
        refused(&un(&mut t, key_n(3), Scope::Server)),
        AdminRefusal::InFile { file: FileKind::CommandLine, line: 0 }
    );
    assert_eq!(
        refused(&un(&mut t, key_n(4), Scope::Chat)),
        AdminRefusal::InFile { file: FileKind::ChatBanFile, line: 4 }
    );
    // An admin's own ban beside a file's: the file's is still named, so the operator knows where it holds.
    done(&t.ban(&owner(), key_n(1), Scope::Server, Some(3600)));
    assert_eq!(
        refused(&un(&mut t, key_n(1), Scope::Server)),
        AdminRefusal::InFile { file: FileKind::BanFile, line: 3 }
    );
    let um = t.ask(&owner(), |id| AdminUp::Unmute { id, target: Target::Key(key_n(4)), reason: why(Category::Other) });
    assert_eq!(refused(&um), AdminRefusal::InFile { file: FileKind::ChatBanFile, line: 4 });
    assert_eq!(std::fs::read_to_string(&ban_file).unwrap(), text, "the operator's file is never written");
}

#[test]
fn the_action_limits_refuse_past_the_burst_per_operator_and_per_server() {
    let mut t = T::new();
    let m = moderator(7);
    for i in 0..ob_net_proto::admin::limits::ACTION_BURST {
        done(&t.ban(&m, key_n(i as u8 + 1), Scope::Chat, Some(3600)));
    }
    let r = refused(&t.ban(&m, key_n(50), Scope::Chat, Some(3600)));
    let AdminRefusal::RateLimited { limit: Limit::OperatorActions, secs } = r else { panic!("{r:?}") };
    assert!((1..=6).contains(&secs), "one action frees up every 6 s: {secs}");
    assert_eq!(
        t.audit.lines().len(),
        ob_net_proto::admin::limits::ACTION_BURST as usize,
        "a refused action is not written or queued"
    );
    done(&t.ban(&moderator(8), key_n(50), Scope::Chat, Some(3600)));
    t.now += 6 * S;
    done(&t.ban(&m, key_n(51), Scope::Chat, Some(3600)));

    let mut t = T::with(ServerConfig::default(), AdminConfig { actions_per_hour: 3, ..AdminConfig::default() });
    for i in 0..3 {
        done(&t.ban(&moderator(i), key_n(i as u8 + 1), Scope::Chat, Some(3600)));
    }
    let r = refused(&t.ban(&moderator(9), key_n(9), Scope::Chat, Some(3600)));
    assert!(matches!(r, AdminRefusal::RateLimited { limit: Limit::ServerActions, secs } if secs > 3500), "{r:?}");
    t.now += 3600 * S;
    done(&t.ban(&moderator(9), key_n(9), Scope::Chat, Some(3600)));
}

struct FakeStore(std::sync::Arc<std::sync::Mutex<Vec<[u8; 32]>>>);

impl RankingsBans for FakeStore {
    fn ban(&mut self, key: &[u8; 32], _note: &str, _t: i64) -> Result<(), String> {
        self.0.lock().unwrap().push(*key);
        Ok(())
    }
    fn unban(&mut self, key: &[u8; 32]) -> Result<(), String> {
        self.0.lock().unwrap().retain(|k| k != key);
        Ok(())
    }
}

#[test]
fn rankings_bans_need_a_store_and_write_its_table() {
    let mut t = T::new();
    assert_eq!(refused(&t.ban(&owner(), key_n(1), Scope::Rankings, None)), AdminRefusal::NoStore);
    let table = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let a = Admin::open(AdminConfig::default())
        .unwrap()
        .with_audit(Box::new(t.audit.clone()))
        .with_rankings(Box::new(FakeStore(table.clone())));
    t.hub.set_admin(a, t.now);
    let (seq, _, _) = done(&t.ban(&owner(), key_n(1), Scope::Rankings, Some(60)));
    assert_eq!(*table.lock().unwrap(), vec![key_n(1)]);
    done(&t.ask(&owner(), |id| AdminUp::Undo { id, action: seq, reason: why(Category::Other) }));
    assert!(table.lock().unwrap().is_empty());
    done(&t.ban(&owner(), key_n(1), Scope::Rankings, Some(60)));
    t.tick(t.now + 61 * S);
    assert!(table.lock().unwrap().is_empty(), "expiry lifts the store's ban");
}

#[test]
fn cases_open_on_an_action_close_with_a_note_and_reopen() {
    let mut t = T::new();
    let n = t.ask(&owner(), |id| AdminUp::CaseNote { id, case: 1, text: "nothing".into(), close: false });
    assert_eq!(refused(&n), AdminRefusal::NoSuchCase);
    done(&t.ban(&moderator(7), key_n(1), Scope::Chat, Some(3600)));
    let AdminDown::Cases { total, rows, .. } =
        t.ask(&watcher(), |id| AdminUp::Cases { id, open_only: true, from: 0, n: 20 })
    else {
        panic!()
    };
    assert_eq!((total, rows[0].actions, rows[0].state), (1, 1, CaseState::Open));
    assert_eq!(rows[0].last_action.as_ref().unwrap().act, Act::Ban);
    let case = rows[0].case;
    done(&t.ask(&moderator(7), |id| AdminUp::CaseNote { id, case, text: "asked for a clip".into(), close: true }));
    assert_eq!(t.audit.lines().last().unwrap().act, Act::CaseClose);
    assert_eq!(t.audit.lines().last().unwrap().case, Some(case));
    let AdminDown::Cases { total, .. } = t.ask(&watcher(), |id| AdminUp::Cases { id, open_only: true, from: 0, n: 20 })
    else {
        panic!()
    };
    assert_eq!(total, 0);
    done(&t.ask(&moderator(7), |id| AdminUp::Mute {
        id,
        target: Target::Key(key_n(1)),
        for_secs: 60,
        reason: why(Category::Spam),
    }));
    let AdminDown::Case { row, history, .. } = t.ask(&watcher(), |id| AdminUp::Case { id, case }) else { panic!() };
    assert_eq!((row.state, row.actions), (CaseState::Open, 2), "a new action reopens it");
    assert_eq!(history.len(), 3);
}

#[test]
fn reports_are_kept_for_the_queries_and_open_a_case() {
    let cfg = ServerConfig {
        world: true,
        max_players: 64,
        reports: crate::report::ReportConfig {
            log: Some(std::env::temp_dir().join("never-written.jsonl")),
            ..Default::default()
        },
        ..ServerConfig::default()
    };
    let mut t = T::with(cfg, AdminConfig::default());
    let (a, b) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
    t.enter(1, "Rude", Some(&a));
    t.enter(2, "Kind", Some(&b));
    t.ctl(1, ClientMsg::Chat { text: "you all cheat".into() });
    let pid = t.hub.players.values().find(|p| p.conn == 1).unwrap().id;
    t.ctl(2, ClientMsg::ChatReport { player: pid });
    let AdminDown::Reports { total, rows, .. } = t.ask(&watcher(), |id| AdminUp::Reports { id, from: 0, n: 10 }) else {
        panic!()
    };
    assert_eq!(total, 1);
    assert_eq!((rows[0].key, rows[0].lines[0].text.as_str()), (a.public(), "you all cheat"));
    let AdminDown::Cases { rows, .. } = t.ask(&watcher(), |id| AdminUp::Cases { id, open_only: false, from: 0, n: 20 })
    else {
        panic!()
    };
    assert_eq!((rows[0].reports, rows[0].last_name.as_str()), (1, "Rude"));
    assert!(t.hub.take_admin_events().iter().any(|e| matches!(e, AdminEvent::Report(_))));
    // Off without a place for reports.
    let mut off = T::new();
    assert_eq!(refused(&off.ask(&watcher(), |id| AdminUp::Reports { id, from: 0, n: 10 })), AdminRefusal::NoReports);
}

#[test]
fn every_list_pages_by_its_own_size_and_every_answer_is_valid() {
    let mut t = T::with(
        ServerConfig { world: true, max_players: 512, ..ServerConfig::default() },
        AdminConfig { actions_per_hour: 1000, actions_per_minute: 1000, ..AdminConfig::default() },
    );
    for i in 0..45u8 {
        done(&t.ban(&moderator(u32::from(i)), key_n(i + 1), Scope::Chat, Some(3600)));
        done(&t.ask(&moderator(u32::from(i)), |id| AdminUp::Mute {
            id,
            target: Target::Key(key_n(i + 1)),
            for_secs: 600,
            reason: why(Category::Spam),
        }));
    }
    for c in 1..=5u64 {
        t.enter(c, &format!("P{c}"), None);
    }
    let check = |a: &AdminDown| assert!(a.validate().is_ok() && encode(a).is_ok(), "{a:?}");
    let a = t.ask(&watcher(), |id| AdminUp::Bans { id, from: 0, n: 40, scope: Some(Scope::Chat) });
    check(&a);
    let AdminDown::Bans { total, rows, .. } = a else { panic!() };
    assert_eq!((total, rows.len()), (45, 40));
    let AdminDown::Bans { rows, .. } = t.ask(&watcher(), |id| AdminUp::Bans { id, from: 40, n: 40, scope: None })
    else {
        panic!()
    };
    assert_eq!(rows.len(), 5);
    let a = t.ask(&watcher(), |id| AdminUp::Mutes { id, from: 30, n: 40 });
    check(&a);
    let AdminDown::Mutes { total, rows, .. } = a else { panic!() };
    assert_eq!((total, rows.len()), (45, 15));
    let a = t.ask(&watcher(), |id| AdminUp::Audit { id, before_seq: None, n: 20, target: None });
    check(&a);
    let AdminDown::Audit { rows, head_seq, .. } = a else { panic!() };
    assert_eq!((rows.len(), rows[0].seq, head_seq), (20, 90, 90));
    let AdminDown::Audit { rows, .. } =
        t.ask(&watcher(), |id| AdminUp::Audit { id, before_seq: Some(5), n: 20, target: None })
    else {
        panic!()
    };
    assert_eq!(rows.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![4, 3, 2, 1]);
    let AdminDown::Audit { rows, .. } =
        t.ask(&watcher(), |id| AdminUp::Audit { id, before_seq: None, n: 20, target: Some(key_n(3)) })
    else {
        panic!()
    };
    assert_eq!(rows.len(), 2);
    let a = t.ask(&watcher(), |id| AdminUp::Cases { id, open_only: false, from: 20, n: 20 });
    check(&a);
    let AdminDown::Cases { total, rows, .. } = a else { panic!() };
    assert_eq!((total, rows.len()), (45, 20));
    let a = t.ask(&watcher(), |id| AdminUp::Players { id, from: 3, n: 100, filter: PlayerFilter::default() });
    check(&a);
    let AdminDown::Players { total, rows, .. } = a else { panic!() };
    assert_eq!((total, rows.len()), (5, 2));
    let f = PlayerFilter { text: Some("p2".into()), ..PlayerFilter::default() };
    let AdminDown::Players { total, .. } = t.ask(&watcher(), |id| AdminUp::Players { id, from: 0, n: 100, filter: f })
    else {
        panic!()
    };
    assert_eq!(total, 1);
    let a = t.ask(&watcher(), |id| AdminUp::Sessions { id, from: 0, n: 100 });
    check(&a);
    let AdminDown::Sessions { rows, .. } = a else { panic!() };
    assert_eq!((rows[0].id, rows[0].players, rows[0].state), (SessionId::World(1), 5, SessionState::Roaming));
    let a = t.ask(&watcher(), |id| AdminUp::Status { id });
    check(&a);
    let AdminDown::Status { health, .. } = a else { panic!() };
    assert_eq!((health.players, health.world_players), (5, 5));
    let since = t.since(2);
    let a = t.ask(&watcher(), |id| AdminUp::Player { id, target: Target::Conn { conn: 2, since_ms: since } });
    check(&a);
    // Session messages are the transport's.
    assert_eq!(refused(&t.ask(&owner(), |_| AdminUp::Bye)), AdminRefusal::OutOfOrder);
}

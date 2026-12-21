//! The admin protocol's spec check (docs/developing/admin-protocol.md, #1079).
//!
//! - Every message of [`AdminUp`] and [`AdminDown`], every refusal and every live update has a golden vector. The
//!   `index` functions match without a wildcard, so a new variant does not compile until it has a vector.
//! - A second encoder (`W`, below) writes each vector from the spec's rules alone (postcard's wire rules) and must give
//!   the same bytes as `postcard`; the decoder must read every vector back.
//! - The digest of all vectors is written in the spec's version table. If a message changes and `ADMIN_VERSION` does
//!   not, the table's row no longer matches and this test fails: bump the version, add a row, write new vectors.
//! - The limits table of the spec equals the constants, and every message, refusal and update is named in the spec.
//! - The largest page of each kind, every field at its maximum, fits a frame.
//!
//! `PRINT_VECTORS=1 cargo test -p ob-net-proto --test admin_spec -- --nocapture` prints the vectors and the digest.

use ob_net_proto::admin::limits::*;
use ob_net_proto::admin::*;
use ob_net_proto::{Activity, DecodeError, Validate};
use sha2::{Digest, Sha256};

/// The second encoder: the spec's wire rules and nothing of the crate's types.
#[derive(Default)]
struct W(Vec<u8>);
impl W {
    fn u(mut self, mut n: u64) -> Self {
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                self.0.push(b);
                return self;
            }
            self.0.push(b | 0x80);
        }
    }
    fn b(mut self, v: bool) -> Self {
        self.0.push(v as u8);
        self
    }
    fn byte(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    fn s(self, t: &str) -> Self {
        self.u(t.len() as u64).raw(t.as_bytes())
    }
    fn none(self) -> Self {
        self.u(0)
    }
    fn some(self) -> Self {
        self.u(1)
    }
    fn w(self, other: W) -> Self {
        self.raw(&other.0)
    }
    fn done(self) -> Vec<u8> {
        self.0
    }
}

fn h(n: u8) -> [u8; 32] {
    [n; 32]
}

const FP: &str = "0123-4567-89ab-cdef";
const T0: u64 = 1_797_775_391_000; // 2026-12-20T14:03:11Z, ms

// Sample values and their hand encodings.

fn reason() -> Reason {
    Reason { category: Category::Cheating, text: "impossible lap on Docks sprint, 3 reports".into() }
}
fn reason_w() -> W {
    W::default().u(0).s("impossible lap on Docks sprint, 3 reports")
}

fn key_target() -> Target {
    Target::Key(h(7))
}
fn key_target_w() -> W {
    W::default().u(0).raw(&h(7))
}
fn conn_target() -> Target {
    Target::Conn { conn: 42, since_ms: T0 }
}
fn conn_target_w() -> W {
    W::default().u(1).u(42).u(T0)
}

fn player_row() -> PlayerRow {
    PlayerRow {
        conn: 42,
        since_ms: T0,
        number: 3,
        name: "Racer".into(),
        key: Some(h(7)),
        fp: Some(FP.into()),
        session: Some(SessionId::Game(12)),
        activity: Activity::Racing,
        rtt_ms: 48,
        kbps_in: 31,
        flags: 3,
        strikes: 1,
        muted_until: None,
    }
}
fn player_row_w() -> W {
    W::default()
        .u(42)
        .u(T0)
        .u(3)
        .s("Racer")
        .some()
        .raw(&h(7))
        .some()
        .s(FP)
        .some()
        .u(1)
        .u(12)
        .u(1)
        .u(48)
        .u(31)
        .u(3)
        .u(1)
        .none()
}

fn local_actor() -> Actor {
    Actor::Local { uid: 1001, user: "op".into() }
}
fn local_actor_w() -> W {
    W::default().u(0).u(1001).s("op")
}

fn audit_row() -> AuditRow {
    AuditRow {
        seq: 42,
        time_ms: T0,
        actor: Actor::Key { key: h(9), note: "laptop of the event lead".into() },
        act: Act::Ban,
        target: Some(AuditTarget { who: key_target(), fp: Some(FP.into()), name: Some("Racer".into()) }),
        scope: Some(Scope::Server),
        for_secs: Some(604_800),
        reason: Some(reason()),
        note: None,
        case: Some(7),
        undo_of: None,
        undo_until_ms: Some(T0 + 600_000),
        affected: 1,
        undone_by: None,
    }
}
fn audit_row_w() -> W {
    W::default()
        .u(42)
        .u(T0)
        .u(1)
        .raw(&h(9))
        .s("laptop of the event lead")
        .u(10)
        .some()
        .w(key_target_w())
        .some()
        .s(FP)
        .some()
        .s("Racer")
        .some()
        .u(0)
        .some()
        .u(604_800)
        .some()
        .w(reason_w())
        .none()
        .some()
        .u(7)
        .none()
        .some()
        .u(T0 + 600_000)
        .u(1)
        .none()
}

fn health() -> Health {
    Health {
        uptime_s: 7200,
        build: "0.16.0".into(),
        room_protocol: 6,
        players: 23,
        max_players: 64,
        connections: 25,
        rooms: 4,
        games: 2,
        world_instances: 1,
        world_players: 11,
        hub_players: 2,
        bytes_in_per_s: 41_000,
        bytes_out_per_s: 230_000,
        kicks_total: 3,
        refusals_last_min: 0,
        lockouts_now: 0,
        hub_tick_us_p50: 900,
        hub_tick_us_p99: 3100,
        event_queue: 2,
        rss_mib: 96,
        store: Some(StoreHealth { players: 120, runs: 900, bytes: 1 << 30, verify_queue: 1, workers_busy: 2 }),
        rendezvous: Rendezvous::Up,
        relay_channels: Some(3),
        report_sink: Some(ReportSink { written: 5, dropped: 0 }),
        warnings: vec![HealthWarning::TickOverBudget],
    }
}
fn health_w() -> W {
    W::default()
        .u(7200)
        .s("0.16.0")
        .u(6)
        .u(23)
        .u(64)
        .u(25)
        .u(4)
        .u(2)
        .u(1)
        .u(11)
        .u(2)
        .u(41_000)
        .u(230_000)
        .u(3)
        .u(0)
        .u(0)
        .u(900)
        .u(3100)
        .u(2)
        .u(96)
        .some()
        .u(120)
        .u(900)
        .u(1 << 30)
        .u(1)
        .u(2)
        .u(1)
        .some()
        .u(3)
        .some()
        .u(5)
        .u(0)
        .u(1)
        .u(0)
}

fn session_row() -> SessionRow {
    SessionRow {
        id: SessionId::Game(12),
        name: "Docks sprint".into(),
        players: 6,
        capacity: 8,
        state: SessionState::Racing,
        mode: Some(1),
        track: Some(4701),
        age_s: 240,
    }
}
fn session_row_w() -> W {
    W::default().u(1).u(12).s("Docks sprint").u(6).u(8).u(2).some().byte(1).some().u(4701).u(240)
}

fn report_row() -> ReportRow {
    ReportRow {
        seq: 5,
        time_ms: T0,
        key: h(7),
        fp: FP.into(),
        lines: vec![ReportLine { secs_before: 12, text: "you all cheat".into() }],
    }
}
fn report_row_w() -> W {
    W::default().u(5).u(T0).raw(&h(7)).s(FP).u(1).u(12).s("you all cheat")
}

fn case_row() -> CaseRow {
    CaseRow {
        case: 7,
        key: h(7),
        fp: FP.into(),
        last_name: "Racer".into(),
        opened_ms: T0 - 60_000,
        updated_ms: T0,
        state: CaseState::Open,
        reports: 3,
        actions: 1,
        last_action: Some(audit_row()),
    }
}
fn case_row_w() -> W {
    W::default().u(7).raw(&h(7)).s(FP).s("Racer").u(T0 - 60_000).u(T0).u(0).u(3).u(1).some().w(audit_row_w())
}

fn check() -> AuditCheck {
    AuditCheck { checked_to: 42, broken_at: None, when_ms: T0 }
}
fn check_w() -> W {
    W::default().u(42).none().u(T0)
}

#[allow(clippy::large_enum_variant)]
enum M {
    Up(AdminUp),
    Down(AdminDown),
    /// Not a message: the bytes an operator signs.
    Bytes,
}

struct V {
    name: &'static str,
    msg: M,
    hand: Vec<u8>,
    bytes: Vec<u8>,
}

fn up(name: &'static str, m: AdminUp, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Up(m), hand: hand.done() }
}
fn down(name: &'static str, m: AdminDown, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Down(m), hand: hand.done() }
}
fn refused(name: &'static str, why: AdminRefusal, hand: W) -> V {
    down(name, AdminDown::Refused { id: Some(9), why }, W::default().u(1).some().u(9).w(hand))
}
fn event(name: &'static str, e: AdminEvent, hand: W) -> V {
    down(name, AdminDown::Event(e), W::default().u(13).w(hand))
}

fn vectors() -> Vec<V> {
    let sig = Signature(h(1), h(2));
    let mut v = vec![
        // Client to server.
        up(
            "up-hello",
            AdminUp::Hello { version: 1, client: "studio 0.16.0".into() },
            W::default().u(0).u(1).s("studio 0.16.0"),
        ),
        up("up-prove", AdminUp::Prove { key: h(9), sig }, W::default().u(1).raw(&h(9)).raw(&h(1)).raw(&h(2))),
        up("up-status", AdminUp::Status { id: 1 }, W::default().u(2).u(1)),
        up("up-sessions", AdminUp::Sessions { id: 2, from: 0, n: 100 }, W::default().u(3).u(2).u(0).byte(100)),
        up(
            "up-players",
            AdminUp::Players {
                id: 3,
                from: 0,
                n: 50,
                filter: PlayerFilter { session: Some(SessionId::World(1)), text: Some("rac".into()), keyed_only: true },
            },
            W::default().u(4).u(3).u(0).byte(50).some().u(2).u(1).some().s("rac").b(true),
        ),
        up("up-player", AdminUp::Player { id: 4, target: conn_target() }, W::default().u(5).u(4).w(conn_target_w())),
        up(
            "up-bans",
            AdminUp::Bans { id: 5, from: 40, n: 40, scope: Some(Scope::Chat) },
            W::default().u(6).u(5).u(40).byte(40).some().u(1),
        ),
        up("up-mutes", AdminUp::Mutes { id: 6, from: 0, n: 10 }, W::default().u(7).u(6).u(0).byte(10)),
        up(
            "up-audit",
            AdminUp::Audit { id: 7, before_seq: Some(42), n: 20, target: Some(h(7)) },
            W::default().u(8).u(7).some().u(42).byte(20).some().raw(&h(7)),
        ),
        up("up-reports", AdminUp::Reports { id: 8, from: 0, n: 10 }, W::default().u(9).u(8).u(0).byte(10)),
        up(
            "up-cases",
            AdminUp::Cases { id: 9, open_only: true, from: 0, n: 20 },
            W::default().u(10).u(9).b(true).u(0).byte(20),
        ),
        up("up-subscribe", AdminUp::Subscribe { id: 10, topics: topics::ALL }, W::default().u(11).u(10).byte(0x1f)),
        up(
            "up-kick",
            AdminUp::Kick { id: 11, target: conn_target(), reason: reason() },
            W::default().u(12).u(11).w(conn_target_w()).w(reason_w()),
        ),
        up(
            "up-mute",
            AdminUp::Mute { id: 12, target: key_target(), for_secs: 3600, reason: reason() },
            W::default().u(13).u(12).w(key_target_w()).u(3600).w(reason_w()),
        ),
        up(
            "up-unmute",
            AdminUp::Unmute { id: 13, target: key_target(), reason: reason() },
            W::default().u(14).u(13).w(key_target_w()).w(reason_w()),
        ),
        up(
            "up-ban",
            AdminUp::Ban {
                id: 14,
                target: key_target(),
                scope: Scope::Server,
                for_secs: Some(604_800),
                reason: reason(),
            },
            W::default().u(15).u(14).w(key_target_w()).u(0).some().u(604_800).w(reason_w()),
        ),
        up(
            "up-ban-permanent",
            AdminUp::Ban { id: 15, target: key_target(), scope: Scope::Rankings, for_secs: None, reason: reason() },
            W::default().u(15).u(15).w(key_target_w()).u(2).none().w(reason_w()),
        ),
        up(
            "up-unban",
            AdminUp::Unban { id: 16, key: h(7), scope: Scope::Server, reason: reason() },
            W::default().u(16).u(16).raw(&h(7)).u(0).w(reason_w()),
        ),
        up(
            "up-undo",
            AdminUp::Undo {
                id: 17,
                action: 42,
                reason: Reason { category: Category::Other, text: "wrong player".into() },
            },
            W::default().u(17).u(17).u(42).u(5).s("wrong player"),
        ),
        up(
            "up-case-note",
            AdminUp::CaseNote { id: 18, case: 7, text: "asked for a clip of the lap".into(), close: false },
            W::default().u(18).u(18).u(7).s("asked for a clip of the lap").b(false),
        ),
        up("up-keys", AdminUp::Keys { id: 19 }, W::default().u(19).u(19)),
        up("up-bye", AdminUp::Bye, W::default().u(20)),
        up("up-audit-verify", AdminUp::AuditVerify { id: 20 }, W::default().u(21).u(20)),
        up("up-case", AdminUp::Case { id: 21, case: 7 }, W::default().u(22).u(21).u(7)),
        // Server to client.
        down(
            "down-welcome-local",
            AdminDown::Welcome {
                version: 1,
                server_build: "0.16.0".into(),
                room_protocol: 6,
                features: 0x1ff,
                role: Some(Role::Owner),
                challenge: None,
                undo_secs: DEFAULT_UNDO_SECS,
                server_name: "Lakeside lobby".into(),
            },
            W::default().u(0).u(1).s("0.16.0").u(6).u(0x1ff).some().u(2).none().u(600).s("Lakeside lobby"),
        ),
        down(
            "down-welcome-remote",
            AdminDown::Welcome {
                version: 1,
                server_build: "0.16.0".into(),
                room_protocol: 6,
                features: 0x1ff,
                role: None,
                challenge: Some(h(8)),
                undo_secs: DEFAULT_UNDO_SECS,
                server_name: String::new(),
            },
            W::default().u(0).u(1).s("0.16.0").u(6).u(0x1ff).none().some().raw(&h(8)).u(600).s(""),
        ),
        down(
            "down-refused-session",
            AdminDown::Refused { id: None, why: AdminRefusal::Version { server: 1 } },
            W::default().u(1).none().u(0).u(1),
        ),
        // Every refusal (the variant index 1, `Some(9)`, then the refusal's own).
        refused("refused-version", AdminRefusal::Version { server: 2 }, W::default().u(0).u(2)),
        refused("refused-not-allowed", AdminRefusal::NotAllowed, W::default().u(1)),
        refused("refused-bad-proof", AdminRefusal::BadProof, W::default().u(2)),
        refused("refused-locked-out", AdminRefusal::LockedOut { secs: 600 }, W::default().u(3).u(600)),
        refused(
            "refused-rate-limited",
            AdminRefusal::RateLimited { limit: Limit::OperatorActions, secs: 6 },
            W::default().u(4).u(1).u(6),
        ),
        refused("refused-no-such-target", AdminRefusal::NoSuchTarget, W::default().u(5)),
        refused("refused-target-left", AdminRefusal::TargetLeft, W::default().u(6)),
        refused("refused-needs-key", AdminRefusal::NeedsKey, W::default().u(7)),
        refused("refused-no-store", AdminRefusal::NoStore, W::default().u(8)),
        refused("refused-undo-expired", AdminRefusal::UndoExpired, W::default().u(9)),
        refused("refused-already-undone", AdminRefusal::AlreadyUndone, W::default().u(10)),
        refused(
            "refused-too-long",
            AdminRefusal::TooLong { max_secs: MODERATOR_MAX_BAN_SECS },
            W::default().u(11).u(MODERATOR_MAX_BAN_SECS.into()),
        ),
        refused(
            "refused-in-file",
            AdminRefusal::InFile { file: FileKind::BanFile, line: 12 },
            W::default().u(12).u(0).u(12),
        ),
        refused("refused-busy", AdminRefusal::Busy, W::default().u(13)),
        refused("refused-out-of-order", AdminRefusal::OutOfOrder, W::default().u(14)),
        refused("refused-no-such-action", AdminRefusal::NoSuchAction, W::default().u(15)),
        refused("refused-no-such-case", AdminRefusal::NoSuchCase, W::default().u(16)),
        refused("refused-no-reports", AdminRefusal::NoReports, W::default().u(17)),
        refused("refused-audit-failing", AdminRefusal::AuditFailing, W::default().u(18)),
        refused("refused-invalid-length", AdminRefusal::Invalid { field: BadField::Length }, W::default().u(19).u(0)),
        down("down-status", AdminDown::Status { id: 1, health: health() }, W::default().u(2).u(1).w(health_w())),
        down(
            "down-sessions",
            AdminDown::Sessions {
                id: 2,
                total: 2,
                rows: vec![
                    session_row(),
                    SessionRow {
                        id: SessionId::Hub,
                        name: String::new(),
                        players: 2,
                        capacity: 0,
                        state: SessionState::Lobby,
                        mode: None,
                        track: None,
                        age_s: 7200,
                    },
                ],
            },
            W::default().u(3).u(2).u(2).u(2).w(session_row_w()).u(3).s("").u(2).u(0).u(0).none().none().u(7200),
        ),
        down(
            "down-players",
            AdminDown::Players { id: 3, total: 1, rows: vec![player_row()] },
            W::default().u(4).u(3).u(1).u(1).w(player_row_w()),
        ),
        down(
            "down-player",
            AdminDown::Player {
                id: 4,
                detail: PlayerDetail {
                    row: player_row(),
                    car: 17,
                    reports: 3,
                    actions: vec![audit_row()],
                    case: Some(7),
                },
            },
            W::default().u(5).u(4).w(player_row_w()).u(17).u(3).u(1).w(audit_row_w()).some().u(7),
        ),
        down(
            "down-bans",
            AdminDown::Bans {
                id: 5,
                total: 2,
                rows: vec![
                    BanRow {
                        key: Some(h(7)),
                        fp: FP.into(),
                        scope: Scope::Server,
                        until_ms: Some(T0 + 604_800_000),
                        source: Source::Admin { action: 42, by: local_actor(), reason: reason(), since_ms: T0 },
                    },
                    BanRow {
                        key: None,
                        fp: "fedc-ba98-7654-3210".into(),
                        scope: Scope::Server,
                        until_ms: None,
                        source: Source::File { file: FileKind::BanFile, line: 12 },
                    },
                ],
            },
            W::default()
                .u(6)
                .u(5)
                .u(2)
                .u(2)
                .some()
                .raw(&h(7))
                .s(FP)
                .u(0)
                .some()
                .u(T0 + 604_800_000)
                .u(0)
                .u(42)
                .w(local_actor_w())
                .w(reason_w())
                .u(T0)
                .none()
                .s("fedc-ba98-7654-3210")
                .u(0)
                .none()
                .u(1)
                .u(0)
                .u(12),
        ),
        down(
            "down-mutes",
            AdminDown::Mutes {
                id: 6,
                total: 1,
                rows: vec![MuteRow {
                    target: Some(conn_target()),
                    fp: None,
                    name: Some("xX_Gr1ef".into()),
                    until_ms: FOREVER,
                    source: Source::Admin { action: 43, by: Actor::Server, reason: reason(), since_ms: T0 },
                }],
            },
            W::default()
                .u(7)
                .u(6)
                .u(1)
                .u(1)
                .some()
                .w(conn_target_w())
                .none()
                .some()
                .s("xX_Gr1ef")
                .u(u64::MAX)
                .u(0)
                .u(43)
                .u(2)
                .w(reason_w())
                .u(T0),
        ),
        down(
            "down-audit",
            AdminDown::Audit { id: 7, rows: vec![audit_row()], head_seq: 42, checked: Some(check()) },
            W::default().u(8).u(7).u(1).w(audit_row_w()).u(42).some().w(check_w()),
        ),
        down(
            "down-reports",
            AdminDown::Reports { id: 8, total: 1, rows: vec![report_row()] },
            W::default().u(9).u(8).u(1).u(1).w(report_row_w()),
        ),
        down(
            "down-cases",
            AdminDown::Cases { id: 9, total: 1, rows: vec![case_row()] },
            W::default().u(10).u(9).u(1).u(1).w(case_row_w()),
        ),
        down("down-subscribed", AdminDown::Subscribed { id: 10, topics: 0x0b }, W::default().u(11).u(10).byte(0x0b)),
        down(
            "down-done",
            AdminDown::Done { id: 14, action: 42, undo_until_ms: T0 + 600_000, affected: 1 },
            W::default().u(12).u(14).u(42).u(T0 + 600_000).u(1),
        ),
        // Every live update (the variant index 13, then the update's own).
        event("event-health", AdminEvent::Health(health()), W::default().u(0).w(health_w())),
        event("event-joined", AdminEvent::Joined(player_row()), W::default().u(1).w(player_row_w())),
        event("event-left", AdminEvent::Left { conn: 42 }, W::default().u(2).u(42)),
        event("event-session", AdminEvent::Session(session_row()), W::default().u(3).w(session_row_w())),
        event("event-session-ended", AdminEvent::SessionEnded(SessionId::Room(77)), W::default().u(4).u(0).u(77)),
        event("event-action", AdminEvent::Action(audit_row()), W::default().u(5).w(audit_row_w())),
        event("event-report", AdminEvent::Report(report_row()), W::default().u(6).w(report_row_w())),
        event("event-missed", AdminEvent::Missed(17), W::default().u(7).u(17)),
        down(
            "down-keys",
            AdminDown::Keys {
                id: 19,
                rows: vec![KeyRow {
                    key: h(9),
                    role: Role::Moderate,
                    until_day: Some(20_634),
                    note: "laptop of the event lead".into(),
                    last_used_ms: Some(T0),
                }],
            },
            W::default().u(14).u(19).u(1).raw(&h(9)).u(1).some().u(20_634).s("laptop of the event lead").some().u(T0),
        ),
        down("down-signed-in", AdminDown::SignedIn { role: Role::Moderate }, W::default().u(15).u(1)),
        down(
            "down-audit-checked",
            AdminDown::AuditChecked { id: 20, check: AuditCheck { checked_to: 42, broken_at: Some(17), when_ms: T0 } },
            W::default().u(16).u(20).u(42).some().u(17).u(T0),
        ),
        down(
            "down-case",
            AdminDown::Case { id: 21, row: case_row(), reports: vec![report_row()], history: vec![audit_row()] },
            W::default().u(17).u(21).w(case_row_w()).u(1).w(report_row_w()).u(1).w(audit_row_w()),
        ),
    ];
    let mut sign_in = SIGN_IN_DOMAIN.to_vec();
    sign_in.extend([h(1), h(2), h(3), h(4)].concat());
    v.push(V {
        name: "bytes-sign-in",
        msg: M::Bytes,
        hand: sign_in,
        bytes: sign_in_message(&h(1), &h(2), &h(3), &h(4)),
    });
    v
}

/// Compile-time completeness: no wildcard, so a new variant breaks the build until it has a vector.
fn up_index(m: &AdminUp) -> usize {
    match m {
        AdminUp::Hello { .. } => 0,
        AdminUp::Prove { .. } => 1,
        AdminUp::Status { .. } => 2,
        AdminUp::Sessions { .. } => 3,
        AdminUp::Players { .. } => 4,
        AdminUp::Player { .. } => 5,
        AdminUp::Bans { .. } => 6,
        AdminUp::Mutes { .. } => 7,
        AdminUp::Audit { .. } => 8,
        AdminUp::Reports { .. } => 9,
        AdminUp::Cases { .. } => 10,
        AdminUp::Subscribe { .. } => 11,
        AdminUp::Kick { .. } => 12,
        AdminUp::Mute { .. } => 13,
        AdminUp::Unmute { .. } => 14,
        AdminUp::Ban { .. } => 15,
        AdminUp::Unban { .. } => 16,
        AdminUp::Undo { .. } => 17,
        AdminUp::CaseNote { .. } => 18,
        AdminUp::Keys { .. } => 19,
        AdminUp::Bye => 20,
        AdminUp::AuditVerify { .. } => 21,
        AdminUp::Case { .. } => 22,
    }
}
const UP_VARIANTS: usize = 23;

fn down_index(m: &AdminDown) -> usize {
    match m {
        AdminDown::Welcome { .. } => 0,
        AdminDown::Refused { .. } => 1,
        AdminDown::Status { .. } => 2,
        AdminDown::Sessions { .. } => 3,
        AdminDown::Players { .. } => 4,
        AdminDown::Player { .. } => 5,
        AdminDown::Bans { .. } => 6,
        AdminDown::Mutes { .. } => 7,
        AdminDown::Audit { .. } => 8,
        AdminDown::Reports { .. } => 9,
        AdminDown::Cases { .. } => 10,
        AdminDown::Subscribed { .. } => 11,
        AdminDown::Done { .. } => 12,
        AdminDown::Event(_) => 13,
        AdminDown::Keys { .. } => 14,
        AdminDown::SignedIn { .. } => 15,
        AdminDown::AuditChecked { .. } => 16,
        AdminDown::Case { .. } => 17,
    }
}
const DOWN_VARIANTS: usize = 18;

fn refusal_index(r: &AdminRefusal) -> usize {
    match r {
        AdminRefusal::Version { .. } => 0,
        AdminRefusal::NotAllowed => 1,
        AdminRefusal::BadProof => 2,
        AdminRefusal::LockedOut { .. } => 3,
        AdminRefusal::RateLimited { .. } => 4,
        AdminRefusal::NoSuchTarget => 5,
        AdminRefusal::TargetLeft => 6,
        AdminRefusal::NeedsKey => 7,
        AdminRefusal::NoStore => 8,
        AdminRefusal::UndoExpired => 9,
        AdminRefusal::AlreadyUndone => 10,
        AdminRefusal::TooLong { .. } => 11,
        AdminRefusal::InFile { .. } => 12,
        AdminRefusal::Busy => 13,
        AdminRefusal::OutOfOrder => 14,
        AdminRefusal::NoSuchAction => 15,
        AdminRefusal::NoSuchCase => 16,
        AdminRefusal::NoReports => 17,
        AdminRefusal::AuditFailing => 18,
        AdminRefusal::Invalid { .. } => 19,
    }
}
const REFUSALS: usize = 20;

fn event_index(e: &AdminEvent) -> usize {
    match e {
        AdminEvent::Health(_) => 0,
        AdminEvent::Joined(_) => 1,
        AdminEvent::Left { .. } => 2,
        AdminEvent::Session(_) => 3,
        AdminEvent::SessionEnded(_) => 4,
        AdminEvent::Action(_) => 5,
        AdminEvent::Report(_) => 6,
        AdminEvent::Missed(_) => 7,
    }
}
const EVENTS: usize = 8;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn digest(v: &[V]) -> String {
    let mut h = Sha256::new();
    for x in v {
        h.update(x.name.as_bytes());
        h.update([0]);
        h.update((x.bytes.len() as u32).to_le_bytes());
        h.update(&x.bytes);
    }
    hex(&h.finalize())
}

/// The golden bytes, in the spec as `` `name` | `hex` `` rows (the spec's "Vectors" section is the one copy).
fn golden() -> Vec<(String, String)> {
    let spec = spec();
    let start = spec.find("<!-- vectors -->").expect("the spec has no <!-- vectors --> table");
    spec[start..]
        .lines()
        .skip(1)
        .take_while(|l| !l.starts_with("<!-- /vectors -->"))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let n = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            let b = cells.get(2)?.strip_prefix('`')?.strip_suffix('`')?;
            Some((n.to_string(), b.to_string()))
        })
        .collect()
}

fn spec() -> String {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/developing/admin-protocol.md");
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

#[test]
fn every_message_has_a_vector() {
    let v = vectors();
    let (mut up, mut down, mut refs, mut evs) = ([0; UP_VARIANTS], [0; DOWN_VARIANTS], [0; REFUSALS], [0; EVENTS]);
    for x in &v {
        match &x.msg {
            M::Up(m) => up[up_index(m)] += 1,
            M::Down(m) => {
                down[down_index(m)] += 1;
                match m {
                    AdminDown::Refused { why, id: Some(_) } => refs[refusal_index(why)] += 1,
                    AdminDown::Event(e) => evs[event_index(e)] += 1,
                    _ => {}
                }
            }
            M::Bytes => {}
        }
    }
    assert!(up.iter().all(|n| *n >= 1), "an AdminUp variant has no vector: {up:?}");
    assert!(down.iter().all(|n| *n >= 1), "an AdminDown variant has no vector: {down:?}");
    assert!(refs.iter().all(|n| *n == 1), "a refusal has no vector: {refs:?}");
    assert!(evs.iter().all(|n| *n == 1), "a live update has no vector: {evs:?}");
}

#[test]
fn the_second_encoder_writes_the_same_bytes_and_the_decoder_reads_them_back() {
    for x in vectors() {
        assert_eq!(hex(&x.hand), hex(&x.bytes), "{}: the spec's rules and postcard disagree", x.name);
        match &x.msg {
            M::Up(m) => {
                assert_eq!(&decode_up(&x.hand, MAX_FRAME).unwrap(), m, "{}", x.name);
                let f = encode(m).unwrap();
                assert_eq!(&f[2..], &x.bytes[..]);
                assert_eq!(u16::from_le_bytes([f[0], f[1]]) as usize, x.bytes.len());
            }
            M::Down(m) => {
                assert_eq!(&decode_down(&x.hand).unwrap(), m, "{}", x.name);
                assert_eq!(&encode(m).unwrap()[2..], &x.bytes[..]);
            }
            M::Bytes => {}
        }
    }
}

#[test]
fn hello_and_prove_fit_the_pre_auth_cap() {
    for x in vectors() {
        if let M::Up(m @ (AdminUp::Hello { .. } | AdminUp::Prove { .. })) = &x.msg {
            assert!(x.bytes.len() <= PRE_AUTH_FRAME);
            assert_eq!(&decode_up(&x.bytes, PRE_AUTH_FRAME).unwrap(), m);
        }
    }
    let longest = AdminUp::Hello { version: u16::MAX, client: "\u{10FFFF}".repeat(CLIENT_CHARS) };
    assert!(postcard::to_stdvec(&longest).unwrap().len() <= PRE_AUTH_FRAME);
    // Before the proof a big request is refused by size alone.
    let big = AdminUp::CaseNote { id: 1, case: 1, text: "\u{E9}".repeat(NOTE_CHARS), close: false };
    assert_eq!(decode_up(&postcard::to_stdvec(&big).unwrap(), PRE_AUTH_FRAME), Err(DecodeError::TooLong));
}

#[test]
fn wire_format_is_unchanged() {
    assert_eq!(ADMIN_VERSION, 1, "a new version needs its own vectors and a row in the spec's table");
    assert_eq!(ADMIN_ALPN, b"overbright-admin/1");
    let v = vectors();
    if std::env::var("PRINT_VECTORS").is_ok() {
        for x in &v {
            println!("| `{}` | `{}` |", x.name, hex(&x.bytes));
        }
        println!("digest {}", digest(&v));
    }
    let g = golden();
    assert_eq!(v.len(), g.len(), "the spec's vector table and the test's vectors differ in number");
    for (x, (n, b)) in v.iter().zip(&g) {
        assert_eq!(x.name, n);
        assert_eq!(&hex(&x.bytes), b, "{n}: the layout changed; bump ADMIN_VERSION and write new vectors");
    }
}

#[test]
fn the_spec_names_this_versions_digest() {
    let want = format!("| {} |", ADMIN_VERSION);
    let d = digest(&vectors());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with(&want) && l.contains("sha256:")).unwrap_or_else(|| {
        panic!("the spec's version table has no row for version {ADMIN_VERSION}: add `{want} ... | sha256:{d} |`")
    });
    assert!(
        row.contains(&format!("sha256:{d}")),
        "an admin message changed but ADMIN_VERSION is still {ADMIN_VERSION}: bump it, add a row to the version table \
         of docs/developing/admin-protocol.md (digest {d}) and keep the old row. Row now: {row}"
    );
}

#[test]
fn the_spec_lists_every_message_refusal_and_update() {
    let spec = spec();
    let names = [
        // AdminUp, in order.
        "Hello",
        "Prove",
        "Status",
        "Sessions",
        "Players",
        "Player",
        "Bans",
        "Mutes",
        "Audit",
        "Reports",
        "Cases",
        "Subscribe",
        "Kick",
        "Mute",
        "Unmute",
        "Ban",
        "Unban",
        "Undo",
        "CaseNote",
        "Keys",
        "Bye",
        "AuditVerify",
        "Case",
        // AdminDown.
        "Welcome",
        "Refused",
        "Subscribed",
        "Done",
        "Event",
        "SignedIn",
        "AuditChecked",
        // Refusals.
        "Version",
        "NotAllowed",
        "BadProof",
        "LockedOut",
        "RateLimited",
        "NoSuchTarget",
        "TargetLeft",
        "NeedsKey",
        "NoStore",
        "UndoExpired",
        "AlreadyUndone",
        "TooLong",
        "InFile",
        "Busy",
        "OutOfOrder",
        "NoSuchAction",
        "NoSuchCase",
        "NoReports",
        "AuditFailing",
        "Invalid",
        // Live updates.
        "Joined",
        "Left",
        "Session",
        "SessionEnded",
        "Action",
        "Report",
        "Missed",
    ];
    for n in names {
        let named =
            spec.contains(&format!("`{n}`")) || spec.contains(&format!("`{n} {{")) || spec.contains(&format!("`{n}("));
        assert!(named, "the spec does not name `{n}`");
    }
    for a in Act::ALL {
        assert!(spec.contains(&format!("`{}`", a.word())), "the spec does not name the act `{}`", a.word());
    }
}

#[test]
fn the_spec_limits_table_equals_the_constants() {
    let spec = spec();
    let rows: &[(&str, u64)] = &[
        ("MAX_FRAME", MAX_FRAME as u64),
        ("PRE_AUTH_FRAME", PRE_AUTH_FRAME as u64),
        ("AUTH_TIMEOUT_SECS", AUTH_TIMEOUT_SECS.into()),
        ("REASON_MIN_CHARS", REASON_MIN_CHARS as u64),
        ("REASON_CHARS", REASON_CHARS as u64),
        ("NOTE_CHARS", NOTE_CHARS as u64),
        ("CLIENT_CHARS", CLIENT_CHARS as u64),
        ("FIND_CHARS", FIND_CHARS as u64),
        ("USER_CHARS", USER_CHARS as u64),
        ("KEY_NOTE_CHARS", KEY_NOTE_CHARS as u64),
        ("SESSIONS_PAGE", SESSIONS_PAGE as u64),
        ("PLAYERS_PAGE", PLAYERS_PAGE as u64),
        ("BANS_PAGE", BANS_PAGE as u64),
        ("MUTES_PAGE", MUTES_PAGE as u64),
        ("AUDIT_PAGE", AUDIT_PAGE as u64),
        ("REPORTS_PAGE", REPORTS_PAGE as u64),
        ("CASES_PAGE", CASES_PAGE as u64),
        ("MAX_KEYS", MAX_KEYS as u64),
        ("DETAIL_ACTIONS", DETAIL_ACTIONS as u64),
        ("CASE_REPORTS", CASE_REPORTS as u64),
        ("CASE_HISTORY", CASE_HISTORY as u64),
        ("REPORT_LINES", REPORT_LINES as u64),
        ("MAX_WARNINGS", MAX_WARNINGS as u64),
        ("MIN_ACTION_SECS", MIN_ACTION_SECS.into()),
        ("MAX_MUTE_SECS", MAX_MUTE_SECS.into()),
        ("MAX_BAN_SECS", MAX_BAN_SECS.into()),
        ("MODERATOR_MAX_BAN_SECS", MODERATOR_MAX_BAN_SECS.into()),
        ("DEFAULT_UNDO_SECS", DEFAULT_UNDO_SECS.into()),
        ("KICK_BAR_SECS", KICK_BAR_SECS.into()),
        ("LOCAL_SESSIONS", LOCAL_SESSIONS as u64),
        ("REMOTE_SESSIONS", REMOTE_SESSIONS as u64),
        ("REQUEST_BURST", REQUEST_BURST.into()),
        ("REQUESTS_PER_SEC", REQUESTS_PER_SEC.into()),
        ("ACTION_BURST", ACTION_BURST.into()),
        ("ACTIONS_PER_MINUTE", ACTIONS_PER_MINUTE.into()),
        ("ACTIONS_PER_HOUR", ACTIONS_PER_HOUR.into()),
        ("PROOF_FAILURES", PROOF_FAILURES.into()),
        ("PROOF_LOCKOUT_SECS", PROOF_LOCKOUT_SECS.into()),
        ("SERVER_PROOF_FAILURES", SERVER_PROOF_FAILURES.into()),
        ("SERVER_LOCKOUT_SECS", SERVER_LOCKOUT_SECS.into()),
        ("EVENTS_PER_SEC", EVENTS_PER_SEC.into()),
    ];
    for (n, val) in rows {
        let want = format!("| `{n}` | {val} |");
        assert!(spec.contains(&want), "the spec's limits table lacks `{want}`");
    }
    for s in [
        String::from_utf8_lossy(ADMIN_ALPN).into_owned(),
        String::from_utf8_lossy(SIGN_IN_EXPORT_LABEL).into_owned(),
        String::from_utf8_lossy(&SIGN_IN_DOMAIN[..SIGN_IN_DOMAIN.len() - 1]).into_owned(),
    ] {
        assert!(spec.contains(&s), "the spec does not name {s:?}");
    }
    for c in Category::ALL {
        assert!(spec.contains(c.default_reason()), "the spec lacks the default reason of {c:?}");
        assert!(spec.contains(&format!("`{}`", c.word())), "the spec lacks the word of {c:?}");
    }
}

// The largest page of each kind, every field at its maximum (text at four bytes a character), fits MAX_FRAME.

fn long(n: usize) -> String {
    "\u{10FFFF}".repeat(n)
}

fn widest_reason() -> Reason {
    Reason { category: Category::Other, text: long(REASON_CHARS) }
}

fn widest_actor() -> Actor {
    Actor::Key { key: [0xff; 32], note: long(KEY_NOTE_CHARS) }
}

fn widest_audit() -> AuditRow {
    AuditRow {
        seq: u64::MAX,
        time_ms: u64::MAX,
        actor: widest_actor(),
        act: Act::StateRepair,
        target: Some(AuditTarget {
            who: Target::Conn { conn: u64::MAX, since_ms: u64::MAX },
            fp: Some(FP.into()),
            name: Some("\u{FF}".repeat(ob_net_proto::limits::NAME_CHARS)),
        }),
        scope: Some(Scope::Rankings),
        for_secs: Some(u32::MAX),
        reason: Some(widest_reason()),
        note: Some(long(NOTE_CHARS)),
        case: Some(u32::MAX),
        undo_of: Some(u64::MAX),
        undo_until_ms: Some(u64::MAX),
        affected: u16::MAX,
        undone_by: Some(u64::MAX),
    }
}

fn widest_player() -> PlayerRow {
    PlayerRow {
        conn: u64::MAX,
        since_ms: u64::MAX,
        number: u16::MAX,
        name: "\u{FF}".repeat(ob_net_proto::limits::NAME_CHARS),
        key: Some([0xff; 32]),
        fp: Some(FP.into()),
        session: Some(SessionId::Game(u32::MAX)),
        activity: Activity::Menus,
        rtt_ms: u16::MAX,
        kbps_in: u32::MAX,
        flags: u16::MAX,
        strikes: u16::MAX,
        muted_until: Some(u64::MAX),
    }
}

fn widest_report() -> ReportRow {
    ReportRow {
        seq: u64::MAX,
        time_ms: u64::MAX,
        key: [0xff; 32],
        fp: FP.into(),
        lines: (0..REPORT_LINES)
            .map(|_| ReportLine { secs_before: u32::MAX, text: "\u{FF}".repeat(ob_net_proto::limits::CHAT_CHARS) })
            .collect(),
    }
}

fn widest_case() -> CaseRow {
    CaseRow {
        case: u32::MAX,
        key: [0xff; 32],
        fp: FP.into(),
        last_name: "\u{FF}".repeat(ob_net_proto::limits::NAME_CHARS),
        opened_ms: u64::MAX,
        updated_ms: u64::MAX,
        state: CaseState::Closed,
        reports: u16::MAX,
        actions: u16::MAX,
        last_action: Some(widest_audit()),
    }
}

fn widest_source() -> Source {
    Source::Admin { action: u64::MAX, by: widest_actor(), reason: widest_reason(), since_ms: u64::MAX }
}

fn widest_health() -> Health {
    Health {
        uptime_s: u64::MAX,
        build: long(CLIENT_CHARS),
        room_protocol: u16::MAX,
        players: u32::MAX,
        max_players: u32::MAX,
        connections: u32::MAX,
        rooms: u32::MAX,
        games: u32::MAX,
        world_instances: u32::MAX,
        world_players: u32::MAX,
        hub_players: u32::MAX,
        bytes_in_per_s: u64::MAX,
        bytes_out_per_s: u64::MAX,
        kicks_total: u64::MAX,
        refusals_last_min: u32::MAX,
        lockouts_now: u32::MAX,
        hub_tick_us_p50: u32::MAX,
        hub_tick_us_p99: u32::MAX,
        event_queue: u32::MAX,
        rss_mib: u32::MAX,
        store: Some(StoreHealth {
            players: u64::MAX,
            runs: u64::MAX,
            bytes: u64::MAX,
            verify_queue: u32::MAX,
            workers_busy: u16::MAX,
        }),
        rendezvous: Rendezvous::Failing,
        relay_channels: Some(u16::MAX),
        report_sink: Some(ReportSink { written: u64::MAX, dropped: u64::MAX }),
        warnings: vec![
            HealthWarning::TickOverBudget,
            HealthWarning::QueueNearFull,
            HealthWarning::StoreWriteFailing,
            HealthWarning::BanFileUnreadable,
            HealthWarning::ReportSinkDropping,
            HealthWarning::AdminKeysUnreadable,
            HealthWarning::AuditWriteFailing,
            HealthWarning::StateWriteFailing,
        ],
    }
}

pub fn widest_pages() -> Vec<(&'static str, AdminDown)> {
    let id = u32::MAX;
    let total = u32::MAX;
    vec![
        ("status", AdminDown::Status { id, health: widest_health() }),
        (
            "sessions",
            AdminDown::Sessions {
                id,
                total,
                rows: vec![
                    SessionRow {
                        id: SessionId::Game(u32::MAX),
                        name: "\u{FF}".repeat(ob_net_proto::limits::GAME_NAME_CHARS),
                        players: u16::MAX,
                        capacity: u16::MAX,
                        state: SessionState::Roaming,
                        mode: Some(u8::MAX),
                        track: Some(u32::MAX),
                        age_s: u32::MAX,
                    };
                    SESSIONS_PAGE
                ],
            },
        ),
        ("players", AdminDown::Players { id, total, rows: vec![widest_player(); PLAYERS_PAGE] }),
        (
            "player",
            AdminDown::Player {
                id,
                detail: PlayerDetail {
                    row: widest_player(),
                    car: u16::MAX,
                    reports: u16::MAX,
                    actions: vec![widest_audit(); DETAIL_ACTIONS],
                    case: Some(u32::MAX),
                },
            },
        ),
        (
            "bans",
            AdminDown::Bans {
                id,
                total,
                rows: vec![
                    BanRow {
                        key: Some([0xff; 32]),
                        fp: FP.into(),
                        scope: Scope::Rankings,
                        until_ms: Some(u64::MAX),
                        source: widest_source(),
                    };
                    BANS_PAGE
                ],
            },
        ),
        (
            "mutes",
            AdminDown::Mutes {
                id,
                total,
                rows: vec![
                    MuteRow {
                        target: Some(Target::Conn { conn: u64::MAX, since_ms: u64::MAX }),
                        fp: Some(FP.into()),
                        name: Some("\u{FF}".repeat(ob_net_proto::limits::NAME_CHARS)),
                        until_ms: u64::MAX,
                        source: widest_source(),
                    };
                    MUTES_PAGE
                ],
            },
        ),
        (
            "audit",
            AdminDown::Audit {
                id,
                rows: vec![widest_audit(); AUDIT_PAGE],
                head_seq: u64::MAX,
                checked: Some(AuditCheck { checked_to: u64::MAX, broken_at: Some(u64::MAX), when_ms: u64::MAX }),
            },
        ),
        ("reports", AdminDown::Reports { id, total, rows: vec![widest_report(); REPORTS_PAGE] }),
        ("cases", AdminDown::Cases { id, total, rows: vec![widest_case(); CASES_PAGE] }),
        (
            "keys",
            AdminDown::Keys {
                id,
                rows: vec![
                    KeyRow {
                        key: [0xff; 32],
                        role: Role::Moderate,
                        until_day: Some(u32::MAX),
                        note: long(KEY_NOTE_CHARS),
                        last_used_ms: Some(u64::MAX),
                    };
                    MAX_KEYS
                ],
            },
        ),
        (
            "case",
            AdminDown::Case {
                id,
                row: widest_case(),
                reports: vec![widest_report(); CASE_REPORTS],
                history: vec![widest_audit(); CASE_HISTORY],
            },
        ),
        ("event-action", AdminDown::Event(AdminEvent::Action(widest_audit()))),
        ("event-report", AdminDown::Event(AdminEvent::Report(widest_report()))),
    ]
}

#[test]
fn the_largest_page_of_each_kind_fits_a_frame_and_is_valid() {
    for (n, m) in widest_pages() {
        m.validate().unwrap_or_else(|e| panic!("{n}: {e}"));
        let bytes = postcard::to_stdvec(&m).unwrap();
        println!("largest {n}: {} bytes", bytes.len());
        assert!(bytes.len() <= MAX_FRAME, "{n}: {} bytes", bytes.len());
        assert_eq!(decode_down(&bytes).unwrap(), m, "{n}");
    }
}

#[test]
fn words_round_trip_and_kick_text_is_room_protocol_text() {
    for c in Category::ALL {
        assert_eq!(Category::from_word(c.word()), Some(c));
        Reason::default_for(c).validate().unwrap();
        // The kicked player's text passes the room protocol's own check.
        let m = ob_net_proto::ServerMsg::Kicked(ob_net_proto::KickReason::Other(kick_text(c)));
        let b = postcard::to_stdvec(&m).unwrap();
        assert_eq!(ob_net_proto::codec::decode_control::<ob_net_proto::ServerMsg>(&b).unwrap(), m, "{c:?}");
    }
    for a in Act::ALL {
        assert_eq!(Act::from_word(a.word()), Some(a));
    }
    for r in [Role::Watch, Role::Moderate, Role::Owner] {
        assert_eq!(Role::from_word(r.word()), Some(r));
    }
    for s in [Scope::Server, Scope::Chat, Scope::Rankings] {
        assert_eq!(Scope::from_word(s.word()), Some(s));
    }
    assert_eq!(Role::Moderate.max_ban_secs(), MODERATOR_MAX_BAN_SECS);
    assert_eq!(MODERATOR_MAX_BAN_SECS, 30 * 86_400);
    assert_eq!(DEFAULT_UNDO_SECS, 600);
    assert!(version_words(2).contains("update Overbright"));
    assert!(version_words(0).contains("update the server"));
    assert_eq!(
        AdminRefusal::InFile { file: FileKind::BanFile, line: 12 }.words(),
        "This entry is in your ban file, line 12; remove it there."
    );
}

#[test]
fn an_open_session_answers_a_value_out_of_range_instead_of_ending() {
    let reason = Reason { category: Category::Abuse, text: "spam in chat".into() };
    let target = Target::Key([7; 32]);
    let frame = |m: &AdminUp| postcard::to_stdvec(m).unwrap();
    let open = |m: &AdminUp| decode_up_open(&frame(m), MAX_FRAME).unwrap();
    let refuse = |id, why| UpFrame::Refuse { id, why };
    // 40 days is over what a mute may be: the limit named, as for a role's ceiling.
    let long = AdminUp::Mute { id: 5, target: target.clone(), for_secs: 40 * 86_400, reason: reason.clone() };
    assert_eq!(decode_up(&frame(&long), MAX_FRAME), Err(DecodeError::Invalid("mute length")));
    assert_eq!(open(&long), refuse(Some(5), AdminRefusal::TooLong { max_secs: MAX_MUTE_SECS }));
    let short = AdminUp::Mute { id: 6, target: target.clone(), for_secs: 5, reason: reason.clone() };
    assert_eq!(open(&short), refuse(Some(6), AdminRefusal::Invalid { field: BadField::Length }));
    let ban = AdminUp::Ban {
        id: 7,
        target: target.clone(),
        scope: Scope::Server,
        for_secs: Some(400 * 86_400),
        reason: reason.clone(),
    };
    assert_eq!(open(&ban), refuse(Some(7), AdminRefusal::TooLong { max_secs: MAX_BAN_SECS }));
    let no_reason = AdminUp::Kick { id: 8, target, reason: Reason { category: Category::Abuse, text: "x".into() } };
    assert_eq!(open(&no_reason), refuse(Some(8), AdminRefusal::Invalid { field: BadField::Reason }));
    assert_eq!(open(&AdminUp::Sessions { id: 9, from: 0, n: 0 }), refuse(Some(9), AdminRefusal::Invalid { field: BadField::Page }));
    assert_eq!(
        open(&AdminUp::Subscribe { id: 10, topics: 0x80 }),
        refuse(Some(10), AdminRefusal::Invalid { field: BadField::Topics })
    );
    let note = AdminUp::CaseNote { id: 11, case: 1, text: String::new(), close: false };
    assert_eq!(open(&note), refuse(Some(11), AdminRefusal::Invalid { field: BadField::Text }));
    // A valid message passes; what is not a message at all is still an error (the session ends).
    assert_eq!(open(&AdminUp::Status { id: 1 }), UpFrame::Msg(AdminUp::Status { id: 1 }));
    assert_eq!(decode_up_open(&[0xff, 0xff], MAX_FRAME), Err(DecodeError::Malformed));
    let mut trailing = frame(&AdminUp::Status { id: 1 });
    trailing.push(0);
    assert_eq!(decode_up_open(&trailing, MAX_FRAME), Err(DecodeError::Trailing));
    for r in [AdminRefusal::Invalid { field: BadField::Length }, AdminRefusal::Invalid { field: BadField::Page }] {
        assert!(!r.words().is_empty() && r.validate().is_ok());
    }
}

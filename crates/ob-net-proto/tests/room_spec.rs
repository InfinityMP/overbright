//! The room protocol's spec check (docs/developing/room-protocol.md, #743), as `verified_spec.rs` is verified play's.
//!
//! - Every message of [`ClientMsg`], [`ServerMsg`], [`DatagramUp`] and [`DatagramDown`], every refusal, kick reason,
//!   error code, race event, lobby state and activity has a golden vector. The `index` functions match without a wildcard, so a
//!   new variant does not compile until it has a vector.
//! - A second encoder (`W`, below) writes each vector from the spec's rules alone and must give the same bytes as
//!   `postcard`; the decoder must read every vector back.
//! - The digest of all vectors is written in the spec's version table: a message that changes without a
//!   `PROTOCOL_VERSION` bump fails `the_spec_names_this_versions_digest`.
//! - The spec's limits table equals the constants, and no message has a blob, URL or path field (the schema check).
//!
//! `PRINT_VECTORS=1 cargo test -p ob-net-proto --test room_spec -- --nocapture` prints the vectors and the digest.

use ob_net_proto::codec::{decode_control, decode_datagram};
use ob_net_proto::*;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;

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
    fn byte(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn b(self, v: bool) -> Self {
        self.byte(v as u8)
    }
    fn f(self, v: f32) -> Self {
        self.raw(&v.to_le_bytes())
    }
    fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    fn s(self, t: &str) -> Self {
        self.u(t.len() as u64).raw(t.as_bytes())
    }
    fn done(self) -> Vec<u8> {
        self.0
    }
}

enum M {
    Up(ClientMsg),
    Down(ServerMsg),
    DgUp(DatagramUp),
    DgDown(DatagramDown),
    /// The server-info query (#758): not postcard, its own fixed layout (`ob_net_proto::query`).
    QueryQ(ob_net_proto::query::Question),
    QueryA(ob_net_proto::query::Answer),
}

struct V {
    name: &'static str,
    msg: M,
    hand: Vec<u8>,
    bytes: Vec<u8>,
}

fn up(name: &'static str, m: ClientMsg, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Up(m), hand: hand.done() }
}
fn down(name: &'static str, m: ServerMsg, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Down(m), hand: hand.done() }
}
fn refused(name: &'static str, r: RefuseReason, hand: W) -> V {
    down(name, ServerMsg::Refused(r), W::default().u(2).raw(&hand.done()))
}
fn kicked(name: &'static str, r: KickReason, hand: W) -> V {
    down(name, ServerMsg::Kicked(r), W::default().u(7).raw(&hand.done()))
}
fn error(name: &'static str, e: ErrorCode, idx: u64) -> V {
    down(name, ServerMsg::Error(e), W::default().u(6).u(idx))
}

fn profile() -> Profile {
    Profile { name: "Zoë".into(), car: 7, color: 0x00FF_8800 }
}
fn profile_hand(w: W) -> W {
    w.s("Zoë").u(7).u(0x00FF_8800)
}
fn setup() -> RaceSetup {
    RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: race_options::REVERSE }
}
fn setup_hand(w: W) -> W {
    w.u(1).u(4021).byte(3).u(1)
}
fn lobby_setup() -> LobbySetup {
    LobbySetup { name: "Jo's game".into(), race: setup(), max_players: 4, access: Access::Code }
}
fn lobby_setup_hand(w: W) -> W {
    setup_hand(w.s("Jo's game")).byte(4).u(1)
}
fn look() -> CarLook {
    CarLook {
        car: 300,
        parts: vec![LookPart { slot: 0x0C, hash: 0x1A2B_3C4D }, LookPart { slot: 0x3F, hash: 0x81 }],
        perf: [0x5, 0, 0x8],
    }
}

fn look_hand(w: W) -> W {
    let w = w.u(300).u(2).byte(0x0C).u(0x1A2B_3C4D).byte(0x3F).u(0x81);
    w.u(5).u(0).u(8)
}

fn pose() -> Pose {
    Pose {
        seq: 300,
        sent_us: 1_000_000,
        epoch: 1,
        activity: Activity::Racing,
        position: [1.0, 2.0, 3.0],
        velocity: [0.5, 0.0, -0.5],
        orientation: [0.0, 0.0, 0.0, 1.0],
        spin: [0.0; 3],
        steer: -0.5,
        throttle: 1.0,
        brake: 0.0,
        rpm: 5000.0,
        speed: 12.0,
        gear: -1,
        lights: lights::HEADLIGHTS | lights::BRAKE,
    }
}
fn pose_hand(w: W) -> W {
    let p = pose();
    let mut w = w.u(300).u(1_000_000).byte(1).u(1);
    for v in p.position.iter().chain(&p.velocity).chain(&p.orientation).chain(&p.spin) {
        w = w.f(*v);
    }
    w.f(-0.5).f(1.0).f(0.0).f(5000.0).f(12.0).byte(0xFF).byte(3)
}
fn addr() -> SocketAddr {
    "203.0.113.9:27020".parse().unwrap()
}
/// A `SocketAddr`: 0 for IPv4 then the 4 bytes, 1 for IPv6 then the 16; then the port.
fn addr_hand(w: W) -> W {
    w.u(0).raw(&[203, 0, 113, 9]).u(27020)
}

/// Version 4's vectors (0.13), in their order: their digest is the version 4 row and never changes.
fn v4_vectors() -> Vec<V> {
    let carry = RaceCarry {
        setup: setup(),
        stage: CarryStage::Running { go_at_us: 20_000_000, first_finish_us: Some(70_000_000) },
        host: 1,
        server_us: 71_000_000,
        racers: vec![CarryRacer {
            player: 2,
            ready: true,
            outcome: Some(CarryOutcome::Finished { value: RaceValue::Time(50_123), at_us: 70_100_000 }),
            flagged: false,
            flags: 0,
            watch: Some(CarryWatch {
                anchor: [1.0, 2.0, 3.0],
                anchor_us: 70_000_000,
                path_m: 1234.5,
                resets: 1,
                epoch: 3,
            }),
        }],
    };
    let carry_hand = setup_hand(W::default().u(15).u(1))
        .u(2)
        .u(20_000_000)
        .u(1)
        .u(70_000_000)
        .u(1)
        .u(71_000_000)
        .u(1)
        .u(2)
        .b(true)
        .u(1)
        .u(0)
        .u(0)
        .u(50_123)
        .u(70_100_000)
        .b(false)
        .u(0)
        .u(1)
        .f(1.0)
        .f(2.0)
        .f(3.0)
        .u(70_000_000)
        .f(1234.5)
        .u(1)
        .byte(3);
    let state = |s: LobbyState, i: u64| {
        let room = RoomState {
            room: "r".into(),
            host: 1,
            players: vec![PlayerInfo { id: 1, profile: profile(), slot: 2, state: s, activity: Activity::FreeRoam }],
            race: RacePhase::Idle,
            lobby: None,
        };
        (room, profile_hand(W::default().u(3).s("r").u(1).u(1).u(1)).byte(2).u(i).u(0).u(0).u(0))
    };
    let mut v = vec![
        // Client to server.
        up("up-hello", ClientMsg::Hello { version: 4, build: "ob".into() }, W::default().u(0).u(4).s("ob")),
        up(
            "up-join",
            ClientMsg::Join {
                room: "r".into(),
                profile: profile(),
                resume: Some(Resume { player: 4, token: [9; 16] }),
                features: features::CHAT,
            },
            profile_hand(W::default().u(1).s("r")).u(1).u(4).raw(&[9; 16]).u(2),
        ),
        up("up-set-profile", ClientMsg::SetProfile(profile()), profile_hand(W::default().u(2))),
        up("up-say", ClientMsg::Say { phrase: 300 }, W::default().u(3).u(300)),
        up("up-pick-race", ClientMsg::PickRace(setup()), setup_hand(W::default().u(4))),
        up("up-race-ready", ClientMsg::RaceReady, W::default().u(5)),
        up("up-finish-time", ClientMsg::FinishReport(RaceValue::Time(61_234)), W::default().u(6).u(0).u(61_234)),
        up("up-finish-score", ClientMsg::FinishReport(RaceValue::Score(4_500)), W::default().u(6).u(1).u(4_500)),
        up("up-abort-race", ClientMsg::AbortRace, W::default().u(7)),
        up("up-leave", ClientMsg::Leave, W::default().u(8)),
        up("up-let-rejoin", ClientMsg::LetRejoin { name: "cy".into() }, W::default().u(9).s("cy")),
        up("up-did-not-finish", ClientMsg::DidNotFinish, W::default().u(10)),
        up(
            "up-reach",
            ClientMsg::Reach(Reach { kind: ReachKind::Lan, addrs: vec![addr()] }),
            addr_hand(W::default().u(11).u(4).u(1)),
        ),
        up("up-successor-key", ClientMsg::SuccessorKey { fingerprint: [7; 16] }, W::default().u(12).raw(&[7; 16])),
        up("up-successor-ack", ClientMsg::SuccessorAck { fingerprint: [7; 16] }, W::default().u(13).raw(&[7; 16])),
        up("up-stage-setup", ClientMsg::StageSetup(lobby_setup()), lobby_setup_hand(W::default().u(14))),
        up("up-set-ready", ClientMsg::SetReady(true), W::default().u(15).b(true)),
        up("up-set-not-ready", ClientMsg::SetReady(false), W::default().u(15).b(false)),
        up("up-start", ClientMsg::Start, W::default().u(16)),
        up("up-chat", ClientMsg::Chat { text: "gg Zoë!".into() }, W::default().u(17).s("gg Zoë!")),
        up(
            "up-chat-key",
            ClientMsg::ChatKey(KeyProof { key: [5; 32], sig_r: [6; 32], sig_s: [7; 32] }),
            W::default().u(18).raw(&[5; 32]).raw(&[6; 32]).raw(&[7; 32]),
        ),
        up("up-chat-mute", ClientMsg::ChatMute { player: 2, muted: true }, W::default().u(19).u(2).b(true)),
        up("up-chat-unmute", ClientMsg::ChatMute { player: 300, muted: false }, W::default().u(19).u(300).b(false)),
        up("up-kick", ClientMsg::Kick { player: 300 }, W::default().u(21).u(300)),
        // Server to client.
        down(
            "down-hello",
            ServerMsg::Hello { version: 4, server_time_us: 5_000_000, pose_hz: 30, features: features::SERVER_QUERY },
            W::default().u(0).u(4).u(5_000_000).byte(30).u(1),
        ),
        down("down-joined", ServerMsg::Joined { player: 3, token: [1; 16] }, W::default().u(1).u(3).raw(&[1; 16])),
        refused("refused-version", RefuseReason::VersionMismatch { server: 4 }, W::default().u(0).u(4)),
        refused("refused-server-full", RefuseReason::ServerFull, W::default().u(1)),
        refused("refused-room-full", RefuseReason::RoomFull, W::default().u(2)),
        refused("refused-name-taken", RefuseReason::NameTaken, W::default().u(3)),
        refused("refused-bad-name", RefuseReason::BadName, W::default().u(4)),
        refused("refused-protocol", RefuseReason::Protocol, W::default().u(5)),
        refused("refused-other", RefuseReason::Other("closed".into()), W::default().u(6).s("closed")),
        refused("refused-removed", RefuseReason::Removed, W::default().u(7)),
        down(
            "down-room-lobby",
            ServerMsg::Room(RoomState {
                room: "r".into(),
                host: 1,
                players: vec![
                    PlayerInfo {
                        id: 1,
                        profile: profile(),
                        slot: 0,
                        state: LobbyState::Ready,
                        activity: Activity::Paused,
                    },
                    PlayerInfo {
                        id: 2,
                        profile: Profile { name: "Bo".into(), car: 3, color: 1 },
                        slot: 1,
                        state: LobbyState::NotReady,
                        activity: Activity::Shop,
                    },
                ],
                race: RacePhase::Idle,
                lobby: Some(Lobby {
                    setup: lobby_setup(),
                    countdown: Some(Countdown { number: 2, from_us: 9_000_000, ticks: 300 }),
                }),
            }),
            lobby_setup_hand(
                profile_hand(W::default().u(3).s("r").u(1).u(2).u(1))
                    .byte(0)
                    .u(1)
                    .u(2)
                    .u(2)
                    .s("Bo")
                    .u(3)
                    .u(1)
                    .byte(1)
                    .u(0)
                    .u(4)
                    .u(0)
                    .u(1),
            )
            .u(1)
            .u(2)
            .u(9_000_000)
            .u(300),
        ),
        down(
            "down-room-race",
            ServerMsg::Room(RoomState {
                room: "r".into(),
                host: 1,
                players: vec![PlayerInfo {
                    id: 1,
                    profile: profile(),
                    slot: 0,
                    state: LobbyState::Racing,
                    activity: Activity::Racing,
                }],
                race: RacePhase::Countdown { setup: setup(), go_at_us: 9_000_000 },
                lobby: None,
            }),
            setup_hand(profile_hand(W::default().u(3).s("r").u(1).u(1).u(1)).byte(0).u(3).u(1).u(2)).u(9_000_000).u(0),
        ),
        down(
            "down-room-loading",
            ServerMsg::Room(RoomState {
                room: String::new(),
                host: 0,
                players: vec![],
                race: RacePhase::Loading { setup: setup() },
                lobby: None,
            }),
            setup_hand(W::default().u(3).s("").u(0).u(0).u(1)).u(0),
        ),
        down(
            "down-room-running",
            ServerMsg::Room(RoomState {
                room: String::new(),
                host: 0,
                players: vec![],
                race: RacePhase::Running { setup: setup(), go_at_us: 1 },
                lobby: None,
            }),
            setup_hand(W::default().u(3).s("").u(0).u(0).u(3)).u(1).u(0),
        ),
        down("down-said", ServerMsg::Said { player: 2, phrase: 14 }, W::default().u(4).u(2).u(14)),
        down(
            "down-race-load",
            ServerMsg::Race(RaceEvent::Load { setup: setup(), racers: vec![1, 2] }),
            setup_hand(W::default().u(5).u(0)).u(2).u(1).u(2),
        ),
        down(
            "down-race-countdown",
            ServerMsg::Race(RaceEvent::Countdown { go_at_us: 9_000_000 }),
            W::default().u(5).u(1).u(9_000_000),
        ),
        down(
            "down-race-results",
            ServerMsg::Race(RaceEvent::Results {
                setup: setup(),
                entries: vec![
                    ResultEntry {
                        player: 1,
                        place: 1,
                        status: FinishStatus::Finished,
                        value: Some(RaceValue::Time(1000)),
                        flagged: false,
                    },
                    ResultEntry { player: 2, place: 2, status: FinishStatus::TimedOut, value: None, flagged: true },
                    ResultEntry { player: 3, place: 3, status: FinishStatus::Left, value: None, flagged: false },
                    ResultEntry {
                        player: 4,
                        place: 4,
                        status: FinishStatus::DidNotFinish,
                        value: None,
                        flagged: false,
                    },
                ],
            }),
            setup_hand(W::default().u(5).u(2))
                .u(4)
                .u(1)
                .byte(1)
                .u(0)
                .u(1)
                .u(0)
                .u(1000)
                .b(false)
                .u(2)
                .byte(2)
                .u(1)
                .u(0)
                .b(true)
                .u(3)
                .byte(3)
                .u(2)
                .u(0)
                .b(false)
                .u(4)
                .byte(4)
                .u(3)
                .u(0)
                .b(false),
        ),
        down("down-race-aborted", ServerMsg::Race(RaceEvent::Aborted), W::default().u(5).u(3)),
        down(
            "down-race-sat-out",
            ServerMsg::Race(RaceEvent::SatOut { player: 300, activity: Activity::CareerRace }),
            W::default().u(5).u(4).u(300).u(3),
        ),
        kicked("kicked-malformed", KickReason::Malformed, W::default().u(0)),
        kicked("kicked-rate-limit", KickReason::RateLimit, W::default().u(1)),
        kicked("kicked-timeout", KickReason::Timeout, W::default().u(2)),
        kicked("kicked-replaced", KickReason::Replaced, W::default().u(3)),
        kicked("kicked-server-closing", KickReason::ServerClosing, W::default().u(4)),
        kicked("kicked-other", KickReason::Other("bye".into()), W::default().u(5).s("bye")),
        down("down-removed", ServerMsg::Removed(RemovedReason::Flagged), W::default().u(8).u(0)),
        down("down-removed-kicked", ServerMsg::Removed(RemovedReason::Kicked), W::default().u(8).u(1)),
        down("down-barred", ServerMsg::Barred { names: vec!["cy".into()] }, W::default().u(9).u(1).s("cy")),
        down("down-be-successor", ServerMsg::BeSuccessor, W::default().u(10)),
        down(
            "down-successor",
            ServerMsg::Successor(Some(SuccessorInfo {
                player: 3,
                fingerprint: [7; 16],
                kind: ReachKind::Public,
                addrs: vec![addr()],
            })),
            addr_hand(W::default().u(11).u(1).u(3).raw(&[7; 16]).u(2).u(1)),
        ),
        down("down-successor-none", ServerMsg::Successor(None), W::default().u(11).u(0)),
        down(
            "down-handover-token",
            ServerMsg::HandoverToken { room: 0xABCD, token: [9; 16] },
            W::default().u(12).u(0xABCD).raw(&[9; 16]),
        ),
        down("down-handover-ready", ServerMsg::HandoverReady { successor: 3 }, W::default().u(13).u(3)),
        down(
            "down-roster",
            ServerMsg::Roster(HandoverRoster {
                room: "lobby".into(),
                code: Some((0x1234, 0x56789)),
                next_player: 5,
                players: vec![RosterEntry { player: 2, profile: profile(), digest: [4; 16] }],
                barred: vec!["cy".into()],
            }),
            profile_hand(W::default().u(14).s("lobby").u(1).u(0x1234).u(0x56789).u(5).u(1).u(2))
                .raw(&[4; 16])
                .u(1)
                .s("cy"),
        ),
        down("down-race-carry", ServerMsg::RaceCarry(Some(carry)), carry_hand),
        down("down-race-carry-none", ServerMsg::RaceCarry(None), W::default().u(15).u(0)),
        down("down-chat", ServerMsg::Chat { player: 2, text: "gg Zoë!".into() }, W::default().u(16).u(2).s("gg Zoë!")),
        down("down-chat-muted", ServerMsg::ChatMuted { players: vec![2, 300] }, W::default().u(18).u(2).u(2).u(300)),
        down("down-chat-muted-none", ServerMsg::ChatMuted { players: vec![] }, W::default().u(18).u(0)),
        // Datagrams.
        V {
            name: "dg-up-pose",
            bytes: postcard::to_stdvec(&DatagramUp::Pose(pose())).unwrap(),
            msg: M::DgUp(DatagramUp::Pose(pose())),
            hand: pose_hand(W::default().u(0)).done(),
        },
        V {
            name: "dg-up-ping",
            bytes: postcard::to_stdvec(&DatagramUp::ClockPing { id: 9, client_us: 100 }).unwrap(),
            msg: M::DgUp(DatagramUp::ClockPing { id: 9, client_us: 100 }),
            hand: W::default().u(1).u(9).u(100).done(),
        },
        V {
            name: "dg-down-pose",
            bytes: postcard::to_stdvec(&DatagramDown::Pose { player: 2, pose: pose() }).unwrap(),
            msg: M::DgDown(DatagramDown::Pose { player: 2, pose: pose() }),
            hand: pose_hand(W::default().u(0).u(2)).done(),
        },
        V {
            name: "dg-down-pong",
            bytes: postcard::to_stdvec(&DatagramDown::ClockPong { id: 9, client_us: 100, server_us: 200 }).unwrap(),
            msg: M::DgDown(DatagramDown::ClockPong { id: 9, client_us: 100, server_us: 200 }),
            hand: W::default().u(1).u(9).u(100).u(200).done(),
        },
    ];
    for (i, e) in ALL_ERRORS.iter().enumerate() {
        v.push(error(ERROR_NAMES[i], *e, i as u64));
    }
    for (i, r) in ALL_CHAT_REFUSALS.iter().enumerate() {
        v.push(down(CHAT_REFUSAL_NAMES[i], ServerMsg::ChatRefused(*r), W::default().u(17).u(i as u64)));
    }
    for (i, a) in ALL_ACTIVITIES.iter().enumerate() {
        v.push(up(ACTIVITY_NAMES[i], ClientMsg::SetActivity(*a), W::default().u(20).u(i as u64)));
    }
    for (i, s) in ALL_STATES.iter().enumerate() {
        let (room, hand) = state(*s, i as u64);
        v.push(down(STATE_NAMES[i], ServerMsg::Room(room), hand));
    }
    v.extend(query_vectors());
    v
}

/// Every vector of the current version (6): its set as shipped in 0.15, then what 0.17 added to it behind a feature bit
/// (compact poses, #795).
fn vectors() -> Vec<V> {
    let mut v = v6_set();
    v.extend(compact_vectors());
    v
}

/// Version 6's whole set (0.15), in its order: version 5's, then version 6's blocks. Version 6 shipped: this set never
/// changes (`version_6_vectors_are_byte_identical`).
fn v6_set() -> Vec<V> {
    let mut v = v5_set();
    v.extend(career_vectors());
    v.extend(look_vectors());
    v.extend(challenge_vectors());
    v.extend(report_vectors());
    v
}

/// The pose of the compact vectors and its 40 bytes written by hand from the rules (docs/developing/room-protocol.md,
/// "Compact poses"): every value is a whole number of its field's steps, so the hand's arithmetic is exact.
fn compact_pose() -> (Pose, Vec<u8>) {
    let p = Pose {
        seq: 300,
        sent_us: 1_000_000,
        epoch: 1,
        activity: Activity::Racing,
        position: [1.0, 2.0, -3.0],
        velocity: [0.5, 0.0, -0.5],
        orientation: [0.0, 0.0, 0.0, 1.0],
        spin: [0.0, 0.0, 1.0],
        steer: -0.5,
        throttle: 1.0,
        brake: 0.0,
        rpm: 5000.0,
        speed: 12.0,
        gear: -1,
        lights: lights::HEADLIGHTS | lights::BRAKE,
    };
    let mut b = Vec::new();
    b.extend(300u16.to_le_bytes());
    b.extend(1_000_000u32.to_le_bytes());
    b.push(1); // epoch
    b.push(1 | (0 << 3)); // activity Racing = 1; gear -1 + 1 = 0
    b.push(lights::HEADLIGHTS | lights::BRAKE);
    for m in [512i32, 1024, -1536] {
        b.extend(&m.to_le_bytes()[..3]); // metres x 512, 24 bits
    }
    for m in [64i16, 0, -64] {
        b.extend(m.to_le_bytes()); // metres per second x 128
    }
    // Smallest three: the largest (w, index 3) is left out; the others are 0, which is code 16383 of 0..32766.
    b.extend(&((3u64 << 45) | (16383 << 30) | (16383 << 15) | 16383).to_le_bytes()[..6]);
    b.extend([0u8, 0, 8]); // spin x 8, signed bytes
    b.push((-64i8) as u8); // steer -0.5 x 127 = -63.5, half away from zero
    b.push(255); // throttle 1
    b.push(0); // brake 0
    b.extend(2500u16.to_le_bytes()); // rpm / 2
    b.extend(1536i16.to_le_bytes()); // speed x 128
    assert_eq!(b.len(), PACKED_LEN);
    (p, b)
}

/// Compact poses (0.17, #795): the hello that offers them, the pose up, the batch down.
fn compact_vectors() -> Vec<V> {
    let (p, hand) = compact_pose();
    let packed = PackedPose::pack(&p);
    let two = PoseBatch(vec![BatchedPose { player: 2, pose: packed }, BatchedPose { player: 300, pose: packed }]);
    let one = PoseBatch(vec![BatchedPose { player: 2, pose: packed }]);
    let dg_up = DatagramUp::PoseQ(packed);
    let dg_one = DatagramDown::PoseBatch(one);
    let dg_two = DatagramDown::PoseBatch(two);
    vec![
        down(
            "down-hello-compact",
            ServerMsg::Hello {
                version: 6,
                server_time_us: 5_000_000,
                pose_hz: 30,
                features: features::CHAT | features::COMPACT_POSE,
            },
            W::default().u(0).u(6).u(5_000_000).byte(30).u(514),
        ),
        V {
            name: "dg-up-pose-q",
            bytes: postcard::to_stdvec(&dg_up).unwrap(),
            msg: M::DgUp(dg_up),
            hand: W::default().u(3).raw(&hand).done(),
        },
        V {
            name: "dg-down-pose-batch-one",
            bytes: postcard::to_stdvec(&dg_one).unwrap(),
            msg: M::DgDown(dg_one),
            hand: W::default().u(3).u(1).u(2).raw(&hand).done(),
        },
        V {
            name: "dg-down-pose-batch-two",
            bytes: postcard::to_stdvec(&dg_two).unwrap(),
            msg: M::DgDown(dg_two),
            hand: W::default().u(3).u(2).u(2).raw(&hand).u(300).raw(&hand).done(),
        },
    ]
}

/// Version 5's whole set (0.14), in its order: version 4's, then what version 5 appended (game rooms, #762; the
/// shared world room, #759; shared traffic, #864; the Server Lobby, #772; trust and moderation, #760). Version 5
/// shipped: this set never changes (`version_5_vectors_are_byte_identical`).
fn v5_set() -> Vec<V> {
    let mut v = v4_vectors();
    v.extend(v5_vectors());
    v.extend(world_vectors());
    v.extend(traffic_vectors());
    v.extend(hub_vectors());
    v.extend(trust_vectors());
    v
}

const ALL_INVITE_ENDS: [InviteEnd; 6] = [
    InviteEnd::Accepted,
    InviteEnd::Declined,
    InviteEnd::Expired,
    InviteEnd::Left,
    InviteEnd::GameClosed,
    InviteEnd::NotJoined,
];
const INVITE_END_NAMES: [&str; 6] = [
    "invite-ended-accepted",
    "invite-ended-declined",
    "invite-ended-expired",
    "invite-ended-left",
    "invite-ended-game-closed",
    "invite-ended-not-joined",
];
const ALL_INVITE_REFUSALS: [InviteRefusal; 11] = [
    InviteRefusal::Off,
    InviteRefusal::NotInHub,
    InviteRefusal::NoSuchPlayer,
    InviteRefusal::Yourself,
    InviteRefusal::NotInGame,
    InviteRefusal::AlreadyThere,
    InviteRefusal::AlreadyInvited,
    InviteRefusal::TooFast,
    InviteRefusal::TooMany,
    InviteRefusal::Cooldown,
    InviteRefusal::NoSuchInvite,
];
const INVITE_REFUSAL_NAMES: [&str; 11] = [
    "invite-refused-off",
    "invite-refused-not-in-hub",
    "invite-refused-no-such-player",
    "invite-refused-yourself",
    "invite-refused-not-in-game",
    "invite-refused-already-there",
    "invite-refused-already-invited",
    "invite-refused-too-fast",
    "invite-refused-too-many",
    "invite-refused-cooldown",
    "invite-refused-no-such-invite",
];

fn invite_end_index(e: &InviteEnd) -> usize {
    ALL_INVITE_ENDS.iter().position(|x| x == e).unwrap()
}
fn invite_refusal_index(r: &InviteRefusal) -> usize {
    ALL_INVITE_REFUSALS.iter().position(|x| x == r).unwrap()
}
fn presence_state_index(s: &PresenceState) -> usize {
    match s {
        PresenceState::InHub => 0,
        PresenceState::InGame { .. } => 1,
        PresenceState::Racing { .. } => 2,
        PresenceState::FreeRoam { .. } => 3,
    }
}

/// Version 5's additions for the Server Lobby (#772): presence, the pushed list of lobby games, invites.
fn hub_vectors() -> Vec<V> {
    let entry = GameEntry { game: 5, setup: lobby_setup(), racers: 2, phase: GamePhase::Waiting };
    let entry_hand = |w: W| lobby_setup_hand(w.u(5)).byte(2).u(0);
    let pe = |id: u32, state: PresenceState| PresenceEntry { id, profile: profile(), state };
    let presence = PresenceUpdate {
        count: 40,
        players: vec![
            pe(3, PresenceState::InHub),
            pe(4, PresenceState::InGame { game: Some(5) }),
            pe(300, PresenceState::Racing { game: None }),
            pe(6, PresenceState::FreeRoam { instance: 2 }),
        ],
        left: vec![9],
    };
    let mut ph = W::default().u(27).u(40).u(4);
    ph = profile_hand(ph.u(3)).u(0);
    ph = profile_hand(ph.u(4)).u(1).byte(1).u(5);
    ph = profile_hand(ph.u(300)).u(2).byte(0);
    ph = profile_hand(ph.u(6)).u(3).u(2);
    ph = ph.u(1).u(9);
    let mut v = vec![
        up(
            "up-enter-hub",
            ClientMsg::EnterHub { profile: profile(), features: features::HUB | features::GAME_ROOMS },
            profile_hand(W::default().u(29)).u(36),
        ),
        up("up-invite", ClientMsg::Invite { player: 300 }, W::default().u(30).u(300)),
        up("up-answer-invite-accept", ClientMsg::AnswerInvite { invite: 7, accept: true }, W::default().u(31).u(7).b(true)),
        up("up-answer-invite-decline", ClientMsg::AnswerInvite { invite: 7, accept: false }, W::default().u(31).u(7).b(false)),
        down("down-hub-entered", ServerMsg::HubEntered { player: 300 }, W::default().u(26).u(300)),
        down("down-presence", ServerMsg::Presence(presence), ph),
        down(
            "down-presence-left",
            ServerMsg::Presence(PresenceUpdate { count: 0, players: vec![], left: vec![3] }),
            W::default().u(27).u(0).u(0).u(1).u(3),
        ),
        down(
            "down-lobbies",
            ServerMsg::Lobbies(LobbyUpdate { count: 3, games: vec![entry.clone()], closed: vec![6] }),
            entry_hand(W::default().u(28).u(3).u(1)).u(1).u(6),
        ),
        down(
            "down-lobbies-none",
            ServerMsg::Lobbies(LobbyUpdate { count: 0, games: vec![], closed: vec![] }),
            W::default().u(28).u(0).u(0).u(0),
        ),
        down(
            "down-invited",
            ServerMsg::Invited(InviteInfo { invite: 7, from: 4, game: entry }),
            entry_hand(W::default().u(29).u(7).u(4)),
        ),
        down("down-invite-sent", ServerMsg::InviteSent { invite: 7, to: 300 }, W::default().u(30).u(7).u(300)),
    ];
    for (i, e) in ALL_INVITE_ENDS.iter().enumerate() {
        v.push(down(INVITE_END_NAMES[i], ServerMsg::InviteEnded { invite: 7, why: *e }, W::default().u(31).u(7).u(i as u64)));
    }
    for (i, r) in ALL_INVITE_REFUSALS.iter().enumerate() {
        v.push(down(INVITE_REFUSAL_NAMES[i], ServerMsg::InviteRefused(*r), W::default().u(32).u(i as u64)));
    }
    v.push(down("down-hub-refused-full", ServerMsg::HubRefused(RefuseReason::RoomFull), W::default().u(33).u(2)));
    v.push(refused("refused-no-hub", RefuseReason::NoHub, W::default().u(9)));
    v.push(down("down-hub-refused-no-hub", ServerMsg::HubRefused(RefuseReason::NoHub), W::default().u(33).u(9)));
    v
}

fn shared_car(id: u32) -> SharedCar {
    SharedCar {
        id,
        model: 12,
        flags: car_flags::HIT | car_flags::BRAKE,
        position: [100.5, -20.25, 3.0],
        orientation: [0.0, 0.0, 0.5, 0.75],
        velocity: [20.0, 0.0, -0.5],
    }
}
fn shared_car_hand(w: W, id: u64) -> W {
    let c = shared_car(0);
    let mut w = w.u(id).u(12).byte(3);
    for v in c.position.iter().chain(&c.orientation).chain(&c.velocity) {
        w = w.f(*v);
    }
    w
}

/// Version 5's additions for shared traffic (#864), after the shared world's.
fn traffic_vectors() -> Vec<V> {
    let id = 3 * 65536 + 70_000 % 65536;
    let batch = TrafficBatch { group: 4, epoch: 300, sent_us: 4_000_000, cars: vec![shared_car(id), shared_car(id + 1)] };
    let batch_hand = |w: W| {
        let w = w.u(4).u(300).u(4_000_000).u(2);
        shared_car_hand(shared_car_hand(w, u64::from(id)), u64::from(id + 1))
    };
    let role = TrafficRole {
        mode: TrafficMode::Ghost,
        group: 4,
        epoch: 300,
        owner: 3,
        members: vec![3, 300],
        held: vec![TrafficHold { car: id, player: 300 }],
    };
    vec![
        up("up-traffic-take", ClientMsg::TrafficTake { epoch: 300, car: id }, W::default().u(27).u(300).u(u64::from(id))),
        up(
            "up-traffic-give",
            ClientMsg::TrafficGive { epoch: 300, cars: vec![shared_car(id)] },
            shared_car_hand(W::default().u(28).u(300).u(1), u64::from(id)),
        ),
        down(
            "down-traffic-role",
            ServerMsg::Traffic(role),
            W::default().u(24).u(1).u(4).u(300).u(3).u(2).u(3).u(300).u(1).u(u64::from(id)).u(300),
        ),
        down(
            "down-traffic-alone-shared",
            ServerMsg::Traffic(TrafficRole::default()),
            W::default().u(24).u(0).u(0).u(0).u(0).u(0).u(0),
        ),
        down(
            "down-traffic-alone-local",
            ServerMsg::Traffic(TrafficRole { mode: TrafficMode::Local, ..Default::default() }),
            W::default().u(24).u(2).u(0).u(0).u(0).u(0).u(0),
        ),
        down(
            "down-traffic-cars",
            ServerMsg::TrafficCars { epoch: 301, cars: vec![shared_car(id)] },
            shared_car_hand(W::default().u(25).u(301).u(1), u64::from(id)),
        ),
        V {
            name: "dg-up-traffic",
            bytes: postcard::to_stdvec(&DatagramUp::Traffic(batch.clone())).unwrap(),
            msg: M::DgUp(DatagramUp::Traffic(batch.clone())),
            hand: batch_hand(W::default().u(2)).done(),
        },
        V {
            name: "dg-down-traffic",
            bytes: postcard::to_stdvec(&DatagramDown::Traffic(batch.clone())).unwrap(),
            msg: M::DgDown(DatagramDown::Traffic(batch)),
            hand: batch_hand(W::default().u(2)).done(),
        },
    ]
}

fn traffic_mode_index(m: &TrafficMode) -> usize {
    match m {
        TrafficMode::Shared => 0,
        TrafficMode::Ghost => 1,
        TrafficMode::Local => 2,
    }
}

/// Version 6 (0.15): tuned cars (#791), after the career event's.
fn look_vectors() -> Vec<V> {
    vec![
        up("up-set-look", ClientMsg::SetLook(look()), look_hand(W::default().u(33))),
        up(
            "up-set-look-stock",
            ClientMsg::SetLook(CarLook { car: 7, parts: vec![], perf: [0; 3] }),
            W::default().u(33).u(7).u(0).u(0).u(0).u(0),
        ),
        down("down-look", ServerMsg::Look { player: 300, look: look() }, look_hand(W::default().u(34).u(300))),
    ]
}

/// Version 6 (0.15): a career event as the picked race (#787).
fn career_vectors() -> Vec<V> {
    vec![
        up(
            "up-pick-career-race",
            ClientMsg::PickCareerRace { setup: setup(), event: 0xDD60_E402 },
            setup_hand(W::default().u(32)).u(0xDD60_E402),
        ),
        down(
            "down-race-career-event",
            ServerMsg::Race(RaceEvent::CareerEvent { event: 0xDD60_E402 }),
            W::default().u(5).u(5).u(0xDD60_E402),
        ),
    ]
}

fn challenge_race() -> ChallengeRace {
    ChallengeRace { mode: RaceMode::Circuit, track: 4021, laps: 3, direction: Direction::Reverse }
}
fn challenge_race_hand(w: W) -> W {
    w.u(1).u(4021).byte(3).u(1)
}

const ALL_CHALLENGE_REFUSALS: [ChallengeRefusal; 7] = [
    ChallengeRefusal::Off,
    ChallengeRefusal::NoSuchPlayer,
    ChallengeRefusal::Yourself,
    ChallengeRefusal::Busy,
    ChallengeRefusal::Pending,
    ChallengeRefusal::TooFast,
    ChallengeRefusal::Race(ErrorCode::TrackNotForMode),
];
const CHALLENGE_REFUSAL_NAMES: [&str; 7] = [
    "challenge-refused-off",
    "challenge-refused-no-such-player",
    "challenge-refused-yourself",
    "challenge-refused-busy",
    "challenge-refused-pending",
    "challenge-refused-too-fast",
    "challenge-refused-race",
];
const ALL_CHALLENGE_ENDS: [ChallengeEnd; 5] =
    [ChallengeEnd::Declined, ChallengeEnd::Withdrawn, ChallengeEnd::Expired, ChallengeEnd::Left, ChallengeEnd::NoRace];
const CHALLENGE_END_NAMES: [&str; 5] =
    ["challenge-ended-declined", "challenge-ended-withdrawn", "challenge-ended-expired", "challenge-ended-left", "challenge-ended-no-race"];
const ALL_NOT_COUNTED: [NotCounted; 3] = [NotCounted::NotSeen, NotCounted::NoFinish, NotCounted::Flagged];
const NOT_COUNTED_NAMES: [&str; 3] =
    ["challenge-result-not-seen", "challenge-result-no-finish", "challenge-result-flagged"];

/// Version 6 (0.15): chat reports (#761), after the challenges': the server's hello offering `REPORT`, and the report.
fn report_vectors() -> Vec<V> {
    vec![
        down(
            "down-hello-report",
            ServerMsg::Hello { version: 6, server_time_us: 5_000_000, pose_hz: 30, features: features::CHAT | features::REPORT },
            W::default().u(0).u(6).u(5_000_000).byte(30).u(258),
        ),
        up("up-chat-report", ClientMsg::ChatReport { player: 300 }, W::default().u(37).u(300)),
        up("up-chat-report-zero", ClientMsg::ChatReport { player: 0 }, W::default().u(37).u(0)),
    ]
}

/// Version 6 (0.15): player challenges (#778), after the tuned cars': the hello at version 6, the three messages up, every
/// `ChallengeEvent` down with every refusal, end and verdict.
fn challenge_vectors() -> Vec<V> {
    let ev = |e: ChallengeEvent| ServerMsg::Challenge(e);
    let drag = ChallengeRace { mode: RaceMode::Drag, track: 7, laps: 1, direction: Direction::Forward };
    let mut v = vec![
        up("up-hello-v6", ClientMsg::Hello { version: 6, build: "ob".into() }, W::default().u(0).u(6).s("ob")),
        down(
            "down-hello-v6",
            ServerMsg::Hello { version: 6, server_time_us: 5_000_000, pose_hz: 30, features: features::CHALLENGES },
            W::default().u(0).u(6).u(5_000_000).byte(30).u(128),
        ),
        refused("refused-version-v6", RefuseReason::VersionMismatch { server: 6 }, W::default().u(0).u(6)),
        up(
            "up-challenge",
            ClientMsg::Challenge { to: 300, race: challenge_race() },
            challenge_race_hand(W::default().u(34).u(300)),
        ),
        up("up-challenge-drag", ClientMsg::Challenge { to: 2, race: drag }, W::default().u(34).u(2).u(4).u(7).byte(1).u(0)),
        up("up-challenge-accept", ClientMsg::ChallengeAnswer { challenge: 5, accept: true }, W::default().u(35).u(5).b(true)),
        up("up-challenge-decline", ClientMsg::ChallengeAnswer { challenge: 5, accept: false }, W::default().u(35).u(5).b(false)),
        up("up-challenge-withdraw", ClientMsg::ChallengeWithdraw { challenge: 5 }, W::default().u(36).u(5)),
        down(
            "down-challenge-sent",
            ev(ChallengeEvent::Sent { challenge: 5, to: 300, race: challenge_race() }),
            challenge_race_hand(W::default().u(35).u(0).u(5).u(300)),
        ),
        down(
            "down-challenge-offered",
            ev(ChallengeEvent::Offered { challenge: 5, from: 2, race: challenge_race() }),
            challenge_race_hand(W::default().u(35).u(1).u(5).u(2)),
        ),
        down("down-challenge-accepted", ev(ChallengeEvent::Accepted { challenge: 5 }), W::default().u(35).u(3).u(5)),
        down(
            "challenge-result-won",
            ev(ChallengeEvent::Result { challenge: 5, verdict: ChallengeVerdict::Won { winner: 300 } }),
            W::default().u(35).u(5).u(5).u(0).u(300),
        ),
    ];
    for (i, r) in ALL_CHALLENGE_REFUSALS.iter().enumerate() {
        let hand = W::default().u(35).u(2).u(i as u64);
        let hand = match r {
            ChallengeRefusal::Race(e) => hand.u(error_index(e) as u64),
            _ => hand,
        };
        v.push(down(CHALLENGE_REFUSAL_NAMES[i], ev(ChallengeEvent::Refused(*r)), hand));
    }
    for (i, why) in ALL_CHALLENGE_ENDS.iter().enumerate() {
        let hand = W::default().u(35).u(4).u(5).u(i as u64);
        v.push(down(CHALLENGE_END_NAMES[i], ev(ChallengeEvent::Ended { challenge: 5, why: *why }), hand));
    }
    for (i, n) in ALL_NOT_COUNTED.iter().enumerate() {
        let hand = W::default().u(35).u(5).u(5).u(1).u(i as u64);
        let verdict = ChallengeVerdict::NotCounted(*n);
        v.push(down(NOT_COUNTED_NAMES[i], ev(ChallengeEvent::Result { challenge: 5, verdict }), hand));
    }
    v
}

fn challenge_event_index(e: &ChallengeEvent) -> usize {
    match e {
        ChallengeEvent::Sent { .. } => 0,
        ChallengeEvent::Offered { .. } => 1,
        ChallengeEvent::Refused(_) => 2,
        ChallengeEvent::Accepted { .. } => 3,
        ChallengeEvent::Ended { .. } => 4,
        ChallengeEvent::Result { .. } => 5,
    }
}
fn challenge_refusal_index(r: &ChallengeRefusal) -> usize {
    match r {
        ChallengeRefusal::Off => 0,
        ChallengeRefusal::NoSuchPlayer => 1,
        ChallengeRefusal::Yourself => 2,
        ChallengeRefusal::Busy => 3,
        ChallengeRefusal::Pending => 4,
        ChallengeRefusal::TooFast => 5,
        ChallengeRefusal::Race(_) => 6,
    }
}
fn challenge_end_index(e: &ChallengeEnd) -> usize {
    match e {
        ChallengeEnd::Declined => 0,
        ChallengeEnd::Withdrawn => 1,
        ChallengeEnd::Expired => 2,
        ChallengeEnd::Left => 3,
        ChallengeEnd::NoRace => 4,
    }
}
fn verdict_index(v: &ChallengeVerdict) -> usize {
    match v {
        ChallengeVerdict::Won { .. } => 0,
        ChallengeVerdict::NotCounted(NotCounted::NotSeen) => 1,
        ChallengeVerdict::NotCounted(NotCounted::NoFinish) => 2,
        ChallengeVerdict::NotCounted(NotCounted::Flagged) => 3,
    }
}
fn direction_index(d: &Direction) -> usize {
    match d {
        Direction::Forward => 0,
        Direction::Reverse => 1,
    }
}

/// Version 5's new messages (0.14): game rooms on a server (#762).
fn v5_vectors() -> Vec<V> {
    const CODE: u64 = 0x1234_5678_9AB;
    let entry = |game: u32, racers: u8, phase: GamePhase| GameEntry { game, setup: lobby_setup(), racers, phase };
    let entry_hand = |w: W, game: u64, racers: u8, phase: u64| lobby_setup_hand(w.u(game)).byte(racers).u(phase);
    let mut v = vec![
        up("up-list-games", ClientMsg::ListGames { from: 300 }, W::default().u(22).u(300)),
        up(
            "up-create-game",
            ClientMsg::CreateGame { profile: profile(), setup: lobby_setup(), features: 7 },
            lobby_setup_hand(profile_hand(W::default().u(23))).u(7),
        ),
        up(
            "up-join-game-listed",
            ClientMsg::JoinGame { target: GameTarget::Listed { game: 5 }, profile: profile(), features: 4 },
            profile_hand(W::default().u(24).u(0).u(5)).u(4),
        ),
        up(
            "up-join-game-code",
            ClientMsg::JoinGame { target: GameTarget::Code { code: CODE }, profile: profile(), features: 4 },
            profile_hand(W::default().u(24).u(1).u(CODE)).u(4),
        ),
        down(
            "down-game-list",
            ServerMsg::GameList {
                games: vec![
                    entry(5, 1, GamePhase::Waiting),
                    entry(6, 2, GamePhase::Countdown),
                    entry(300, 4, GamePhase::Racing),
                ],
                more: true,
            },
            entry_hand(entry_hand(entry_hand(W::default().u(19).u(3), 5, 1, 0), 6, 2, 1), 300, 4, 2).byte(1),
        ),
        down("down-game-list-empty", ServerMsg::GameList { games: vec![], more: false }, W::default().u(19).u(0).byte(0)),
        down("down-game-created", ServerMsg::GameCreated { game: 5, code: CODE }, W::default().u(20).u(5).u(CODE)),
    ];
    for (i, r) in ALL_GAME_REFUSALS.iter().enumerate() {
        let hand = W::default().u(21).u(i as u64);
        let hand = match r {
            GameRefusal::LockedOut { seconds } => hand.u(u64::from(*seconds)),
            GameRefusal::Setup(e) => hand.u(error_index(e) as u64),
            _ => hand,
        };
        v.push(down(GAME_REFUSAL_NAMES[i], ServerMsg::GameRefused(*r), hand));
    }
    v
}

const ALL_GAME_REFUSALS: [GameRefusal; 8] = [
    GameRefusal::Off,
    GameRefusal::NoSuchGame,
    GameRefusal::NeedsCode,
    GameRefusal::LockedOut { seconds: 600 },
    GameRefusal::Busy,
    GameRefusal::TooFast,
    GameRefusal::TooManyGames,
    GameRefusal::Setup(ErrorCode::TrackNotInstalled),
];
const GAME_REFUSAL_NAMES: [&str; 8] = [
    "game-refused-off",
    "game-refused-no-such-game",
    "game-refused-needs-code",
    "game-refused-locked-out",
    "game-refused-busy",
    "game-refused-too-fast",
    "game-refused-too-many-games",
    "game-refused-setup",
];

fn game_refusal_index(r: &GameRefusal) -> usize {
    match r {
        GameRefusal::Off => 0,
        GameRefusal::NoSuchGame => 1,
        GameRefusal::NeedsCode => 2,
        GameRefusal::LockedOut { .. } => 3,
        GameRefusal::Busy => 4,
        GameRefusal::TooFast => 5,
        GameRefusal::TooManyGames => 6,
        GameRefusal::Setup(_) => 7,
    }
}
fn game_phase_index(p: &GamePhase) -> usize {
    match p {
        GamePhase::Waiting => 0,
        GamePhase::Countdown => 1,
        GamePhase::Racing => 2,
    }
}
fn game_target_index(t: &GameTarget) -> usize {
    match t {
        GameTarget::Listed { .. } => 0,
        GameTarget::Code { .. } => 1,
    }
}

/// Version 5's additions for the shared world room (#759): the hello at version 5, the shared world's messages, refusal and errors.
fn world_vectors() -> Vec<V> {
    let world = WorldUpdate {
        instance: 2,
        count: 17,
        capacity: 64,
        players: vec![WorldPlayer { id: 300, profile: profile(), activity: Activity::Shop }],
        left: vec![7],
    };
    let world_hand = profile_hand(W::default().u(22).u(2).u(17).u(64).u(1).u(300)).u(4).u(1).u(7);
    let gone = WorldUpdate { instance: 1, count: 0, capacity: 64, players: vec![], left: vec![300] };
    vec![
        up("up-hello-v5", ClientMsg::Hello { version: 5, build: "ob".into() }, W::default().u(0).u(5).s("ob")),
        down(
            "down-hello-v5",
            ServerMsg::Hello { version: 5, server_time_us: 5_000_000, pose_hz: 30, features: features::WORLD },
            W::default().u(0).u(5).u(5_000_000).byte(30).u(8),
        ),
        refused("refused-version-v5", RefuseReason::VersionMismatch { server: 5 }, W::default().u(0).u(5)),
        up(
            "up-join-world",
            ClientMsg::JoinWorld { profile: profile(), resume: None, instance: Some(2), features: features::WORLD },
            profile_hand(W::default().u(25)).byte(0).byte(1).u(2).u(8),
        ),
        up(
            "up-join-world-any",
            ClientMsg::JoinWorld {
                profile: profile(),
                resume: Some(Resume { player: 3, token: [9; 16] }),
                instance: None,
                features: features::WORLD | features::CHAT,
            },
            profile_hand(W::default().u(25)).byte(1).u(3).raw(&[9; 16]).byte(0).u(10),
        ),
        up("up-world-list", ClientMsg::WorldList, W::default().u(26)),
        down("down-world", ServerMsg::World(world), world_hand),
        down("down-world-left", ServerMsg::World(gone), W::default().u(22).u(1).u(0).u(64).u(0).u(1).u(300)),
        down(
            "down-worlds",
            ServerMsg::Worlds {
                capacity: 64,
                instances: vec![WorldInstance { instance: 1, players: 64 }, WorldInstance { instance: 2, players: 17 }],
            },
            W::default().u(23).u(64).u(2).u(1).u(64).u(2).u(17),
        ),
        down("down-worlds-none", ServerMsg::Worlds { capacity: 8, instances: vec![] }, W::default().u(23).u(8).u(0)),
        refused("refused-no-world", RefuseReason::NoWorld, W::default().u(8)),
        error("error-in-world", ErrorCode::InWorld, 17),
        error("error-no-world", ErrorCode::NoWorld, 18),
    ]
}

/// Version 5's additions for trust and moderation (#760), after the shared world's: the car refusal, the operator's
/// ban and bar, the world's missing key, and the profile errors.
fn trust_vectors() -> Vec<V> {
    vec![
        refused("refused-bad-car", RefuseReason::BadCar, W::default().u(10)),
        kicked("kicked-banned", KickReason::Banned, W::default().u(6)),
        kicked("kicked-barred", KickReason::Barred { secs: 600 }, W::default().u(7).u(600)),
        kicked("kicked-no-key", KickReason::NoKey, W::default().u(8)),
        error("error-bad-name", ErrorCode::BadName, 19),
        error("error-bad-car", ErrorCode::BadCar, 20),
    ]
}

/// The server-info query's vectors (#758), kept in their own block at the end: the question (padded to 96 bytes) and
/// two answers. The hand-written bytes follow the spec's layout and nothing of the crate's encoder.
fn query_vectors() -> Vec<V> {
    use ob_net_proto::query::{encode_answer, encode_question, Answer, Question, ServerInfo};
    let nonce = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let q = Question { version: 4, nonce };
    let mut qh = vec![0x30, b'O', b'B', b'Q', 4, 0, 1];
    qh.extend_from_slice(&nonce);
    qh.resize(96, 0);
    let named = Answer {
        nonce,
        info: ServerInfo { version: 4, features: 1, players: 3, max_players: 64, name: Some("Night Run".into()) },
    };
    let mut nh = vec![0x31, b'O', b'B', b'Q', 4, 0, 1, 0, 0, 0];
    nh.extend_from_slice(&nonce);
    nh.extend_from_slice(&[3, 0, 64, 0, 9]);
    nh.extend_from_slice(b"Night Run");
    let bare = Answer { nonce, info: ServerInfo { version: 4, features: 0, players: 0, max_players: 8, name: None } };
    let mut bh = vec![0x31, b'O', b'B', b'Q', 4, 0, 0, 0, 0, 0];
    bh.extend_from_slice(&nonce);
    bh.extend_from_slice(&[0, 0, 8, 0, 0]);
    vec![
        V { name: "query-question", bytes: encode_question(&q), msg: M::QueryQ(q), hand: qh },
        V { name: "query-answer-named", bytes: encode_answer(&named).unwrap(), msg: M::QueryA(named), hand: nh },
        V { name: "query-answer-bare", bytes: encode_answer(&bare).unwrap(), msg: M::QueryA(bare), hand: bh },
    ]
}

const ALL_ERRORS: [ErrorCode; 17] = [
    ErrorCode::NotInRoom,
    ErrorCode::NotHost,
    ErrorCode::RaceBusy,
    ErrorCode::NoRace,
    ErrorCode::BadFinish,
    ErrorCode::SayTooFast,
    ErrorCode::NameTaken,
    ErrorCode::BadRace,
    ErrorCode::NotSuccessor,
    ErrorCode::NoLobby,
    ErrorCode::NotAllReady,
    ErrorCode::CountdownRunning,
    ErrorCode::TrackNotInstalled,
    ErrorCode::TrackNotForMode,
    ErrorCode::BadLaps,
    ErrorCode::TooManyPlayers,
    ErrorCode::TooFast,
];
const ERROR_NAMES: [&str; 17] = [
    "error-not-in-room",
    "error-not-host",
    "error-race-busy",
    "error-no-race",
    "error-bad-finish",
    "error-say-too-fast",
    "error-name-taken",
    "error-bad-race",
    "error-not-successor",
    "error-no-lobby",
    "error-not-all-ready",
    "error-countdown-running",
    "error-track-not-installed",
    "error-track-not-for-mode",
    "error-bad-laps",
    "error-too-many-players",
    "error-too-fast",
];
const ALL_CHAT_REFUSALS: [ChatRefusal; 5] =
    [ChatRefusal::Off, ChatRefusal::NoKey, ChatRefusal::TooFast, ChatRefusal::Muted, ChatRefusal::Banned];
const CHAT_REFUSAL_NAMES: [&str; 5] =
    ["chat-refused-off", "chat-refused-no-key", "chat-refused-too-fast", "chat-refused-muted", "chat-refused-banned"];
const ALL_ACTIVITIES: [Activity; 7] = [
    Activity::FreeRoam,
    Activity::Racing,
    Activity::Paused,
    Activity::CareerRace,
    Activity::Shop,
    Activity::Scene,
    Activity::Menus,
];
const ACTIVITY_NAMES: [&str; 7] = [
    "up-activity-free-roam",
    "up-activity-racing",
    "up-activity-paused",
    "up-activity-career-race",
    "up-activity-shop",
    "up-activity-scene",
    "up-activity-menus",
];
const ALL_STATES: [LobbyState; 5] =
    [LobbyState::NotReady, LobbyState::Ready, LobbyState::Loading, LobbyState::Racing, LobbyState::Results];
const STATE_NAMES: [&str; 5] = ["state-not-ready", "state-ready", "state-loading", "state-racing", "state-results"];

fn up_index(m: &ClientMsg) -> usize {
    match m {
        ClientMsg::Hello { .. } => 0,
        ClientMsg::Join { .. } => 1,
        ClientMsg::SetProfile(_) => 2,
        ClientMsg::Say { .. } => 3,
        ClientMsg::PickRace(_) => 4,
        ClientMsg::RaceReady => 5,
        ClientMsg::FinishReport(_) => 6,
        ClientMsg::AbortRace => 7,
        ClientMsg::Leave => 8,
        ClientMsg::LetRejoin { .. } => 9,
        ClientMsg::DidNotFinish => 10,
        ClientMsg::Reach(_) => 11,
        ClientMsg::SuccessorKey { .. } => 12,
        ClientMsg::SuccessorAck { .. } => 13,
        ClientMsg::StageSetup(_) => 14,
        ClientMsg::SetReady(_) => 15,
        ClientMsg::Start => 16,
        ClientMsg::Chat { .. } => 17,
        ClientMsg::ChatKey(_) => 18,
        ClientMsg::ChatMute { .. } => 19,
        ClientMsg::SetActivity(_) => 20,
        ClientMsg::Kick { .. } => 21,
        ClientMsg::ListGames { .. } => 22,
        ClientMsg::CreateGame { .. } => 23,
        ClientMsg::JoinGame { .. } => 24,
        ClientMsg::JoinWorld { .. } => 25,
        ClientMsg::WorldList => 26,
        ClientMsg::TrafficTake { .. } => 27,
        ClientMsg::TrafficGive { .. } => 28,
        ClientMsg::EnterHub { .. } => 29,
        ClientMsg::Invite { .. } => 30,
        ClientMsg::AnswerInvite { .. } => 31,
        ClientMsg::PickCareerRace { .. } => 32,
        ClientMsg::SetLook(_) => 33,
        ClientMsg::Challenge { .. } => 34,
        ClientMsg::ChallengeAnswer { .. } => 35,
        ClientMsg::ChallengeWithdraw { .. } => 36,
        ClientMsg::ChatReport { .. } => 37,
    }
}
const UP_VARIANTS: usize = 38;

fn down_index(m: &ServerMsg) -> usize {
    match m {
        ServerMsg::Hello { .. } => 0,
        ServerMsg::Joined { .. } => 1,
        ServerMsg::Refused(_) => 2,
        ServerMsg::Room(_) => 3,
        ServerMsg::Said { .. } => 4,
        ServerMsg::Race(_) => 5,
        ServerMsg::Error(_) => 6,
        ServerMsg::Kicked(_) => 7,
        ServerMsg::Removed(_) => 8,
        ServerMsg::Barred { .. } => 9,
        ServerMsg::BeSuccessor => 10,
        ServerMsg::Successor(_) => 11,
        ServerMsg::HandoverToken { .. } => 12,
        ServerMsg::HandoverReady { .. } => 13,
        ServerMsg::Roster(_) => 14,
        ServerMsg::RaceCarry(_) => 15,
        ServerMsg::Chat { .. } => 16,
        ServerMsg::ChatRefused(_) => 17,
        ServerMsg::ChatMuted { .. } => 18,
        ServerMsg::GameList { .. } => 19,
        ServerMsg::GameCreated { .. } => 20,
        ServerMsg::GameRefused(_) => 21,
        ServerMsg::World(_) => 22,
        ServerMsg::Worlds { .. } => 23,
        ServerMsg::Traffic(_) => 24,
        ServerMsg::TrafficCars { .. } => 25,
        ServerMsg::HubEntered { .. } => 26,
        ServerMsg::Presence(_) => 27,
        ServerMsg::Lobbies(_) => 28,
        ServerMsg::Invited(_) => 29,
        ServerMsg::InviteSent { .. } => 30,
        ServerMsg::InviteEnded { .. } => 31,
        ServerMsg::InviteRefused(_) => 32,
        ServerMsg::HubRefused(_) => 33,
        ServerMsg::Look { .. } => 34,
        ServerMsg::Challenge(_) => 35,
    }
}
const DOWN_VARIANTS: usize = 36;

fn refusal_index(r: &RefuseReason) -> usize {
    match r {
        RefuseReason::VersionMismatch { .. } => 0,
        RefuseReason::ServerFull => 1,
        RefuseReason::RoomFull => 2,
        RefuseReason::NameTaken => 3,
        RefuseReason::BadName => 4,
        RefuseReason::Protocol => 5,
        RefuseReason::Other(_) => 6,
        RefuseReason::Removed => 7,
        RefuseReason::NoWorld => 8,
        RefuseReason::NoHub => 9,
        RefuseReason::BadCar => 10,
    }
}
fn kick_index(k: &KickReason) -> usize {
    match k {
        KickReason::Malformed => 0,
        KickReason::RateLimit => 1,
        KickReason::Timeout => 2,
        KickReason::Replaced => 3,
        KickReason::ServerClosing => 4,
        KickReason::Other(_) => 5,
        KickReason::Banned => 6,
        KickReason::Barred { .. } => 7,
        KickReason::NoKey => 8,
    }
}
fn error_index(e: &ErrorCode) -> usize {
    match e {
        ErrorCode::NotInRoom => 0,
        ErrorCode::NotHost => 1,
        ErrorCode::RaceBusy => 2,
        ErrorCode::NoRace => 3,
        ErrorCode::BadFinish => 4,
        ErrorCode::SayTooFast => 5,
        ErrorCode::NameTaken => 6,
        ErrorCode::BadRace => 7,
        ErrorCode::NotSuccessor => 8,
        ErrorCode::NoLobby => 9,
        ErrorCode::NotAllReady => 10,
        ErrorCode::CountdownRunning => 11,
        ErrorCode::TrackNotInstalled => 12,
        ErrorCode::TrackNotForMode => 13,
        ErrorCode::BadLaps => 14,
        ErrorCode::TooManyPlayers => 15,
        ErrorCode::TooFast => 16,
        ErrorCode::InWorld => 17,
        ErrorCode::NoWorld => 18,
        ErrorCode::BadName => 19,
        ErrorCode::BadCar => 20,
    }
}
fn event_index(e: &RaceEvent) -> usize {
    match e {
        RaceEvent::Load { .. } => 0,
        RaceEvent::Countdown { .. } => 1,
        RaceEvent::Results { .. } => 2,
        RaceEvent::Aborted => 3,
        RaceEvent::SatOut { .. } => 4,
        RaceEvent::CareerEvent { .. } => 5,
    }
}
fn activity_index(a: &Activity) -> usize {
    match a {
        Activity::FreeRoam => 0,
        Activity::Racing => 1,
        Activity::Paused => 2,
        Activity::CareerRace => 3,
        Activity::Shop => 4,
        Activity::Scene => 5,
        Activity::Menus => 6,
    }
}
fn chat_refusal_index(r: &ChatRefusal) -> usize {
    match r {
        ChatRefusal::Off => 0,
        ChatRefusal::NoKey => 1,
        ChatRefusal::TooFast => 2,
        ChatRefusal::Muted => 3,
        ChatRefusal::Banned => 4,
    }
}
fn state_index(s: &LobbyState) -> usize {
    match s {
        LobbyState::NotReady => 0,
        LobbyState::Ready => 1,
        LobbyState::Loading => 2,
        LobbyState::Racing => 3,
        LobbyState::Results => 4,
    }
}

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

#[test]
fn every_message_has_a_vector() {
    let v = vectors();
    let (mut up, mut down) = ([0; UP_VARIANTS], [0; DOWN_VARIANTS]);
    let (mut refs, mut kicks, mut errs, mut events, mut states) = ([0; 11], [0; 9], [0; 21], [0; 6], [0; 5]);
    let (mut invite_ends, mut invite_refusals, mut presence_states) = ([0; 6], [0; 11], [0; 4]);
    let mut activities = [0; 7];
    let (mut dg_up, mut dg_down, mut chat) = ([0; 4], [0; 4], [0; 5]);
    let mut traffic_modes = [0; 3];
    let (mut game_refusals, mut phases, mut targets) = ([0; 8], [0; 3], [0; 2]);
    let (mut ch_events, mut ch_refusals, mut ch_ends, mut verdicts, mut directions) = ([0; 6], [0; 7], [0; 5], [0; 4], [0; 2]);
    for x in &v {
        match &x.msg {
            M::Up(m) => {
                up[up_index(m)] += 1;
                if let ClientMsg::SetActivity(a) = m {
                    activities[activity_index(a)] += 1;
                }
                if let ClientMsg::JoinGame { target, .. } = m {
                    targets[game_target_index(target)] += 1;
                }
                if let ClientMsg::Challenge { race, .. } = m {
                    directions[direction_index(&race.direction)] += 1;
                }
            }
            M::Down(m) => {
                down[down_index(m)] += 1;
                match m {
                    ServerMsg::Refused(r) => refs[refusal_index(r)] += 1,
                    ServerMsg::Kicked(k) => kicks[kick_index(k)] += 1,
                    ServerMsg::Error(e) => errs[error_index(e)] += 1,
                    ServerMsg::Race(e) => events[event_index(e)] += 1,
                    ServerMsg::Room(r) => r.players.iter().for_each(|p| states[state_index(&p.state)] += 1),
                    ServerMsg::ChatRefused(r) => chat[chat_refusal_index(r)] += 1,
                    ServerMsg::GameRefused(r) => game_refusals[game_refusal_index(r)] += 1,
                    ServerMsg::GameList { games, .. } => games.iter().for_each(|g| phases[game_phase_index(&g.phase)] += 1),
                    ServerMsg::Traffic(r) => traffic_modes[traffic_mode_index(&r.mode)] += 1,
                    ServerMsg::InviteEnded { why, .. } => invite_ends[invite_end_index(why)] += 1,
                    ServerMsg::InviteRefused(r) => invite_refusals[invite_refusal_index(r)] += 1,
                    ServerMsg::Presence(u) => {
                        u.players.iter().for_each(|p| presence_states[presence_state_index(&p.state)] += 1)
                    }
                    ServerMsg::Challenge(e) => {
                        ch_events[challenge_event_index(e)] += 1;
                        match e {
                            ChallengeEvent::Refused(r) => ch_refusals[challenge_refusal_index(r)] += 1,
                            ChallengeEvent::Ended { why, .. } => ch_ends[challenge_end_index(why)] += 1,
                            ChallengeEvent::Result { verdict, .. } => verdicts[verdict_index(verdict)] += 1,
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            M::DgUp(DatagramUp::Pose(_)) => dg_up[0] += 1,
            M::DgUp(DatagramUp::ClockPing { .. }) => dg_up[1] += 1,
            M::DgDown(DatagramDown::Pose { .. }) => dg_down[0] += 1,
            M::DgDown(DatagramDown::ClockPong { .. }) => dg_down[1] += 1,
            M::DgUp(DatagramUp::Traffic(_)) => dg_up[2] += 1,
            M::DgDown(DatagramDown::Traffic(_)) => dg_down[2] += 1,
            M::DgUp(DatagramUp::PoseQ(_)) => dg_up[3] += 1,
            M::DgDown(DatagramDown::PoseBatch(_)) => dg_down[3] += 1,
            M::QueryQ(_) | M::QueryA(_) => {}
        }
    }
    for (what, counts) in [
        ("ClientMsg", &up[..]),
        ("ServerMsg", &down[..]),
        ("RefuseReason", &refs[..]),
        ("KickReason", &kicks[..]),
        ("ErrorCode", &errs[..]),
        ("RaceEvent", &events[..]),
        ("LobbyState", &states[..]),
        ("Activity", &activities[..]),
        ("ChatRefusal", &chat[..]),
        ("GameRefusal", &game_refusals[..]),
        ("GamePhase", &phases[..]),
        ("GameTarget", &targets[..]),
        ("TrafficMode", &traffic_modes[..]),
        ("InviteEnd", &invite_ends[..]),
        ("InviteRefusal", &invite_refusals[..]),
        ("PresenceState", &presence_states[..]),
        ("ChallengeEvent", &ch_events[..]),
        ("ChallengeRefusal", &ch_refusals[..]),
        ("ChallengeEnd", &ch_ends[..]),
        ("ChallengeVerdict", &verdicts[..]),
        ("Direction", &directions[..]),
        ("DatagramUp", &dg_up[..]),
        ("DatagramDown", &dg_down[..]),
    ] {
        assert!(counts.iter().all(|n| *n >= 1), "a {what} variant has no vector: {counts:?}");
    }
}

#[test]
fn the_second_encoder_writes_the_same_bytes_and_the_decoder_reads_them_back() {
    for x in vectors() {
        assert_eq!(hex(&x.hand), hex(&x.bytes), "{}: the spec's rules and postcard disagree", x.name);
        match &x.msg {
            M::Up(m) => assert_eq!(&decode_control::<ClientMsg>(&x.hand).unwrap(), m, "{}", x.name),
            M::Down(m) => assert_eq!(&decode_control::<ServerMsg>(&x.hand).unwrap(), m, "{}", x.name),
            M::DgUp(m) => assert_eq!(&decode_datagram::<DatagramUp>(&x.hand).unwrap(), m, "{}", x.name),
            M::DgDown(m) => assert_eq!(&decode_datagram::<DatagramDown>(&x.hand).unwrap(), m, "{}", x.name),
            M::QueryQ(m) => assert_eq!(&ob_net_proto::query::decode_question(&x.hand).unwrap(), m, "{}", x.name),
            M::QueryA(m) => assert_eq!(&ob_net_proto::query::decode_answer(&x.hand).unwrap(), m, "{}", x.name),
        }
    }
}

/// The two messages every version keeps, byte for byte: the client's hello and the version refusal. An older or a
/// newer build reaches the version check through them and is told which side is older.
#[test]
fn the_hello_and_the_version_refusal_never_change() {
    let hello = postcard::to_stdvec(&ClientMsg::Hello { version: 3, build: "ob 0.12.0".into() }).unwrap();
    assert_eq!(hex(&hello), "0003096f6220302e31322e30");
    let refusal = postcard::to_stdvec(&ServerMsg::Refused(RefuseReason::VersionMismatch { server: 3 })).unwrap();
    assert_eq!(hex(&refusal), "020003");
    // A version 3 build's hello decodes here (to be refused with words), and so does a later version's.
    for v in [1u16, 3, 5, u16::MAX] {
        let b = postcard::to_stdvec(&ClientMsg::Hello { version: v, build: "ob".into() }).unwrap();
        assert!(matches!(decode_control::<ClientMsg>(&b), Ok(ClientMsg::Hello { version, .. }) if version == v));
    }
    // The words say which side is older.
    assert_eq!(older_side(PROTOCOL_VERSION - 1), Some(OlderSide::Other));
    assert_eq!(older_side(PROTOCOL_VERSION + 1), Some(OlderSide::ThisGame));
    assert_eq!(older_side(PROTOCOL_VERSION), None);
    let w = version_words("the server", PROTOCOL_VERSION - 1);
    assert!(w.starts_with("The server is older than this game"), "{w}");
    let w = version_words("the host", PROTOCOL_VERSION + 1);
    assert!(w.starts_with("This game is older than the host"), "{w}");
    // The game's dialog finds the words in a connection error and in a bare refusal, and nothing else (#754).
    for words in [version_words("the host", PROTOCOL_VERSION + 1), version_words("the server", PROTOCOL_VERSION - 1)] {
        assert_eq!(ob_net_proto::version_words_in(&words), Some(words.as_str()));
        let wrapped = format!("could not connect: {words}");
        assert_eq!(ob_net_proto::version_words_in(&wrapped), Some(words.as_str()));
    }
    assert_eq!(ob_net_proto::version_words_in("the room is full (8 players at most)"), None);
    assert_eq!(ob_net_proto::version_words_in("could not connect: timed out"), None);
}

#[test]
fn wire_format_is_unchanged() {
    assert_eq!(PROTOCOL_VERSION, 6, "a new version needs its own vectors and a row in the spec's table");
    assert_eq!(ALPN, b"overbright/1");
    let v = vectors();
    if std::env::var("PRINT_VECTORS").is_ok() {
        for x in &v {
            println!("{} ({} bytes): {}", x.name, x.bytes.len(), hex(&x.bytes));
        }
        println!("digest {}", digest(&v));
    }
}

fn spec() -> String {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/developing/room-protocol.md");
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

#[test]
fn the_spec_names_this_versions_digest() {
    let want = format!("| {} |", PROTOCOL_VERSION);
    let d = digest(&v6_set());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with(&want) && l.contains("sha256:")).unwrap_or_else(|| {
        panic!("the spec's version table has no row for version {PROTOCOL_VERSION}: add `{want} ... | sha256:{d} |`")
    });
    assert!(
        row.contains(&format!("sha256:{d}")),
        "a room-protocol message changed but PROTOCOL_VERSION is still {PROTOCOL_VERSION}: bump it, add a row to the \
         version table of docs/developing/room-protocol.md (digest {d}) and keep the old row. Row now: {row}"
    );
    // Every vector is listed in the spec's message table with its size.
    for x in vectors() {
        let cell = format!("`{}` | {} |", x.name, x.bytes.len());
        assert!(spec.contains(&cell), "the spec's vector table lacks `{cell}`");
    }
}

/// Version 4 shipped in 0.13: its vectors keep their bytes, so the digest of version 4's own vectors still equals
/// its row of the spec's table.
#[test]
fn version_4_vectors_are_byte_identical() {
    let d = digest(&v4_vectors());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with("| 4 |")).expect("the spec's version table has a row for version 4");
    assert!(row.contains(&format!("sha256:{d}")), "a version 4 vector changed (digest now {d}); row: {row}");
    assert_eq!(d, "eeb5d153f09c422e14da4e5613c412267ca50cda480bd904c25b4c8db0cdb769");
}

/// Version 5 shipped in 0.14: its vectors keep their bytes, so the digest of version 5's whole set still equals its
/// row of the spec's table.
#[test]
fn version_5_vectors_are_byte_identical() {
    let d = digest(&v5_set());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with("| 5 |")).expect("the spec's version table has a row for version 5");
    assert!(row.contains(&format!("sha256:{d}")), "a version 5 vector changed (digest now {d}); row: {row}");
    assert_eq!(d, "1c8ddd7d120e38bfc50ced19242e49f9379da36764ea4e6411dd2f9389ee6faf");
}

/// Version 6 shipped in 0.15: its whole set keeps its bytes, so its digest still equals its row of the spec's table.
#[test]
fn version_6_vectors_are_byte_identical() {
    let d = digest(&v6_set());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with("| 6 |")).expect("the spec's version table has a row for version 6");
    assert!(row.contains(&format!("sha256:{d}")), "a version 6 vector changed (digest now {d}); row: {row}");
}

/// What 0.17 added to version 6 appends after its shipped set: the datagram variants after the last one, behind a bit of
/// their own that a 0.15 or 0.16 build does not know, so it is never sent one. The block's digest has a row too.
#[test]
fn compact_poses_append_to_version_6_behind_their_bit() {
    let d = digest(&compact_vectors());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with("| 6 + `COMPACT_POSE` |")).expect("the spec's row of the compact poses");
    assert!(row.contains(&format!("sha256:{d}")), "a compact pose vector changed (digest now {d}); row: {row}");
    let shipped = features::DEFINED & !features::COMPACT_POSE;
    assert_eq!((features::COMPACT_POSE, shipped), (512, 511), "0.15 and 0.16 know the bits up to 256");
    for x in compact_vectors() {
        match &x.msg {
            M::Down(ServerMsg::Hello { .. }) => {}
            M::DgUp(m) => assert!(matches!(m, DatagramUp::PoseQ(_)), "{}", x.name),
            M::DgDown(m) => assert!(matches!(m, DatagramDown::PoseBatch(_)), "{}", x.name),
            _ => panic!("{}: compact poses change datagrams only", x.name),
        }
    }
    // The tags are the next free ones (3), after the clock's and the traffic's.
    assert_eq!(postcard::to_stdvec(&DatagramUp::Traffic(TrafficBatch { group: 1, epoch: 0, sent_us: 0, cars: vec![] })).unwrap()[0], 2);
    let (p, _) = compact_pose();
    assert_eq!(postcard::to_stdvec(&DatagramUp::PoseQ(PackedPose::pack(&p))).unwrap()[0], 3);
}

/// Version 6's blocks (career events #787, tuned cars #791, player challenges #778) hold only what version 6 appended:
/// the variants after version 5's last ones, and no version 5 message changed (above).
#[test]
fn version_6_appends_after_version_5() {
    for x in career_vectors().into_iter().chain(look_vectors()).chain(challenge_vectors()).chain(report_vectors()) {
        match &x.msg {
            M::Up(ClientMsg::Hello { .. }) | M::Down(ServerMsg::Hello { .. } | ServerMsg::Refused(_)) => {}
            M::Up(m) => assert!(up_index(m) >= 32, "{}", x.name),
            // A version 6 race event rides in version 5's `Race` message: the event itself is new.
            M::Down(ServerMsg::Race(e)) => assert!(event_index(e) >= 5, "{}", x.name),
            M::Down(m) => assert!(down_index(m) >= 34, "{}", x.name),
            _ => panic!("{}: no datagram changes in version 6", x.name),
        }
    }
    // The bits are new: no version 5 bit is reused, and none twice.
    let v5 = features::SERVER_QUERY | features::CHAT | features::GAME_ROOMS | features::WORLD | features::TRAFFIC | features::HUB;
    assert_eq!((features::CAR_LOOK | features::CHALLENGES | features::REPORT) & v5, 0);
    assert_eq!(features::CAR_LOOK & features::CHALLENGES, 0);
    assert_eq!((features::CAR_LOOK | features::CHALLENGES) & features::REPORT, 0);
}

/// The spec's numbers reserved for changes that have not landed (its "Numbers reserved for version 6" table) are free in
/// this build: past the last `ClientMsg` and `ServerMsg` variant, and no feature bit this version defines.
#[test]
fn reserved_numbers_are_free() {
    let spec = spec();
    let at = spec.find("### Numbers reserved for version 6").expect("the spec has the table of reserved numbers");
    for l in spec[at..].lines().take_while(|l| !l.starts_with("## ")) {
        let cells: Vec<&str> = l.split('|').map(str::trim).collect();
        let (Some(kind), Some(n)) = (cells.get(1), cells.get(2).and_then(|c| c.parse::<u64>().ok())) else { continue };
        match *kind {
            "`ClientMsg`" => assert!(n as usize >= UP_VARIANTS, "ClientMsg {n} is reserved but taken: {l}"),
            "`ServerMsg`" => assert!(n as usize >= DOWN_VARIANTS, "ServerMsg {n} is reserved but taken: {l}"),
            "feature bit" => {
                assert!(n.is_power_of_two() && n <= u64::from(u32::MAX), "{l}");
                assert_eq!(n as u32 & features::DEFINED, 0, "feature bit {n} is reserved but taken: {l}");
            }
            _ => continue,
        }
    }
    // The table may be empty: then every reserved number has landed.
}

#[test]
fn the_spec_limits_table_equals_the_constants() {
    let spec = spec();
    use limits::*;
    let rows: &[(&str, u64)] = &[
        ("MAX_CONTROL", MAX_CONTROL as u64),
        ("MAX_DATAGRAM", MAX_DATAGRAM as u64),
        ("NAME_CHARS", NAME_CHARS as u64),
        ("ROOM_CHARS", ROOM_CHARS as u64),
        ("GAME_NAME_CHARS", GAME_NAME_CHARS as u64),
        ("TEXT_CHARS", TEXT_CHARS as u64),
        ("MAX_ROOM_PLAYERS", MAX_ROOM_PLAYERS as u64),
        ("MAX_PLAYERS", MAX_PLAYERS as u64),
        ("MAX_REACH_ADDRS", MAX_REACH_ADDRS as u64),
        ("MAX_PHRASE", u64::from(MAX_PHRASE)),
        ("MAX_LAPS", u64::from(MAX_LAPS)),
        ("LOBBY_MAX_LAPS", u64::from(LOBBY_MAX_LAPS)),
        ("MAX_COUNTDOWN_TICKS", u64::from(MAX_COUNTDOWN_TICKS)),
        ("MAX_RACE_MS", u64::from(MAX_RACE_MS)),
        ("MAX_SCORE", u64::from(MAX_SCORE)),
        ("CHAT_CHARS", CHAT_CHARS as u64),
        ("MAX_MUTED", MAX_MUTED as u64),
        ("MAX_LISTED_GAMES", MAX_LISTED_GAMES as u64),
        ("MAX_GAME_CODE", MAX_GAME_CODE),
        ("WORLD_BATCH", WORLD_BATCH as u64),
        ("MAX_WORLD_LIST", MAX_WORLD_LIST as u64),
        ("HUB_BATCH", HUB_BATCH as u64),
        ("MAX_LOOK_PARTS", MAX_LOOK_PARTS as u64),
        ("MAX_PERF_ID", u64::from(MAX_PERF_ID)),
    ];
    for (n, val) in rows {
        let want = format!("| `{n}` | {val} |");
        assert!(spec.contains(&want), "the spec's limits table lacks `{want}`");
    }
    for (n, bit) in [
        ("SERVER_QUERY", features::SERVER_QUERY),
        ("CHAT", features::CHAT),
        ("GAME_ROOMS", features::GAME_ROOMS),
        ("WORLD", features::WORLD),
        ("HUB", features::HUB),
        ("CAR_LOOK", features::CAR_LOOK),
        ("CHALLENGES", features::CHALLENGES),
    ] {
        let want = format!("| `{n}` | {bit} |");
        assert!(spec.contains(&want), "the spec's feature table lacks `{want}`");
    }
}

/// The schema check: no message of the room protocol carries game data or a pointer to it. The message source is read
/// and every field's type and name are held against the rules: no byte blob (`Vec<u8>`, `Box<[u8]>`, `Bytes`), no
/// path, no URL, no file; fixed-size byte arrays (keys, tokens, fingerprints) are fine. Every text field must be one
/// of the known ones (each capped by the validators); a new one fails here until it is added with its cap.
#[test]
fn no_message_carries_a_blob_url_or_path() {
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/msg.rs"));
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//") && !l.starts_with("#[")).collect();
    let code = code.join("\n");
    // Every `name: Type` of a struct or a variant, and every tuple variant's `(Type)`.
    let mut fields: Vec<(String, String)> = Vec::new();
    for l in code.lines().filter(|l| !l.starts_with("impl") && !l.contains("fn ") && !l.contains(" => ")) {
        for part in l.split([',', '{', '}']) {
            let p = part.trim().trim_start_matches("pub ").trim();
            if let Some((n, t)) = p.split_once(": ").filter(|(n, _)| !n.contains("::") && !n.contains(' ')) {
                fields.push((n.to_string(), t.to_string()));
            } else if let Some((v, t)) = p.split_once('(').filter(|(v, _)| v.chars().all(char::is_alphanumeric)) {
                fields.push((v.to_string(), t.trim_end_matches(')').to_string()));
            }
        }
    }
    assert!(fields.len() > 80, "the schema check read too few fields: {}", fields.len());
    for (n, t) in &fields {
        for banned in ["Vec<u8>", "[u8]", "Bytes", "PathBuf", "Path", "Url", "Uri", "OsString", "serde_bytes"] {
            assert!(!t.contains(banned), "the field `{n}: {t}` is a blob, path or URL");
        }
        // A field that can hold text or bytes must not be named like game data or a pointer to it (a number such as
        // `path_m`, metres driven, cannot hold either).
        if t.contains("String") || t.contains("Vec<") || t.starts_with('[') {
            let lower = n.to_lowercase();
            for word in ["url", "uri", "path", "file", "blob", "texture", "data", "image", "mesh", "asset"] {
                assert!(
                    !lower.split('_').any(|w| w.starts_with(word)),
                    "the field `{n}: {t}` is named like game data or a pointer to it ({word})"
                );
            }
        }
        // Fixed byte arrays are keys, tokens and fingerprints, at most 32 bytes.
        if let Some(len) = t.strip_prefix("[u8; ").and_then(|r| r.strip_suffix(']')) {
            assert!(len.parse::<usize>().unwrap() <= 32, "`{n}: {t}`: a byte array past 32 bytes");
        }
    }
    // Text fields: `name: String` style and tuple variants holding a String.
    let known =
        [
        "name: String",
        "room: String",
        "build: String",
        "Other(String)",
        "names: Vec<String>",
        "barred: Vec<String>",
        // Chat (#756): capped to CHAT_CHARS chat glyphs by the validators.
        "text: String",
    ];
    let mut seen = Vec::new();
    for l in code.lines() {
        if l.contains("String") && !l.starts_with("impl") && !l.contains("fn ") {
            for part in l.split([',', '{', '}']) {
                let p = part.trim().trim_start_matches("pub ").trim();
                if p.contains("String") {
                    assert!(
                        known.contains(&p),
                        "a new text field `{p}`: cap it in validate.rs and add it to the schema check"
                    );
                    seen.push(p.to_string());
                }
            }
        }
    }
    assert!(seen.len() >= known.len(), "the schema check read no text fields: {seen:?}");
}

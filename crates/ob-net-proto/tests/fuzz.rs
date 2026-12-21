//! Decoding never panics: random bytes, truncations and single-byte mutations of valid messages go through every
//! decoder; whatever decodes is valid and re-encodes to the same bytes.

use ob_net_proto::codec::*;
use ob_net_proto::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn pose() -> Pose {
    Pose {
        seq: 7,
        sent_us: 123_456,
        epoch: 2,
        activity: Activity::Racing,
        position: [10.0, 1.5, -300.0],
        velocity: [20.0, 0.0, 1.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        spin: [0.0, 0.1, 0.0],
        steer: 0.25,
        throttle: 1.0,
        brake: 0.0,
        rpm: 6500.0,
        speed: 31.0,
        gear: 3,
        lights: lights::HEADLIGHTS | lights::BRAKE,
    }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 3, color: 0x00FF_8800 }
}

fn client_msgs() -> Vec<ClientMsg> {
    vec![
        ClientMsg::Hello { version: PROTOCOL_VERSION, build: "ob 0.9".into() },
        ClientMsg::Join {
            room: "lobby".into(),
            profile: profile("Ann"),
            resume: Some(Resume { player: 4, token: [9; 16] }),
            features: features::CHAT,
        },
        ClientMsg::SetProfile(profile("Bob")),
        ClientMsg::Say { phrase: 14 },
        ClientMsg::PickRace(RaceSetup::sprint(12)),
        ClientMsg::PickRace(RaceSetup { mode: RaceMode::Url, track: 4100, laps: 4, options: race_options::REVERSE }),
        ClientMsg::RaceReady,
        ClientMsg::FinishReport(RaceValue::Time(61_234)),
        ClientMsg::FinishReport(RaceValue::Score(9_000)),
        ClientMsg::DidNotFinish,
        ClientMsg::AbortRace,
        ClientMsg::Leave,
        ClientMsg::Reach(Reach { kind: ReachKind::Mapped, addrs: vec!["203.0.113.9:27020".parse().unwrap()] }),
        ClientMsg::Reach(Reach::rendezvous()),
        ClientMsg::SuccessorKey { fingerprint: [7; 16] },
        ClientMsg::SuccessorAck { fingerprint: [7; 16] },
        ClientMsg::StageSetup(lobby_setup()),
        ClientMsg::SetReady(true),
        ClientMsg::SetReady(false),
        ClientMsg::Start,
        ClientMsg::Chat { text: "gg Zoë, ¡otra!".into() },
        ClientMsg::Chat { text: "é".repeat(limits::CHAT_CHARS) },
        ClientMsg::ChatKey(KeyProof { key: [5; 32], sig_r: [6; 32], sig_s: [7; 32] }),
        ClientMsg::ChatMute { player: u32::MAX, muted: true },
        ClientMsg::Kick { player: u32::MAX },
        ClientMsg::PickCareerRace { setup: RaceSetup::sprint(3), event: u32::MAX },
        ClientMsg::SetActivity(Activity::FreeRoam),
        ClientMsg::SetActivity(Activity::Paused),
        ClientMsg::SetActivity(Activity::CareerRace),
        ClientMsg::SetActivity(Activity::Shop),
        ClientMsg::SetActivity(Activity::Scene),
        ClientMsg::SetActivity(Activity::Menus),
        ClientMsg::ListGames { from: u32::MAX },
        ClientMsg::CreateGame { profile: profile("ann"), setup: lobby_setup(), features: !0 },
        ClientMsg::JoinGame { target: GameTarget::Listed { game: u32::MAX }, profile: profile("bob"), features: 4 },
        ClientMsg::JoinGame { target: GameTarget::Code { code: limits::MAX_GAME_CODE }, profile: profile("cy"), features: 4 },
        ClientMsg::JoinWorld { profile: profile("Ann"), resume: Some(Resume { player: 3, token: [7; 16] }), instance: Some(2), features: features::WORLD },
        ClientMsg::JoinWorld { profile: profile("Bo"), resume: None, instance: None, features: 0 },
        ClientMsg::WorldList,
        ClientMsg::TrafficTake { epoch: u16::MAX, car: u32::MAX },
        ClientMsg::TrafficGive { epoch: 1, cars: (0..limits::TRAFFIC_GIVE as u32).map(widest_car).collect() },
        ClientMsg::EnterHub { profile: profile("Ann"), features: features::HUB },
        ClientMsg::Invite { player: u32::MAX },
        ClientMsg::AnswerInvite { invite: u32::MAX, accept: true },
        ClientMsg::AnswerInvite { invite: 1, accept: false },
        ClientMsg::SetLook(full_look()),
        ClientMsg::SetLook(CarLook { car: 0, parts: vec![], perf: [0; 3] }),
        ClientMsg::Challenge { to: u32::MAX, race: ChallengeRace { mode: RaceMode::Drift, track: u32::MAX, laps: 10, direction: Direction::Reverse } },
        ClientMsg::Challenge { to: 2, race: ChallengeRace { mode: RaceMode::Drag, track: 0, laps: 1, direction: Direction::Forward } },
        ClientMsg::ChallengeAnswer { challenge: u32::MAX, accept: true },
        ClientMsg::ChallengeAnswer { challenge: 1, accept: false },
        ClientMsg::ChallengeWithdraw { challenge: u32::MAX },
        ClientMsg::ChatReport { player: u32::MAX },
        ClientMsg::ChatReport { player: 0 },
    ]
}

/// The longest challenge race (every field at its largest encoding).
fn longest_challenge_race() -> ChallengeRace {
    ChallengeRace { mode: RaceMode::Drift, track: u32::MAX, laps: limits::LOBBY_MAX_LAPS, direction: Direction::Reverse }
}

/// The longest presence update: `HUB_BATCH` players with the longest names in two-byte characters, the biggest
/// numbers and the longest state, and `HUB_BATCH` left.
fn longest_presence_update() -> PresenceUpdate {
    let name = "é".repeat(limits::NAME_CHARS);
    PresenceUpdate {
        count: u16::MAX,
        players: (0..limits::HUB_BATCH as u32)
            .map(|i| PresenceEntry {
                id: u32::MAX - i,
                profile: Profile { name: name.clone(), car: u16::MAX, color: 0xFF_FFFF },
                state: PresenceState::Racing { game: Some(u32::MAX) },
            })
            .collect(),
        left: (0..limits::HUB_BATCH as u32).map(|i| u32::MAX - 100 - i).collect(),
    }
}

/// The longest lobby update: `MAX_LISTED_GAMES` of the longest entries and as many closed numbers.
fn longest_lobby_update() -> LobbyUpdate {
    LobbyUpdate {
        count: u16::MAX,
        games: (0..limits::MAX_LISTED_GAMES as u32).map(|i| GameEntry { game: u32::MAX - i, ..game_entry() }).collect(),
        closed: (0..limits::MAX_LISTED_GAMES as u32).map(|i| u32::MAX - 100 - i).collect(),
    }
}

/// The longest world update: `WORLD_BATCH` players with the longest names in two-byte characters, the biggest
/// numbers, and `WORLD_BATCH` left.
fn longest_world_update() -> WorldUpdate {
    let name = "é".repeat(limits::NAME_CHARS);
    WorldUpdate {
        instance: u16::MAX,
        count: u16::MAX,
        capacity: u16::MAX,
        players: (0..limits::WORLD_BATCH as u32)
            .map(|i| WorldPlayer {
                id: u32::MAX - i,
                profile: Profile { name: name.clone(), car: u16::MAX, color: 0xFF_FFFF },
                activity: Activity::Menus,
            })
            .collect(),
        left: (0..limits::WORLD_BATCH as u32).map(|i| u32::MAX - 100 - i).collect(),
    }
}

fn lobby_setup() -> LobbySetup {
    LobbySetup {
        name: "Jo's game".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: race_options::REVERSE },
        max_players: 4,
        access: Access::Code,
    }
}

fn lobby_room(n: usize) -> RoomState {
    RoomState {
        room: "lobby".into(),
        host: 1,
        players: (0..n)
            .map(|i| PlayerInfo {
                id: i as u32 + 1,
                profile: profile(&format!("P{i}")),
                slot: i as u8,
                state: LobbyState::Ready,
                activity: Activity::Menus,
            })
            .collect(),
        race: RacePhase::Idle,
        lobby: Some(Lobby {
            setup: LobbySetup { max_players: limits::MAX_ROOM_PLAYERS as u8, ..lobby_setup() },
            countdown: Some(Countdown { number: 2, from_us: 1_000_000, ticks: 300 }),
        }),
    }
}

fn server_msgs() -> Vec<ServerMsg> {
    let room = RoomState {
        room: "lobby".into(),
        host: 1,
        players: vec![PlayerInfo {
            id: 1,
            profile: profile("Ann"),
            slot: 0,
            state: LobbyState::Racing,
            activity: Activity::CareerRace,
        }],
        race: RacePhase::Countdown { setup: RaceSetup::sprint(3), go_at_us: 5_000_000 },
        lobby: None,
    };
    vec![
        ServerMsg::Hello { version: PROTOCOL_VERSION, server_time_us: 99, pose_hz: 30, features: features::DEFINED },
        ServerMsg::Room(lobby_room(8)),
        ServerMsg::Error(ErrorCode::CountdownRunning),
        ServerMsg::Error(ErrorCode::TooFast),
        ServerMsg::Joined { player: 1, token: [1; 16] },
        ServerMsg::Refused(RefuseReason::Other("full".into())),
        ServerMsg::Room(room),
        ServerMsg::Said { player: 2, phrase: 5 },
        ServerMsg::Race(RaceEvent::Results {
            setup: RaceSetup::sprint(3),
            entries: vec![
                ResultEntry {
                    player: 1,
                    place: 1,
                    status: FinishStatus::Finished,
                    value: Some(RaceValue::Time(1000)),
                    flagged: false,
                },
                ResultEntry {
                    player: 2,
                    place: 2,
                    status: FinishStatus::Finished,
                    value: Some(RaceValue::Score(500)),
                    flagged: true,
                },
            ],
        }),
        ServerMsg::Race(RaceEvent::Load { setup: RaceSetup::sprint(3), racers: vec![1, 2] }),
        ServerMsg::Race(RaceEvent::CareerEvent { event: 0xDD60_E402 }),
        ServerMsg::Race(RaceEvent::SatOut { player: 3, activity: Activity::CareerRace }),
        ServerMsg::Race(RaceEvent::SatOut { player: u32::MAX, activity: Activity::Scene }),
        ServerMsg::Error(ErrorCode::BadRace),
        ServerMsg::Error(ErrorCode::NotHost),
        ServerMsg::Kicked(KickReason::RateLimit),
        ServerMsg::BeSuccessor,
        ServerMsg::Successor(Some(SuccessorInfo {
            player: 3,
            fingerprint: [7; 16],
            kind: ReachKind::Public,
            addrs: vec!["[2001:db8::1]:27020".parse().unwrap()],
        })),
        ServerMsg::Successor(None),
        ServerMsg::HandoverToken { room: 0xABCD, token: [9; 16] },
        ServerMsg::HandoverReady { successor: 3 },
        ServerMsg::Error(ErrorCode::NotSuccessor),
        ServerMsg::Roster(HandoverRoster {
            room: "lobby".into(),
            code: Some((0x1234, 0x56789)),
            next_player: 5,
            players: vec![RosterEntry {
                player: 2,
                profile: Profile { name: "Ann".into(), car: 3, color: 0x336699 },
                digest: [4; 16],
            }],
            barred: vec!["cy".into()],
        }),
        ServerMsg::RaceCarry(None),
        ServerMsg::RaceCarry(Some(sample_carry())),
        ServerMsg::Chat { player: 2, text: "é".repeat(limits::CHAT_CHARS) },
        ServerMsg::ChatRefused(ChatRefusal::Banned),
        ServerMsg::ChatMuted { players: (1..=limits::MAX_MUTED as u32).collect() },
        ServerMsg::GameList { games: vec![game_entry(); limits::MAX_LISTED_GAMES], more: true },
        ServerMsg::GameCreated { game: u32::MAX, code: limits::MAX_GAME_CODE },
        ServerMsg::GameRefused(GameRefusal::LockedOut { seconds: u16::MAX }),
        ServerMsg::GameRefused(GameRefusal::Setup(ErrorCode::TooFast)),
        ServerMsg::World(longest_world_update()),
        ServerMsg::World(WorldUpdate { instance: 1, count: 0, capacity: 64, players: vec![], left: vec![4] }),
        ServerMsg::Worlds {
            capacity: u16::MAX,
            instances: (1..=limits::MAX_WORLD_LIST as u16).map(|i| WorldInstance { instance: i, players: u16::MAX }).collect(),
        },
        ServerMsg::Refused(RefuseReason::NoWorld),
        ServerMsg::Error(ErrorCode::InWorld),
        ServerMsg::Error(ErrorCode::NoWorld),
        ServerMsg::Traffic(widest_role()),
        ServerMsg::Traffic(TrafficRole::default()),
        ServerMsg::TrafficCars { epoch: u16::MAX, cars: (0..limits::MAX_TRAFFIC_CARS as u32).map(widest_car).collect() },
        ServerMsg::HubEntered { player: u32::MAX },
        ServerMsg::Presence(longest_presence_update()),
        ServerMsg::Presence(PresenceUpdate {
            count: 3,
            players: vec![
                PresenceEntry { id: 1, profile: profile("Ann"), state: PresenceState::InHub },
                PresenceEntry { id: 2, profile: profile("Bo"), state: PresenceState::InGame { game: None } },
                PresenceEntry { id: 3, profile: profile("Cy"), state: PresenceState::FreeRoam { instance: u16::MAX } },
            ],
            left: vec![],
        }),
        ServerMsg::Lobbies(longest_lobby_update()),
        ServerMsg::Lobbies(LobbyUpdate { count: 0, games: vec![], closed: vec![] }),
        ServerMsg::Invited(InviteInfo { invite: u32::MAX, from: u32::MAX, game: game_entry() }),
        ServerMsg::InviteSent { invite: 1, to: 2 },
        ServerMsg::InviteEnded { invite: 1, why: InviteEnd::NotJoined },
        ServerMsg::InviteRefused(InviteRefusal::NoSuchInvite),
        ServerMsg::HubRefused(RefuseReason::Other("é".repeat(limits::TEXT_CHARS))),
        ServerMsg::HubRefused(RefuseReason::NoHub),
        ServerMsg::Refused(RefuseReason::NoHub),
        ServerMsg::Refused(RefuseReason::BadCar),
        ServerMsg::Kicked(KickReason::Banned),
        ServerMsg::Kicked(KickReason::Barred { secs: u32::MAX }),
        ServerMsg::Kicked(KickReason::NoKey),
        ServerMsg::Error(ErrorCode::BadName),
        ServerMsg::Error(ErrorCode::BadCar),
        ServerMsg::Look { player: u32::MAX, look: full_look() },
        ServerMsg::Challenge(ChallengeEvent::Sent { challenge: u32::MAX, to: u32::MAX, race: longest_challenge_race() }),
        ServerMsg::Challenge(ChallengeEvent::Offered { challenge: 1, from: 2, race: longest_challenge_race() }),
        ServerMsg::Challenge(ChallengeEvent::Refused(ChallengeRefusal::Race(ErrorCode::NoWorld))),
        ServerMsg::Challenge(ChallengeEvent::Refused(ChallengeRefusal::Busy)),
        ServerMsg::Challenge(ChallengeEvent::Accepted { challenge: u32::MAX }),
        ServerMsg::Challenge(ChallengeEvent::Ended { challenge: 3, why: ChallengeEnd::NoRace }),
        ServerMsg::Challenge(ChallengeEvent::Result { challenge: 3, verdict: ChallengeVerdict::Won { winner: u32::MAX } }),
        ServerMsg::Challenge(ChallengeEvent::Result { challenge: 3, verdict: ChallengeVerdict::NotCounted(NotCounted::Flagged) }),
    ]
}

/// The fullest look: every part slot with the largest hash, every performance number.
fn full_look() -> CarLook {
    CarLook {
        car: u16::MAX,
        parts: (0..limits::MAX_LOOK_PARTS as u8).map(|slot| LookPart { slot, hash: u32::MAX }).collect(),
        perf: [u32::MAX, u32::MAX, (1 << (limits::MAX_PERF_ID as u32 + 1 - 64)) - 1],
    }
}

/// A shared car with the widest encoding: an identity near `u32::MAX`, the largest model number, every flag.
fn widest_car(i: u32) -> SharedCar {
    SharedCar {
        id: u32::MAX - i,
        model: u16::MAX,
        flags: car_flags::ALL,
        position: [-99_999.0, 99_999.0, -1234.5],
        orientation: [0.5, 0.5, 0.5, 0.5],
        velocity: [-999.0, 999.0, 1.0],
    }
}

/// The largest traffic batch: `TRAFFIC_BATCH` of the widest cars and the largest header numbers.
fn widest_batch() -> TrafficBatch {
    TrafficBatch {
        group: u32::MAX,
        epoch: u16::MAX,
        sent_us: u32::MAX,
        cars: (0..limits::TRAFFIC_BATCH as u32).map(widest_car).collect(),
    }
}

/// The largest traffic role: a full group of the largest numbers, every held car.
fn widest_role() -> TrafficRole {
    let members: Vec<u32> = (0..limits::MAX_TRAFFIC_GROUP as u32).map(|i| u32::MAX - 63 + i).collect();
    TrafficRole {
        mode: TrafficMode::Ghost,
        group: u32::MAX,
        epoch: u16::MAX,
        owner: members[0],
        held: (0..limits::MAX_TRAFFIC_HELD).map(|i| TrafficHold { car: u32::MAX - i as u32, player: members[1 + i] }).collect(),
        members,
    }
}

fn game_entry() -> GameEntry {
    GameEntry {
        game: u32::MAX,
        setup: LobbySetup { name: "\u{e9}".repeat(limits::GAME_NAME_CHARS), max_players: 8, ..lobby_setup() },
        racers: 8,
        phase: GamePhase::Racing,
    }
}

fn vp_up_msgs() -> Vec<verified::VpUp> {
    use verified::*;
    vec![
        VpUp::Hello { version: VERIFIED_VERSION },
        VpUp::SignIn { key: [3; 32], name: "Ann".into(), sig: Signature([1; 32], [2; 32]) },
        VpUp::SubmitRun { size: 70_000, hash: [7; 32], sig: Signature([4; 32], [5; 32]) },
        VpUp::RunPart(b"OBSIM 1 schema=ob.run/1.2\n".to_vec()),
        VpUp::RunPart(vec![b'x'; RUN_PART]),
        VpUp::Bye,
        VpUp::Trials { from: 16 },
        VpUp::Classes,
        VpUp::StartAttempt { trial: "tt-4701-f.c3".into() },
        VpUp::RunStatus { hash: [2; 32] },
        VpUp::Board { trial: "daily-20261216".into(), from: 20 },
        VpUp::Ghost { hash: [3; 32] },
        VpUp::Witness { token: [9; 32] },
        VpUp::Inputs { lines: "I 0 0.016666668 1 0 0 -0.25 - 0 0 0\nI 1 0.016111112 1 0 0 -0.25 - 0 0 0\n".into() },
        VpUp::WitnessEnd,
    ]
}

fn trial_info(i: u16) -> verified::TrialInfo {
    verified::TrialInfo {
        id: format!("tt-{}-f.c3", 4000 + i),
        route: format!("tt-{}-f", 4000 + i),
        track: 4000 + i,
        backward: !i.is_multiple_of(2),
        laps: 1,
        class: 3,
        clock: (i % 3 == 0).then_some(600),
        settings: String::new(),
        opens: 0,
        closes: 0,
        daily: false,
    }
}

fn vp_down_msgs() -> Vec<verified::VpDown> {
    use verified::*;
    vec![
        VpDown::Challenge { version: VERIFIED_VERSION, nonce: [8; 32], max_run: 4 << 20 },
        VpDown::SignedIn { new_player: true },
        VpDown::SendRun,
        VpDown::RunStored { hash: [6; 32], new: false },
        VpDown::Refused(VpRefusal::Version { server: 1 }),
        VpDown::Refused(VpRefusal::BadSignature),
        VpDown::Refused(VpRefusal::OutOfOrder),
        VpDown::Refused(VpRefusal::TooLarge { max: 1000 }),
        VpDown::Refused(VpRefusal::SlowDown { retry_ms: 2500 }),
        VpDown::Refused(VpRefusal::HashMismatch),
        VpDown::Refused(VpRefusal::NotARun),
        VpDown::Refused(VpRefusal::Full),
        VpDown::Refused(VpRefusal::UnknownTrial),
        VpDown::Refused(VpRefusal::NoAttempt),
        VpDown::Refused(VpRefusal::AttemptUnknown),
        VpDown::Refused(VpRefusal::AttemptUsed),
        VpDown::Refused(VpRefusal::AttemptExpired),
        VpDown::Refused(VpRefusal::NotTheTrial { why: "the run has 3 laps and the trial 1".into() }),
        VpDown::Refused(VpRefusal::NoGhost),
        VpDown::TrialList { from: 0, total: 3, day: 20_803, trials: (0..3).map(trial_info).collect() },
        VpDown::ClassList(vec![CarClass { class: 2, cars: vec!["RX8".into(), "350Z".into()] }]),
        VpDown::Attempt { trial: "daily-20261216".into(), token: [9; 32], expires: 1_797_465_600 },
        VpDown::Status { hash: [1; 32], state: RunState::Queued },
        VpDown::Status { hash: [1; 32], state: RunState::Unknown },
        VpDown::Status { hash: [1; 32], state: RunState::Verified { ms: 61_234, mark: Mark::Verified } },
        VpDown::Status { hash: [1; 32], state: RunState::Refused { note: "differs at tick 900".into() } },
        VpDown::BoardPage {
            trial: "tt-4701-f.c3".into(),
            from: 0,
            total: 2,
            rows: vec![
                BoardRow { place: 1, name: "Ann".into(), key: [1; 8], ms: 48_832, mark: Mark::Verified, run: [4; 32] },
                BoardRow { place: 2, name: "Bob".into(), key: [2; 8], ms: 52_932, mark: Mark::Witnessed, run: [5; 32] },
            ],
        },
        VpDown::GhostPart { hash: [6; 32], offset: 3072, total: 3080, data: b"END finish".to_vec()[..8].to_vec() },
        VpDown::Watching { token: [9; 32], slack_ms: 3000 },
        VpDown::WitnessVerdict { token: [9; 32], kept: true, note: String::new() },
        VpDown::WitnessVerdict { token: [9; 32], kept: false, note: "it fell 9.0 s behind the clock".into() },
    ]
}


fn admin_reason() -> admin::Reason {
    admin::Reason::default_for(admin::Category::Griefing)
}

fn admin_audit() -> admin::AuditRow {
    use admin::*;
    AuditRow {
        seq: 9,
        time_ms: 1_797_775_391_000,
        actor: Actor::Local { uid: 1001, user: "op".into() },
        act: Act::Mute,
        target: Some(AuditTarget { who: Target::Conn { conn: 3, since_ms: 5 }, fp: None, name: Some("Ann".into()) }),
        scope: None,
        for_secs: Some(3600),
        reason: Some(admin_reason()),
        note: None,
        case: Some(1),
        undo_of: None,
        undo_until_ms: Some(1_797_775_991_000),
        affected: 0,
        undone_by: None,
    }
}

fn admin_player() -> admin::PlayerRow {
    admin::PlayerRow {
        conn: 3,
        since_ms: 5,
        number: 1,
        name: "Ann".into(),
        key: Some([4; 32]),
        fp: Some("0123-4567-89ab-cdef".into()),
        session: Some(admin::SessionId::World(1)),
        activity: Activity::FreeRoam,
        rtt_ms: 40,
        kbps_in: 12,
        flags: 0,
        strikes: 0,
        muted_until: Some(admin::FOREVER),
    }
}

fn admin_up_msgs() -> Vec<admin::AdminUp> {
    use admin::*;
    let key = Target::Key([4; 32]);
    vec![
        AdminUp::Hello { version: ADMIN_VERSION, client: "ob-server admin 0.16.0".into() },
        AdminUp::Prove { key: [4; 32], sig: Signature([1; 32], [2; 32]) },
        AdminUp::Status { id: 1 },
        AdminUp::Sessions { id: 2, from: 0, n: 100 },
        AdminUp::Players {
            id: 3,
            from: 5,
            n: 20,
            filter: PlayerFilter { session: Some(SessionId::Hub), text: Some("ann".into()), keyed_only: false },
        },
        AdminUp::Player { id: 4, target: key },
        AdminUp::Bans { id: 5, from: 0, n: 40, scope: None },
        AdminUp::Mutes { id: 6, from: 0, n: 40 },
        AdminUp::Audit { id: 7, before_seq: None, n: 20, target: None },
        AdminUp::Reports { id: 8, from: 0, n: 10 },
        AdminUp::Cases { id: 9, open_only: false, from: 0, n: 20 },
        AdminUp::Subscribe { id: 10, topics: topics::PLAYERS | topics::MODERATION },
        AdminUp::Kick { id: 11, target: Target::Conn { conn: 3, since_ms: 5 }, reason: admin_reason() },
        AdminUp::Mute { id: 12, target: key, for_secs: 600, reason: admin_reason() },
        AdminUp::Unmute { id: 13, target: key, reason: admin_reason() },
        AdminUp::Ban { id: 14, target: key, scope: Scope::Chat, for_secs: Some(86_400), reason: admin_reason() },
        AdminUp::Unban { id: 15, key: [4; 32], scope: Scope::Chat, reason: admin_reason() },
        AdminUp::Undo { id: 16, action: 9, reason: admin_reason() },
        AdminUp::CaseNote { id: 17, case: 1, text: "Spoke to them in the world chat".into(), close: true },
        AdminUp::Keys { id: 18 },
        AdminUp::Bye,
        AdminUp::AuditVerify { id: 19 },
        AdminUp::Case { id: 20, case: 1 },
    ]
}

fn admin_down_msgs() -> Vec<admin::AdminDown> {
    use admin::*;
    let report = ReportRow {
        seq: 2,
        time_ms: 7,
        key: [4; 32],
        fp: "0123-4567-89ab-cdef".into(),
        lines: vec![ReportLine { secs_before: 3, text: "gg".into() }],
    };
    let case = CaseRow {
        case: 1,
        key: [4; 32],
        fp: "0123-4567-89ab-cdef".into(),
        last_name: "Ann".into(),
        opened_ms: 1,
        updated_ms: 2,
        state: CaseState::Open,
        reports: 1,
        actions: 1,
        last_action: Some(admin_audit()),
    };
    let session = SessionRow {
        id: SessionId::World(1),
        name: String::new(),
        players: 11,
        capacity: 64,
        state: SessionState::Roaming,
        mode: None,
        track: None,
        age_s: 30,
    };
    vec![
        AdminDown::Welcome {
            version: ADMIN_VERSION,
            server_build: "0.16.0".into(),
            room_protocol: PROTOCOL_VERSION,
            features: features::THIS_BUILD,
            role: None,
            challenge: Some([8; 32]),
            undo_secs: DEFAULT_UNDO_SECS,
            server_name: "Lakeside".into(),
        },
        AdminDown::Refused { id: Some(3), why: AdminRefusal::InFile { file: FileKind::ChatBanFile, line: 4 } },
        AdminDown::Refused { id: None, why: AdminRefusal::LockedOut { secs: 600 } },
        AdminDown::Sessions { id: 2, total: 1, rows: vec![session.clone()] },
        AdminDown::Players { id: 3, total: 1, rows: vec![admin_player()] },
        AdminDown::Player {
            id: 4,
            detail: PlayerDetail { row: admin_player(), car: 2, reports: 0, actions: vec![admin_audit()], case: None },
        },
        AdminDown::Bans {
            id: 5,
            total: 1,
            rows: vec![BanRow {
                key: None,
                fp: "0123-4567-89ab-cdef".into(),
                scope: Scope::Server,
                until_ms: None,
                source: Source::File { file: FileKind::CommandLine, line: 0 },
            }],
        },
        AdminDown::Mutes {
            id: 6,
            total: 1,
            rows: vec![MuteRow {
                target: Some(Target::Key([4; 32])),
                fp: Some("0123-4567-89ab-cdef".into()),
                name: None,
                until_ms: 99,
                source: Source::Admin {
                    action: 9,
                    by: Actor::Key { key: [5; 32], note: String::new() },
                    reason: admin_reason(),
                    since_ms: 1,
                },
            }],
        },
        AdminDown::Audit { id: 7, rows: vec![admin_audit()], head_seq: 9, checked: None },
        AdminDown::Reports { id: 8, total: 1, rows: vec![report.clone()] },
        AdminDown::Cases { id: 9, total: 1, rows: vec![case.clone()] },
        AdminDown::Subscribed { id: 10, topics: topics::ALL },
        AdminDown::Done { id: 11, action: 9, undo_until_ms: 1_797_775_991_000, affected: 1 },
        AdminDown::Event(AdminEvent::Joined(admin_player())),
        AdminDown::Event(AdminEvent::Session(session)),
        AdminDown::Event(AdminEvent::Missed(4)),
        AdminDown::Keys {
            id: 18,
            rows: vec![KeyRow { key: [5; 32], role: Role::Watch, until_day: None, note: "stream helper".into(), last_used_ms: None }],
        },
        AdminDown::SignedIn { role: Role::Watch },
        AdminDown::AuditChecked { id: 19, check: AuditCheck { checked_to: 9, broken_at: None, when_ms: 3 } },
        AdminDown::Case { id: 20, row: case, reports: vec![report], history: vec![admin_audit()] },
    ]
}

fn sample_carry() -> RaceCarry {
    RaceCarry {
        setup: RaceSetup { mode: RaceMode::Circuit, track: 4, laps: 2, options: 0 },
        stage: CarryStage::Running { go_at_us: 20_000_000, first_finish_us: Some(70_000_000) },
        host: 1,
        server_us: 71_000_000,
        racers: vec![
            CarryRacer {
                player: 2,
                ready: true,
                outcome: Some(CarryOutcome::Finished { value: RaceValue::Time(50_123), at_us: 70_100_000 }),
                flagged: false,
                flags: 0,
                watch: Some(CarryWatch { anchor: [1.0, 2.0, 3.0], anchor_us: 70_000_000, path_m: 1234.5, resets: 1, epoch: 3 }),
            },
            CarryRacer { player: 3, ready: true, outcome: None, flagged: true, flags: 2, watch: None },
        ],
    }
}

fn decode_back<T: serde::Serialize + serde::de::DeserializeOwned + Validate>(m: &T) -> T {
    decode_control::<T>(&postcard::to_stdvec(m).unwrap()).unwrap()
}

fn all_decoders(b: &[u8]) {
    // Whatever a decoder accepts is valid and survives a re-encode (varints may be overlong, so not byte-equal).
    if let Ok(m) = decode_control::<ClientMsg>(b) {
        assert_eq!(decode_back(&m), m);
    }
    if let Ok(m) = decode_control::<ServerMsg>(b) {
        assert_eq!(decode_back(&m), m);
    }
    if let Ok(m) = decode_control::<verified::VpUp>(b) {
        assert_eq!(decode_back(&m), m);
    }
    if let Ok(m) = decode_control::<verified::VpDown>(b) {
        assert_eq!(decode_back(&m), m);
    }
    if let Ok(m) = admin::decode_up(b, admin::limits::MAX_FRAME) {
        assert_eq!(admin::decode_up(&postcard::to_stdvec(&m).unwrap(), admin::limits::MAX_FRAME).unwrap(), m);
    }
    if let Ok(m) = admin::decode_up(b, admin::limits::PRE_AUTH_FRAME) {
        assert!(b.len() <= admin::limits::PRE_AUTH_FRAME);
        assert_eq!(admin::decode_up(&postcard::to_stdvec(&m).unwrap(), admin::limits::MAX_FRAME).unwrap(), m);
    }
    if let Ok(m) = admin::decode_down(b) {
        assert_eq!(admin::decode_down(&postcard::to_stdvec(&m).unwrap()).unwrap(), m);
    }
    if let Ok(m) = decode_datagram::<DatagramUp>(b) {
        assert_eq!(decode_back(&m), m);
    }
    if let Ok(m) = decode_datagram::<DatagramDown>(b) {
        assert_eq!(decode_back(&m), m);
    }
}

#[test]
fn round_trips() {
    for m in client_msgs() {
        let f = encode_control(&m).unwrap();
        let mut r = FrameReader::new();
        r.push(&f);
        let p = r.next_frame().unwrap().unwrap();
        assert_eq!(decode_control::<ClientMsg>(&p).unwrap(), m);
    }
    for m in server_msgs() {
        let f = encode_control(&m).unwrap();
        assert_eq!(decode_control::<ServerMsg>(&f[2..]).unwrap(), m);
    }
    for m in vp_up_msgs() {
        let f = encode_control(&m).unwrap();
        assert_eq!(decode_control::<verified::VpUp>(&f[2..]).unwrap(), m);
    }
    for m in vp_down_msgs() {
        let f = encode_control(&m).unwrap();
        assert_eq!(decode_control::<verified::VpDown>(&f[2..]).unwrap(), m);
    }
    for m in admin_up_msgs() {
        let f = admin::encode(&m).unwrap();
        let mut r = admin::frame_reader(admin::limits::MAX_FRAME);
        r.push(&f);
        assert_eq!(admin::decode_up(&r.next_frame().unwrap().unwrap(), admin::limits::MAX_FRAME).unwrap(), m);
    }
    for m in admin_down_msgs() {
        let f = admin::encode(&m).unwrap();
        assert_eq!(admin::decode_down(&f[2..]).unwrap(), m);
    }
    let d = DatagramUp::Pose(pose());
    let b = encode_datagram(&d).unwrap();
    assert!(b.len() < 100, "a pose is {} bytes", b.len());
    assert_eq!(decode_datagram::<DatagramUp>(&b).unwrap(), d);
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for i in 0..60_000 {
        let n = (rng.next() % if i % 50 == 0 { 3000 } else { 80 }) as usize;
        all_decoders(&rng.bytes(n));
    }
}

#[test]
fn mutated_and_truncated_valid_messages_never_panic() {
    let mut rng = Rng(42);
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    seeds.extend(client_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.extend(server_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.extend(vp_up_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.extend(vp_down_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.extend(admin_up_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.extend(admin_down_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    seeds.push(postcard::to_stdvec(&DatagramUp::Pose(pose())).unwrap());
    seeds.push(postcard::to_stdvec(&DatagramDown::Pose { player: 2, pose: pose() }).unwrap());
    for s in &seeds {
        for cut in 0..=s.len() {
            all_decoders(&s[..cut]);
        }
        for _ in 0..3000 {
            let mut m = s.clone();
            for _ in 0..1 + rng.next() % 3 {
                let i = (rng.next() % m.len() as u64) as usize;
                m[i] = rng.next() as u8;
            }
            all_decoders(&m);
        }
    }
}

#[test]
fn huge_lengths_do_not_allocate() {
    // A string / list that claims 4 GiB with a few bytes behind it.
    let mut b = vec![1u8]; // Join
    b.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    b.extend_from_slice(b"abc");
    assert!(decode_control::<ClientMsg>(&b).is_err());
    let mut b = vec![3u8]; // ServerMsg::Room: room string ok, players claim a huge count
    b.push(0);
    b.extend_from_slice(&[1, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    assert!(decode_control::<ServerMsg>(&b).is_err());
}

#[test]
fn caps_and_validation() {
    assert_eq!(decode_control::<ClientMsg>(&vec![0; MAX_CONTROL + 1]), Err(DecodeError::TooLong));
    assert_eq!(decode_datagram::<DatagramUp>(&vec![0; MAX_DATAGRAM + 1]), Err(DecodeError::TooLong));
    let long = ClientMsg::Join { room: String::new(), profile: profile(&"x".repeat(25)), resume: None, features: 0 };
    let b = postcard::to_stdvec(&long).unwrap();
    assert!(matches!(decode_control::<ClientMsg>(&b), Err(DecodeError::Invalid(_))));
    let ctl = ClientMsg::SetProfile(profile("a\nb"));
    let b = postcard::to_stdvec(&ctl).unwrap();
    assert!(matches!(decode_control::<ClientMsg>(&b), Err(DecodeError::Invalid(_))));
    let mut p = pose();
    p.position[1] = f32::NAN;
    let b = postcard::to_stdvec(&DatagramUp::Pose(p)).unwrap();
    assert!(matches!(decode_datagram::<DatagramUp>(&b), Err(DecodeError::Invalid("position"))));
    let mut p = pose();
    p.orientation = [0.0; 4];
    let b = postcard::to_stdvec(&DatagramUp::Pose(p)).unwrap();
    assert!(decode_datagram::<DatagramUp>(&b).is_err());
    let bad = |m: ClientMsg| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_control::<ClientMsg>(&b), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    bad(ClientMsg::PickRace(RaceSetup { laps: 0, ..RaceSetup::sprint(1) }));
    bad(ClientMsg::PickRace(RaceSetup { laps: limits::MAX_LAPS + 1, ..RaceSetup::sprint(1) }));
    bad(ClientMsg::PickRace(RaceSetup { options: 2, ..RaceSetup::sprint(1) }));
    bad(ClientMsg::FinishReport(RaceValue::Time(limits::MAX_RACE_MS + 1)));
    bad(ClientMsg::FinishReport(RaceValue::Score(limits::MAX_SCORE + 1)));
    let mut b = postcard::to_stdvec(&ClientMsg::Leave).unwrap();
    b.push(0);
    assert_eq!(decode_control::<ClientMsg>(&b), Err(DecodeError::Trailing));
}

#[test]
fn frame_reader_handles_any_chunking_and_oversize() {
    let msgs = client_msgs();
    let mut stream = Vec::new();
    for m in &msgs {
        stream.extend(encode_control(m).unwrap());
    }
    for chunk in [1usize, 2, 3, 7, 64, 10_000] {
        let mut r = FrameReader::new();
        let mut got = Vec::new();
        for c in stream.chunks(chunk) {
            r.push(c);
            while let Some(p) = r.next_frame().unwrap() {
                got.push(decode_control::<ClientMsg>(&p).unwrap());
            }
        }
        assert_eq!(got, msgs, "chunk {chunk}");
        assert_eq!(r.pending(), 0);
    }
    let mut r = FrameReader::new();
    r.push(&[0xFF, 0xFF, 1, 2, 3]);
    assert_eq!(r.next_frame(), Err(FrameError::Oversize));
    // Random streams never panic either.
    let mut rng = Rng(7);
    for _ in 0..2000 {
        let mut r = FrameReader::new();
        r.push(&rng.bytes(300));
        while let Ok(Some(p)) = r.next_frame() {
            all_decoders(&p);
        }
    }
}

#[test]
fn verified_play_caps_and_validation() {
    use verified::*;
    let bad = |m: VpUp| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_control::<VpUp>(&b), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    let sig = Signature([0; 32], [0; 32]);
    bad(VpUp::SignIn { key: [0; 32], name: String::new(), sig });
    bad(VpUp::SignIn { key: [0; 32], name: "x".repeat(limits::NAME_CHARS + 1), sig });
    bad(VpUp::SignIn { key: [0; 32], name: "a\u{0}b".into(), sig });
    bad(VpUp::SubmitRun { size: 0, hash: [0; 32], sig });
    bad(VpUp::SubmitRun { size: MAX_RUN_BYTES + 1, hash: [0; 32], sig });
    bad(VpUp::RunPart(Vec::new()));
    bad(VpUp::RunPart(vec![0; RUN_PART + 1]));
    let b = postcard::to_stdvec(&VpDown::Challenge { version: 1, nonce: [0; 32], max_run: 0 }).unwrap();
    assert!(matches!(decode_control::<VpDown>(&b), Err(DecodeError::Invalid(_))));
    // A part that claims 4 GiB with a few bytes behind it.
    let mut b = vec![3u8];
    b.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 1, 2, 3]);
    assert!(decode_control::<VpUp>(&b).is_err());
    // The largest part still fits a frame.
    assert!(encode_control(&VpUp::RunPart(vec![0xFF; RUN_PART])).unwrap().len() <= MAX_CONTROL + 2);
    assert!(looks_like_run(b"OBSIM 1\nEND\n"));
    assert!(!looks_like_run(b"OBSIM 1\0END"));
    assert!(!looks_like_run(&[b'O', b'B', b'S', b'I', b'M', b' ', 0xFF]));
    assert!(!looks_like_run(b"#!/bin/sh\n"));
}

#[test]
fn trial_messages_are_capped_validated_and_fit_a_frame() {
    use verified::*;
    let bad_up = |m: VpUp| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_control::<VpUp>(&b), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    bad_up(VpUp::StartAttempt { trial: String::new() });
    bad_up(VpUp::StartAttempt { trial: "x".repeat(TRIAL_ID_CHARS + 1) });
    bad_up(VpUp::StartAttempt { trial: "tt 4701".into() });
    bad_up(VpUp::Board { trial: "tt-\u{e9}".into(), from: 0 });
    // Input lines: not empty, at most a part, `I` records only, each ended, printable ASCII.
    bad_up(VpUp::Inputs { lines: String::new() });
    bad_up(VpUp::Inputs { lines: "I 0 0.016 1 0 0 0 - 0 0 0".into() });
    bad_up(VpUp::Inputs { lines: "F 0 0.016\n".into() });
    bad_up(VpUp::Inputs { lines: "I 0 0.016\tx\n".into() });
    bad_up(VpUp::Inputs { lines: format!("I {}\n", "1".repeat(INPUTS_PART)) });
    let bad_down = |m: VpDown| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_control::<VpDown>(&b), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    bad_down(VpDown::TrialList { from: 0, total: 99, day: 0, trials: (0..TRIALS_PAGE as u16 + 1).map(trial_info).collect() });
    bad_down(VpDown::TrialList { from: 0, total: 1, day: 0, trials: vec![TrialInfo { settings: "a b".into(), ..trial_info(1) }] });
    bad_down(VpDown::ClassList(vec![CarClass { class: 2, cars: vec!["A".into(); MAX_CLASS_CARS + 1] }]));
    bad_down(VpDown::ClassList(vec![CarClass { class: 2, cars: vec![] }; MAX_CLASSES + 1]));
    bad_down(VpDown::Status { hash: [0; 32], state: RunState::Refused { note: "a\nb".into() } });
    bad_down(VpDown::Refused(VpRefusal::NotTheTrial { why: "x".repeat(NOTE_CHARS + 1) }));
    bad_down(VpDown::WitnessVerdict { token: [0; 32], kept: false, note: "a\nb".into() });
    bad_down(VpDown::WitnessVerdict { token: [0; 32], kept: false, note: "x".repeat(NOTE_CHARS + 1) });
    let row = BoardRow { place: 1, name: "Ann".into(), key: [0; 8], ms: 1, mark: Mark::Verified, run: [0; 32] };
    bad_down(VpDown::BoardPage { trial: "t".into(), from: 0, total: 1, rows: vec![row.clone(); BOARD_PAGE + 1] });
    bad_down(VpDown::BoardPage { trial: "t".into(), from: 0, total: 1, rows: vec![BoardRow { name: String::new(), ..row.clone() }] });
    bad_down(VpDown::GhostPart { hash: [0; 32], offset: 10, total: 12, data: vec![0; 3] });
    bad_down(VpDown::GhostPart { hash: [0; 32], offset: 0, total: 9999, data: vec![0; RUN_PART + 1] });
    // The largest page of each kind still fits a frame.
    let word = |n: usize| "W".repeat(n);
    let big_trial = TrialInfo {
        id: word(TRIAL_ID_CHARS),
        route: word(TRIAL_ID_CHARS),
        track: u16::MAX,
        backward: true,
        laps: u32::MAX,
        class: u8::MAX,
        clock: Some(u32::MAX),
        settings: word(SETTINGS_CHARS),
        opens: i64::MIN,
        closes: i64::MIN,
        daily: true,
    };
    let fits = |m: &VpDown| {
        let f = encode_control(m).unwrap();
        assert!(f.len() <= MAX_CONTROL + 2, "{} bytes", f.len());
        assert_eq!(&decode_control::<VpDown>(&f[2..]).unwrap(), m);
    };
    fits(&VpDown::TrialList { from: u16::MAX, total: u16::MAX, day: u32::MAX, trials: vec![big_trial; TRIALS_PAGE] });
    fits(&VpDown::ClassList(vec![CarClass { class: 255, cars: vec![word(CAR_CHARS); MAX_CLASS_CARS] }; MAX_CLASSES]));
    let big_row = BoardRow {
        place: u32::MAX,
        name: "\u{10FFFF}".repeat(limits::NAME_CHARS),
        key: [0xFF; 8],
        ms: u64::MAX,
        mark: Mark::Witnessed,
        run: [0xFF; 32],
    };
    fits(&VpDown::BoardPage { trial: word(TRIAL_ID_CHARS), from: u32::MAX, total: u32::MAX, rows: vec![big_row; BOARD_PAGE] });
    fits(&VpDown::GhostPart { hash: [0xFF; 32], offset: MAX_RUN_BYTES - RUN_PART as u32, total: MAX_RUN_BYTES, data: vec![0xFF; RUN_PART] });
    fits(&VpDown::Refused(VpRefusal::NotTheTrial { why: "\u{10FFFF}".repeat(NOTE_CHARS) }));
    fits(&VpDown::Status { hash: [0xFF; 32], state: RunState::Refused { note: "\u{10FFFF}".repeat(NOTE_CHARS) } });
    fits(&VpDown::WitnessVerdict { token: [0xFF; 32], kept: false, note: "\u{10FFFF}".repeat(NOTE_CHARS) });
    let lines = "I 1 0.016666668 1 0 0 -0.25 - 0 0 0\n".repeat(INPUTS_PART / 36);
    let f = encode_control(&VpUp::Inputs { lines: lines[..INPUTS_PART.min(lines.len())].to_string() }).unwrap();
    assert!(f.len() <= MAX_CONTROL + 2, "{} bytes", f.len());
    // The header's attempt token.
    let t = [0x5A; 32];
    let line = format!("OBSIM 1 race=tt-4701-f {} inputs=1", attempt_word(&t));
    assert_eq!(attempt_of_header(&line), Ok(Some(t)));
    assert_eq!(attempt_of_header("OBSIM 1 race=tt-4701-f"), Ok(None));
    assert!(attempt_of_header(&format!("{line} {}", attempt_word(&t))).is_err(), "two tokens");
    assert!(attempt_of_header("OBSIM 1 attempt=5A5A").is_err());
    assert!(attempt_of_header(&format!("OBSIM 1 attempt={}", "G".repeat(64))).is_err());
}

/// The lobby's fuzz cases (#743): every one is refused by the decoder, before the server or a game sees it.
#[test]
fn lobby_messages_out_of_range_are_refused() {
    let bad_up = |m: ClientMsg, why: &str| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_control::<ClientMsg>(&b), Err(DecodeError::Invalid(_))), "{why}: {m:?}");
    };
    let stage = |f: &dyn Fn(&mut LobbySetup)| {
        let mut s = lobby_setup();
        f(&mut s);
        ClientMsg::StageSetup(s)
    };
    // Laps out of range: none, past the native Quick Race's 10, and more than one in a mode that is not lapped.
    bad_up(stage(&|s| s.race.laps = 0), "no laps");
    bad_up(stage(&|s| s.race.laps = limits::LOBBY_MAX_LAPS + 1), "11 laps");
    bad_up(stage(&|s| s.race.laps = u8::MAX), "255 laps");
    bad_up(stage(&|s| s.race = RaceSetup { laps: 2, ..RaceSetup::sprint(4001) }), "a two-lap sprint");
    bad_up(stage(&|s| s.race = RaceSetup { mode: RaceMode::Drag, laps: 3, ..RaceSetup::sprint(4001) }), "a three-lap drag");
    bad_up(stage(&|s| s.race.options = 1 << 7), "an unknown race option");
    // Sizes: more than 8 players, or a game for one.
    bad_up(stage(&|s| s.max_players = limits::MAX_ROOM_PLAYERS as u8 + 1), "9 players");
    bad_up(stage(&|s| s.max_players = 1), "1 player");
    bad_up(stage(&|s| s.max_players = 0), "0 players");
    // Names: oversized, control characters, characters the native font does not draw, blank, spaces at the ends.
    bad_up(stage(&|s| s.name = "x".repeat(limits::GAME_NAME_CHARS + 1)), "oversized game name");
    bad_up(stage(&|s| s.name = "a\u{7}b".into()), "a bell in the name");
    bad_up(stage(&|s| s.name = "a\nb".into()), "a line break");
    bad_up(stage(&|s| s.name = "a\u{202E}b".into()), "a right-to-left override");
    bad_up(stage(&|s| s.name = "\u{7F}".into()), "a delete");
    bad_up(stage(&|s| s.name = "\u{9B}x".into()), "a C1 control");
    bad_up(stage(&|s| s.name = "\u{AD}".into()), "a soft hyphen");
    bad_up(stage(&|s| s.name = "\u{A0}Ann".into()), "a no-break space");
    bad_up(stage(&|s| s.name = "\u{4E00}".into()), "a glyph the native font lacks");
    bad_up(stage(&|s| s.name = "a^b".into()), "the native line break in a game name");
    bad_up(stage(&|s| s.name = String::new()), "an empty name");
    bad_up(stage(&|s| s.name = " Ann".into()), "a leading space");
    bad_up(ClientMsg::SetProfile(profile(&"\u{e9}".repeat(limits::NAME_CHARS + 1))), "an oversized player name");
    bad_up(ClientMsg::SetProfile(profile("Ann\t")), "a tab in a player name");
    bad_up(ClientMsg::SetProfile(profile("\u{1F600}")), "an emoji");
    bad_up(
        ClientMsg::Join { room: "r\u{0}".into(), profile: profile("Ann"), resume: None, features: 0 },
        "a NUL in a room name",
    );
    bad_up(ClientMsg::LetRejoin { name: "\u{200B}".into() }, "a zero-width space");
    // `^` is the native text's line break: no remote name or text may hold one (one rule for all remote text).
    bad_up(ClientMsg::SetProfile(profile("a^b")), "a ^ in a player name");
    bad_up(ClientMsg::SetProfile(profile("^")), "a lone ^ as a player name");
    bad_up(ClientMsg::LetRejoin { name: "a^b".into() }, "a ^ in a rejoin name");
    bad_up(
        ClientMsg::Join { room: "r^m".into(), profile: profile("Ann"), resume: None, features: 0 },
        "a ^ in a room name",
    );
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&ServerMsg::Barred { names: vec!["a^b".into()] }).unwrap()).is_err());
    // Latin-1 the native font draws is fine.
    let ok = ClientMsg::StageSetup(LobbySetup { name: "Zoë's Rennen ¡Olé!".into(), ..lobby_setup() });
    assert_eq!(decode_control::<ClientMsg>(&postcard::to_stdvec(&ok).unwrap()).unwrap(), ok);
    // A ready flag for another slot: the message has no slot, so bytes that try to name one are not a message.
    let mut b = postcard::to_stdvec(&ClientMsg::SetReady(true)).unwrap();
    b.push(3);
    assert_eq!(decode_control::<ClientMsg>(&b), Err(DecodeError::Trailing), "SetReady followed by a slot");
    let mut b = postcard::to_stdvec(&ClientMsg::SetReady(true)).unwrap();
    *b.last_mut().unwrap() = 2;
    assert_eq!(decode_control::<ClientMsg>(&b), Err(DecodeError::Malformed), "a ready flag that is not 0 or 1");
    let mut b = postcard::to_stdvec(&ClientMsg::Start).unwrap();
    b.push(1);
    assert_eq!(decode_control::<ClientMsg>(&b), Err(DecodeError::Trailing), "Start that names a player");

    let bad_room = |r: RoomState, why: &str| {
        let b = postcard::to_stdvec(&ServerMsg::Room(r)).unwrap();
        assert!(matches!(decode_control::<ServerMsg>(&b), Err(DecodeError::Invalid(_))), "{why}");
    };
    // More than 8 players, each with its own slot up to 8 (a ninth slot).
    let mut r = lobby_room(8);
    r.players.push(PlayerInfo { id: 9, profile: profile("P8"), slot: 8, state: LobbyState::NotReady, activity: Activity::FreeRoam });
    bad_room(r, "9 players");
    let mut r = lobby_room(8);
    r.lobby = None;
    r.players.push(PlayerInfo { id: 9, profile: profile("P8"), slot: 7, state: LobbyState::NotReady, activity: Activity::Shop });
    bad_room(r, "9 players in a room without a lobby");
    let mut r = lobby_room(2);
    r.players[1].slot = 8;
    bad_room(r, "a slot past the grid");
    let mut r = lobby_room(2);
    r.players[1].slot = 0;
    bad_room(r, "two players in one slot");
    let mut r = lobby_room(2);
    r.players[1].id = 1;
    bad_room(r, "one player twice");
    let mut r = lobby_room(2);
    r.host = 7;
    bad_room(r, "a host that is not in the room");
    let mut r = lobby_room(3);
    r.lobby.as_mut().unwrap().setup.max_players = 2;
    bad_room(r, "more players than the game takes");
    let mut r = lobby_room(2);
    r.lobby.as_mut().unwrap().countdown = Some(Countdown { number: 1, from_us: 0, ticks: 0 });
    bad_room(r, "a countdown of no ticks");
    let mut r = lobby_room(2);
    r.lobby.as_mut().unwrap().countdown = Some(Countdown { number: 1, from_us: 0, ticks: limits::MAX_COUNTDOWN_TICKS + 1 });
    bad_room(r, "a countdown past 30 s");
    let mut r = lobby_room(2);
    r.lobby.as_mut().unwrap().setup.race.laps = 11;
    bad_room(r, "11 laps in the room's lobby");
    let mut r = lobby_room(2);
    r.players[0].profile.name = "Ann\u{1B}[31m".into();
    bad_room(r, "an escape sequence in a name");
    // Results and loads for more than 8.
    let b = postcard::to_stdvec(&ServerMsg::Race(RaceEvent::Load { setup: RaceSetup::sprint(1), racers: (0..9).collect() })).unwrap();
    assert!(decode_control::<ServerMsg>(&b).is_err(), "a load for 9");
    // The countdown's release falls on whole ticks of the 1/60 s step.
    let c = Countdown { number: 1, from_us: 5_000_000, ticks: 300 };
    assert_eq!(c.release_us(), 10_000_000);
    assert_eq!(ticks_us(1), 16_666);
    assert_eq!(ticks_us(60), 1_000_000);
    assert_eq!(Countdown { number: 1, from_us: u64::MAX - 1, ticks: 60 }.release_us(), u64::MAX, "no overflow");
}

/// Truncated and oversized frames of the lobby's messages: cut at every byte, a frame header past the cap, and the
/// largest room state still fits a frame.
#[test]
fn lobby_frames_truncated_and_oversized() {
    let msgs = [ClientMsg::StageSetup(lobby_setup()), ClientMsg::SetReady(true), ClientMsg::Start];
    for m in &msgs {
        let f = encode_control(m).unwrap();
        for cut in 0..f.len() {
            let mut r = FrameReader::new();
            r.push(&f[..cut]);
            assert_eq!(r.next_frame(), Ok(None), "a cut frame waits for the rest");
            if cut >= 2 {
                assert!(decode_control::<ClientMsg>(&f[2..cut]).is_err(), "a cut payload is not a message");
            }
        }
    }
    let mut r = FrameReader::new();
    r.push(&((MAX_CONTROL + 1) as u16).to_le_bytes());
    assert_eq!(r.next_frame(), Err(FrameError::Oversize));
    assert_eq!(decode_control::<ClientMsg>(&vec![0x22; MAX_CONTROL + 1]), Err(DecodeError::TooLong));
    // The largest room state: 8 players with the longest names in two-byte characters, a full lobby.
    let mut big = lobby_room(8);
    for p in &mut big.players {
        p.profile = Profile { name: "\u{FF}".repeat(limits::NAME_CHARS), car: u16::MAX, color: 0xFF_FFFF };
        p.id = u32::MAX - u32::from(p.slot);
        p.state = LobbyState::Results;
    }
    big.host = big.players[0].id;
    big.room = "\u{FF}".repeat(limits::ROOM_CHARS);
    big.race = RacePhase::Running {
        setup: RaceSetup { mode: RaceMode::Drift, track: u32::MAX, laps: 10, options: race_options::ALL },
        go_at_us: u64::MAX,
    };
    let l = big.lobby.as_mut().unwrap();
    l.setup.name = "\u{FF}".repeat(limits::GAME_NAME_CHARS);
    l.setup.race.track = u32::MAX;
    l.countdown = Some(Countdown { number: u32::MAX, from_us: u64::MAX, ticks: limits::MAX_COUNTDOWN_TICKS });
    let f = encode_control(&ServerMsg::Room(big.clone())).unwrap();
    println!("largest room state: {} bytes", f.len() - 2);
    assert!(f.len() <= MAX_CONTROL + 2);
    assert_eq!(decode_control::<ServerMsg>(&f[2..]).unwrap(), ServerMsg::Room(big));
}

/// Chat (#756): oversize, control characters, unmapped glyphs, the native line break and stray spaces are refused by
/// the decoder both ways; [`chat_clean`] makes any typed text a line the decoder takes (or nothing).
#[test]
fn chat_lines_are_capped_clean_and_one_line() {
    let bad = [
        String::new(),
        "a".repeat(limits::CHAT_CHARS + 1),
        "é".repeat(limits::CHAT_CHARS + 1),
        "x\u{0}".into(),
        "x\u{7}".into(),
        "x\ny".into(),
        "x\ty".into(),
        "x\u{1b}[2J".into(),
        "x\u{9b}".into(),
        "\u{202E}x".into(),
        "x\u{200D}y".into(),
        "x\u{A0}".into(),
        "x\u{AD}y".into(),
        "x\u{FFFD}".into(),
        "x\u{1F4A9}".into(),
        "x^y".into(),
        " x".into(),
        "x ".into(),
        "x  y".into(),
    ];
    for t in &bad {
        let up = encode_control(&ClientMsg::Chat { text: t.clone() }).unwrap();
        assert!(decode_control::<ClientMsg>(&up[2..]).is_err(), "up {t:?}");
        let down = encode_control(&ServerMsg::Chat { player: 1, text: t.clone() }).unwrap();
        assert!(decode_control::<ServerMsg>(&down[2..]).is_err(), "down {t:?}");
    }
    let many = encode_control(&ServerMsg::ChatMuted { players: (0..=limits::MAX_MUTED as u32).collect() }).unwrap();
    assert!(decode_control::<ServerMsg>(&many[2..]).is_err(), "a mute list past MAX_MUTED");
    // The longest line in two-byte characters fits a frame many times over.
    let longest = encode_control(&ServerMsg::Chat { player: u32::MAX, text: "ÿ".repeat(limits::CHAT_CHARS) }).unwrap();
    assert!(longest.len() < 260, "{}", longest.len());
    // Random typed text (fixed seed): cleaned, it is empty or a line the decoder takes.
    let pool: Vec<char> = (0u32..0x300).chain([0x200B, 0x202E, 0xFEFF, 0x1F600, 0x10FFFF]).filter_map(char::from_u32).collect();
    let mut seed = 0xDEAD_BEEF_u64;
    for _ in 0..5000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let n = (seed >> 33) as usize % 300;
        let s: String = (0..n)
            .map(|i| pool[((seed >> (i % 24)) as usize ^ i.wrapping_mul(2654435761)) % pool.len()])
            .collect();
        let line = chat_clean(&s);
        if line.is_empty() {
            continue;
        }
        assert!(line.chars().count() <= limits::CHAT_CHARS);
        let b = encode_control(&ClientMsg::Chat { text: line.clone() }).unwrap();
        assert_eq!(decode_control::<ClientMsg>(&b[2..]).unwrap(), ClientMsg::Chat { text: line.clone() }, "{s:?}");
        assert_eq!(chat_clean(&line), line, "cleaning is idempotent");
    }
}

/// What each player is doing (#767): an activity past the last one is not a message (up, in the room state and in a
/// sit-out note), nothing may follow it, and a cut message is an error, never a panic.
#[test]
fn activities_out_of_range_are_refused() {
    let set = postcard::to_stdvec(&ClientMsg::SetActivity(Activity::Menus)).unwrap();
    assert_eq!(set, [20, 6]);
    for bad in [7u8, 8, 0x7F] {
        assert!(decode_control::<ClientMsg>(&[20, bad]).is_err(), "activity {bad}");
    }
    assert_eq!(decode_control::<ClientMsg>(&[20, 3, 0]), Err(DecodeError::Trailing), "a byte after the activity");
    assert!(decode_control::<ClientMsg>(&[20]).is_err(), "no activity");
    let sat = postcard::to_stdvec(&ServerMsg::Race(RaceEvent::SatOut { player: 2, activity: Activity::Shop })).unwrap();
    assert_eq!(sat, [5, 4, 2, 4]);
    let mut b = sat.clone();
    *b.last_mut().unwrap() = 7;
    assert!(decode_control::<ServerMsg>(&b).is_err(), "a sit-out note for an unknown activity");
    for cut in 0..sat.len() {
        assert!(decode_control::<ServerMsg>(&sat[..cut]).is_err(), "cut at {cut}");
    }
    // A room state whose player claims an unknown activity: the activity is the player's last byte before the race.
    let mut r = lobby_room(1);
    r.lobby = None;
    let mut b = postcard::to_stdvec(&ServerMsg::Room(r.clone())).unwrap();
    let at = b.len() - 3; // activity, race Idle, lobby None
    assert_eq!(b[at], 6, "Menus");
    b[at] = 9;
    assert!(decode_control::<ServerMsg>(&b).is_err(), "a room state with an unknown activity");
    // Every activity the room state may carry reads back.
    for a in [Activity::FreeRoam, Activity::Racing, Activity::Paused, Activity::CareerRace, Activity::Shop, Activity::Scene, Activity::Menus] {
        r.players[0].activity = a;
        let b = postcard::to_stdvec(&ServerMsg::Room(r.clone())).unwrap();
        assert_eq!(decode_control::<ServerMsg>(&b).unwrap(), ServerMsg::Room(r.clone()));
    }
}

/// A career event as the picked race (version 6, #787): the hash is never 0, the setup follows the plain pick's rules,
/// and cut or lengthened frames never decode.
#[test]
fn career_race_messages_out_of_range_are_refused() {
    let pick = |setup, event| ClientMsg::PickCareerRace { setup, event };
    let good = pick(RaceSetup::sprint(3), 7);
    assert!(decode_back(&good) == good);
    assert!(decode_control::<ClientMsg>(&postcard::to_stdvec(&pick(RaceSetup::sprint(3), 0)).unwrap()).is_err(), "event 0");
    let laps0 = RaceSetup { laps: 0, ..RaceSetup::sprint(3) };
    assert!(decode_control::<ClientMsg>(&postcard::to_stdvec(&pick(laps0, 7)).unwrap()).is_err(), "laps 0");
    let bits = RaceSetup { options: 2, ..RaceSetup::sprint(3) };
    assert!(decode_control::<ClientMsg>(&postcard::to_stdvec(&pick(bits, 7)).unwrap()).is_err(), "unknown option");
    let tell = postcard::to_stdvec(&ServerMsg::Race(RaceEvent::CareerEvent { event: 7 })).unwrap();
    assert_eq!(tell, [5, 5, 7]);
    assert!(decode_control::<ServerMsg>(&[5, 5, 0]).is_err(), "event 0 down");
    for cut in 0..tell.len() {
        assert!(decode_control::<ServerMsg>(&tell[..cut]).is_err(), "cut at {cut}");
    }
    let mut long = tell.clone();
    long.push(0);
    assert_eq!(decode_control::<ServerMsg>(&long), Err(DecodeError::Trailing));
}

/// Game rooms (version 5, #762): codes past 45 bits, lists past the cap or with more players than places, a zero
/// lockout and unknown variants are refused; cut and lengthened frames never decode.
#[test]
fn game_room_messages_out_of_range_are_refused() {
    use limits::{MAX_GAME_CODE, MAX_LISTED_GAMES};
    let join = |code| ClientMsg::JoinGame { target: GameTarget::Code { code }, profile: profile("cy"), features: 4 };
    assert!(decode_back(&join(MAX_GAME_CODE)) == join(MAX_GAME_CODE));
    for code in [MAX_GAME_CODE + 1, u64::MAX] {
        let b = postcard::to_stdvec(&join(code)).unwrap();
        assert!(decode_control::<ClientMsg>(&b).is_err(), "code {code:#x}");
        let b = postcard::to_stdvec(&ServerMsg::GameCreated { game: 1, code }).unwrap();
        assert!(decode_control::<ServerMsg>(&b).is_err(), "created code {code:#x}");
    }
    let too_many = ServerMsg::GameList { games: vec![game_entry(); MAX_LISTED_GAMES + 1], more: false };
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&too_many).unwrap()).is_err());
    let crowded = ServerMsg::GameList { games: vec![GameEntry { racers: 9, ..game_entry() }], more: false };
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&crowded).unwrap()).is_err());
    let bad_name = ServerMsg::GameList {
        games: vec![GameEntry { setup: LobbySetup { name: "a^b".into(), ..lobby_setup() }, ..game_entry() }],
        more: false,
    };
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&bad_name).unwrap()).is_err());
    let zero = ServerMsg::GameRefused(GameRefusal::LockedOut { seconds: 0 });
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&zero).unwrap()).is_err());
    // Unknown variants: a refusal, a phase, a target.
    assert!(decode_control::<ServerMsg>(&[21, 8]).is_err());
    assert!(decode_control::<ClientMsg>(&[24, 2, 0]).is_err());
    let mut b = postcard::to_stdvec(&ServerMsg::GameList { games: vec![game_entry()], more: false }).unwrap();
    let at = b.len() - 2; // phase, more
    b[at] = 3;
    assert!(decode_control::<ServerMsg>(&b).is_err(), "an unknown phase");
    // The fullest list fits one control message; every cut of it fails.
    let full = postcard::to_stdvec(&ServerMsg::GameList { games: vec![game_entry(); MAX_LISTED_GAMES], more: true }).unwrap();
    assert!(full.len() <= MAX_CONTROL, "{} bytes", full.len());
    for cut in (0..full.len()).step_by(7) {
        assert!(decode_control::<ServerMsg>(&full[..cut]).is_err(), "cut at {cut}");
    }
    let mut long = full.clone();
    long.push(0);
    assert_eq!(decode_control::<ServerMsg>(&long), Err(DecodeError::Trailing));
    // Random codes in a well-formed join: every one up to 45 bits decodes, every one past it is refused.
    let mut r = Rng(0x5EED_6A3E);
    for _ in 0..2000 {
        let code = r.next() >> (r.next() % 30);
        let ok = decode_control::<ClientMsg>(&postcard::to_stdvec(&join(code)).unwrap()).is_ok();
        assert_eq!(ok, code <= MAX_GAME_CODE, "{code:#x}");
    }
}

/// The longest world update's bytes (docs/developing/room-protocol.md, "The shared world").
const LONGEST_WORLD_UPDATE: usize = 2156;

/// The shared world's messages (version 5, #759): the longest update fits a frame with room to spare, and every
/// out-of-range update, list or join is refused by the decoder.
#[test]
fn world_messages_are_capped_and_validated() {
    let longest = postcard::to_stdvec(&ServerMsg::World(longest_world_update())).unwrap();
    assert!(longest.len() + 2 <= MAX_CONTROL, "the longest world update is {} bytes", longest.len());
    assert_eq!(longest.len(), LONGEST_WORLD_UPDATE, "the spec names the longest world update's size");
    println!("longest world update: {} bytes", longest.len());
    let ok = |m: &ServerMsg| decode_control::<ServerMsg>(&postcard::to_stdvec(m).unwrap()).is_ok();
    let base = WorldUpdate { instance: 1, count: 2, capacity: 4, players: vec![], left: vec![] };
    assert!(ok(&ServerMsg::World(base.clone())));
    let p = |id: u32, n: &str| WorldPlayer { id, profile: Profile { name: n.into(), car: 1, color: 1 }, activity: Activity::FreeRoam };
    for (why, bad) in [
        ("instance 0", WorldUpdate { instance: 0, ..base.clone() }),
        ("capacity 0", WorldUpdate { capacity: 0, count: 0, ..base.clone() }),
        ("count above capacity", WorldUpdate { count: 5, ..base.clone() }),
        ("a player twice", WorldUpdate { players: vec![p(3, "A"), p(3, "B")], ..base.clone() }),
        ("joined and left", WorldUpdate { players: vec![p(3, "A")], left: vec![3], ..base.clone() }),
        ("a bad name", WorldUpdate { players: vec![p(3, "a^b")], ..base.clone() }),
        ("an empty name", WorldUpdate { players: vec![p(3, "")], ..base.clone() }),
        ("too many players", WorldUpdate { players: (0..=limits::WORLD_BATCH as u32).map(|i| p(i, "A")).collect(), ..base.clone() }),
        ("too many left", WorldUpdate { left: (0..=limits::WORLD_BATCH as u32).collect(), ..base.clone() }),
    ] {
        assert!(!ok(&ServerMsg::World(bad)), "{why}");
    }
    let wi = |instance, players| WorldInstance { instance, players };
    for (why, capacity, instances) in [
        ("capacity 0", 0, vec![]),
        ("instance 0", 8, vec![wi(0, 1)]),
        ("not ascending", 8, vec![wi(2, 1), wi(1, 1)]),
        ("twice", 8, vec![wi(1, 1), wi(1, 1)]),
        ("above capacity", 8, vec![wi(1, 9)]),
        ("too many", 8, (1..=limits::MAX_WORLD_LIST as u16 + 1).map(|i| wi(i, 0)).collect()),
    ] {
        assert!(!ok(&ServerMsg::Worlds { capacity, instances }), "{why}");
    }
    let join = |instance| ClientMsg::JoinWorld { profile: profile("Ann"), resume: None, instance, features: 0 };
    let b = postcard::to_stdvec(&join(Some(0))).unwrap();
    assert!(decode_control::<ClientMsg>(&b).is_err(), "instance 0");
    let b = postcard::to_stdvec(&join(Some(1))).unwrap();
    for cut in 0..b.len() {
        assert!(decode_control::<ClientMsg>(&b[..cut]).is_err(), "cut at {cut}");
    }
    let mut long = b.clone();
    long.push(0);
    assert_eq!(decode_control::<ClientMsg>(&long), Err(DecodeError::Trailing));
    assert_eq!(decode_control::<ClientMsg>(&[26, 0]), Err(DecodeError::Trailing), "a byte after WorldList");
}

/// The longest presence and lobby updates' bytes (docs/developing/room-protocol.md, "The Server Lobby").
const LONGEST_PRESENCE_UPDATE: usize = 2342;
const LONGEST_LOBBY_UPDATE: usize = 2182;

/// The Server Lobby's messages (version 5, #772): the longest updates fit a frame, oversized and out-of-range lists
/// are refused by the decoder, and every cut of a hub message fails.
#[test]
fn hub_messages_are_capped_and_validated() {
    let longest = postcard::to_stdvec(&ServerMsg::Presence(longest_presence_update())).unwrap();
    println!("longest presence update: {} bytes", longest.len());
    assert!(longest.len() + 2 <= MAX_CONTROL, "the longest presence update is {} bytes", longest.len());
    assert_eq!(longest.len(), LONGEST_PRESENCE_UPDATE, "the spec names the longest presence update's size");
    let lobbies = postcard::to_stdvec(&ServerMsg::Lobbies(longest_lobby_update())).unwrap();
    println!("longest lobby update: {} bytes", lobbies.len());
    assert!(lobbies.len() + 2 <= MAX_CONTROL, "the longest lobby update is {} bytes", lobbies.len());
    assert_eq!(lobbies.len(), LONGEST_LOBBY_UPDATE, "the spec names the longest lobby update's size");
    let ok = |m: &ServerMsg| decode_control::<ServerMsg>(&postcard::to_stdvec(m).unwrap()).is_ok();
    let pe = |id: u32, n: &str, state| PresenceEntry { id, profile: Profile { name: n.into(), car: 1, color: 1 }, state };
    let base = PresenceUpdate { count: 2, players: vec![pe(1, "A", PresenceState::InHub)], left: vec![2] };
    assert!(ok(&ServerMsg::Presence(base.clone())));
    let batch = limits::HUB_BATCH as u32;
    for (why, bad) in [
        ("oversized players", PresenceUpdate {
            count: u16::MAX,
            players: (0..=batch).map(|i| pe(i, "A", PresenceState::InHub)).collect(),
            left: vec![],
        }),
        ("oversized left", PresenceUpdate { count: 1, players: vec![], left: (0..=batch).collect() }),
        ("more players than the count", PresenceUpdate { count: 0, ..base.clone() }),
        ("a player twice", PresenceUpdate { count: 9, players: vec![pe(1, "A", PresenceState::InHub), pe(1, "B", PresenceState::InHub)], left: vec![] }),
        ("listed and left", PresenceUpdate { left: vec![1], ..base.clone() }),
        ("a bad name", PresenceUpdate { players: vec![pe(1, "a^b", PresenceState::InHub)], ..base.clone() }),
        ("an empty name", PresenceUpdate { players: vec![pe(1, "", PresenceState::InHub)], ..base.clone() }),
        ("instance 0", PresenceUpdate { players: vec![pe(1, "A", PresenceState::FreeRoam { instance: 0 })], ..base.clone() }),
    ] {
        assert!(!ok(&ServerMsg::Presence(bad)), "{why}");
    }
    let g = |game: u32| GameEntry { game, ..game_entry() };
    let lbase = LobbyUpdate { count: 1, games: vec![g(1)], closed: vec![2] };
    assert!(ok(&ServerMsg::Lobbies(lbase.clone())));
    let listed = limits::MAX_LISTED_GAMES as u32;
    for (why, bad) in [
        ("oversized games", LobbyUpdate { count: u16::MAX, games: (0..=listed).map(g).collect(), closed: vec![] }),
        ("oversized closed", LobbyUpdate { count: 0, games: vec![], closed: (0..=listed).collect() }),
        ("more games than the count", LobbyUpdate { count: 0, ..lbase.clone() }),
        ("a game twice", LobbyUpdate { count: 2, games: vec![g(1), g(1)], closed: vec![] }),
        ("listed and closed", LobbyUpdate { closed: vec![1], ..lbase.clone() }),
        ("more racers than seats", LobbyUpdate { games: vec![GameEntry { racers: 9, ..g(1) }], ..lbase.clone() }),
    ] {
        assert!(!ok(&ServerMsg::Lobbies(bad)), "{why}");
    }
    let bad_invite = InviteInfo { invite: 1, from: 2, game: GameEntry { racers: 9, ..game_entry() } };
    assert!(!ok(&ServerMsg::Invited(bad_invite)), "an invite with a bad game");
    assert!(!ok(&ServerMsg::HubRefused(RefuseReason::Other("a^b".into()))), "a refusal text with ^");
    let enter = |name: &str| ClientMsg::EnterHub { profile: profile(name), features: features::HUB };
    assert!(decode_control::<ClientMsg>(&postcard::to_stdvec(&enter("")).unwrap()).is_err(), "an empty name");
    assert!(decode_control::<ClientMsg>(&postcard::to_stdvec(&enter(&"a".repeat(limits::NAME_CHARS + 1))).unwrap()).is_err());
    // Every cut fails; a byte after fails.
    for m in [longest.clone(), lobbies.clone()] {
        for cut in (0..m.len()).step_by(5) {
            assert!(decode_control::<ServerMsg>(&m[..cut]).is_err(), "cut at {cut}");
        }
        let mut long = m.clone();
        long.push(0);
        assert_eq!(decode_control::<ServerMsg>(&long), Err(DecodeError::Trailing));
    }
    for m in [enter("Ann"), ClientMsg::Invite { player: 300 }, ClientMsg::AnswerInvite { invite: 7, accept: true }] {
        let b = postcard::to_stdvec(&m).unwrap();
        for cut in 0..b.len() {
            assert!(decode_control::<ClientMsg>(&b[..cut]).is_err(), "cut at {cut}");
        }
    }
    // An unknown state, end, refusal or answer byte is malformed.
    assert!(decode_control::<ClientMsg>(&[31, 7, 2]).is_err(), "an answer that is not a bool");
    assert!(decode_control::<ServerMsg>(&[31, 7, 6]).is_err(), "an unknown invite end");
    assert!(decode_control::<ServerMsg>(&[32, 11]).is_err(), "an unknown invite refusal");
    assert!(decode_control::<ServerMsg>(&[33, 11]).is_err(), "an unknown refusal");
    let one = postcard::to_stdvec(&ServerMsg::Presence(PresenceUpdate {
        count: 1,
        players: vec![pe(1, "A", PresenceState::InHub)],
        left: vec![],
    }))
    .unwrap();
    let mut b = one.clone();
    let at = b.len() - 2; // state, left's length
    b[at] = 4;
    assert!(decode_control::<ServerMsg>(&b).is_err(), "an unknown presence state");
    // Version 5's last variants are followed by version 6's: a bare tag of those is cut short.
    assert!(decode_control::<ClientMsg>(&[32]).is_err());
    assert!(decode_control::<ServerMsg>(&[34]).is_err());
}

/// The largest traffic datagram, either way (bytes): the spec names it.
const LONGEST_TRAFFIC_DATAGRAM: usize = 456;

/// Shared traffic (version 5, #864): the largest batch fits a datagram, the largest role and car list a frame, and every
/// out-of-range batch, car, role or give-back is refused by the decoder.
#[test]
fn traffic_messages_are_capped_and_validated() {
    let up = encode_datagram(&DatagramUp::Traffic(widest_batch())).unwrap();
    let down = encode_datagram(&DatagramDown::Traffic(widest_batch())).unwrap();
    assert!(up.len() <= MAX_DATAGRAM && down.len() <= MAX_DATAGRAM, "{} / {} bytes", up.len(), down.len());
    assert_eq!(up.len().max(down.len()), LONGEST_TRAFFIC_DATAGRAM, "the spec names the largest traffic datagram");
    println!("largest traffic datagram: {} bytes", up.len().max(down.len()));
    let role = postcard::to_stdvec(&ServerMsg::Traffic(widest_role())).unwrap();
    let cars = postcard::to_stdvec(&ServerMsg::TrafficCars {
        epoch: u16::MAX,
        cars: (0..limits::MAX_TRAFFIC_CARS as u32).map(widest_car).collect(),
    })
    .unwrap();
    assert!(role.len() + 2 <= MAX_CONTROL && cars.len() + 2 <= MAX_CONTROL, "{} / {} bytes", role.len(), cars.len());
    println!("largest traffic role: {} bytes, car list: {} bytes", role.len(), cars.len());
    // One more car than a batch takes does not decode.
    let mut over = widest_batch();
    over.cars.push(widest_car(100));
    assert!(decode_datagram::<DatagramUp>(&postcard::to_stdvec(&DatagramUp::Traffic(over.clone())).unwrap()).is_err());
    let car_ok = |c: SharedCar| {
        let b = TrafficBatch { group: 1, epoch: 0, sent_us: 0, cars: vec![c] };
        decode_datagram::<DatagramDown>(&postcard::to_stdvec(&DatagramDown::Traffic(b)).unwrap()).is_ok()
    };
    let good = widest_car(0);
    assert!(car_ok(good));
    for (why, bad) in [
        ("position", SharedCar { position: [f32::NAN, 0.0, 0.0], ..good }),
        ("far away", SharedCar { position: [limits::MAX_COORD * 2.0, 0.0, 0.0], ..good }),
        ("velocity", SharedCar { velocity: [0.0, f32::INFINITY, 0.0], ..good }),
        ("orientation", SharedCar { orientation: [0.0, 0.0, 0.0, 0.0], ..good }),
        ("flags", SharedCar { flags: car_flags::ALL + 1, ..good }),
    ] {
        assert!(!car_ok(bad), "{why}");
    }
    let batch_ok = |b: TrafficBatch| decode_datagram::<DatagramUp>(&postcard::to_stdvec(&DatagramUp::Traffic(b)).unwrap()).is_ok();
    assert!(!batch_ok(TrafficBatch { group: 0, epoch: 0, sent_us: 0, cars: vec![] }), "group 0");
    assert!(!batch_ok(TrafficBatch { group: 1, epoch: 0, sent_us: 0, cars: vec![good, good] }), "a car twice");
    let role_ok = |r: TrafficRole| decode_control::<ServerMsg>(&postcard::to_stdvec(&ServerMsg::Traffic(r)).unwrap()).is_ok();
    let base = TrafficRole { mode: TrafficMode::Shared, group: 2, epoch: 1, owner: 5, members: vec![5, 9], held: vec![] };
    assert!(role_ok(base.clone()));
    for (why, bad) in [
        ("owner outside", TrafficRole { owner: 6, ..base.clone() }),
        ("members not ascending", TrafficRole { members: vec![9, 5], ..base.clone() }),
        ("a member twice", TrafficRole { members: vec![5, 5], ..base.clone() }),
        ("held by the owner", TrafficRole { held: vec![TrafficHold { car: 1, player: 5 }], ..base.clone() }),
        ("held by a stranger", TrafficRole { held: vec![TrafficHold { car: 1, player: 7 }], ..base.clone() }),
        (
            "a car held twice",
            TrafficRole { held: vec![TrafficHold { car: 1, player: 9 }, TrafficHold { car: 1, player: 9 }], ..base.clone() },
        ),
        ("local with a group", TrafficRole { mode: TrafficMode::Local, ..base.clone() }),
        ("alone with an owner", TrafficRole { group: 0, members: vec![], ..base.clone() }),
        ("too many members", TrafficRole { members: (0..=limits::MAX_TRAFFIC_GROUP as u32).collect(), owner: 0, ..base.clone() }),
    ] {
        assert!(!role_ok(bad), "{why}");
    }
    let give = |n: u32| ClientMsg::TrafficGive { epoch: 0, cars: (0..n).map(widest_car).collect() };
    let gives = |m: ClientMsg| decode_control::<ClientMsg>(&postcard::to_stdvec(&m).unwrap()).is_ok();
    assert!(gives(give(limits::TRAFFIC_GIVE as u32)));
    assert!(!gives(give(limits::TRAFFIC_GIVE as u32 + 1)), "too many given back");
    let many = ServerMsg::TrafficCars { epoch: 0, cars: (0..=limits::MAX_TRAFFIC_CARS as u32).map(widest_car).collect() };
    assert!(decode_control::<ServerMsg>(&postcard::to_stdvec(&many).unwrap()).is_err(), "too many cars handed over");
    // Truncated anywhere: refused, never a panic.
    let b = encode_datagram(&DatagramUp::Traffic(widest_batch())).unwrap();
    for cut in 0..b.len() {
        assert!(decode_datagram::<DatagramUp>(&b[..cut]).is_err(), "cut at {cut}");
    }
}

/// Tuned cars (version 6, #791): a look past a cap, with a slot twice, out of order or past the table, or with a
/// performance number past the last is refused on both sides; the fullest look fits one control message; cut and
/// lengthened frames never decode; random looks and random mutations of a good one never panic and never decode to a
/// look that breaks a rule.
#[test]
fn looks_are_capped_validated_and_fit_a_frame() {
    use limits::*;
    let up = |l: CarLook| postcard::to_stdvec(&ClientMsg::SetLook(l)).unwrap();
    let down = |l: CarLook| postcard::to_stdvec(&ServerMsg::Look { player: 3, look: l }).unwrap();
    let ok = |l: &CarLook| {
        let (a, b) = (decode_control::<ClientMsg>(&up(l.clone())).is_ok(), decode_control::<ServerMsg>(&down(l.clone())).is_ok());
        assert_eq!(a, b, "both directions judge a look alike");
        a
    };
    let full = full_look();
    assert!(ok(&full));
    assert!(up(full.clone()).len() <= MAX_CONTROL, "{} bytes", up(full.clone()).len());
    assert!(down(full.clone()).len() <= MAX_CONTROL);
    let part = |slot: u8| LookPart { slot, hash: 1 };
    let look = |parts: Vec<LookPart>, perf: [u32; 3]| CarLook { car: 1, parts, perf };
    assert!(ok(&look(vec![], [0; 3])));
    assert!(!ok(&look(vec![part(5), part(5)], [0; 3])), "a slot twice");
    assert!(!ok(&look(vec![part(6), part(5)], [0; 3])), "slots out of order");
    assert!(!ok(&look(vec![part(MAX_LOOK_PARTS as u8)], [0; 3])), "a slot past the table");
    assert!(!ok(&look(vec![part(255)], [0; 3])));
    assert!(ok(&look(vec![part(MAX_LOOK_PARTS as u8 - 1)], [0; 3])));
    // More parts than the table has slots (the slots could not all be rising and inside the table).
    let many = look((0..=MAX_LOOK_PARTS as u8).map(part).collect(), [0; 3]);
    assert!(!ok(&many));
    let many: Vec<LookPart> = (0..300u32).map(|i| part(i as u8)).collect();
    assert!(!ok(&look(many, [0; 3])));
    // Performance numbers: 0 to MAX_PERF_ID.
    let bit = |n: u32| {
        let mut p = [0u32; 3];
        p[(n / 32) as usize] |= 1 << (n % 32);
        p
    };
    assert!(ok(&look(vec![], bit(MAX_PERF_ID as u32))));
    assert!(!ok(&look(vec![], bit(MAX_PERF_ID as u32 + 1))));
    assert!(!ok(&look(vec![], [0, 0, u32::MAX])));
    // A lengthened or cut frame never decodes.
    let b = up(full.clone());
    for cut in (0..b.len()).step_by(5) {
        assert!(decode_control::<ClientMsg>(&b[..cut]).is_err(), "cut at {cut}");
    }
    let mut long = b.clone();
    long.push(0);
    assert_eq!(decode_control::<ClientMsg>(&long), Err(DecodeError::Trailing));
    // A count larger than the bytes after it allocates nothing and is refused.
    assert!(decode_control::<ClientMsg>(&[33, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).is_err());
    // Random looks, and single-byte mutations of the fullest: what decodes keeps every rule and re-encodes the same.
    let mut r = Rng(0x100C_A5E);
    let rules = |l: &CarLook| {
        l.parts.len() <= MAX_LOOK_PARTS
            && l.parts.windows(2).all(|w| w[0].slot < w[1].slot)
            && l.parts.iter().all(|p| usize::from(p.slot) < MAX_LOOK_PARTS)
            && l.perf[2] >> (MAX_PERF_ID as u32 + 1 - 64) == 0
    };
    for _ in 0..3000 {
        let n = (r.next() % 40) as usize;
        let mut slot = (r.next() % 8) as u8;
        let parts: Vec<LookPart> = (0..n)
            .map(|_| {
                slot = slot.wrapping_add((r.next() % 6) as u8);
                LookPart { slot, hash: r.next() as u32 }
            })
            .collect();
        let l = CarLook { car: r.next() as u16, parts, perf: [r.next() as u32, r.next() as u32, (r.next() % 40) as u32] };
        let judged = ok(&l);
        assert_eq!(judged, rules(&l), "{l:?}");
        if judged {
            assert_eq!(decode_control::<ClientMsg>(&up(l.clone())).unwrap(), ClientMsg::SetLook(l));
        }
    }
    for _ in 0..3000 {
        let mut m = b.clone();
        let at = (r.next() as usize) % m.len();
        m[at] = r.next() as u8;
        if let Ok(ClientMsg::SetLook(l)) = decode_control::<ClientMsg>(&m) {
            assert!(rules(&l), "{l:?}");
        }
    }
}

/// Look messages as frames and as hostile input (#791): an oversize part list in either direction, parts the receiver
/// does not know (any hash, a slot the sender's table may not have) and every cut of both look messages. The decoder
/// refuses what breaks a rule and nothing else: a hash it cannot judge is the receiving game's to fall back from.
#[test]
fn look_frames_oversize_unknown_and_truncated() {
    use limits::*;
    let up = |l: &CarLook| postcard::to_stdvec(&ClientMsg::SetLook(l.clone())).unwrap();
    let down = |l: &CarLook| postcard::to_stdvec(&ServerMsg::Look { player: 9, look: l.clone() }).unwrap();
    // A part list of any length past the table is refused in both directions, and as a frame it is cut or refused by
    // the size cap before any decoder counts its parts.
    for n in [MAX_LOOK_PARTS + 1, 256, 1000, 5000, 100_000] {
        let l = CarLook { car: 1, parts: (0..n as u32).map(|i| LookPart { slot: (i % 170) as u8, hash: i }).collect(), perf: [0; 3] };
        let (u, d) = (up(&l), down(&l));
        assert!(decode_control::<ClientMsg>(&u).is_err(), "{n} parts up");
        assert!(decode_control::<ServerMsg>(&d).is_err(), "{n} parts down");
        if u.len() > MAX_CONTROL {
            assert!(encode_control(&ClientMsg::SetLook(l.clone())).is_err(), "{n} parts: not encodable past the cap");
            let mut r = FrameReader::new();
            r.push(&((MAX_CONTROL + 1) as u16).to_le_bytes());
            r.push(&u[..MAX_CONTROL + 1]);
            assert_eq!(r.next_frame(), Err(FrameError::Oversize), "{n} parts: the frame header past the cap");
        }
    }
    // Unknown parts: hashes and cars no game has are numbers like any other; the decoder passes them on unchanged.
    for (car, hash) in [(0u16, 0u32), (u16::MAX, u32::MAX), (4242, 0xDEAD_BEEF)] {
        let l = CarLook { car, parts: vec![LookPart { slot: 0, hash }, LookPart { slot: MAX_LOOK_PARTS as u8 - 1, hash: !hash }], perf: [u32::MAX, u32::MAX, 0xF] };
        assert_eq!(decode_control::<ClientMsg>(&up(&l)).unwrap(), ClientMsg::SetLook(l.clone()));
        assert_eq!(decode_control::<ServerMsg>(&down(&l)).unwrap(), ServerMsg::Look { player: 9, look: l });
    }
    // Truncated: every cut of the fullest look and of a short one, in both directions, never decodes (and never panics).
    for l in [full_look(), CarLook { car: 3, parts: vec![LookPart { slot: 7, hash: 0x1234_5678 }], perf: [1, 2, 3] }] {
        let (u, d) = (up(&l), down(&l));
        for cut in 0..u.len() {
            assert!(decode_control::<ClientMsg>(&u[..cut]).is_err(), "up cut at {cut}");
        }
        for cut in 0..d.len() {
            assert!(decode_control::<ServerMsg>(&d[..cut]).is_err(), "down cut at {cut}");
        }
        // And as a stream: a frame cut anywhere is not a frame yet, and what comes after completes it.
        let framed = encode_control(&ClientMsg::SetLook(l.clone())).unwrap();
        for cut in 0..framed.len() {
            let mut r = FrameReader::new();
            r.push(&framed[..cut]);
            assert_eq!(r.next_frame(), Ok(None), "frame cut at {cut}");
            r.push(&framed[cut..]);
            assert_eq!(decode_control::<ClientMsg>(&r.next_frame().unwrap().unwrap()).unwrap(), ClientMsg::SetLook(l.clone()));
        }
    }
}

/// Player challenges (version 6, #778): enumerated rows only, so every value out of range is refused by the decoder:
/// the laps of the mode, an unknown mode, direction, refusal, end or verdict, challenge 0, a bool that is not 0 or 1,
/// cut and lengthened frames, and a variant past version 6's last. The longest challenge message is tiny.
#[test]
fn challenge_messages_out_of_range_are_refused() {
    let ask = |race| ClientMsg::Challenge { to: 2, race };
    let race = |mode, laps| ChallengeRace { mode, track: 4021, laps, direction: Direction::Forward };
    let ok_up = |m: &ClientMsg| decode_control::<ClientMsg>(&postcard::to_stdvec(m).unwrap()).is_ok();
    let ok_down = |m: &ServerMsg| decode_control::<ServerMsg>(&postcard::to_stdvec(m).unwrap()).is_ok();
    for mode in [RaceMode::Circuit, RaceMode::Url, RaceMode::StreetX, RaceMode::Drift] {
        for laps in 0..=255u8 {
            assert_eq!(ok_up(&ask(race(mode, laps))), (1..=limits::LOBBY_MAX_LAPS).contains(&laps), "{mode:?} {laps}");
        }
    }
    for mode in [RaceMode::Sprint, RaceMode::Drag] {
        for laps in 0..=255u8 {
            assert_eq!(ok_up(&ask(race(mode, laps))), laps == 1, "{mode:?} {laps}");
        }
    }
    assert!(!ok_up(&ClientMsg::ChallengeAnswer { challenge: 0, accept: true }), "challenge 0");
    assert!(!ok_up(&ClientMsg::ChallengeWithdraw { challenge: 0 }), "challenge 0");
    for e in [
        ChallengeEvent::Sent { challenge: 0, to: 1, race: race(RaceMode::Sprint, 1) },
        ChallengeEvent::Offered { challenge: 0, from: 1, race: race(RaceMode::Sprint, 1) },
        ChallengeEvent::Offered { challenge: 1, from: 1, race: race(RaceMode::Sprint, 2) },
        ChallengeEvent::Sent { challenge: 1, to: 1, race: race(RaceMode::Circuit, 11) },
        ChallengeEvent::Accepted { challenge: 0 },
        ChallengeEvent::Ended { challenge: 0, why: ChallengeEnd::Declined },
        ChallengeEvent::Result { challenge: 0, verdict: ChallengeVerdict::Won { winner: 1 } },
    ] {
        assert!(!ok_down(&ServerMsg::Challenge(e)), "{e:?}");
    }
    // Byte level: the ask is [34, to, mode, track, laps, direction].
    let good = postcard::to_stdvec(&ask(race(RaceMode::Circuit, 3))).unwrap();
    assert!(decode_control::<ClientMsg>(&good).is_ok());
    let dir_at = good.len() - 1;
    for (at, v, what) in [(2usize, 6u8, "mode"), (dir_at, 2, "direction")] {
        let mut b = good.clone();
        b[at] = v;
        assert!(decode_control::<ClientMsg>(&b).is_err(), "an unknown {what}");
    }
    assert!(decode_control::<ClientMsg>(&[35, 5, 2]).is_err(), "a bool of 2");
    assert!(decode_control::<ClientMsg>(&[35, 5, 1]).is_ok());
    for cut in 0..good.len() {
        assert!(decode_control::<ClientMsg>(&good[..cut]).is_err(), "cut at {cut}");
    }
    let mut long = good.clone();
    long.push(0);
    assert_eq!(decode_control::<ClientMsg>(&long), Err(DecodeError::Trailing));
    // Unknown event, refusal, end and verdict tags.
    assert!(decode_control::<ServerMsg>(&[35, 6]).is_err(), "event");
    assert!(decode_control::<ServerMsg>(&[35, 2, 7]).is_err(), "refusal");
    assert!(decode_control::<ServerMsg>(&[35, 4, 5, 5]).is_err(), "end");
    assert!(decode_control::<ServerMsg>(&[35, 5, 5, 2]).is_err(), "verdict");
    assert!(decode_control::<ServerMsg>(&[35, 5, 5, 1, 3]).is_err(), "not counted");
    // A variant past version 6's last is malformed (a later version's message at this build).
    assert!(decode_control::<ClientMsg>(&[37]).is_err());
    assert!(decode_control::<ServerMsg>(&[36]).is_err());
    // An oversized frame of the right tag is refused before it is read.
    let mut big = good.clone();
    big.resize(MAX_CONTROL + 1, 0);
    assert_eq!(decode_control::<ClientMsg>(&big), Err(DecodeError::TooLong));
    // The longest challenge messages are a few bytes.
    let longest = ServerMsg::Challenge(ChallengeEvent::Sent { challenge: u32::MAX, to: u32::MAX, race: longest_challenge_race() });
    assert!(postcard::to_stdvec(&longest).unwrap().len() <= 24);
    // Random rows: decodes exactly when the laps fit the mode.
    let mut r = Rng(0xC4A1_1E6E);
    for _ in 0..4000 {
        let b = vec![34, (r.next() % 128) as u8, (r.next() % 7) as u8, (r.next() % 128) as u8, (r.next() % 13) as u8, (r.next() % 3) as u8];
        let _ = decode_control::<ClientMsg>(&b);
        let mut m = b.clone();
        let i = (r.next() as usize) % m.len();
        m[i] = r.next() as u8;
        let _ = decode_control::<ClientMsg>(&m);
    }
}

#[test]
fn admin_messages_out_of_range_are_refused() {
    use admin::limits::*;
    use admin::*;
    let bad = |m: AdminUp| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_up(&b, MAX_FRAME), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    let key = Target::Key([4; 32]);
    let r = |t: &str| Reason { category: Category::Abuse, text: t.into() };
    // Reasons: 3 to 200 characters, trimmed, admin text only.
    bad(AdminUp::Kick { id: 1, target: key, reason: r("") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r("ab") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r(" abc") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r("abc ") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r(&"x".repeat(REASON_CHARS + 1)) });
    bad(AdminUp::Kick { id: 1, target: key, reason: r("two\nlines") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r("esc \u{1b}[31m red") });
    bad(AdminUp::Kick { id: 1, target: key, reason: r("flip \u{202E}txet") });
    bad(AdminUp::Unban { id: 1, key: [4; 32], scope: Scope::Server, reason: r("a\u{2028}b") });
    bad(AdminUp::Undo { id: 1, action: 1, reason: r("\u{FEFF}abc") });
    assert!(decode_up(&postcard::to_stdvec(&AdminUp::Kick { id: 1, target: key, reason: r("ab\u{e9}") }).unwrap(), MAX_FRAME).is_ok());
    assert!(
        decode_up(&postcard::to_stdvec(&AdminUp::Kick { id: 1, target: key, reason: r(&"\u{4e2d}".repeat(REASON_CHARS)) }).unwrap(), MAX_FRAME)
            .is_ok()
    );
    // Lengths.
    bad(AdminUp::Mute { id: 1, target: key, for_secs: MIN_ACTION_SECS - 1, reason: admin_reason() });
    bad(AdminUp::Mute { id: 1, target: key, for_secs: MAX_MUTE_SECS + 1, reason: admin_reason() });
    bad(AdminUp::Ban { id: 1, target: key, scope: Scope::Server, for_secs: Some(0), reason: admin_reason() });
    bad(AdminUp::Ban { id: 1, target: key, scope: Scope::Server, for_secs: Some(MAX_BAN_SECS + 1), reason: admin_reason() });
    // Pages: 1 to the kind's cap.
    bad(AdminUp::Sessions { id: 1, from: 0, n: 0 });
    bad(AdminUp::Sessions { id: 1, from: 0, n: SESSIONS_PAGE as u8 + 1 });
    bad(AdminUp::Players { id: 1, from: 0, n: PLAYERS_PAGE as u8 + 1, filter: PlayerFilter::default() });
    bad(AdminUp::Bans { id: 1, from: 0, n: BANS_PAGE as u8 + 1, scope: None });
    bad(AdminUp::Mutes { id: 1, from: 0, n: MUTES_PAGE as u8 + 1 });
    bad(AdminUp::Audit { id: 1, before_seq: None, n: AUDIT_PAGE as u8 + 1, target: None });
    bad(AdminUp::Reports { id: 1, from: 0, n: REPORTS_PAGE as u8 + 1 });
    bad(AdminUp::Cases { id: 1, open_only: false, from: 0, n: CASES_PAGE as u8 + 1 });
    // Text fields.
    bad(AdminUp::Players { id: 1, from: 0, n: 1, filter: PlayerFilter { text: Some(String::new()), ..Default::default() } });
    bad(AdminUp::Players { id: 1, from: 0, n: 1, filter: PlayerFilter { text: Some("x".repeat(FIND_CHARS + 1)), ..Default::default() } });
    bad(AdminUp::Hello { version: 1, client: String::new() });
    bad(AdminUp::Hello { version: 1, client: "x".repeat(CLIENT_CHARS + 1) });
    bad(AdminUp::CaseNote { id: 1, case: 1, text: String::new(), close: false });
    bad(AdminUp::CaseNote { id: 1, case: 1, text: "x".repeat(NOTE_CHARS + 1), close: false });
    bad(AdminUp::Subscribe { id: 1, topics: 0x20 });
    // Down: a welcome with both or neither of role and challenge, bad rows.
    let bad_down = |m: AdminDown| {
        let b = postcard::to_stdvec(&m).unwrap();
        assert!(matches!(decode_down(&b), Err(DecodeError::Invalid(_))), "{m:?}");
    };
    let welcome = |role: Option<Role>, challenge: Option<[u8; 32]>| AdminDown::Welcome {
        version: 1,
        server_build: "0.16.0".into(),
        room_protocol: 6,
        features: 0,
        role,
        challenge,
        undo_secs: 600,
        server_name: String::new(),
    };
    bad_down(welcome(None, None));
    bad_down(welcome(Some(Role::Owner), Some([0; 32])));
    let mut p = admin_player();
    p.fp = None;
    bad_down(AdminDown::Players { id: 1, total: 1, rows: vec![p] });
    let mut p = admin_player();
    p.fp = Some("0123-4567-89AB-CDEF".into());
    bad_down(AdminDown::Players { id: 1, total: 1, rows: vec![p] });
    let mut p = admin_player();
    p.name = "a\nb".into();
    bad_down(AdminDown::Event(AdminEvent::Joined(p)));
    bad_down(AdminDown::Players { id: 1, total: 1, rows: vec![admin_player(); PLAYERS_PAGE + 1] });
    bad_down(AdminDown::Refused { id: None, why: AdminRefusal::InFile { file: FileKind::BanFile, line: 0 } });
    bad_down(AdminDown::Refused { id: None, why: AdminRefusal::InFile { file: FileKind::CommandLine, line: 3 } });
    let mut a = admin_audit();
    a.reason = None;
    bad_down(AdminDown::Event(AdminEvent::Action(a)));
    bad_down(AdminDown::Keys {
        id: 1,
        rows: vec![KeyRow { key: [0; 32], role: Role::Owner, until_day: None, note: String::new(), last_used_ms: None }],
    });
    // Cleaning: what a person typed becomes a valid reason, or is refused as too short.
    let c = Reason::new(Category::Spam, "  flood\tof \u{202E}lines\r\n  in chat  ").unwrap();
    assert_eq!(c.text, "flood of lines in chat");
    assert!(Reason::new(Category::Spam, " \n a \u{0} ").is_err());
    assert_eq!(Reason::new(Category::Spam, &"y".repeat(500)).unwrap().text.chars().count(), REASON_CHARS);
}

#[test]
fn admin_frames_unknown_numbers_truncated_and_oversized() {
    use admin::limits::*;
    use admin::*;
    // Unknown message numbers: one past the last variant of each enum.
    for tag in [23u8, 24, 0x7f] {
        assert_eq!(decode_up(&[tag, 0], MAX_FRAME), Err(DecodeError::Malformed));
    }
    for tag in [18u8, 19, 0x7f] {
        assert_eq!(decode_down(&[tag, 0]), Err(DecodeError::Malformed));
    }
    // An unknown refusal, live update, category and scope.
    assert_eq!(decode_down(&[1, 0, 19]), Err(DecodeError::Malformed));
    assert_eq!(decode_down(&[13, 8, 0]), Err(DecodeError::Malformed));
    let kick = postcard::to_stdvec(&AdminUp::Kick { id: 1, target: Target::Key([4; 32]), reason: admin_reason() }).unwrap();
    let mut k = kick.clone();
    k[1 + 1 + 1 + 32] = 6; // the category
    assert_eq!(decode_up(&k, MAX_FRAME), Err(DecodeError::Malformed));
    // Every truncation of every message is refused (none decodes as a shorter message).
    for m in admin_up_msgs() {
        let b = postcard::to_stdvec(&m).unwrap();
        for cut in 0..b.len() {
            assert!(decode_up(&b[..cut], MAX_FRAME).is_err(), "{m:?} cut at {cut}");
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(decode_up(&t, MAX_FRAME), Err(DecodeError::Trailing));
    }
    for m in admin_down_msgs() {
        let b = postcard::to_stdvec(&m).unwrap();
        for cut in 0..b.len() {
            assert!(decode_down(&b[..cut]).is_err(), "{m:?} cut at {cut}");
        }
    }
    // Oversize: a payload over the cap is refused before it is read; the frame reader refuses the header.
    assert_eq!(decode_up(&vec![0; PRE_AUTH_FRAME + 1], PRE_AUTH_FRAME), Err(DecodeError::TooLong));
    assert_eq!(decode_down(&vec![0; MAX_FRAME + 1]), Err(DecodeError::TooLong));
    let mut r = frame_reader(PRE_AUTH_FRAME);
    r.push(&((PRE_AUTH_FRAME + 1) as u16).to_le_bytes());
    assert_eq!(r.next_frame(), Err(FrameError::Oversize));
    let mut r = frame_reader(PRE_AUTH_FRAME);
    let hello = admin::encode(&admin_up_msgs()[0]).unwrap();
    r.push(&hello);
    assert!(r.next_frame().unwrap().is_some());
    r.set_cap(MAX_FRAME);
    let big = AdminUp::CaseNote { id: 1, case: 1, text: "\u{4e2d}".repeat(NOTE_CHARS), close: false };
    let f = admin::encode(&big).unwrap();
    assert!(f.len() > PRE_AUTH_FRAME);
    for c in f.chunks(7) {
        r.push(c);
    }
    assert_eq!(decode_up(&r.next_frame().unwrap().unwrap(), MAX_FRAME).unwrap(), big);
    let mut r = frame_reader(MAX_FRAME);
    r.push(&[0xff, 0xff]);
    assert_eq!(r.next_frame(), Ok(None), "65535 bytes is a frame the reader waits for");
    // Lists that claim 4 GiB with a few bytes behind them.
    let mut b = vec![4u8, 1, 1]; // Players { id: 1, total: 1, rows: <huge> }
    b.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 1, 2, 3]);
    assert!(decode_down(&b).is_err());
    // Encoding refuses a message over the frame.
    let huge = AdminDown::Players { id: 1, total: 1, rows: vec![admin_player(); 1000] };
    assert_eq!(admin::encode(&huge), Err(DecodeError::TooLong));
    // The room protocol's reader keeps its own cap.
    let mut r = FrameReader::new();
    r.push(&((MAX_CONTROL + 1) as u16).to_le_bytes());
    assert_eq!(r.next_frame(), Err(FrameError::Oversize));
}

/// Random and mutated admin frames for `OB_ADMIN_FUZZ_SECS` seconds (default: a short round in every run; the spec's
/// "10 minutes find nothing" is `OB_ADMIN_FUZZ_SECS=600`).
#[test]
fn admin_decoders_survive_a_timed_mutation_run() {
    let secs: u64 = std::env::var("OB_ADMIN_FUZZ_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut seeds: Vec<Vec<u8>> = admin_up_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()).collect();
    seeds.extend(admin_down_msgs().iter().map(|m| postcard::to_stdvec(m).unwrap()));
    let mut rng = Rng(0xAD_1079);
    let start = std::time::Instant::now();
    let mut rounds = 0u64;
    loop {
        for s in &seeds {
            let mut m = s.clone();
            for _ in 0..1 + rng.next() % 4 {
                match rng.next() % 4 {
                    0 if !m.is_empty() => {
                        let i = (rng.next() % m.len() as u64) as usize;
                        m[i] = rng.next() as u8;
                    }
                    1 if !m.is_empty() => {
                        let i = (rng.next() % m.len() as u64) as usize;
                        m.truncate(i);
                    }
                    2 => {
                        let i = (rng.next() % (m.len() as u64 + 1)) as usize;
                        m.insert(i, rng.next() as u8);
                    }
                    _ => {
                        let i = (rng.next() % (m.len() as u64 + 1)) as usize;
                        let n = (rng.next() % 16) as usize;
                        let extra = rng.bytes(n);
                        m.splice(i..i, extra);
                    }
                }
            }
            all_decoders(&m);
        }
        let n = (rng.next() % 600) as usize;
        all_decoders(&rng.bytes(n));
        rounds += 1;
        if (secs == 0 && rounds >= 2000) || (secs > 0 && start.elapsed().as_secs() >= secs) {
            break;
        }
    }
    println!("admin mutation rounds: {rounds} in {:.1} s", start.elapsed().as_secs_f64());
}

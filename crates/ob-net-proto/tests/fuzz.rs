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
    ]
}

fn server_msgs() -> Vec<ServerMsg> {
    let room = RoomState {
        room: "lobby".into(),
        host: 1,
        players: vec![PlayerInfo { id: 1, profile: profile("Ann"), in_race: false }],
        race: RacePhase::Countdown { setup: RaceSetup::sprint(3), go_at_us: 5_000_000 },
    };
    vec![
        ServerMsg::Hello { version: PROTOCOL_VERSION, server_time_us: 99, pose_hz: 30 },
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
    ]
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
    let long = ClientMsg::Join { room: String::new(), profile: profile(&"x".repeat(25)), resume: None };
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

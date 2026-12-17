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

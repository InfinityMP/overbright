//! Golden bytes: the wire format of protocol version 3 (0.12: version 2's race messages plus the did-not-finish report
//! and result; the room code's join exchange before them is ob-net's pake.rs). If one of these fails, the layout changed: bump `PROTOCOL_VERSION` and write the new
//! vectors, do not just edit them.

use ob_net_proto::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn vectors() -> Vec<(&'static str, Vec<u8>)> {
    let pose = Pose {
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
    };
    let profile = Profile { name: "Ann".into(), car: 7, color: 0x00FF_0000 };
    vec![
        ("hello", postcard::to_stdvec(&ClientMsg::Hello { version: 2, build: "ob".into() }).unwrap()),
        (
            "join",
            postcard::to_stdvec(&ClientMsg::Join { room: "r".into(), profile: profile.clone(), resume: None }).unwrap(),
        ),
        ("finish", postcard::to_stdvec(&ClientMsg::FinishReport(RaceValue::Time(61_234))).unwrap()),
        ("finish-score", postcard::to_stdvec(&ClientMsg::FinishReport(RaceValue::Score(4_500))).unwrap()),
        (
            "pick",
            postcard::to_stdvec(&ClientMsg::PickRace(RaceSetup {
                mode: RaceMode::Circuit,
                track: 4021,
                laps: 3,
                options: race_options::REVERSE,
            }))
            .unwrap(),
        ),
        (
            "results",
            postcard::to_stdvec(&ServerMsg::Race(RaceEvent::Results {
                setup: RaceSetup::sprint(7),
                entries: vec![ResultEntry {
                    player: 1,
                    place: 1,
                    status: FinishStatus::Finished,
                    value: Some(RaceValue::Time(1000)),
                    flagged: false,
                }],
            }))
            .unwrap(),
        ),
        (
            "server-hello",
            postcard::to_stdvec(&ServerMsg::Hello { version: 2, server_time_us: 5_000_000, pose_hz: 30 }).unwrap(),
        ),
        (
            "room",
            postcard::to_stdvec(&ServerMsg::Room(RoomState {
                room: "r".into(),
                host: 1,
                players: vec![PlayerInfo { id: 1, profile, in_race: true }],
                race: RacePhase::Countdown { setup: RaceSetup::sprint(3), go_at_us: 9_000_000 },
            }))
            .unwrap(),
        ),
        ("pose-up", postcard::to_stdvec(&DatagramUp::Pose(pose)).unwrap()),
        ("pose-down", postcard::to_stdvec(&DatagramDown::Pose { player: 2, pose }).unwrap()),
        ("pong", postcard::to_stdvec(&DatagramDown::ClockPong { id: 9, client_us: 100, server_us: 200 }).unwrap()),
        ("did-not-finish", postcard::to_stdvec(&ClientMsg::DidNotFinish).unwrap()),
        (
            "results-did-not-finish",
            postcard::to_stdvec(&ServerMsg::Race(RaceEvent::Results {
                setup: RaceSetup::sprint(7),
                entries: vec![ResultEntry {
                    player: 2,
                    place: 1,
                    status: FinishStatus::DidNotFinish,
                    value: None,
                    flagged: false,
                }],
            }))
            .unwrap(),
        ),
        // Verified play, its own protocol version 1 (ALPN overbright-vp/1).
        ("vp-hello", postcard::to_stdvec(&verified::VpUp::Hello { version: 1 }).unwrap()),
        (
            "vp-submit",
            postcard::to_stdvec(&verified::VpUp::SubmitRun {
                size: 300,
                hash: [0xAB; 32],
                sig: verified::Signature([1; 32], [2; 32]),
            })
            .unwrap(),
        ),
        ("vp-refused", postcard::to_stdvec(&verified::VpDown::Refused(verified::VpRefusal::TooLarge { max: 1000 })).unwrap()),
        ("vp-sign-in-bytes", verified::sign_in_message(&[1; 32], &[2; 32], &[3; 32], &[4; 32])),
        ("vp-run-bytes", verified::run_message(&[2; 32], &[5; 32], 258)),
        // Trials (#733), appended to the same version: older messages keep their numbers.
        ("vp-start-attempt", postcard::to_stdvec(&verified::VpUp::StartAttempt { trial: "tt-4701-f.c3".into() }).unwrap()),
        (
            "vp-attempt",
            postcard::to_stdvec(&verified::VpDown::Attempt { trial: "daily-20261216".into(), token: [7; 32], expires: 1_797_466_500 })
                .unwrap(),
        ),
        (
            "vp-board-page",
            postcard::to_stdvec(&verified::VpDown::BoardPage {
                trial: "tt-4701-f.c3".into(),
                from: 0,
                total: 1,
                rows: vec![verified::BoardRow {
                    place: 1,
                    name: "Ann".into(),
                    key: [1; 8],
                    ms: 48_832,
                    mark: verified::Mark::Verified,
                    run: [4; 32],
                }],
            })
            .unwrap(),
        ),
        (
            "vp-status",
            postcard::to_stdvec(&verified::VpDown::Status {
                hash: [3; 32],
                state: verified::RunState::Verified { ms: 61_234, mark: verified::Mark::Verified },
            })
            .unwrap(),
        ),
        ("vp-attempt-word", verified::attempt_word(&[0xAB; 32]).into_bytes()),
    ]
}

const GOLDEN: &[(&str, &str)] = &[
    ("hello", "0002026f62"),
    ("join", "01017203416e6e078080fc0700"),
    ("finish", "0600b2de03"),
    ("finish-score", "06019423"),
    ("pick", "0401b51f0301"),
    ("results", "050200070100010101000100e80700"),
    ("server-hello", "0002c096b1021e"),
    ("room", "03017201010103416e6e078080fc07010200030100c0a8a504"),
    (
        "pose-up",
        "00ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03",
    ),
    (
        "pose-down",
        "0002ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03",
    ),
    ("pong", "010964c801"),
    ("did-not-finish", "0a"),
    ("results-did-not-finish", "050200070100010201030000"),
    ("vp-hello", "0001"),
    ("vp-submit", "02ac02abababababababababababababababababababababababababababababababab01010101010101010101010101010101010101010101010101010101010101010202020202020202020202020202020202020202020202020202020202020202"),
    ("vp-refused", "0403e807"),
    ("vp-sign-in-bytes", "6f7665726272696768742076657269666965642d706c6179207369676e2d696e207631000101010101010101010101010101010101010101010101010101010101010101020202020202020202020202020202020202020202020202020202020202020203030303030303030303030303030303030303030303030303030303030303030404040404040404040404040404040404040404040404040404040404040404"),
    ("vp-run-bytes", "6f7665726272696768742076657269666965642d706c61792072756e207631000202020202020202020202020202020202020202020202020202020202020202050505050505050505050505050505050505050505050505050505050505050502010000"),
    ("vp-start-attempt", "070c74742d343730312d662e6333"),
    ("vp-attempt", "070e6461696c792d3230323631323136070707070707070707070707070707070707070707070707070707070707070788a699b20d"),
    ("vp-board-page", "090c74742d343730312d662e63330001010103416e6e0101010101010101c0fd02000404040404040404040404040404040404040404040404040404040404040404"),
    ("vp-status", "08030303030303030303030303030303030303030303030303030303030303030302b2de0300"),
    ("vp-attempt-word", "617474656d70743d61626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162"),
];

#[test]
fn wire_format_is_unchanged() {
    assert_eq!(PROTOCOL_VERSION, 3);
    assert_eq!(verified::VERIFIED_VERSION, 2);
    let v = vectors();
    if std::env::var("PRINT_VECTORS").is_ok() {
        for (n, b) in &v {
            println!("    (\"{n}\", \"{}\"),", hex(b));
        }
    }
    assert_eq!(v.len(), GOLDEN.len(), "a vector is missing");
    for ((n, b), (gn, gh)) in v.iter().zip(GOLDEN) {
        assert_eq!(n, gn);
        assert_eq!(&hex(b), gh, "{n}");
    }
}

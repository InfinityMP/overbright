//! Golden bytes: the wire format of the messages since protocol version 1. If one of these fails, the layout changed:
//! bump `PROTOCOL_VERSION` and write the new vectors, do not just edit them. Version 2 (0.11) kept the messages and
//! changed the join exchange before them (the room code's proof, ob-net's pake.rs).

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
        ("hello", postcard::to_stdvec(&ClientMsg::Hello { version: 1, build: "ob".into() }).unwrap()),
        (
            "join",
            postcard::to_stdvec(&ClientMsg::Join { room: "r".into(), profile: profile.clone(), resume: None }).unwrap(),
        ),
        ("finish", postcard::to_stdvec(&ClientMsg::FinishReport { time_ms: 61_234 }).unwrap()),
        (
            "server-hello",
            postcard::to_stdvec(&ServerMsg::Hello { version: 1, server_time_us: 5_000_000, pose_hz: 30 }).unwrap(),
        ),
        (
            "room",
            postcard::to_stdvec(&ServerMsg::Room(RoomState {
                room: "r".into(),
                host: 1,
                players: vec![PlayerInfo { id: 1, profile, in_race: true }],
                race: RacePhase::Countdown { sprint: 3, go_at_us: 9_000_000 },
            }))
            .unwrap(),
        ),
        ("pose-up", postcard::to_stdvec(&DatagramUp::Pose(pose)).unwrap()),
        ("pose-down", postcard::to_stdvec(&DatagramDown::Pose { player: 2, pose }).unwrap()),
        ("pong", postcard::to_stdvec(&DatagramDown::ClockPong { id: 9, client_us: 100, server_us: 200 }).unwrap()),
    ]
}

const GOLDEN: &[(&str, &str)] = &[
    ("hello", "0001026f62"),
    ("join", "01017203416e6e078080fc0700"),
    ("finish", "06b2de03"),
    ("server-hello", "0001c096b1021e"),
    ("room", "03017201010103416e6e078080fc07010203c0a8a504"),
    (
        "pose-up",
        "00ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03",
    ),
    (
        "pose-down",
        "0002ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03",
    ),
    ("pong", "010964c801"),
];

#[test]
fn wire_format_is_unchanged() {
    assert_eq!(PROTOCOL_VERSION, 2);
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

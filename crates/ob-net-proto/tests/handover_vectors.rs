//! Golden bytes of the handover messages added in protocol version 3 (#718). Separate from `vectors.rs` so the 0.11
//! vectors stay as they are; if one fails the layout changed: bump `PROTOCOL_VERSION` and write new vectors.
//!
//! The first byte after the length is the variant number. Merged with #725 (which adds `ClientMsg::DidNotFinish` before
//! these), the `ClientMsg` numbers here are one higher than in the handover branch alone; regenerate with `PRINT_VECTORS=1`.

use ob_net_proto::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn vectors() -> Vec<(&'static str, Vec<u8>)> {
    let enc = |v: &dyn Fn() -> Result<Vec<u8>, codec::DecodeError>| v().unwrap();
    let addr: std::net::SocketAddr = "203.0.113.9:27020".parse().unwrap();
    let reach = Reach { kind: ReachKind::Mapped, addrs: vec![addr] };
    let info = SuccessorInfo { player: 3, fingerprint: [7; 16], kind: ReachKind::Mapped, addrs: vec![addr] };
    let roster = HandoverRoster {
        room: "lobby".into(),
        code: Some((0x1234, 0x56789)),
        next_player: 5,
        players: vec![RosterEntry {
            player: 2,
            profile: Profile { name: "Ann".into(), car: 3, color: 0x336699 },
            digest: [4; 16],
        }],
        barred: vec!["cy".into()],
    };
    let carry = RaceCarry {
        setup: RaceSetup { mode: RaceMode::Circuit, track: 4, laps: 2, options: 0 },
        stage: CarryStage::Running { go_at_us: 20_000_000, first_finish_us: Some(70_000_000) },
        host: 1,
        server_us: 71_000_000,
        racers: vec![CarryRacer {
            player: 2,
            ready: true,
            outcome: Some(CarryOutcome::Finished { value: RaceValue::Time(50_123), at_us: 70_100_000 }),
            flagged: false,
            flags: 0,
            watch: Some(CarryWatch { anchor: [1.0, 2.0, 3.0], anchor_us: 70_000_000, path_m: 1234.5, resets: 1, epoch: 3 }),
        }],
    };
    vec![
        ("reach", enc(&|| codec::encode_control(&ClientMsg::Reach(reach.clone())))),
        ("reach-rendezvous", enc(&|| codec::encode_control(&ClientMsg::Reach(Reach::rendezvous())))),
        ("successor-key", enc(&|| codec::encode_control(&ClientMsg::SuccessorKey { fingerprint: [7; 16] }))),
        ("successor-ack", enc(&|| codec::encode_control(&ClientMsg::SuccessorAck { fingerprint: [7; 16] }))),
        ("be-successor", enc(&|| codec::encode_control(&ServerMsg::BeSuccessor))),
        ("successor", enc(&|| codec::encode_control(&ServerMsg::Successor(Some(info.clone()))))),
        ("no-successor", enc(&|| codec::encode_control(&ServerMsg::Successor(None)))),
        ("token", enc(&|| codec::encode_control(&ServerMsg::HandoverToken { room: 0xABCD, token: [9; 16] }))),
        ("ready", enc(&|| codec::encode_control(&ServerMsg::HandoverReady { successor: 3 }))),
        ("not-successor", enc(&|| codec::encode_control(&ServerMsg::Error(ErrorCode::NotSuccessor)))),
        ("reach-lan", enc(&|| codec::encode_control(&ClientMsg::Reach(Reach { kind: ReachKind::Lan, addrs: vec![addr] })))),
        ("roster", enc(&|| codec::encode_control(&ServerMsg::Roster(roster.clone())))),
        ("race-carry", enc(&|| codec::encode_control(&ServerMsg::RaceCarry(Some(carry.clone()))))),
        ("race-carry-none", enc(&|| codec::encode_control(&ServerMsg::RaceCarry(None)))),
    ]
}

const GOLDEN: &[(&str, &str)] = &[
    ("reach", "0b000b010100cb0071098cd301"),
    ("reach-rendezvous", "03000b0300"),
    ("successor-key", "11000c07070707070707070707070707070707"),
    ("successor-ack", "11000d07070707070707070707070707070707"),
    ("be-successor", "01000a"),
    ("successor", "1d000b010307070707070707070707070707070707010100cb0071098cd301"),
    ("no-successor", "02000b00"),
    ("token", "14000ccdd70209090909090909090909090909090909"),
    ("ready", "02000d03"),
    ("not-successor", "02000608"),
    ("reach-lan", "0b000b040100cb0071098cd301"),
    ("roster", "2d000e056c6f62627901b42489cf1505010203416e6e0399cdcd010404040404040404040404040404040401026379"),
    ("race-carry", "3b000f01010402000280dac4090180bbb02101c0bfed21010201010000cb8703a0c8b6210000010000803f000000400000404080bbb02100509a440103"),
    ("race-carry-none", "02000f00"),
];

#[test]
fn handover_wire_format_is_unchanged() {
    // Versions 4 (the lobby), 5 (game rooms, the shared world) and 6 (0.15: career events, tuned cars, player challenges) kept these layouts: the handover messages are unchanged.
    assert!((3..=6).contains(&PROTOCOL_VERSION));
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

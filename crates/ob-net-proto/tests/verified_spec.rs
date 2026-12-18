//! The verified-play protocol's spec check (docs/developing/verified-protocol.md, #736).
//!
//! - Every message of [`VpUp`] and [`VpDown`], every refusal, run state and mark has a golden vector. The `index`
//!   functions match without a wildcard, so a new variant does not compile until it has a vector.
//! - A second encoder (`W`, below) writes each vector from the spec's rules alone (postcard's wire rules: LEB128
//!   varints, zig-zag for signed numbers, a length then the bytes for text and lists, fixed arrays without a length,
//!   a variant's index first) and must give the same bytes as `postcard`; the decoder must read every vector back.
//! - The digest of all vectors is written in the spec's version table. If a message changes and
//!   `VERIFIED_VERSION` does not, the table's row for this version no longer matches and this test fails: bump the
//!   version, add a row, and write the new vectors; do not edit the old row.
//! - The limits table of the spec equals the constants.
//!
//! `PRINT_VECTORS=1 cargo test -p ob-net-proto --test verified_spec -- --nocapture` prints the vectors and the digest.

use ob_net_proto::codec::decode_control;
use ob_net_proto::verified::*;
use ob_net_proto::*;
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
    fn i(self, n: i64) -> Self {
        self.u(((n << 1) ^ (n >> 63)) as u64)
    }
    fn b(mut self, v: bool) -> Self {
        self.0.push(v as u8);
        self
    }
    fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    fn s(self, t: &str) -> Self {
        self.u(t.len() as u64).raw(t.as_bytes())
    }
    fn bytes(self, v: &[u8]) -> Self {
        self.u(v.len() as u64).raw(v)
    }
    fn done(self) -> Vec<u8> {
        self.0
    }
}

enum M {
    Up(VpUp),
    Down(VpDown),
    /// Not a message: the bytes a client signs.
    Bytes,
}

struct V {
    name: &'static str,
    msg: M,
    /// The same bytes from the second encoder.
    hand: Vec<u8>,
    bytes: Vec<u8>,
}

fn sig() -> Signature {
    Signature([1; 32], [2; 32])
}

fn trial(daily: bool) -> TrialInfo {
    TrialInfo {
        id: if daily { "daily-20261216".into() } else { "tt-4701-f.c3".into() },
        route: "tt-4701-f".into(),
        track: 4701,
        backward: false,
        laps: 1,
        class: 3,
        clock: if daily { Some(600) } else { None },
        settings: if daily { "ab+cd".into() } else { String::new() },
        opens: 1_797_465_600,
        closes: if daily { 1_797_552_900 } else { 0 },
        daily,
    }
}

fn trial_hand(t: &TrialInfo) -> W {
    let w = W::default().s(&t.id).s(&t.route).u(t.track.into()).b(t.backward).u(t.laps.into()).u(t.class.into());
    let w = match t.clock {
        None => w.u(0),
        Some(c) => w.u(1).u(c.into()),
    };
    w.s(&t.settings).i(t.opens).i(t.closes).b(t.daily)
}

fn up(name: &'static str, m: VpUp, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Up(m), hand: hand.done() }
}

fn down(name: &'static str, m: VpDown, hand: W) -> V {
    V { name, bytes: postcard::to_stdvec(&m).unwrap(), msg: M::Down(m), hand: hand.done() }
}

fn refused(name: &'static str, r: VpRefusal, hand: W) -> V {
    down(name, VpDown::Refused(r), W::default().u(4).raw(&hand.done()))
}

fn vectors() -> Vec<V> {
    let h = |n: u8| [n; 32];
    let row = BoardRow { place: 1, name: "Ann".into(), key: [1; 8], ms: 48_832, mark: Mark::Verified, run: h(4) };
    let mut v = vec![
        // Client to server.
        up("up-hello", VpUp::Hello { version: 1 }, W::default().u(0).u(1)),
        up(
            "up-sign-in",
            VpUp::SignIn { key: h(3), name: "Ann".into(), sig: sig() },
            W::default().u(1).raw(&h(3)).s("Ann").raw(&[1; 32]).raw(&[2; 32]),
        ),
        up(
            "up-submit-run",
            VpUp::SubmitRun { size: 300, hash: h(0xab), sig: sig() },
            W::default().u(2).u(300).raw(&h(0xab)).raw(&[1; 32]).raw(&[2; 32]),
        ),
        up("up-run-part", VpUp::RunPart(b"OBSIM 1\n".to_vec()), W::default().u(3).bytes(b"OBSIM 1\n")),
        up("up-bye", VpUp::Bye, W::default().u(4)),
        up("up-trials", VpUp::Trials { from: 16 }, W::default().u(5).u(16)),
        up("up-classes", VpUp::Classes, W::default().u(6)),
        up(
            "up-start-attempt",
            VpUp::StartAttempt { trial: "tt-4701-f.c3".into() },
            W::default().u(7).s("tt-4701-f.c3"),
        ),
        up("up-run-status", VpUp::RunStatus { hash: h(2) }, W::default().u(8).raw(&h(2))),
        up(
            "up-board",
            VpUp::Board { trial: "daily-20261216".into(), from: 20 },
            W::default().u(9).s("daily-20261216").u(20),
        ),
        up("up-ghost", VpUp::Ghost { hash: h(3) }, W::default().u(10).raw(&h(3))),
        // Version 2: witnessed runs (#732).
        up("up-witness", VpUp::Witness { token: h(9) }, W::default().u(11).raw(&h(9))),
        up(
            "up-inputs",
            VpUp::Inputs { lines: "I 0 0.016666668 1 0 0 -0.25 - 0 0 0\n".into() },
            W::default().u(12).s("I 0 0.016666668 1 0 0 -0.25 - 0 0 0\n"),
        ),
        up("up-witness-end", VpUp::WitnessEnd, W::default().u(13)),
        // Server to client.
        down(
            "down-challenge",
            VpDown::Challenge { version: 1, nonce: h(8), max_run: 4 << 20 },
            W::default().u(0).u(1).raw(&h(8)).u(4 << 20),
        ),
        down("down-signed-in", VpDown::SignedIn { new_player: true }, W::default().u(1).b(true)),
        down("down-send-run", VpDown::SendRun, W::default().u(2)),
        down("down-run-stored", VpDown::RunStored { hash: h(6), new: false }, W::default().u(3).raw(&h(6)).b(false)),
        // Every refusal (the variant index 4, then the refusal's own).
        refused("refused-version", VpRefusal::Version { server: 1 }, W::default().u(0).u(1)),
        refused("refused-bad-signature", VpRefusal::BadSignature, W::default().u(1)),
        refused("refused-out-of-order", VpRefusal::OutOfOrder, W::default().u(2)),
        refused("refused-too-large", VpRefusal::TooLarge { max: 1000 }, W::default().u(3).u(1000)),
        refused("refused-slow-down", VpRefusal::SlowDown { retry_ms: 2500 }, W::default().u(4).u(2500)),
        refused("refused-hash-mismatch", VpRefusal::HashMismatch, W::default().u(5)),
        refused("refused-not-a-run", VpRefusal::NotARun, W::default().u(6)),
        refused("refused-full", VpRefusal::Full, W::default().u(7)),
        refused("refused-unknown-trial", VpRefusal::UnknownTrial, W::default().u(8)),
        refused("refused-no-attempt", VpRefusal::NoAttempt, W::default().u(9)),
        refused("refused-attempt-unknown", VpRefusal::AttemptUnknown, W::default().u(10)),
        refused("refused-attempt-used", VpRefusal::AttemptUsed, W::default().u(11)),
        refused("refused-attempt-expired", VpRefusal::AttemptExpired, W::default().u(12)),
        refused(
            "refused-not-the-trial",
            VpRefusal::NotTheTrial { why: "the run has 3 laps and the trial 1".into() },
            W::default().u(13).s("the run has 3 laps and the trial 1"),
        ),
        refused("refused-no-ghost", VpRefusal::NoGhost, W::default().u(14)),
        refused("refused-banned", VpRefusal::Banned, W::default().u(15)),
        down(
            "down-trial-list",
            VpDown::TrialList { from: 0, total: 2, day: 20_803, trials: vec![trial(true), trial(false)] },
            W::default()
                .u(5)
                .u(0)
                .u(2)
                .u(20_803)
                .u(2)
                .raw(&trial_hand(&trial(true)).done())
                .raw(&trial_hand(&trial(false)).done()),
        ),
        down(
            "down-class-list",
            VpDown::ClassList(vec![CarClass { class: 2, cars: vec!["RX8".into(), "350Z".into()] }]),
            W::default().u(6).u(1).u(2).u(2).s("RX8").s("350Z"),
        ),
        down(
            "down-attempt",
            VpDown::Attempt { trial: "daily-20261216".into(), token: h(9), expires: 1_797_465_600 },
            W::default().u(7).s("daily-20261216").raw(&h(9)).i(1_797_465_600),
        ),
        down(
            "down-status-unknown",
            VpDown::Status { hash: h(1), state: RunState::Unknown },
            W::default().u(8).raw(&h(1)).u(0),
        ),
        down(
            "down-status-queued",
            VpDown::Status { hash: h(1), state: RunState::Queued },
            W::default().u(8).raw(&h(1)).u(1),
        ),
        down(
            "down-status-verified",
            VpDown::Status { hash: h(1), state: RunState::Verified { ms: 61_234, mark: Mark::Verified } },
            W::default().u(8).raw(&h(1)).u(2).u(61_234).u(0),
        ),
        down(
            "down-status-witnessed",
            VpDown::Status { hash: h(1), state: RunState::Verified { ms: 61_234, mark: Mark::Witnessed } },
            W::default().u(8).raw(&h(1)).u(2).u(61_234).u(1),
        ),
        down(
            "down-status-refused",
            VpDown::Status { hash: h(1), state: RunState::Refused { note: "differs at tick 900".into() } },
            W::default().u(8).raw(&h(1)).u(3).s("differs at tick 900"),
        ),
        down(
            "down-board-page",
            VpDown::BoardPage {
                trial: "tt-4701-f.c3".into(),
                from: 0,
                total: 2,
                rows: vec![
                    row.clone(),
                    BoardRow {
                        place: 2,
                        name: "Bob".into(),
                        key: [2; 8],
                        ms: 52_932,
                        mark: Mark::Witnessed,
                        run: h(5),
                    },
                ],
            },
            W::default()
                .u(9)
                .s("tt-4701-f.c3")
                .u(0)
                .u(2)
                .u(2)
                .u(1)
                .s("Ann")
                .raw(&[1; 8])
                .u(48_832)
                .u(0)
                .raw(&h(4))
                .u(2)
                .s("Bob")
                .raw(&[2; 8])
                .u(52_932)
                .u(1)
                .raw(&h(5)),
        ),
        down(
            "down-ghost-part",
            VpDown::GhostPart { hash: h(6), offset: 3072, total: 3080, data: b"END fini".to_vec() },
            W::default().u(10).raw(&h(6)).u(3072).u(3080).bytes(b"END fini"),
        ),
        down(
            "down-watching",
            VpDown::Watching { token: h(9), slack_ms: 3000 },
            W::default().u(11).raw(&h(9)).u(3000),
        ),
        down(
            "down-witness-kept",
            VpDown::WitnessVerdict { token: h(9), kept: true, note: String::new() },
            W::default().u(12).raw(&h(9)).b(true).s(""),
        ),
        down(
            "down-witness-not-kept",
            VpDown::WitnessVerdict { token: h(9), kept: false, note: "it fell 9.5 s behind the clock".into() },
            W::default().u(12).raw(&h(9)).b(false).s("it fell 9.5 s behind the clock"),
        ),
    ];
    // The bytes a client signs (not messages; plain concatenations, spec section "Signed bytes").
    let mut sign_in = SIGN_IN_DOMAIN.to_vec();
    sign_in.extend([h(1), h(2), h(3), h(4)].concat());
    let mut run_sig = RUN_DOMAIN.to_vec();
    run_sig.extend([h(2), h(5)].concat());
    run_sig.extend(258u32.to_le_bytes());
    v.push(V {
        name: "bytes-sign-in",
        msg: M::Bytes,
        hand: sign_in,
        bytes: sign_in_message(&h(1), &h(2), &h(3), &h(4)),
    });
    v.push(V { name: "bytes-run", msg: M::Bytes, hand: run_sig, bytes: run_message(&h(2), &h(5), 258) });
    v.push(V {
        name: "bytes-attempt-word",
        msg: M::Bytes,
        hand: format!("attempt={}", "ab".repeat(32)).into_bytes(),
        bytes: attempt_word(&h(0xab)).into_bytes(),
    });
    v
}

/// Compile-time completeness: no wildcard, so a new variant breaks the build until it has a vector (and an index).
fn up_index(m: &VpUp) -> usize {
    match m {
        VpUp::Hello { .. } => 0,
        VpUp::SignIn { .. } => 1,
        VpUp::SubmitRun { .. } => 2,
        VpUp::RunPart(_) => 3,
        VpUp::Bye => 4,
        VpUp::Trials { .. } => 5,
        VpUp::Classes => 6,
        VpUp::StartAttempt { .. } => 7,
        VpUp::RunStatus { .. } => 8,
        VpUp::Board { .. } => 9,
        VpUp::Ghost { .. } => 10,
        VpUp::Witness { .. } => 11,
        VpUp::Inputs { .. } => 12,
        VpUp::WitnessEnd => 13,
    }
}
const UP_VARIANTS: usize = 14;

fn down_index(m: &VpDown) -> usize {
    match m {
        VpDown::Challenge { .. } => 0,
        VpDown::SignedIn { .. } => 1,
        VpDown::SendRun => 2,
        VpDown::RunStored { .. } => 3,
        VpDown::Refused(_) => 4,
        VpDown::TrialList { .. } => 5,
        VpDown::ClassList(_) => 6,
        VpDown::Attempt { .. } => 7,
        VpDown::Status { .. } => 8,
        VpDown::BoardPage { .. } => 9,
        VpDown::GhostPart { .. } => 10,
        VpDown::Watching { .. } => 11,
        VpDown::WitnessVerdict { .. } => 12,
    }
}
const DOWN_VARIANTS: usize = 13;

fn refusal_index(r: &VpRefusal) -> usize {
    match r {
        VpRefusal::Version { .. } => 0,
        VpRefusal::BadSignature => 1,
        VpRefusal::OutOfOrder => 2,
        VpRefusal::TooLarge { .. } => 3,
        VpRefusal::SlowDown { .. } => 4,
        VpRefusal::HashMismatch => 5,
        VpRefusal::NotARun => 6,
        VpRefusal::Full => 7,
        VpRefusal::UnknownTrial => 8,
        VpRefusal::NoAttempt => 9,
        VpRefusal::AttemptUnknown => 10,
        VpRefusal::AttemptUsed => 11,
        VpRefusal::AttemptExpired => 12,
        VpRefusal::NotTheTrial { .. } => 13,
        VpRefusal::NoGhost => 14,
        VpRefusal::Banned => 15,
    }
}
const REFUSALS: usize = 16;

fn state_index(s: &RunState) -> usize {
    match s {
        RunState::Unknown => 0,
        RunState::Queued => 1,
        RunState::Verified { mark: Mark::Verified, .. } => 2,
        RunState::Verified { mark: Mark::Witnessed, .. } => 3,
        RunState::Refused { .. } => 4,
    }
}
const STATES: usize = 5;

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

const GOLDEN: &[(&str, &str)] = &[
    ("up-hello", "0001"),
    (
        "up-sign-in",
        "01030303030303030303030303030303030303030303030303030303030303030303416e6e01010101010101010101010101010101010101010101010101010101010101010202020202020202020202020202020202020202020202020202020202020202",
    ),
    (
        "up-submit-run",
        "02ac02abababababababababababababababababababababababababababababababab01010101010101010101010101010101010101010101010101010101010101010202020202020202020202020202020202020202020202020202020202020202",
    ),
    ("up-run-part", "03084f4253494d20310a"),
    ("up-bye", "04"),
    ("up-trials", "0510"),
    ("up-classes", "06"),
    ("up-start-attempt", "070c74742d343730312d662e6333"),
    ("up-run-status", "080202020202020202020202020202020202020202020202020202020202020202"),
    ("up-board", "090e6461696c792d323032363132313614"),
    ("up-ghost", "0a0303030303030303030303030303030303030303030303030303030303030303"),
    ("up-witness", "0b0909090909090909090909090909090909090909090909090909090909090909"),
    ("up-inputs", "0c2449203020302e303136363636363638203120302030202d302e3235202d2030203020300a"),
    ("up-witness-end", "0d"),
    ("down-challenge", "0001080808080808080808080808080808080808080808080808080808080808080880808002"),
    ("down-signed-in", "0101"),
    ("down-send-run", "02"),
    ("down-run-stored", "03060606060606060606060606060606060606060606060606060606060606060600"),
    ("refused-version", "040001"),
    ("refused-bad-signature", "0401"),
    ("refused-out-of-order", "0402"),
    ("refused-too-large", "0403e807"),
    ("refused-slow-down", "0404c413"),
    ("refused-hash-mismatch", "0405"),
    ("refused-not-a-run", "0406"),
    ("refused-full", "0407"),
    ("refused-unknown-trial", "0408"),
    ("refused-no-attempt", "0409"),
    ("refused-attempt-unknown", "040a"),
    ("refused-attempt-used", "040b"),
    ("refused-attempt-expired", "040c"),
    ("refused-not-the-trial", "040d227468652072756e206861732033206c61707320616e642074686520747269616c2031"),
    ("refused-no-ghost", "040e"),
    ("refused-banned", "040f"),
    (
        "down-trial-list",
        "050002c3a201020e6461696c792d32303236313231360974742d343730312d66dd2400010301d8040561622b6364809899b20d88eca3b20d010c74742d343730312d662e63330974742d343730312d66dd240001030000809899b20d0000",
    ),
    ("down-class-list", "0601020203525838043335305a"),
    (
        "down-attempt",
        "070e6461696c792d32303236313231360909090909090909090909090909090909090909090909090909090909090909809899b20d",
    ),
    ("down-status-unknown", "08010101010101010101010101010101010101010101010101010101010101010100"),
    ("down-status-queued", "08010101010101010101010101010101010101010101010101010101010101010101"),
    ("down-status-verified", "08010101010101010101010101010101010101010101010101010101010101010102b2de0300"),
    ("down-status-witnessed", "08010101010101010101010101010101010101010101010101010101010101010102b2de0301"),
    (
        "down-status-refused",
        "080101010101010101010101010101010101010101010101010101010101010101031364696666657273206174207469636b20393030",
    ),
    (
        "down-board-page",
        "090c74742d343730312d662e63330002020103416e6e0101010101010101c0fd020004040404040404040404040404040404040404040404040404040404040404040203426f620202020202020202c49d03010505050505050505050505050505050505050505050505050505050505050505",
    ),
    ("down-ghost-part", "0a06060606060606060606060606060606060606060606060606060606060606068018881808454e442066696e69"),
    ("down-watching", "0b0909090909090909090909090909090909090909090909090909090909090909b817"),
    ("down-witness-kept", "0c09090909090909090909090909090909090909090909090909090909090909090100"),
    (
        "down-witness-not-kept",
        "0c0909090909090909090909090909090909090909090909090909090909090909001e69742066656c6c20392e35207320626568696e642074686520636c6f636b",
    ),
    (
        "bytes-sign-in",
        "6f7665726272696768742076657269666965642d706c6179207369676e2d696e207631000101010101010101010101010101010101010101010101010101010101010101020202020202020202020202020202020202020202020202020202020202020203030303030303030303030303030303030303030303030303030303030303030404040404040404040404040404040404040404040404040404040404040404",
    ),
    (
        "bytes-run",
        "6f7665726272696768742076657269666965642d706c61792072756e207631000202020202020202020202020202020202020202020202020202020202020202050505050505050505050505050505050505050505050505050505050505050502010000",
    ),
    (
        "bytes-attempt-word",
        "617474656d70743d61626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162616261626162",
    ),
];

#[test]
fn every_message_has_a_vector() {
    let v = vectors();
    let (mut up, mut down, mut refs, mut states) = ([0; UP_VARIANTS], [0; DOWN_VARIANTS], [0; REFUSALS], [0; STATES]);
    for x in &v {
        match &x.msg {
            M::Up(m) => up[up_index(m)] += 1,
            M::Down(m) => {
                down[down_index(m)] += 1;
                match m {
                    VpDown::Refused(r) => refs[refusal_index(r)] += 1,
                    VpDown::Status { state, .. } => states[state_index(state)] += 1,
                    _ => {}
                }
            }
            M::Bytes => {}
        }
    }
    assert!(up.iter().all(|n| *n >= 1), "a VpUp variant has no vector: {up:?}");
    assert!(down.iter().all(|n| *n >= 1), "a VpDown variant has no vector: {down:?}");
    assert!(refs.iter().all(|n| *n == 1), "a refusal has no vector: {refs:?}");
    assert!(states.iter().all(|n| *n == 1), "a run state has no vector: {states:?}");
}

#[test]
fn the_second_encoder_writes_the_same_bytes_and_the_decoder_reads_them_back() {
    for x in vectors() {
        assert_eq!(hex(&x.hand), hex(&x.bytes), "{}: the spec's rules and postcard disagree", x.name);
        match &x.msg {
            M::Up(m) => assert_eq!(&decode_control::<VpUp>(&x.hand).unwrap(), m, "{}", x.name),
            M::Down(m) => assert_eq!(&decode_control::<VpDown>(&x.hand).unwrap(), m, "{}", x.name),
            M::Bytes => {}
        }
    }
}

#[test]
fn wire_format_is_unchanged() {
    assert_eq!(VERIFIED_VERSION, 2, "a new version needs its own vectors and a row in the spec's table");
    assert_eq!(VERIFIED_ALPN, b"overbright-vp/1");
    let v = vectors();
    if std::env::var("PRINT_VECTORS").is_ok() {
        for x in &v {
            println!("    (\"{}\", \"{}\"),", x.name, hex(&x.bytes));
        }
        println!("digest {}", digest(&v));
    }
    assert_eq!(v.len(), GOLDEN.len(), "a vector is missing from GOLDEN (PRINT_VECTORS=1 prints them)");
    for (x, (n, g)) in v.iter().zip(GOLDEN) {
        assert_eq!(&x.name, n);
        assert_eq!(&hex(&x.bytes), g, "{n}: the layout changed; bump VERIFIED_VERSION and write new vectors");
    }
}

fn spec() -> String {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/developing/verified-protocol.md");
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

#[test]
fn the_spec_names_this_versions_digest() {
    let want = format!("| {} |", VERIFIED_VERSION);
    let d = digest(&vectors());
    let spec = spec();
    let row = spec.lines().find(|l| l.starts_with(&want) && l.contains("sha256:")).unwrap_or_else(|| {
        panic!("the spec's version table has no row for version {VERIFIED_VERSION}: add `{want} ... | sha256:{d} |`")
    });
    assert!(
        row.contains(&format!("sha256:{d}")),
        "a verified-play message changed but VERIFIED_VERSION is still {VERIFIED_VERSION}: bump it, add a row to the \
         version table of docs/developing/verified-protocol.md (digest {d}) and keep the old row. Row now: {row}"
    );
}

#[test]
fn the_spec_limits_table_equals_the_constants() {
    let spec = spec();
    let rows: &[(&str, u64)] = &[
        ("MAX_CONTROL", MAX_CONTROL as u64),
        ("RUN_PART", RUN_PART as u64),
        ("MAX_RUN_BYTES", MAX_RUN_BYTES as u64),
        ("TRIALS_PAGE", TRIALS_PAGE as u64),
        ("BOARD_PAGE", BOARD_PAGE as u64),
        ("MAX_CLASSES", MAX_CLASSES as u64),
        ("MAX_CLASS_CARS", MAX_CLASS_CARS as u64),
        ("TRIAL_ID_CHARS", TRIAL_ID_CHARS as u64),
        ("CAR_CHARS", CAR_CHARS as u64),
        ("SETTINGS_CHARS", SETTINGS_CHARS as u64),
        ("NOTE_CHARS", NOTE_CHARS as u64),
        ("INPUTS_PART", INPUTS_PART as u64),
        ("NAME_CHARS", limits::NAME_CHARS as u64),
    ];
    for (n, val) in rows {
        let want = format!("| `{n}` | {val} |");
        assert!(spec.contains(&want), "the spec's limits table lacks `{want}`");
    }
    for s in [
        String::from_utf8_lossy(VERIFIED_ALPN).into_owned(),
        String::from_utf8_lossy(SIGN_IN_EXPORT_LABEL).into_owned(),
        String::from_utf8_lossy(&SIGN_IN_DOMAIN[..SIGN_IN_DOMAIN.len() - 1]).into_owned(),
        String::from_utf8_lossy(&RUN_DOMAIN[..RUN_DOMAIN.len() - 1]).into_owned(),
    ] {
        assert!(spec.contains(&s), "the spec does not name {s:?}");
    }
}

#[test]
fn the_largest_page_of_each_kind_fits_a_frame() {
    let t = |i: usize| TrialInfo {
        id: "t".repeat(TRIAL_ID_CHARS),
        route: "r".repeat(TRIAL_ID_CHARS),
        track: u16::MAX,
        backward: true,
        laps: u32::MAX,
        class: u8::MAX,
        clock: Some(u32::MAX),
        settings: "s".repeat(SETTINGS_CHARS),
        opens: i64::MIN,
        closes: i64::MAX,
        daily: i % 2 == 0,
    };
    let page =
        VpDown::TrialList { from: u16::MAX, total: u16::MAX, day: u32::MAX, trials: (0..TRIALS_PAGE).map(t).collect() };
    let rows = (0..BOARD_PAGE)
        .map(|_| BoardRow {
            place: u32::MAX,
            name: "n".repeat(limits::NAME_CHARS * 4),
            key: [0xff; 8],
            ms: u64::MAX,
            mark: Mark::Witnessed,
            run: [0xff; 32],
        })
        .collect();
    let board = VpDown::BoardPage { trial: "t".repeat(TRIAL_ID_CHARS), from: u32::MAX, total: u32::MAX, rows };
    let classes = VpDown::ClassList(
        (0..MAX_CLASSES)
            .map(|c| CarClass { class: c as u8, cars: vec!["c".repeat(CAR_CHARS); MAX_CLASS_CARS] })
            .collect(),
    );
    let ghost = VpDown::GhostPart { hash: [0xff; 32], offset: u32::MAX, total: u32::MAX, data: vec![0xff; RUN_PART] };
    let part = VpUp::RunPart(vec![0xff; RUN_PART]);
    for (n, bytes) in [
        ("trial list", postcard::to_stdvec(&page).unwrap()),
        ("board page", postcard::to_stdvec(&board).unwrap()),
        ("class list", postcard::to_stdvec(&classes).unwrap()),
        ("ghost part", postcard::to_stdvec(&ghost).unwrap()),
        ("run part", postcard::to_stdvec(&part).unwrap()),
    ] {
        println!("largest {n}: {} bytes", bytes.len());
        assert!(bytes.len() <= MAX_CONTROL, "{n}: {} bytes", bytes.len());
    }
}

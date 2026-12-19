//! The server-info query (#758): fuzz of both decoders and of the server's whole rule for one datagram, and the
//! reply-size rule (an answer is never longer than the question that asked, and a question under the padded length
//! gets none). Deterministic: a fixed seed.

use ob_net_proto::query::*;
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

fn info(name: Option<&str>) -> ServerInfo {
    ServerInfo { version: PROTOCOL_VERSION, features: features::THIS_BUILD, players: 3, max_players: 64, name: name.map(Into::into) }
}

/// The longest name there can be: 24 characters of two UTF-8 bytes (U+00FF).
fn longest_name() -> String {
    "\u{ff}".repeat(limits::ROOM_CHARS)
}

#[test]
fn the_longest_answer_is_shorter_than_the_shortest_question() {
    let a = Answer { nonce: [9; 8], info: ServerInfo { players: u16::MAX, max_players: u16::MAX, features: u32::MAX, name: Some(longest_name()), ..info(None) } };
    let bytes = encode_answer(&a).expect("a legal answer encodes");
    assert_eq!(bytes.len(), MAX_REPLY_LEN);
    assert!(bytes.len() < QUERY_MIN_LEN, "{} >= {}", bytes.len(), QUERY_MIN_LEN);
    assert_eq!(decode_answer(&bytes).unwrap(), a);
}

#[test]
fn an_answer_is_never_longer_than_its_question() {
    let q = encode_question(&Question { version: 4, nonce: [5; 8] });
    assert_eq!(q.len(), QUERY_MIN_LEN);
    let mut rng = Rng(0x5eed_0758);
    for name in [None, Some("A"), Some("Night Run"), Some(longest_name().as_str())] {
        // The question as short as it may be, and every length up to the datagram cap.
        for len in QUERY_MIN_LEN..=QUERY_MAX_LEN {
            let mut d = q.clone();
            d.resize(len, 0);
            let a = answer(&d, &info(name)).expect("a padded question is answered");
            assert!(a.len() <= d.len());
        }
        // Anything shorter than the padded length gets nothing, including every prefix of a good question.
        for len in 0..QUERY_MIN_LEN {
            assert_eq!(answer(&q[..len], &info(name)), None, "a question of {len} bytes was answered");
        }
        // Longer than a datagram: nothing.
        let mut long = q.clone();
        long.resize(QUERY_MAX_LEN + 1, 0);
        assert_eq!(answer(&long, &info(name)), None);
        // Random and mutated bytes: whatever is answered is no longer than what asked, and decodes as an answer.
        for _ in 0..20_000 {
            let n = (rng.next() % 600) as usize;
            let mut d = if rng.next() % 2 == 0 { rng.bytes(n) } else { q.clone() };
            for _ in 0..(rng.next() % 4) {
                let i = (rng.next() as usize) % d.len().max(1);
                if i < d.len() {
                    d[i] = rng.next() as u8;
                }
            }
            if rng.next() % 4 == 0 {
                d.truncate(n);
            }
            if let Some(a) = answer(&d, &info(name)) {
                assert!(a.len() <= d.len());
                assert!(decode_question(&d).is_ok());
                let back = decode_answer(&a).unwrap();
                assert_eq!(back.info, info(name));
            }
        }
    }
}

#[test]
fn the_decoders_never_panic_and_accept_only_what_they_would_write() {
    let mut rng = Rng(0x0758_f00d);
    let good_q = encode_question(&Question { version: 4, nonce: [1; 8] });
    let good_a = encode_answer(&Answer { nonce: [1; 8], info: info(Some("Night Run")) }).unwrap();
    for _ in 0..60_000 {
        for base in [&good_q, &good_a] {
            let mut d = base.clone();
            match rng.next() % 4 {
                0 => {
                    let n = (rng.next() % 130) as usize;
                    d = rng.bytes(n)
                }
                1 => d.truncate((rng.next() as usize) % (d.len() + 1)),
                _ => {
                    for _ in 0..(1 + rng.next() % 3) {
                        let i = (rng.next() as usize) % d.len();
                        d[i] = rng.next() as u8;
                    }
                }
            }
            if let Ok(q) = decode_question(&d) {
                // A question that decodes is the question's own encoding, padded to the length it came in.
                let mut e = encode_question(&q);
                e.resize(d.len(), 0);
                assert_eq!(e, d);
            }
            if let Ok(a) = decode_answer(&d) {
                assert_eq!(encode_answer(&a).expect("a decoded answer encodes"), d);
            }
        }
    }
}

#[test]
fn a_name_that_is_not_native_text_is_neither_said_nor_taken() {
    for bad in ["", " lead", "trail ", "tab\there", "new\nline", "\u{a0}", "\u{ad}", "caf\u{20ac}", "\u{202e}rtl", &"x".repeat(25), "emoji \u{1f697}", "a^b"] {
        let a = Answer { nonce: [0; 8], info: info(Some(bad)) };
        assert_eq!(encode_answer(&a), None, "{bad:?} was said");
        // And a received answer that carries it is refused.
        let mut b = encode_answer(&Answer { nonce: [0; 8], info: info(Some("Okay")) }).unwrap();
        b.truncate(b.len() - 4);
        b.extend_from_slice(bad.as_bytes());
        let n = bad.len();
        let at = b.len() - n - 1;
        if n <= 255 && at < b.len() {
            b[22] = n as u8;
        }
        // (An empty name on the wire is "no name", which is fine.)
        assert!(bad.is_empty() || decode_answer(&b).is_err(), "{bad:?} was taken");
    }
    assert!(ServerInfo::name_ok(&longest_name()));
}

#[test]
fn more_players_than_the_maximum_is_not_an_answer() {
    let a = Answer { nonce: [0; 8], info: ServerInfo { players: 9, max_players: 8, ..info(None) } };
    assert_eq!(encode_answer(&a), None);
    let mut b = encode_answer(&Answer { nonce: [0; 8], info: ServerInfo { players: 8, max_players: 8, ..info(None) } }).unwrap();
    b[18] = 9;
    assert_eq!(decode_answer(&b), Err(QueryError::Counts));
}

#[test]
fn the_question_is_not_quic_not_punch_not_relay() {
    let q = encode_question(&Question { version: 4, nonce: [0; 8] });
    // QUIC sets the fixed bit (0x40) in every packet; the hole punch uses 0x20..=0x2F; the relay's types are below 0x20.
    for b in [QUERY_BYTE, REPLY_BYTE] {
        assert!(b < 0x40 && b > 0x2F);
        assert!(is_query_byte(b));
    }
    assert!(q[0] < 0x40);
    for b in [0x00u8, 0x10, 0x20, 0x2f, 0x32, 0x40, 0xc0, 0xff] {
        assert!(!is_query_byte(b));
    }
}

#[test]
fn compatibility_says_which_side_is_older_in_the_version_words() {
    let same = info(None);
    assert_eq!(same.compat(), Compat::Compatible { features: features::THIS_BUILD & same.features });
    assert_eq!(same.version_words(), None);
    let older = ServerInfo { version: PROTOCOL_VERSION - 1, ..info(None) };
    assert_eq!(older.compat(), Compat::ServerOlder { theirs: PROTOCOL_VERSION - 1 });
    assert!(older.version_words().unwrap().contains("older than this game"));
    let newer = ServerInfo { version: PROTOCOL_VERSION + 1, ..info(None) };
    assert_eq!(newer.compat(), Compat::GameOlder { theirs: PROTOCOL_VERSION + 1 });
    assert!(newer.version_words().unwrap().contains("This game is older"));
    // A bit this build does not know is never in the shared set.
    let odd = ServerInfo { features: u32::MAX, ..info(None) };
    assert_eq!(odd.compat(), Compat::Compatible { features: features::THIS_BUILD & features::DEFINED });
}

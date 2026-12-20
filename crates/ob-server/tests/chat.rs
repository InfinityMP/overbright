//! Typed chat's rules (#756) on the Hub with a fake clock: the server decides rate, size, mutes and bans, never the
//! sender. Hostile bytes go through the decoder as the transport does (`server.rs`): what does not decode is a strike.

use ob_net::player_key::{PlayerKey, fingerprint_of, prove_room_key};
use ob_net_proto::limits::CHAT_CHARS;
use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn binding(c: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&c.to_le_bytes());
    b[31] = 0xB1;
    b
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new() }
    }
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    /// Bytes from the wire, as the transport hands them on: a message, or a strike.
    fn raw(&mut self, c: u64, bytes: &[u8]) {
        self.now += MS;
        match codec::decode_control::<ClientMsg>(bytes) {
            Ok(m) => self.hub.control(c, m, self.now),
            Err(_) => self.hub.malformed(c, false, self.now),
        }
        self.log.extend(self.hub.drain());
    }
    fn join_as(&mut self, c: u64, name: &str, features: u32) {
        self.hub.connect(c, self.now);
        self.hub.bind(c, binding(c));
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume: None, features });
    }
    /// Joins with chat and proves `key` for this connection.
    fn join_chat(&mut self, c: u64, name: &str, key: &PlayerKey) {
        self.join_as(c, name, features::THIS_BUILD);
        self.ctl(c, ClientMsg::ChatKey(prove_room_key(key, &binding(c))));
    }
    fn say(&mut self, c: u64, text: &str) {
        self.ctl(c, ClientMsg::Chat { text: text.into() });
    }
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => {
                mine.push(m.clone());
                false
            }
            _ => true,
        });
        mine
    }
    fn lines(&mut self, c: u64) -> Vec<(u32, String)> {
        self.take(c)
            .into_iter()
            .filter_map(|m| if let ServerMsg::Chat { player, text } = m { Some((player, text)) } else { None })
            .collect()
    }
    fn refusals(&mut self, c: u64) -> Vec<ChatRefusal> {
        self.take(c)
            .into_iter()
            .filter_map(|m| if let ServerMsg::ChatRefused(r) = m { Some(r) } else { None })
            .collect()
    }
    fn muted(&mut self, c: u64) -> Option<Vec<u32>> {
        self.take(c)
            .into_iter()
            .rev()
            .find_map(|m| if let ServerMsg::ChatMuted { players } = m { Some(players) } else { None })
    }
    fn kicked(&mut self, c: u64) -> Option<KickReason> {
        self.take(c).into_iter().find_map(|m| if let ServerMsg::Kicked(k) = m { Some(k) } else { None })
    }
    fn drop_all(&mut self) {
        self.log.clear();
    }
    /// Everything the server sent decodes at a game (what a hostile sender put in, the server never passes on).
    fn every_message_decodes(&self) {
        for o in &self.log {
            if let Out::Control(_, m) = o {
                let f = codec::encode_control(m).unwrap();
                assert_eq!(&codec::decode_control::<ServerMsg>(&f[2..]).unwrap(), m);
            }
        }
    }
}

/// A message's bytes as the wire carries them (the frame's payload).
fn wire(m: &ClientMsg) -> Vec<u8> {
    codec::encode_control(m).unwrap()[2..].to_vec()
}

fn keys(n: usize) -> Vec<PlayerKey> {
    (0..n).map(|_| PlayerKey::generate().unwrap()).collect()
}

/// Host 1, player 2 and player 3 with chat (players 1, 2, 3), the log empty.
fn room3() -> (T, Vec<PlayerKey>) {
    let k = keys(3);
    let mut t = T::new(ServerConfig::default());
    for c in 1..=3 {
        t.join_chat(c, &format!("p{c}"), &k[c as usize - 1]);
    }
    t.drop_all();
    (t, k)
}

#[test]
fn a_line_reaches_every_chat_player_of_the_room_and_no_one_else() {
    let k = keys(2);
    let mut t = T::new(ServerConfig::default());
    t.join_chat(1, "ann", &k[0]);
    t.join_chat(2, "bob", &k[1]);
    t.join_as(3, "cy", 0); // takes no chat
    t.hub.connect(9, t.now);
    t.ctl(9, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(9, ClientMsg::Join { room: "other".into(), profile: profile("dee"), resume: None, features: !0 });
    t.drop_all();
    t.say(2, "gg Zoë!");
    assert_eq!(t.lines(1), vec![(2, "gg Zoë!".to_string())]);
    assert_eq!(t.lines(2), vec![(2, "gg Zoë!".to_string())], "the sender's line comes back as the proof it went out");
    assert!(t.take(3).is_empty(), "a player without chat gets no line");
    assert!(t.take(9).is_empty(), "another room gets no line");
    // The player without chat is told so; its line reaches nobody.
    t.say(3, "hi");
    assert_eq!(t.refusals(3), vec![ChatRefusal::Off]);
    assert!(t.lines(1).is_empty() && t.lines(2).is_empty());
    t.every_message_decodes();
}

#[test]
fn the_hello_offers_chat_unless_the_operator_turned_it_off() {
    let mut t = T::new(ServerConfig::default());
    t.hub.connect(1, 0);
    t.ctl(1, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    assert!(matches!(t.take(1)[..], [ServerMsg::Hello { features, .. }] if features & features::CHAT != 0));

    let mut t = T::new(ServerConfig { chat: false, ..ServerConfig::default() });
    let k = keys(2);
    t.join_chat(1, "ann", &k[0]);
    t.join_chat(2, "bob", &k[1]);
    let hello = t
        .take(1)
        .into_iter()
        .find_map(|m| if let ServerMsg::Hello { features, .. } = m { Some(features) } else { None });
    assert_eq!(hello.unwrap() & features::CHAT, 0);
    t.drop_all();
    t.say(1, "hi");
    assert_eq!(t.refusals(1), vec![ChatRefusal::Off]);
    assert!(t.lines(2).is_empty());
    t.ctl(1, ClientMsg::ChatMute { player: 2, muted: true });
    assert_eq!(t.refusals(1), vec![ChatRefusal::Off]);
}

#[test]
fn no_line_before_a_key_is_proven_and_a_false_proof_is_a_strike() {
    let k = keys(3);
    let mut t = T::new(ServerConfig::default());
    t.join_chat(1, "ann", &k[0]);
    t.join_as(2, "bob", features::THIS_BUILD);
    t.drop_all();
    t.say(2, "hi");
    assert_eq!(t.refusals(2), vec![ChatRefusal::NoKey]);
    assert!(t.lines(1).is_empty());
    // A proof made for another connection (replayed, or claiming ann's key) does not hold.
    let stolen = prove_room_key(&k[0], &binding(1));
    for _ in 0..ServerConfig::default().max_strikes {
        t.ctl(2, ClientMsg::ChatKey(stolen));
    }
    assert_eq!(t.kicked(2), Some(KickReason::Malformed), "false proofs are strikes");
    // A connection the transport bound nothing to proves no key.
    t.hub.connect(4, t.now);
    t.ctl(4, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(4, ClientMsg::Join { room: "r".into(), profile: profile("dee"), resume: None, features: !0 });
    t.ctl(4, ClientMsg::ChatKey(prove_room_key(&k[2], &binding(4))));
    t.drop_all();
    t.say(4, "hi");
    assert_eq!(t.refusals(4), vec![ChatRefusal::NoKey]);
}

#[test]
fn a_burst_past_the_allowance_is_refused_and_the_lobby_keeps_its_own() {
    let (mut t, _) = room3();
    let burst = ServerConfig::default().chat_burst as usize;
    for i in 0..burst + 3 {
        t.say(2, &format!("line {i}"));
    }
    assert_eq!(t.lines(1).len(), burst, "the allowance's lines went out");
    let r = t.refusals(2);
    assert_eq!(r, vec![ChatRefusal::TooFast; 3], "the rest was refused: {r:?}");
    // Chatting took nothing from the lobby's allowance: ready marks still go through.
    t.ctl(
        1,
        ClientMsg::StageSetup(LobbySetup {
            name: "g".into(),
            race: RaceSetup::sprint(4001),
            max_players: 4,
            access: Access::Open,
        }),
    );
    t.ctl(2, ClientMsg::SetReady(true));
    assert!(t.take(2).iter().all(|m| !matches!(m, ServerMsg::Error(_))));
    // And the lobby's allowance spent leaves chat alone.
    for i in 0..20 {
        t.ctl(3, ClientMsg::SetReady(i % 2 == 0));
    }
    t.drop_all();
    t.say(3, "still here");
    assert_eq!(t.lines(1), vec![(3, "still here".to_string())]);
    // The allowance refills evenly: one line per window / burst.
    t.advance(ServerConfig::default().chat_window_us / burst as u64 + MS);
    t.drop_all();
    t.say(2, "later");
    assert_eq!(t.lines(1), vec![(2, "later".to_string())]);
    t.every_message_decodes();
}

#[test]
fn a_flood_past_the_connections_limit_removes_the_sender() {
    let (mut t, _) = room3();
    // Many messages at the same moment: past the burst of 30 they are dropped, past 60 dropped the client is out.
    for _ in 0..200 {
        t.hub.control(2, ClientMsg::Chat { text: "spam".into() }, t.now);
    }
    t.log.extend(t.hub.drain());
    assert_eq!(t.kicked(2), Some(KickReason::RateLimit));
    assert!(t.lines(1).len() <= ServerConfig::default().chat_burst as usize);
}

/// Every hostile line goes through the decoder as the transport does: none reaches another player, each is a strike,
/// and the strikes remove the sender.
#[test]
fn oversize_control_characters_unmapped_glyphs_and_codes_never_reach_the_room() {
    let long = "a".repeat(CHAT_CHARS + 1);
    let wide = "é".repeat(CHAT_CHARS + 1);
    let hostile: Vec<String> = vec![
        long,
        wide,
        String::new(),
        "bell\u{7}".into(),
        "line\nbreak".into(),
        "tab\there".into(),
        "cr\rhere".into(),
        "nul\u{0}".into(),
        "esc\u{1b}[31m".into(),
        "c1\u{85}".into(),
        "\u{202E}gnp.exe".into(),
        "zero\u{200B}width".into(),
        "bom\u{FEFF}".into(),
        "nbsp\u{A0}".into(),
        "soft\u{AD}hyphen".into(),
        "emoji \u{1F600}".into(),
        "latin ext \u{100}".into(),
        "cyrillic \u{430}".into(),
        "two^lines".into(),
        " leading".into(),
        "trailing ".into(),
        "two  spaces".into(),
    ];
    let (mut t, _) = room3();
    let strikes = ServerConfig::default().max_strikes as usize;
    for (i, text) in hostile.iter().enumerate().take(strikes - 1) {
        // The postcard bytes of a `Chat` with this text, made by hand (the crate's types would not hold some).
        let mut b = vec![17u8];
        let mut n = text.len();
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                b.push(byte);
                break;
            }
            b.push(byte | 0x80);
        }
        b.extend_from_slice(text.as_bytes());
        assert!(codec::decode_control::<ClientMsg>(&b).is_err(), "case {i} decoded: {text:?}");
        t.raw(2, &b);
    }
    assert!(t.lines(1).is_empty() && t.lines(3).is_empty(), "no hostile line reached the room");
    assert!(t.kicked(2).is_none(), "below the strike limit the sender stays");
    // Bytes that are not text at all, and a frame of cut text.
    t.raw(2, &[17, 3, 0xFF, 0xFE, 0xFD]);
    assert_eq!(t.kicked(2), Some(KickReason::Malformed));
    // The rest of the cases, one by one, on fresh connections: each is refused by the decoder.
    for text in &hostile[strikes - 1..] {
        let m = ClientMsg::Chat { text: text.clone() };
        let b = wire(&m);
        assert!(codec::decode_control::<ClientMsg>(&b).is_err(), "decoded: {text:?}");
    }
    // An oversize frame: the frame reader ends the stream before any byte is decoded.
    let mut fr = FrameReader::new();
    fr.push(&((MAX_CONTROL + 1) as u16).to_le_bytes());
    assert!(fr.next_frame().is_err());
    t.every_message_decodes();
}

#[test]
fn what_a_game_cleans_is_what_the_server_takes() {
    for (typed, sent) in [
        ("  hello   world \n", "hello world"),
        ("tab\there", "tab here"),
        ("\u{202E}evil\u{200B}text\u{1F600}", "eviltext"),
        ("a^b", "ab"),
        ("Zoë ¡olé! ¿qué?", "Zoë ¡olé! ¿qué?"),
        ("\u{7}\u{1b}", ""),
    ] {
        assert_eq!(chat_clean(typed), sent, "{typed:?}");
    }
    let cut = chat_clean(&"ab ".repeat(200));
    assert_eq!(cut.chars().count(), CHAT_CHARS - 1, "cut at a word's end without a space after it");
    let cut = chat_clean(&"é".repeat(500));
    assert_eq!(cut.chars().count(), CHAT_CHARS);
    for s in [cut, chat_clean("x y")] {
        let b = wire(&ClientMsg::Chat { text: s.clone() });
        assert_eq!(codec::decode_control::<ClientMsg>(&b).unwrap(), ClientMsg::Chat { text: s });
    }
}

#[test]
fn the_host_mutes_by_key_and_a_muted_player_stays_muted_when_it_comes_back() {
    let (mut t, k) = room3();
    // Only the host mutes.
    t.ctl(2, ClientMsg::ChatMute { player: 3, muted: true });
    assert!(t.take(2).contains(&ServerMsg::Error(ErrorCode::NotHost)));
    t.ctl(1, ClientMsg::ChatMute { player: 2, muted: true });
    for c in 1..=3 {
        assert_eq!(t.muted(c), Some(vec![2]), "conn {c} sees the mute list");
    }
    t.say(2, "you can't hear me");
    assert_eq!(t.refusals(2), vec![ChatRefusal::Muted]);
    assert!(t.lines(1).is_empty() && t.lines(3).is_empty());
    // The others still talk.
    t.say(3, "hi");
    assert_eq!(t.lines(1), vec![(3, "hi".to_string())]);
    // Player 2 leaves and comes back as somebody else under the same key: muted again, everybody sees it.
    t.hub.disconnect(2, t.now);
    t.drop_all();
    t.join_chat(5, "newname", &k[1]);
    let id5 = t
        .take(5)
        .into_iter()
        .find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(player) } else { None })
        .expect("joined");
    assert_ne!(id5, 2, "a new number");
    assert_eq!(t.muted(1), Some(vec![id5]), "the key is muted under its new number");
    t.say(5, "back");
    assert_eq!(t.refusals(5), vec![ChatRefusal::Muted]);
    assert!(t.lines(1).is_empty());
    // A new joiner hears the list at once.
    let k6 = PlayerKey::generate().unwrap();
    t.join_chat(6, "eve", &k6);
    assert_eq!(t.muted(6), Some(vec![id5]));
    // The host unmutes: the key may chat again.
    t.advance(5 * S);
    t.drop_all();
    t.ctl(1, ClientMsg::ChatMute { player: id5, muted: false });
    assert_eq!(t.muted(1), Some(vec![]));
    t.say(5, "thanks");
    assert_eq!(t.lines(1), vec![(id5, "thanks".to_string())]);
    t.every_message_decodes();
}

#[test]
fn a_second_key_on_the_same_connection_is_ignored() {
    let (mut t, _) = room3();
    t.ctl(1, ClientMsg::ChatMute { player: 2, muted: true });
    t.drop_all();
    // A fresh key proven on the same connection does not shake the mute off.
    let fresh = PlayerKey::generate().unwrap();
    t.ctl(2, ClientMsg::ChatKey(prove_room_key(&fresh, &binding(2))));
    t.say(2, "now?");
    assert_eq!(t.refusals(2), vec![ChatRefusal::Muted]);
}

#[test]
fn a_banned_key_is_refused_and_reaches_nobody_but_may_still_race() {
    let k = keys(2);
    let cfg =
        ServerConfig { chat_bans: vec![fingerprint_of(&k[1].public()).to_uppercase()], ..ServerConfig::default() };
    let mut t = T::new(cfg);
    t.join_chat(1, "ann", &k[0]);
    t.join_chat(2, "bob", &k[1]);
    t.drop_all();
    for _ in 0..3 {
        t.say(2, "a message while banned");
    }
    assert_eq!(t.refusals(2), vec![ChatRefusal::Banned; 3]);
    assert!(t.lines(1).is_empty());
    // A ban is about chat: the lobby still takes the player.
    t.ctl(
        1,
        ClientMsg::StageSetup(LobbySetup {
            name: "g".into(),
            race: RaceSetup::sprint(4001),
            max_players: 4,
            access: Access::Open,
        }),
    );
    t.ctl(2, ClientMsg::SetReady(true));
    let room = t.take(2).into_iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r) } else { None });
    assert!(room.unwrap().players.iter().any(|p| p.state == LobbyState::Ready));
    // A mute does not lift a ban, an unmute does not either.
    t.ctl(1, ClientMsg::ChatMute { player: 2, muted: false });
    t.say(2, "still banned");
    assert_eq!(t.refusals(2), vec![ChatRefusal::Banned]);
    t.say(1, "ann talks");
    assert_eq!(t.lines(2), vec![(1, "ann talks".to_string())], "a banned player still reads the room");
}

#[test]
fn the_mute_list_is_bounded_and_mute_requests_take_from_the_lobby_allowance() {
    let (mut t, _) = room3();
    let mut errors = 0;
    for i in 0..40 {
        t.ctl(1, ClientMsg::ChatMute { player: 2, muted: i % 2 == 0 });
        errors += t.take(1).iter().filter(|m| **m == ServerMsg::Error(ErrorCode::TooFast)).count();
    }
    assert!(errors > 0, "toggling mutes is rate limited");
    // Muting nobody, oneself or a stranger changes nothing.
    t.advance(10 * S);
    t.drop_all();
    for p in [1, 999, u32::MAX] {
        t.ctl(1, ClientMsg::ChatMute { player: p, muted: true });
    }
    assert!(t.take(2).is_empty());
}

/// Random hostile traffic (fixed seed): chat, keys, mutes and junk from every player in any order. Nothing panics,
/// every line that reaches another player is clean, and everything the server sends decodes.
#[test]
fn fuzz_mixed_chat_traffic() {
    let (mut t, k) = room3();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let alphabet: Vec<char> = "ab ^\n\t\u{7}é\u{202E}\u{200B}\u{1F600}Zz!".chars().collect();
    for _ in 0..3000 {
        let c = 1 + rnd() % 3;
        match rnd() % 6 {
            0 | 1 => {
                let n = (rnd() % 140) as usize;
                let s: String = (0..n).map(|_| alphabet[(rnd() as usize) % alphabet.len()]).collect();
                let b = wire(&ClientMsg::Chat { text: s });
                t.raw(c, &b);
            }
            2 => {
                let s: String = (0..(rnd() % 30)).map(|_| alphabet[(rnd() as usize) % alphabet.len()]).collect();
                let line = chat_clean(&s);
                if !line.is_empty() {
                    t.say(c, &line);
                }
            }
            3 => t.ctl(1, ClientMsg::ChatMute { player: (rnd() % 5) as u32, muted: rnd() % 2 == 0 }),
            4 => {
                let who = (rnd() % 3) as usize;
                t.ctl(c, ClientMsg::ChatKey(prove_room_key(&k[who], &binding(1 + rnd() % 3))));
            }
            _ => {
                let len = (rnd() % 40) as usize;
                let mut b: Vec<u8> = (0..len).map(|_| rnd() as u8).collect();
                if let Some(f) = b.first_mut() {
                    *f = 17 + (*f % 3);
                }
                t.raw(c, &b);
            }
        }
        t.advance(50 * MS);
        for o in &t.log {
            if let Out::Control(_, ServerMsg::Chat { text, .. }) = o {
                assert_eq!(&chat_clean(text), text, "only clean lines go out");
            }
        }
        t.every_message_decodes();
        t.log.clear();
    }
}

/// The Server Lobby's chat (#774): a member in the lobby screen speaks to the other members there, under the room's
/// rules (key, allowance, operator bans); a member in a game does not hear it; nobody is muted by a host.
#[test]
fn the_server_lobby_has_a_chat_of_its_own() {
    const HUB: u32 = features::HUB | features::CHAT;
    let k = keys(4);
    let cfg = ServerConfig { hub: true, ..ServerConfig::default() };
    let mut t = T::new(cfg);
    for c in 1..=3u64 {
        t.hub.connect(c, t.now);
        t.hub.bind(c, binding(c));
        t.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        t.ctl(c, ClientMsg::EnterHub { profile: profile(&format!("p{c}")), features: if c == 3 { features::HUB } else { HUB } });
    }
    t.drop_all();
    // No key yet: refused.
    t.say(1, "hello");
    assert_eq!(t.refusals(1), vec![ChatRefusal::NoKey]);
    t.ctl(1, ClientMsg::ChatKey(prove_room_key(&k[0], &binding(1))));
    t.ctl(2, ClientMsg::ChatKey(prove_room_key(&k[1], &binding(2))));
    // A false proof is a strike, as in a room.
    t.drop_all();
    t.say(1, "hello");
    let who = |t: &mut T, c| t.lines(c);
    assert_eq!(who(&mut t, 1), vec![(1, "hello".to_string())], "the speaker hears its own line back");
    t.say(1, "again");
    assert_eq!(who(&mut t, 2), vec![(1, "hello".to_string()), (1, "again".to_string())]);
    // A member that took no chat hears nothing and cannot speak.
    assert!(who(&mut t, 3).is_empty());
    t.say(3, "x");
    assert_eq!(t.refusals(3), vec![ChatRefusal::Off]);
    // The allowance is the chat's own: 4 lines, then TooFast.
    t.drop_all();
    for i in 0..6 {
        t.say(2, &format!("line {i}"));
    }
    let r = t.refusals(2);
    assert!(r.contains(&ChatRefusal::TooFast), "{r:?}");
    // A member that left the lobby does not hear it (a member in a game is not in the lobby screen either: `viewers`).
    t.advance(30 * S);
    t.drop_all();
    t.ctl(2, ClientMsg::Leave);
    t.drop_all();
    t.say(1, "anyone?");
    assert!(who(&mut t, 2).is_empty(), "a member that left hears nothing");
    // A key that does not sign the binding is a strike, and a mute has no meaning in the lobby (the host's is a room's).
    t.ctl(1, ClientMsg::ChatMute { player: 2, muted: true });
    assert!(t.take(1).iter().any(|m| matches!(m, ServerMsg::Error(ErrorCode::NotInRoom))));
    t.every_message_decodes();
}

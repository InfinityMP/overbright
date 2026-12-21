//! Chat extras (#761) on the Hub with a fake clock: typed chat in the shared world, and the report-to-operator hook's
//! abuse cases (flooding, spoofed reports, report spam, long and non-Latin-1 lines). A report holds the reported key
//! and its own last lines only, and nothing is kept or queued unless the operator turned reports on and a player
//! pressed Report.

use ob_net::player_key::{PlayerKey, prove_room_key};
use ob_net_proto::limits::CHAT_CHARS;
use ob_net_proto::*;
use ob_server::report::{ReportConfig, ReportOutcome, ReportedLine, KEEP_US, REPORTER_BURST, SERVER_PER_MINUTE};
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn binding(c: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&c.to_le_bytes());
    b[31] = 0xC4;
    b
}

fn reports_on() -> ReportConfig {
    ReportConfig { log: Some("/nonexistent/never-written".into()), url: None, lines: 3 }
}

fn world_cfg(reports: ReportConfig) -> ServerConfig {
    ServerConfig { world: true, world_capacity: 300, max_players: 4096, reports, ..ServerConfig::default() }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
    keys: Vec<PlayerKey>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new(), keys: Vec::new() }
    }
    fn key(&mut self, c: u64) -> &PlayerKey {
        while self.keys.len() < c as usize {
            self.keys.push(PlayerKey::generate().unwrap());
        }
        &self.keys[c as usize - 1]
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.log.extend(self.hub.drain());
    }
    fn hello(&mut self, c: u64) {
        self.hub.connect(c, self.now);
        self.hub.bind(c, binding(c));
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    }
    /// Enters the world with chat (or not) and proves its key.
    fn enter(&mut self, c: u64, name: &str, chat: bool) {
        self.hello(c);
        let f = features::WORLD | if chat { features::CHAT } else { 0 };
        self.ctl(c, ClientMsg::JoinWorld { profile: profile(name), resume: None, instance: None, features: f });
        let proof = prove_room_key(self.key(c), &binding(c));
        self.ctl(c, ClientMsg::ChatKey(proof));
    }
    /// Joins room `room` with chat and proves its key.
    fn join_room(&mut self, c: u64, room: &str, name: &str) {
        self.hello(c);
        self.ctl(c, ClientMsg::Join { room: room.into(), profile: profile(name), resume: None, features: features::THIS_BUILD });
        let proof = prove_room_key(self.key(c), &binding(c));
        self.ctl(c, ClientMsg::ChatKey(proof));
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
    fn pid(&self, c: u64) -> u32 {
        self.log
            .iter()
            .find_map(|o| match o {
                Out::Control(to, ServerMsg::Joined { player, .. }) if *to == c => Some(*player),
                _ => None,
            })
            .expect("joined")
    }
    fn report(&mut self, c: u64, target: u32) -> ReportOutcome {
        self.now += MS;
        self.hub.report_chat(c, target, self.now)
    }
}

/// Typed chat in the shared world reaches every player of the instance that took chat, the sender too; a player that
/// took none hears nothing and is told chat is off; no line before a key; the world has no mutes.
#[test]
fn world_chat_reaches_the_instance() {
    let mut t = T::new(world_cfg(ReportConfig::default()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    t.enter(3, "Cy", false);
    let (ann, bo) = (t.pid(1), t.pid(2));
    t.say(1, "hello world");
    assert_eq!(t.lines(1), [(ann, "hello world".to_string())]);
    assert_eq!(t.lines(2), [(ann, "hello world".to_string())]);
    assert!(t.lines(3).is_empty(), "no chat taken, nothing heard");
    t.say(3, "hi");
    assert_eq!(t.refusals(3), [ChatRefusal::Off]);
    // No key proven yet: refused.
    t.hello(4);
    t.ctl(4, ClientMsg::JoinWorld { profile: profile("Di"), resume: None, instance: None, features: features::WORLD | features::CHAT });
    t.say(4, "early");
    assert_eq!(t.refusals(4), [ChatRefusal::NoKey]);
    assert!(t.lines(1).is_empty());
    // Mutes are a room host's: none in the world.
    t.ctl(1, ClientMsg::ChatMute { player: bo, muted: true });
    assert_eq!(t.take(1), [ServerMsg::Error(ErrorCode::InWorld)]);
    // Without chat on the server, nobody in the world takes it.
    let mut off = T::new(ServerConfig { chat: false, ..world_cfg(ReportConfig::default()) });
    off.enter(1, "Ann", true);
    off.say(1, "x");
    assert_eq!(off.refusals(1), [ChatRefusal::Off]);
}

/// An operator's chat ban holds in the world as in a room.
#[test]
fn a_chat_banned_key_is_refused_in_the_world() {
    let k = PlayerKey::generate().unwrap();
    let fp = ob_net::player_key::fingerprint_of(&k.public());
    let mut t = T::new(ServerConfig { chat_bans: vec![fp], ..world_cfg(ReportConfig::default()) });
    t.keys.push(k);
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    t.say(1, "spam");
    assert_eq!(t.refusals(1), [ChatRefusal::Banned]);
    assert!(t.lines(2).is_empty());
}

/// Flooding: one player past its own allowance is refused, and a crowd that each stays inside its own allowance is
/// held by the instance's, so a busy instance never relays more than the operator's rate.
#[test]
fn flooding_is_held_by_the_player_and_by_the_instance() {
    let mut t = T::new(world_cfg(ReportConfig::default()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    for i in 0..10 {
        t.say(1, &format!("flood {i}"));
    }
    assert_eq!(t.lines(2).len(), 4, "the chat allowance: 4 lines");
    assert_eq!(t.refusals(1).iter().filter(|r| **r == ChatRefusal::TooFast).count(), 6);
    // A crowd of 30 players, one line each within a second: the instance relays its burst (4 s of 2 lines) only.
    let mut t = T::new(world_cfg(ReportConfig::default()));
    for c in 1..=30 {
        t.enter(c, &format!("p{c}"), true);
    }
    t.log.clear();
    for c in 1..=30 {
        t.say(c, "hello");
    }
    let heard = t.lines(1).len();
    assert_eq!(heard, 8, "the instance's burst");
    let refused: usize = (1..=30).map(|c| t.refusals(c).len()).sum();
    assert_eq!(refused, 22);
    // It fills again at the operator's rate.
    t.advance(10 * S);
    t.say(5, "again");
    assert_eq!(t.lines(1).len(), 1);
}

/// Long and non-Latin-1 lines never decode (a strike), so they reach nobody and are never kept for a report.
#[test]
fn long_and_unicode_lines_never_reach_the_world_or_a_report() {
    let mut t = T::new(world_cfg(reports_on()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    for text in ["a".repeat(CHAT_CHARS + 1), "é".repeat(CHAT_CHARS + 1), "emoji \u{1F600}".into(), "rtl \u{202E}x".into(), "zw\u{200B}j".into(), "cyr \u{430}".into()] {
        let b = codec::encode_control(&ClientMsg::Chat { text: text.clone() }).unwrap();
        assert!(codec::decode_control::<ClientMsg>(&b[2..]).is_err(), "decoded: {text:?}");
    }
    // The longest clean line is relayed and kept whole.
    let longest = "w".repeat(CHAT_CHARS);
    t.say(1, &longest);
    assert_eq!(t.lines(2).len(), 1);
    let ann = t.pid(1);
    assert_eq!(t.report(2, ann), ReportOutcome::Queued);
    assert_eq!(t.hub.take_reports()[0].lines[0].text, longest);
}

/// Off by default: no line is kept, a Report does nothing and nothing is queued.
#[test]
fn with_reports_off_nothing_is_kept_or_queued() {
    let mut t = T::new(world_cfg(ReportConfig::default()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    for i in 0..3 {
        t.say(1, &format!("line {i}"));
    }
    let k = t.key(1).public();
    assert_eq!(t.hub.report_kept_lines(&k), 0, "nothing of a line is kept");
    assert_eq!(t.report(2, t.pid(1)), ReportOutcome::Off);
    assert!(t.hub.take_reports().is_empty());
}

/// With reports on, lines are kept but nothing is queued until a player presses Report; then the report holds the
/// reported key and its own last lines, never the reporter's or a third player's, never a name.
#[test]
fn a_report_holds_the_key_and_its_last_lines_only() {
    let mut t = T::new(world_cfg(reports_on()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    t.enter(3, "Cy", true);
    let ann = t.pid(1);
    for (c, text) in [(1, "one"), (3, "third player"), (1, "two"), (2, "reporter"), (1, "three"), (1, "four")] {
        t.say(c, text);
        t.advance(2 * S);
        assert!(t.hub.take_reports().is_empty(), "nothing goes out while players only chat");
    }
    // Past the allowance: only the lines the server relayed are kept, never a refused one.
    for i in 0..8 {
        t.say(1, &format!("burst {i}"));
    }
    assert!(t.refusals(1).contains(&ChatRefusal::TooFast));
    let heard: Vec<String> = t.lines(3).into_iter().filter(|(p, _)| *p == ann).map(|(_, s)| s).collect();
    t.advance(3 * S);
    assert_eq!(t.report(2, ann), ReportOutcome::Queued);
    let r = t.hub.take_reports();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].key, t.key(1).public());
    let texts: Vec<String> = r[0].lines.iter().map(|l| l.text.clone()).collect();
    assert_eq!(texts, heard[heard.len() - 3..], "the operator's last 3 lines of Ann as relayed, nobody else's");
    assert!(r[0].lines.iter().all(|l: &ReportedLine| l.secs_before < 20));
    let json = r[0].json(0);
    for other in ["third player", "reporter", "Ann", "Bo", "Cy"] {
        assert!(!json.contains(other), "{other} in {json}");
    }
}

/// Spoofed reports: a report names a player number only, so the words are always the server's own copy. Reporting
/// oneself, a player elsewhere or a player who said nothing queues nothing; a connection without a proven key cannot
/// report.
#[test]
fn spoofed_and_pointless_reports_queue_nothing() {
    let mut t = T::new(world_cfg(reports_on()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    t.join_room(3, "room", "Cy");
    let (ann, bo, cy) = (t.pid(1), t.pid(2), t.pid(3));
    t.say(1, "hi");
    t.say(3, "in a room");
    assert_eq!(t.report(1, ann), ReportOutcome::Itself);
    assert_eq!(t.report(2, cy), ReportOutcome::NotHere, "a player in another room");
    assert_eq!(t.report(3, ann), ReportOutcome::NotHere, "and the other way round");
    assert_eq!(t.report(1, bo), ReportOutcome::NothingSaid);
    assert_eq!(t.report(2, 9999), ReportOutcome::NotHere, "no such player");
    // No key: a world player that never proved one.
    t.hello(4);
    t.ctl(4, ClientMsg::JoinWorld { profile: profile("Di"), resume: None, instance: None, features: features::WORLD | features::CHAT });
    assert_eq!(t.report(4, ann), ReportOutcome::NoKey);
    // A connection in no room at all.
    t.hello(5);
    assert_eq!(t.report(5, ann), ReportOutcome::NoKey);
    assert!(t.hub.take_reports().is_empty());
    // The same key under a second connection is still "itself".
    let mut u = T::new(world_cfg(reports_on()));
    u.enter(1, "Ann", true);
    let proof = prove_room_key(u.key(1), &binding(2));
    u.hello(2);
    u.ctl(2, ClientMsg::JoinWorld { profile: profile("Ann2"), resume: None, instance: None, features: features::WORLD | features::CHAT });
    u.ctl(2, ClientMsg::ChatKey(proof));
    u.say(1, "x");
    assert_eq!(u.report(2, u.pid(1)), ReportOutcome::Itself);
}

/// Report spam: one reporter reports a key once, and at most a few keys per window; the whole server writes at most
/// its allowance a minute however many reporters there are.
#[test]
fn report_spam_is_held_per_reporter_and_per_server() {
    let mut t = T::new(world_cfg(reports_on()));
    let n = 40u64;
    for c in 1..=n {
        t.enter(c, &format!("p{c}"), true);
        t.say(c, "words");
    }
    let pids: Vec<u32> = (1..=n).map(|c| t.pid(c)).collect();
    assert_eq!(t.report(1, pids[1]), ReportOutcome::Queued);
    assert_eq!(t.report(1, pids[1]), ReportOutcome::Repeated, "the same key twice");
    let burst = REPORTER_BURST as usize;
    for i in 2..=burst {
        assert_eq!(t.report(1, pids[i]), ReportOutcome::Queued);
    }
    assert_eq!(t.report(1, pids[burst + 1]), ReportOutcome::TooFast);
    // Many reporters against one key: the server's allowance.
    let mut queued = 0;
    for c in 2..=n {
        if t.report(c, pids[0]) == ReportOutcome::Queued {
            queued += 1;
        }
    }
    assert_eq!(queued + burst, SERVER_PER_MINUTE as usize);
    assert_eq!(t.hub.take_reports().len(), SERVER_PER_MINUTE as usize);
}

/// A player who said something and left is still reportable from the same place for a while; then its lines are
/// forgotten and a report finds nothing.
#[test]
fn lines_are_forgotten_after_the_keep_time() {
    let mut t = T::new(world_cfg(reports_on()));
    t.enter(1, "Ann", true);
    t.enter(2, "Bo", true);
    t.enter(3, "Cy", true);
    let ann = t.pid(1);
    t.say(1, "rude");
    t.hub.disconnect(1, t.now);
    assert_eq!(t.report(2, ann), ReportOutcome::Queued, "Ann just left: still reportable");
    t.advance(KEEP_US + S);
    let k = t.key(1).public();
    assert_eq!(t.hub.report_kept_lines(&k), 0);
    assert_eq!(t.report(3, ann), ReportOutcome::NotHere);
}

/// Room chat keeps lines for a report too (with reports on), and a room report names only the room's own lines.
#[test]
fn room_lines_are_reportable_in_the_room() {
    let mut t = T::new(ServerConfig { reports: reports_on(), ..ServerConfig::default() });
    t.join_room(1, "r", "Ann");
    t.join_room(2, "r", "Bo");
    t.say(1, "in the room");
    assert_eq!(t.report(2, t.pid(1)), ReportOutcome::Queued);
    let r = t.hub.take_reports();
    assert_eq!(r[0].lines.len(), 1);
    assert_eq!(r[0].lines[0].text, "in the room");
}

/// The Server Lobby's chat (#774) is reportable from the lobby screen: the report holds the speaker's key and its lobby
/// lines; a room player and a lobby member are not in each other's place.
#[test]
fn server_lobby_lines_are_reportable_in_the_lobby() {
    let mut t = T::new(ServerConfig { hub: true, reports: reports_on(), ..ServerConfig::default() });
    for c in 1..=3u64 {
        t.hello(c);
        t.ctl(c, ClientMsg::EnterHub { profile: profile(&format!("p{c}")), features: features::HUB | features::CHAT });
        let proof = prove_room_key(t.key(c), &binding(c));
        t.ctl(c, ClientMsg::ChatKey(proof));
    }
    t.join_room(4, "r", "Room");
    let room_player = t.pid(4);
    t.say(4, "said in a room");
    t.log.clear();
    t.say(1, "said in the lobby");
    let heard = t.lines(2);
    assert_eq!(heard.len(), 1, "{heard:?}");
    let ann = heard[0].0;
    // A lobby member cannot report a room player (not in its place), nor itself.
    assert_eq!(t.report(2, room_player), ReportOutcome::NotHere);
    let k2 = t.key(2).public();
    assert_eq!(t.hub.report_kept_lines(&k2), 0, "a member that said nothing has nothing kept");
    assert_eq!(t.report(2, ann), ReportOutcome::Queued);
    let r = t.hub.take_reports();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].key, t.key(1).public());
    assert_eq!(r[0].lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["said in the lobby"]);
    // The room player cannot report the lobby member either.
    assert_eq!(t.report(4, ann), ReportOutcome::NotHere);
    // The same report again is spam; a member that left the lobby keeps its kept lines reportable for the keep time.
    assert_eq!(t.report(2, ann), ReportOutcome::Repeated);
    t.ctl(1, ClientMsg::Leave);
    assert_eq!(t.report(3, ann), ReportOutcome::Queued);
    assert_eq!(t.hub.take_reports().len(), 1);
}

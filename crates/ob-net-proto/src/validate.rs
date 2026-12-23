//! What a decoded message must satisfy before anybody uses it.

use crate::limits::*;
use crate::*;

/// A message that can say whether its values are in range.
pub trait Validate {
    /// `Err` names the first thing wrong (a static text, no input echoed).
    fn validate(&self) -> Result<(), &'static str>;
}

pub(crate) fn text_ok(s: &str, max_chars: usize, allow_empty: bool) -> Result<(), &'static str> {
    let n = s.chars().count();
    if n > max_chars || (!allow_empty && n == 0) {
        return Err("text length");
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("control character in text");
    }
    Ok(())
}

/// Whether the native front-end fonts draw `c`. Traced from the shipped fonts (LANGUAGES/English.bin, chunk 0x30201:
/// font_arial, conduitmditc_tt14i and font_conduitmditctt38bi hold glyphs for U+0020 to U+007E and U+00A0 to U+00FF).
/// The no-break space (U+00A0, a space that looks like none) and the soft hyphen (U+00AD, drawn as nothing) are left
/// out: a name made of them could pass for another.
pub fn native_glyph(c: char) -> bool {
    matches!(c, '\u{20}'..='\u{7E}' | '\u{A1}'..='\u{FF}') && c != '\u{AD}'
}

/// Whether `c` may stand in any remote text: a [`native_glyph`] that is not `^`. The front end's string drawing
/// (0x51C110) starts a new line at `^` as at `\n`, so a remote name holding one would break the line wherever it is
/// drawn. The original's own text boxes cannot type `^` either (traced: the entry's character filter, 0x4FF310, takes
/// letters and digits, a few punctuation marks per kind and the table at 0x7FA3D0, none of them `^`), so no native
/// name holds one and the rule costs nothing.
pub fn remote_glyph(c: char) -> bool {
    native_glyph(c) && c != '^'
}

/// Remote text of the room protocol (version 4): at most `max_chars` characters, each one a [`remote_glyph`]; no
/// control characters, no line breaks (and no `^`, the native line break), nothing outside Latin-1.
pub(crate) fn remote_text_ok(s: &str, max_chars: usize, allow_empty: bool) -> Result<(), &'static str> {
    // Each allowed character is at most 2 bytes: a longer string is out without counting.
    if s.len() > max_chars * 2 {
        return Err("text length");
    }
    let n = s.chars().count();
    if n > max_chars || (!allow_empty && n == 0) {
        return Err("text length");
    }
    if !s.chars().all(remote_glyph) {
        return Err("character the native font does not draw");
    }
    Ok(())
}

/// Whether `c` may stand in a chat line: the protocol's one rule for remote text ([`remote_glyph`]).
pub fn chat_glyph(c: char) -> bool {
    remote_glyph(c)
}

/// A chat line as the protocol takes it: every character a [`chat_glyph`] (control characters, line breaks and
/// characters the native font does not draw are dropped, a tab or line break becomes a space), runs of spaces made
/// one, no space at either end, cut to [`CHAT_CHARS`] characters. Empty when nothing is left. A sender cleans with
/// this; a receiver refuses what is not clean, it never cleans for the sender.
pub fn chat_clean(s: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut space = false;
    for c in s.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if !chat_glyph(c) {
            continue;
        }
        if c == ' ' {
            space = !out.is_empty();
            continue;
        }
        if space {
            if n + 2 > CHAT_CHARS {
                break;
            }
            out.push(' ');
            n += 1;
            space = false;
        }
        if n + 1 > CHAT_CHARS {
            break;
        }
        out.push(c);
        n += 1;
    }
    out
}

/// A chat line: 1 to [`CHAT_CHARS`] [`chat_glyph`]s, no space at either end, no two spaces in a row.
pub(crate) fn chat_text_ok(s: &str) -> Result<(), &'static str> {
    if s.len() > CHAT_CHARS * 2 {
        return Err("text length");
    }
    let n = s.chars().count();
    if n == 0 || n > CHAT_CHARS {
        return Err("text length");
    }
    if !s.chars().all(chat_glyph) {
        return Err("character a chat line may not hold");
    }
    if s.trim() != s || s.contains("  ") {
        return Err("spaces in a chat line");
    }
    Ok(())
}

/// A name (player, game): remote text, not empty, no space at either end.
pub(crate) fn name_ok(s: &str, max_chars: usize) -> Result<(), &'static str> {
    remote_text_ok(s, max_chars, false)?;
    if s.trim() != s {
        return Err("space at the end of a name");
    }
    Ok(())
}

/// Printable ASCII, no space (ids, car names, settings words).
pub(crate) fn ascii_ok(s: &str, max: usize, allow_empty: bool) -> Result<(), &'static str> {
    if s.len() > max || (!allow_empty && s.is_empty()) {
        return Err("text length");
    }
    if !s.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("not a plain word");
    }
    Ok(())
}

fn finite_within(v: &[f32], max: f32) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() <= max)
}

impl Validate for Pose {
    fn validate(&self) -> Result<(), &'static str> {
        if !finite_within(&self.position, MAX_COORD) {
            return Err("position");
        }
        if !finite_within(&self.velocity, MAX_SPEED) || !finite_within(&[self.speed], MAX_SPEED) {
            return Err("velocity");
        }
        if !finite_within(&self.spin, MAX_SPIN) {
            return Err("spin");
        }
        if !finite_within(&self.orientation, 1.5) {
            return Err("orientation");
        }
        let n2: f32 = self.orientation.iter().map(|x| x * x).sum();
        if !(0.5..=1.5).contains(&n2) {
            return Err("orientation not a unit quaternion");
        }
        if !finite_within(&[self.steer, self.throttle, self.brake], 2.0) {
            return Err("controls");
        }
        if !self.rpm.is_finite() || !(0.0..=MAX_RPM).contains(&self.rpm) {
            return Err("rpm");
        }
        if self.lights & !lights::ALL != 0 {
            return Err("lights");
        }
        Ok(())
    }
}

impl Validate for crate::PackedPose {
    fn validate(&self) -> Result<(), &'static str> {
        self.unpack().ok_or("compact pose")?.validate()
    }
}

impl Validate for crate::PoseBatch {
    fn validate(&self) -> Result<(), &'static str> {
        if self.0.is_empty() || self.0.len() > crate::MAX_POSE_BATCH {
            return Err("pose batch size");
        }
        self.0.iter().try_for_each(|b| b.pose.validate())
    }
}

impl Validate for Profile {
    fn validate(&self) -> Result<(), &'static str> {
        name_ok(&self.name, NAME_CHARS)?;
        if self.color > 0xFF_FFFF {
            return Err("colour");
        }
        Ok(())
    }
}

impl Validate for CarLook {
    fn validate(&self) -> Result<(), &'static str> {
        if self.parts.len() > MAX_LOOK_PARTS {
            return Err("too many parts");
        }
        // Rising slots: each slot once, one way to write a look.
        let mut last: Option<u8> = None;
        for p in &self.parts {
            if usize::from(p.slot) >= MAX_LOOK_PARTS || last.is_some_and(|l| p.slot <= l) {
                return Err("part slot");
            }
            last = Some(p.slot);
        }
        // Performance numbers 0 to MAX_PERF_ID: bit n of the 96 bits.
        let used = u128::from(self.perf[0]) | u128::from(self.perf[1]) << 32 | u128::from(self.perf[2]) << 64;
        if used >> (u32::from(MAX_PERF_ID) + 1) != 0 {
            return Err("performance part");
        }
        Ok(())
    }
}

impl Validate for RaceSetup {
    fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_LAPS).contains(&self.laps) {
            return Err("laps");
        }
        if self.options & !race_options::ALL != 0 {
            return Err("race options");
        }
        Ok(())
    }
}

impl Validate for LobbySetup {
    fn validate(&self) -> Result<(), &'static str> {
        name_ok(&self.name, GAME_NAME_CHARS)?;
        self.race.validate()?;
        // The lapped modes take the native Quick Race's 1 to 10 laps; the others one.
        let laps = if self.race.mode.lapped() { 1..=LOBBY_MAX_LAPS } else { 1..=1 };
        if !laps.contains(&self.race.laps) {
            return Err("laps");
        }
        if !(2..=MAX_ROOM_PLAYERS as u8).contains(&self.max_players) {
            return Err("max players");
        }
        Ok(())
    }
}

impl Validate for Lobby {
    fn validate(&self) -> Result<(), &'static str> {
        self.setup.validate()?;
        match self.countdown {
            Some(c) if !(1..=MAX_COUNTDOWN_TICKS).contains(&c.ticks) => Err("countdown"),
            _ => Ok(()),
        }
    }
}

impl Validate for RaceValue {
    fn validate(&self) -> Result<(), &'static str> {
        match *self {
            RaceValue::Time(t) if t > MAX_RACE_MS => Err("finish time"),
            RaceValue::Score(s) if s > MAX_SCORE => Err("score"),
            _ => Ok(()),
        }
    }
}

impl Validate for ResultEntry {
    fn validate(&self) -> Result<(), &'static str> {
        self.value.map_or(Ok(()), |v| v.validate())
    }
}

impl Validate for RacePhase {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            RacePhase::Idle => Ok(()),
            RacePhase::Loading { setup } | RacePhase::Countdown { setup, .. } | RacePhase::Running { setup, .. } => {
                setup.validate()
            }
        }
    }
}

impl Validate for ClientMsg {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            // The hello's rule is the one of every version (any text without control characters): a build of
            // another version must reach the version check, not fail here.
            ClientMsg::Hello { build, .. } => text_ok(build, BUILD_CHARS, true),
            ClientMsg::Join { room, profile, .. } => {
                remote_text_ok(room, ROOM_CHARS, true)?;
                profile.validate()
            }
            ClientMsg::StageSetup(setup) => setup.validate(),
            ClientMsg::SetProfile(p) => p.validate(),
            ClientMsg::SetLook(l) => l.validate(),
            ClientMsg::Say { phrase } if *phrase > MAX_PHRASE => Err("phrase"),
            ClientMsg::PickRace(setup) => setup.validate(),
            ClientMsg::PickCareerRace { setup, event } => {
                if *event == 0 {
                    return Err("career event");
                }
                setup.validate()
            }
            ClientMsg::FinishReport(v) => v.validate(),
            ClientMsg::LetRejoin { name } => remote_text_ok(name, NAME_CHARS, false),
            ClientMsg::Reach(r) => r.validate(),
            ClientMsg::Chat { text } => chat_text_ok(text),
            ClientMsg::CreateGame { profile, setup, .. } => {
                profile.validate()?;
                setup.validate()
            }
            ClientMsg::JoinGame { target, profile, .. } => {
                target.validate()?;
                profile.validate()
            }
            ClientMsg::EnterHub { profile, .. } => profile.validate(),
            ClientMsg::JoinWorld { profile, instance, .. } => {
                if *instance == Some(0) {
                    return Err("instance 0");
                }
                profile.validate()
            }
            ClientMsg::TrafficGive { cars, .. } => shared_cars_ok(cars, TRAFFIC_GIVE),
            ClientMsg::Challenge { race, .. } => race.validate(),
            ClientMsg::ChallengeAnswer { challenge: 0, .. } | ClientMsg::ChallengeWithdraw { challenge: 0 } => {
                Err("challenge 0")
            }
            _ => Ok(()),
        }
    }
}

impl Validate for ChallengeRace {
    fn validate(&self) -> Result<(), &'static str> {
        // The native Quick Race's rows: 1 to 10 laps for the lapped modes, one for the others.
        let laps = if self.mode.lapped() { 1..=LOBBY_MAX_LAPS } else { 1..=1 };
        if !laps.contains(&self.laps) {
            return Err("laps");
        }
        Ok(())
    }
}

impl Validate for ChallengeEvent {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            ChallengeEvent::Sent { challenge: 0, .. }
            | ChallengeEvent::Offered { challenge: 0, .. }
            | ChallengeEvent::Accepted { challenge: 0 }
            | ChallengeEvent::Ended { challenge: 0, .. }
            | ChallengeEvent::Result { challenge: 0, .. } => Err("challenge 0"),
            ChallengeEvent::Sent { race, .. } | ChallengeEvent::Offered { race, .. } => race.validate(),
            _ => Ok(()),
        }
    }
}

impl Validate for GameTarget {
    fn validate(&self) -> Result<(), &'static str> {
        match *self {
            GameTarget::Code { code } if code > MAX_GAME_CODE => Err("game code"),
            _ => Ok(()),
        }
    }
}

impl Validate for GameEntry {
    fn validate(&self) -> Result<(), &'static str> {
        self.setup.validate()?;
        if self.racers > self.setup.max_players {
            return Err("racers");
        }
        Ok(())
    }
}

impl Validate for HandoverRoster {
    fn validate(&self) -> Result<(), &'static str> {
        remote_text_ok(&self.room, NAME_CHARS, false)?;
        if self.players.len() > MAX_PLAYERS {
            return Err("too many players");
        }
        if self.barred.len() > MAX_PLAYERS {
            return Err("too many names");
        }
        self.barred.iter().try_for_each(|n| remote_text_ok(n, NAME_CHARS, false))?;
        self.players.iter().try_for_each(|p| p.profile.validate())
    }
}

impl Validate for RaceCarry {
    fn validate(&self) -> Result<(), &'static str> {
        self.setup.validate()?;
        if self.racers.len() > MAX_PLAYERS {
            return Err("too many racers");
        }
        for r in &self.racers {
            if let Some(CarryOutcome::Finished { value, .. }) = r.outcome {
                value.validate()?;
            }
            if let Some(w) = &r.watch {
                if !finite_within(&w.anchor, MAX_COORD) || !w.path_m.is_finite() || w.path_m < 0.0 {
                    return Err("watch");
                }
            }
        }
        Ok(())
    }
}

impl Validate for Reach {
    fn validate(&self) -> Result<(), &'static str> {
        if self.addrs.len() > MAX_REACH_ADDRS {
            return Err("too many addresses");
        }
        if self.addrs.iter().any(|a| a.port() == 0 || a.ip().is_unspecified() || a.ip().is_multicast()) {
            return Err("address");
        }
        if self.kind == ReachKind::Unreachable && !self.addrs.is_empty() {
            return Err("addresses of an unreachable player");
        }
        Ok(())
    }
}

impl Validate for DatagramUp {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            DatagramUp::Pose(p) => p.validate(),
            DatagramUp::ClockPing { .. } => Ok(()),
            DatagramUp::Traffic(b) => b.validate(),
            DatagramUp::PoseQ(p) => p.validate(),
        }
    }
}

impl Validate for DatagramDown {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            DatagramDown::Pose { pose, .. } => pose.validate(),
            DatagramDown::ClockPong { .. } => Ok(()),
            DatagramDown::Traffic(b) => b.validate(),
            DatagramDown::PoseBatch(b) => b.validate(),
        }
    }
}

impl Validate for SharedCar {
    fn validate(&self) -> Result<(), &'static str> {
        if !finite_within(&self.position, MAX_COORD) {
            return Err("position");
        }
        if !finite_within(&self.velocity, MAX_SPEED) {
            return Err("velocity");
        }
        if !finite_within(&self.orientation, 1.5) {
            return Err("orientation");
        }
        let n2: f32 = self.orientation.iter().map(|x| x * x).sum();
        if !(0.5..=1.5).contains(&n2) {
            return Err("orientation not a unit quaternion");
        }
        if self.flags & !car_flags::ALL != 0 {
            return Err("car flags");
        }
        Ok(())
    }
}

/// At most `max` cars, each valid, no identity twice.
fn shared_cars_ok(cars: &[SharedCar], max: usize) -> Result<(), &'static str> {
    if cars.len() > max {
        return Err("too many cars");
    }
    cars.iter().try_for_each(Validate::validate)?;
    let mut ids: Vec<u32> = cars.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return Err("car twice");
    }
    Ok(())
}

impl Validate for TrafficBatch {
    fn validate(&self) -> Result<(), &'static str> {
        if self.group == 0 {
            return Err("group 0");
        }
        shared_cars_ok(&self.cars, TRAFFIC_BATCH)
    }
}

impl Validate for TrafficRole {
    fn validate(&self) -> Result<(), &'static str> {
        if self.members.len() > MAX_TRAFFIC_GROUP || self.held.len() > MAX_TRAFFIC_HELD {
            return Err("too many players");
        }
        if self.members.windows(2).any(|w| w[0] >= w[1]) {
            return Err("members not ascending");
        }
        if self.group == 0 {
            // Alone: nobody else, nothing held.
            if self.owner != 0 || !self.members.is_empty() || !self.held.is_empty() {
                return Err("alone with a group");
            }
            return Ok(());
        }
        if self.mode == TrafficMode::Local {
            return Err("a local traffic has no group");
        }
        if !self.members.contains(&self.owner) {
            return Err("owner not in the group");
        }
        let mut cars: Vec<u32> = Vec::with_capacity(self.held.len());
        for h in &self.held {
            if !self.members.contains(&h.player) || h.player == self.owner {
                return Err("held by a player outside the group");
            }
            cars.push(h.car);
        }
        cars.sort_unstable();
        if cars.windows(2).any(|w| w[0] == w[1]) {
            return Err("car held twice");
        }
        Ok(())
    }
}

impl Validate for RoomState {
    fn validate(&self) -> Result<(), &'static str> {
        remote_text_ok(&self.room, ROOM_CHARS, true)?;
        // A race grid has eight slots: a ninth player has no place.
        if self.players.len() > MAX_ROOM_PLAYERS {
            return Err("too many players");
        }
        self.race.validate()?;
        let mut slots = 0u32;
        let mut ids = Vec::with_capacity(self.players.len());
        for p in &self.players {
            p.profile.validate()?;
            if usize::from(p.slot) >= MAX_ROOM_PLAYERS || slots & 1 << p.slot != 0 {
                return Err("slot");
            }
            slots |= 1 << p.slot;
            if ids.contains(&p.id) {
                return Err("player twice");
            }
            ids.push(p.id);
        }
        if !self.players.is_empty() && !ids.contains(&self.host) {
            return Err("host not in the room");
        }
        if let Some(l) = &self.lobby {
            l.validate()?;
            if self.players.len() > usize::from(l.setup.max_players) {
                return Err("more players than the game takes");
            }
        }
        Ok(())
    }
}

impl Validate for WorldUpdate {
    fn validate(&self) -> Result<(), &'static str> {
        if self.instance == 0 || self.capacity == 0 || self.count > self.capacity {
            return Err("instance");
        }
        if self.players.len() > WORLD_BATCH || self.left.len() > WORLD_BATCH {
            return Err("too many players");
        }
        let mut ids: Vec<u32> = Vec::with_capacity(self.players.len() + self.left.len());
        for p in &self.players {
            p.profile.validate()?;
            ids.push(p.id);
        }
        ids.extend_from_slice(&self.left);
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err("player twice");
        }
        Ok(())
    }
}

impl Validate for PresenceState {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            PresenceState::FreeRoam { instance: 0 } => Err("instance 0"),
            _ => Ok(()),
        }
    }
}

/// No number twice in `ids`.
fn unique(mut ids: Vec<u32>) -> Result<(), &'static str> {
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return Err("a number twice");
    }
    Ok(())
}

impl Validate for PresenceUpdate {
    fn validate(&self) -> Result<(), &'static str> {
        if self.players.len() > HUB_BATCH || self.left.len() > HUB_BATCH {
            return Err("too many players");
        }
        if self.players.len() > usize::from(self.count) {
            return Err("more players than the count");
        }
        for p in &self.players {
            p.profile.validate()?;
            p.state.validate()?;
        }
        unique(self.players.iter().map(|p| p.id).chain(self.left.iter().copied()).collect())
    }
}

impl Validate for LobbyUpdate {
    fn validate(&self) -> Result<(), &'static str> {
        if self.games.len() > MAX_LISTED_GAMES || self.closed.len() > MAX_LISTED_GAMES {
            return Err("too many games");
        }
        if self.games.len() > usize::from(self.count) {
            return Err("more games than the count");
        }
        self.games.iter().try_for_each(Validate::validate)?;
        unique(self.games.iter().map(|g| g.game).chain(self.closed.iter().copied()).collect())
    }
}

impl Validate for RaceEvent {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            RaceEvent::Load { racers, .. } if racers.len() > MAX_ROOM_PLAYERS => Err("too many racers"),
            RaceEvent::Load { setup, .. } => setup.validate(),
            RaceEvent::CareerEvent { event: 0 } => Err("career event"),
            RaceEvent::Results { entries, .. } if entries.len() > MAX_ROOM_PLAYERS => Err("too many results"),
            RaceEvent::Results { setup, entries } => {
                setup.validate()?;
                entries.iter().try_for_each(Validate::validate)
            }
            _ => Ok(()),
        }
    }
}

fn reason_text(s: &str) -> Result<(), &'static str> {
    remote_text_ok(s, TEXT_CHARS, true)
}

impl Validate for ServerMsg {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            ServerMsg::Room(r) => r.validate(),
            ServerMsg::Race(r) => r.validate(),
            ServerMsg::Roster(r) => r.validate(),
            ServerMsg::RaceCarry(Some(c)) => c.validate(),
            ServerMsg::Successor(Some(i)) if i.addrs.len() > MAX_REACH_ADDRS => Err("too many addresses"),
            ServerMsg::Barred { names } if names.len() > MAX_PLAYERS => Err("too many names"),
            ServerMsg::Barred { names } => names.iter().try_for_each(|n| remote_text_ok(n, NAME_CHARS, false)),
            ServerMsg::Refused(RefuseReason::Other(s)) | ServerMsg::Kicked(KickReason::Other(s)) => reason_text(s),
            ServerMsg::Chat { text, .. } => chat_text_ok(text),
            ServerMsg::ChatMuted { players } if players.len() > MAX_MUTED => Err("too many muted players"),
            ServerMsg::GameList { games, .. } if games.len() > MAX_LISTED_GAMES => Err("too many games"),
            ServerMsg::GameList { games, .. } => games.iter().try_for_each(Validate::validate),
            ServerMsg::GameCreated { code, .. } if *code > MAX_GAME_CODE => Err("game code"),
            ServerMsg::GameRefused(GameRefusal::LockedOut { seconds: 0 }) => Err("lockout"),
            ServerMsg::World(w) => w.validate(),
            ServerMsg::Traffic(r) => r.validate(),
            ServerMsg::TrafficCars { cars, .. } => shared_cars_ok(cars, MAX_TRAFFIC_CARS),
            ServerMsg::Presence(p) => p.validate(),
            ServerMsg::Lobbies(l) => l.validate(),
            ServerMsg::Invited(i) => i.game.validate(),
            ServerMsg::HubRefused(RefuseReason::Other(s)) => reason_text(s),
            ServerMsg::Challenge(e) => e.validate(),
            ServerMsg::Worlds { capacity, instances } => {
                if *capacity == 0 {
                    return Err("capacity");
                }
                if instances.len() > MAX_WORLD_LIST {
                    return Err("too many instances");
                }
                let mut last = 0u16;
                for i in instances {
                    // Ascending and unique, numbered from 1.
                    if i.instance <= last || i.players > *capacity {
                        return Err("instance");
                    }
                    last = i.instance;
                }
                Ok(())
            }
            ServerMsg::Look { look, .. } => look.validate(),
            _ => Ok(()),
        }
    }
}

impl Validate for crate::verified::VpUp {
    fn validate(&self) -> Result<(), &'static str> {
        use crate::verified::*;
        match self {
            VpUp::SignIn { name, .. } => text_ok(name, NAME_CHARS, false),
            VpUp::SubmitRun { size, .. } if *size == 0 || *size > MAX_RUN_BYTES => Err("run size"),
            VpUp::RunPart(b) if b.is_empty() || b.len() > RUN_PART => Err("run part size"),
            VpUp::StartAttempt { trial } | VpUp::Board { trial, .. } => ascii_ok(trial, TRIAL_ID_CHARS, false),
            VpUp::Inputs { lines } if !inputs_ok(lines) => Err("input lines"),
            _ => Ok(()),
        }
    }
}

impl Validate for crate::verified::VpDown {
    fn validate(&self) -> Result<(), &'static str> {
        use crate::verified::*;
        match self {
            VpDown::Challenge { max_run, .. } if *max_run == 0 || *max_run > MAX_RUN_BYTES => Err("run cap"),
            VpDown::Refused(VpRefusal::TooLarge { max }) if *max > MAX_RUN_BYTES => Err("run cap"),
            VpDown::Refused(VpRefusal::NotTheTrial { why }) => text_ok(why, NOTE_CHARS, true),
            VpDown::TrialList { trials, .. } => {
                if trials.len() > TRIALS_PAGE {
                    return Err("too many trials");
                }
                for t in trials {
                    ascii_ok(&t.id, TRIAL_ID_CHARS, false)?;
                    ascii_ok(&t.route, TRIAL_ID_CHARS, false)?;
                    ascii_ok(&t.settings, SETTINGS_CHARS, true)?;
                }
                Ok(())
            }
            VpDown::ClassList(classes) => {
                if classes.len() > MAX_CLASSES {
                    return Err("too many classes");
                }
                for c in classes {
                    if c.cars.len() > MAX_CLASS_CARS {
                        return Err("too many cars");
                    }
                    for car in &c.cars {
                        ascii_ok(car, CAR_CHARS, false)?;
                    }
                }
                Ok(())
            }
            VpDown::Attempt { trial, .. } => ascii_ok(trial, TRIAL_ID_CHARS, false),
            VpDown::Status { state: RunState::Refused { note }, .. } => text_ok(note, NOTE_CHARS, true),
            VpDown::WitnessVerdict { note, .. } => text_ok(note, NOTE_CHARS, true),
            VpDown::BoardPage { trial, rows, .. } => {
                ascii_ok(trial, TRIAL_ID_CHARS, false)?;
                if rows.len() > BOARD_PAGE {
                    return Err("too many rows");
                }
                for r in rows {
                    text_ok(&r.name, NAME_CHARS, false)?;
                }
                Ok(())
            }
            VpDown::GhostPart { offset, total, data, .. } => {
                if data.len() > RUN_PART || *total > MAX_RUN_BYTES || u64::from(*offset) + data.len() as u64 > u64::from(*total) {
                    return Err("ghost part");
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

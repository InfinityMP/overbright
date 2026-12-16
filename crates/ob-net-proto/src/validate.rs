//! What a decoded message must satisfy before anybody uses it.

use crate::limits::*;
use crate::*;

/// A message that can say whether its values are in range.
pub trait Validate {
    /// `Err` names the first thing wrong (a static text, no input echoed).
    fn validate(&self) -> Result<(), &'static str>;
}

fn text_ok(s: &str, max_chars: usize, allow_empty: bool) -> Result<(), &'static str> {
    let n = s.chars().count();
    if n > max_chars || (!allow_empty && n == 0) {
        return Err("text length");
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("control character in text");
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

impl Validate for Profile {
    fn validate(&self) -> Result<(), &'static str> {
        text_ok(&self.name, NAME_CHARS, false)?;
        if self.color > 0xFF_FFFF {
            return Err("colour");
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
            ClientMsg::Hello { build, .. } => text_ok(build, TEXT_CHARS, true),
            ClientMsg::Join { room, profile, .. } => {
                text_ok(room, ROOM_CHARS, true)?;
                profile.validate()
            }
            ClientMsg::SetProfile(p) => p.validate(),
            ClientMsg::Say { phrase } if *phrase > MAX_PHRASE => Err("phrase"),
            ClientMsg::PickRace(setup) => setup.validate(),
            ClientMsg::FinishReport(v) => v.validate(),
            ClientMsg::LetRejoin { name } => text_ok(name, NAME_CHARS, false),
            _ => Ok(()),
        }
    }
}

impl Validate for DatagramUp {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            DatagramUp::Pose(p) => p.validate(),
            DatagramUp::ClockPing { .. } => Ok(()),
        }
    }
}

impl Validate for DatagramDown {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            DatagramDown::Pose { pose, .. } => pose.validate(),
            DatagramDown::ClockPong { .. } => Ok(()),
        }
    }
}

impl Validate for RoomState {
    fn validate(&self) -> Result<(), &'static str> {
        text_ok(&self.room, ROOM_CHARS, true)?;
        if self.players.len() > MAX_PLAYERS {
            return Err("too many players");
        }
        self.race.validate()?;
        self.players.iter().try_for_each(|p| p.profile.validate())
    }
}

impl Validate for RaceEvent {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            RaceEvent::Load { racers, .. } if racers.len() > MAX_PLAYERS => Err("too many racers"),
            RaceEvent::Load { setup, .. } => setup.validate(),
            RaceEvent::Results { entries, .. } if entries.len() > MAX_PLAYERS => Err("too many results"),
            RaceEvent::Results { setup, entries } => {
                setup.validate()?;
                entries.iter().try_for_each(Validate::validate)
            }
            _ => Ok(()),
        }
    }
}

fn reason_text(s: &str) -> Result<(), &'static str> {
    text_ok(s, TEXT_CHARS, true)
}

impl Validate for ServerMsg {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            ServerMsg::Room(r) => r.validate(),
            ServerMsg::Race(r) => r.validate(),
            ServerMsg::Barred { names } if names.len() > MAX_PLAYERS => Err("too many names"),
            ServerMsg::Barred { names } => names.iter().try_for_each(|n| text_ok(n, NAME_CHARS, false)),
            ServerMsg::Refused(RefuseReason::Other(s)) | ServerMsg::Kicked(KickReason::Other(s)) => reason_text(s),
            _ => Ok(()),
        }
    }
}

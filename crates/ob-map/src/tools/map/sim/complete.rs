//! Is a run file complete? A run is read as a whole by a ghost, a comparison or a check, and a file that stopped
//! early, lost a line or never carried a channel it says it has must be refused with its reason, not played
//! half-way. [`check_complete`] reads the text once and returns what the run holds ([`RunInfo`]) or every
//! refusal it found, each in words with the line it concerns (docs/modding/asset-format/runs.md, "Complete").

use std::collections::{BTreeSet, HashSet};

use super::format::{CarSample, Header, Line, VERSION};

/// The most refusals listed for one file.
const MAX_REFUSALS: usize = 8;

/// What a complete run holds.
#[derive(Clone, Debug, PartialEq)]
pub struct RunInfo {
    pub header: Header,
    /// The frames (ticks) and the first and last tick.
    pub frames: usize,
    pub first_tick: u64,
    pub last_tick: u64,
    /// The cars that appear, by id.
    pub cars: BTreeSet<u32>,
    /// The drive channels are in every car of every tick.
    pub drive: bool,
    /// The state hash is written every tick.
    pub hash_every_tick: bool,
    /// The player's inputs are in every tick (`I`, `ob.run/1.2`): the run can be replayed from them.
    pub inputs: bool,
    /// How it ended: `finish`, `quit`, `limit` or `restart`.
    pub end: String,
}

/// The refusals of one file, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused(pub Vec<String>);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.join("; "))
    }
}

impl std::error::Error for Refused {}

/// Read `text` as a whole run: Ok with what it holds, or why it is not complete. A run that is complete has
/// its header (a version this reader knows), every line readable, its end line (a run still being written has
/// none), at least one tick and the player's car in it, the ticks one after the other, every car with its
/// name and look before its first tick, finite poses, and, for each channel the file says it has, that channel
/// in every tick: the state hash at its interval and after the last tick, the drive fields in every car or in
/// none.
pub fn check_complete(text: &str) -> Result<RunInfo, Refused> {
    let mut bad: Vec<String> = Vec::new();
    let mut refuse = |line: usize, why: String| {
        if bad.len() < MAX_REFUSALS {
            bad.push(if line > 0 { format!("line {line}: {why}") } else { why });
        }
    };
    let mut header: Option<Header> = None;
    let mut end: Option<String> = None;
    let mut named: HashSet<u32> = HashSet::new();
    let mut looks: HashSet<u32> = HashSet::new();
    let mut cars: BTreeSet<u32> = BTreeSet::new();
    let mut frames = 0usize;
    let (mut first, mut last): (Option<u64>, Option<u64>) = (None, None);
    let mut hashes: Vec<u64> = Vec::new();
    let (mut with_drive, mut without_drive) = (0usize, 0usize);
    let mut player = false;
    // The ticks an `I` line came for, and the tick of the last one (it stands before its tick's `F`).
    let (mut inputs, mut input_at): (usize, Option<u64>) = (0, None);
    let mut input_missing: Option<u64> = None;
    for (i, text_line) in text.lines().enumerate() {
        let n = i + 1;
        if text_line.trim().is_empty() {
            continue;
        }
        if end.is_some() {
            refuse(n, "a record after the end line".into());
            break;
        }
        let line = match Line::parse(text_line) {
            Ok(Some(l)) => l,
            Ok(None) => continue,
            Err(e) => {
                refuse(n, e);
                continue;
            }
        };
        if header.is_none() && !matches!(line, Line::Header(_)) {
            refuse(n, "the file does not start with its header line (OBSIM)".into());
            break;
        }
        match line {
            Line::Header(h) => {
                if header.is_some() {
                    refuse(n, "a second header".into());
                } else if h.version != VERSION {
                    refuse(n, format!("version {} of the run format, this reader knows version {VERSION}", h.version));
                    break;
                } else if !h.schema.is_empty() && !h.schema.starts_with("ob.run/1.") {
                    refuse(n, format!("schema `{}`, this reader knows ob.run/1.x", h.schema));
                    break;
                } else {
                    header = Some(h);
                }
            }
            Line::Car(c) => {
                named.insert(c.id);
            }
            Line::Look(l) => {
                looks.insert(l.id);
            }
            Line::Frame(f) => {
                frames += 1;
                if input_at.take() == Some(f.tick) {
                    inputs += 1;
                } else if input_missing.is_none() {
                    input_missing = Some(f.tick);
                }
                match last {
                    None => first = Some(f.tick),
                    Some(l) if f.tick != l + 1 => {
                        refuse(n, format!("tick {} follows tick {l}: ticks are missing or out of order", f.tick))
                    }
                    _ => {}
                }
                last = Some(f.tick);
                for c in &f.cars {
                    cars.insert(c.id);
                    player |= c.id == 0;
                    if !named.contains(&c.id) {
                        refuse(n, format!("car {} has no name line before its first tick", c.id));
                        named.insert(c.id);
                    }
                    if !looks.contains(&c.id) {
                        refuse(n, format!("car {} has no look line (its model is not known)", c.id));
                        looks.insert(c.id);
                    }
                    if !pose_ok(c) {
                        refuse(n, format!("car {} has a pose that is not a number or not a rotation", c.id));
                    }
                    if c.drive.is_some() {
                        with_drive += 1;
                    } else {
                        without_drive += 1;
                    }
                }
            }
            Line::Hash { tick, .. } => hashes.push(tick),
            Line::Input(i) => input_at = Some(i.tick),
            Line::End(why) => end = Some(why),
            Line::Event(_) | Line::Ai(_) | Line::Result(_) => {}
        }
    }
    let Some(header) = header else {
        refuse(0, "no header line: not a run file".into());
        return Err(Refused(bad));
    };
    match &end {
        None => refuse(0, "no end line: the run is still being written, or the game stopped before it closed the file".into()),
        Some(why) if why.starts_with("error") => refuse(0, format!("the run ended with an error ({why})")),
        _ => {}
    }
    let (Some(first), Some(last)) = (first, last) else {
        refuse(0, "no ticks: the run holds no frame".into());
        return Err(Refused(bad));
    };
    if !player {
        refuse(0, "the player's car (0) is in no tick".into());
    }
    if with_drive > 0 && without_drive > 0 {
        refuse(0, "the drive channels are in some cars and missing in others".into());
    }
    let every = header.hash_interval();
    // A hash after each interval of ticks and after the last tick: the channel the header promises.
    if header.hash_every != 0 || !hashes.is_empty() {
        let have: HashSet<u64> = hashes.iter().copied().collect();
        if !have.contains(&last) {
            refuse(0, format!("no state hash after the last tick ({last})"));
        }
        if let Some(t) = (first..=last).find(|t| (t + 1).is_multiple_of(every) && !have.contains(t)) {
            refuse(0, format!("the state hash after tick {t} is missing (it is written every {every} tick(s))"));
        }
    } else if header.schema == super::format::SCHEMA_DRIVE || header.schema == super::format::SCHEMA_INPUTS {
        refuse(0, format!("the header says {} but the file carries no state hash", header.schema));
    }
    // The inputs channel: an `I` line before every tick's `F`, when the file carries it.
    if inputs > 0 || header.schema == super::format::SCHEMA_INPUTS {
        if let Some(t) = input_missing {
            refuse(0, format!("the player's inputs of tick {t} are missing (the run says it carries them)"));
        } else if inputs == 0 {
            refuse(0, "the header says ob.run/1.2 but the file carries no inputs".into());
        }
    }
    if !bad.is_empty() {
        return Err(Refused(bad));
    }
    Ok(RunInfo {
        inputs: inputs > 0 && input_missing.is_none(),
        frames,
        first_tick: first,
        last_tick: last,
        cars,
        drive: with_drive > 0,
        hash_every_tick: every == 1,
        end: end.unwrap_or_default(),
        header,
    })
}

fn pose_ok(c: &CarSample) -> bool {
    let q = c.rotation;
    c.position.is_finite() && q.is_finite() && (q.length() - 1.0).abs() < 0.01 && c.speed.is_finite()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tools::map::sim::format::{CarInfo, CarKind, CarLook, Drive, Frame, SCHEMA_DRIVE, StateHash, Wheels};
    use glam::{Quat, Vec3};

    /// A run of `ticks` ticks of the player and one racer, written with `Line::write`; with the drive channels and
    /// a state hash every tick when `channels`.
    pub(crate) fn run_text(ticks: u64, channels: bool, end: Option<&str>) -> String {
        let mut o = vec![Line::Header(Header {
            version: VERSION,
            schema: if channels { SCHEMA_DRIVE.into() } else { String::new() },
            race: "dock".into(),
            track: 4014,
            hash_every: u64::from(channels),
            ..Default::default()
        })];
        for id in 0..2u32 {
            let kind = if id == 0 { CarKind::Player } else { CarKind::Racer };
            o.push(Line::Car(CarInfo { id, kind, name: format!("car {id}") }));
            o.push(Line::Look(CarLook { id, model: "RX8".into(), camber_bits: 0, parts: vec![(0x3f, 0x1a2b)] }));
        }
        let mut hash = StateHash::default();
        for t in 0..ticks {
            let cars = (0..2u32)
                .map(|id| CarSample {
                    id,
                    kind: if id == 0 { CarKind::Player } else { CarKind::Racer },
                    position: Vec3::new(t as f32 * 0.5 + id as f32 * 3.0, 2.0 * id as f32, 1.0),
                    rotation: Quat::from_rotation_z(t as f32 * 0.01),
                    speed: 30.0,
                    lap: 0,
                    checkpoint: 0,
                    place: id + 1,
                    wheels: Some(Wheels { roll: [t as f32 * 0.1; 4], ..Default::default() }),
                    drive: channels.then_some(Drive { gear: 2, rpm: 4000.0, throttle: 1.0, ..Default::default() }),
                })
                .collect();
            o.push(Line::Frame(Frame { tick: t, time: -3.0 + t as f32 / 60.0, cars }));
            hash.tick(t);
            if channels || (t + 1) % 60 == 0 || t + 1 == ticks {
                o.push(Line::Hash { tick: t, hash, root: None });
            }
        }
        if let Some(why) = end {
            o.push(Line::End(why.into()));
        }
        o.iter().map(|l| l.write() + "\n").collect()
    }

    #[test]
    fn a_complete_run_reads_with_its_channels() {
        let info = check_complete(&run_text(130, true, Some("finish"))).unwrap();
        assert_eq!((info.frames, info.first_tick, info.last_tick), (130, 0, 129));
        assert!(info.drive && info.hash_every_tick);
        assert_eq!(info.cars.len(), 2);
        let plain = check_complete(&run_text(130, false, Some("quit"))).unwrap();
        assert!(!plain.drive && !plain.hash_every_tick, "a plain run says it has no channels");
    }

    #[test]
    fn a_run_without_its_end_is_refused_in_words() {
        let e = check_complete(&run_text(10, true, None)).unwrap_err();
        assert!(e.to_string().contains("no end line"), "{e}");
    }

    #[test]
    fn a_missing_tick_a_lost_channel_and_a_foreign_file_are_refused() {
        let text = run_text(10, true, Some("finish"));
        let lines: Vec<&str> = text.lines().collect();
        let without = |pred: &dyn Fn(&str) -> bool| lines.iter().filter(|l| !pred(l)).map(|l| format!("{l}\n")).collect::<String>();
        let e = check_complete(&without(&|l| l.starts_with("F 5 "))).unwrap_err().to_string();
        assert!(e.contains("tick 6 follows tick 4"), "{e}");
        let e = check_complete(&without(&|l| l.starts_with("H 3 "))).unwrap_err().to_string();
        assert!(e.contains("state hash after tick 3 is missing"), "{e}");
        let e = check_complete(&without(&|l| l.starts_with("L 1 "))).unwrap_err().to_string();
        assert!(e.contains("car 1 has no look"), "{e}");
        let e = check_complete(&text.replace("OBSIM 1", "OBSIM 2")).unwrap_err().to_string();
        assert!(e.contains("version 2"), "{e}");
        assert!(check_complete("hello\nworld\n").unwrap_err().to_string().contains("header"));
        assert!(check_complete("").unwrap_err().to_string().contains("not a run file"));
        // A drive channel on some cars only.
        let cut: String = lines
            .iter()
            .map(|l| match l.starts_with("F 2 ") {
                true => format!("{}\n", l.split_once('|').map_or(*l, |(a, b)| format!("{}|{}", a.rsplitn(8, ' ').last().unwrap(), b).leak())),
                false => format!("{l}\n"),
            })
            .collect();
        let e = check_complete(&cut).unwrap_err().to_string();
        assert!(e.contains("drive channels"), "{e}");
        let e = check_complete(&text.replace("END finish", "END error disk full")).unwrap_err().to_string();
        assert!(e.contains("ended with an error"), "{e}");
    }

    #[test]
    fn every_channel_a_run_carries_round_trips() {
        let text = run_text(70, true, Some("finish"));
        let mut again = String::new();
        for l in text.lines() {
            again += &Line::parse(l).unwrap().unwrap().write();
            again += "\n";
        }
        assert_eq!(text, again, "gear, rpm, pedals, wheels and hashes read back as written");
    }
}

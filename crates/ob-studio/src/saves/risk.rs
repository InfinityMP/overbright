//! What an edit could do to a career, said before it is written. [`warnings`] compares the profile the draft
//! would make with the one in the copy and names every way the career could end up odd: a stage skipped or
//! reopened, a stage latch that disagrees with the stage, no unlocked car left, a car swap that clears what the
//! old car owned, and anything the check on open would newly flag. The window shows the lines under the draft and
//! asks for a second Apply; the copy keeps its earlier state as a backup either way, so Undo brings it back.

use anyhow::Result;
use ob_formats::formats::native_save::NativeSave;

use super::copy;
use super::edit::{Draft, Field};
use super::view::{CAREER_COMPLETE, Place, Profile};

/// One thing an edit could break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// A stable name (tests, `saves set`'s JSON).
    pub key: &'static str,
    pub text: String,
}

/// `stage 2 is` for one, `stages 2, 3 and 4 are` for several (the verb comes with the list).
fn stage_list(n: &[String]) -> String {
    match n {
        [one] => format!("stage {one} is"),
        [init @ .., last] => format!("stages {} and {last} are", init.join(", ")),
        [] => String::new(),
    }
}

/// Every risk of applying `draft` to `base`; empty when the career stays as sound as it was.
pub fn warnings(base: &NativeSave, draft: &Draft) -> Result<Vec<Warning>> {
    let new = draft.applied(base)?;
    let (a, b) = (Profile::read(base), Profile::read(&new));
    let mut v = Vec::new();
    let mut say = |key: &'static str, text: String| v.push(Warning { key, text });
    if b.stage > a.stage && b.stage <= CAREER_COMPLETE {
        let skipped: Vec<String> = (a.stage..b.stage)
            .filter(|&s| b.stages.get(s as usize).is_some_and(|g| !g.completed))
            .map(|s| s.to_string())
            .collect();
        if !skipped.is_empty() {
            say(
                "stage.skips",
                format!(
                    "The career jumps ahead, but {} not completed: {} stage end and what {} unlocks never happened, so events that need them stay locked",
                    stage_list(&skipped),
                    if skipped.len() == 1 { "its" } else { "their" },
                    if skipped.len() == 1 { "it" } else { "they" },
                ),
            );
        }
    }
    if b.stage < a.stage {
        say("stage.back", format!("The career goes back to stage {}: events of the later stages that were won are offered again, and their rewards are paid a second time", b.stage));
    }
    for g in &b.stages {
        let was = a.stages.get(usize::from(g.index)).is_some_and(|o| o.completed);
        if was && !g.completed && u32::from(g.index) < b.stage {
            say("stage.reopened", format!("Stage {} reads as not completed while the career is past it: the game would need its stage end again, which may not come", g.index));
        }
    }
    let unlocked = |p: &Profile| p.cars.iter().filter(|c| matches!(c.place, Place::Career(_))).filter(|c| c.locked == Some(false)).count();
    if unlocked(&a) > 0 && unlocked(&b) == 0 {
        say("slots.none", "Every career slot ends up locked: the garage would have no car to drive".into());
    }
    for c in &draft.changes {
        if let Field::Car(n) = c.field {
            say("car.swap", format!("Career {} gets another car: the parts it owned, its performance state and the money spent on it are cleared", n + 1));
        }
    }
    let before: Vec<copy::Kind> = copy::check(&base.to_bytes()).iter().map(|p| p.kind).collect();
    for p in copy::check(&new.to_bytes()) {
        if !before.contains(&p.kind) {
            say("check", format!("The check on open would flag it: {}", p.text));
        }
    }
    Ok(v)
}

//! A race's set-up with no window, graphics or audio: the opponents' line-up and looks (`lineup`: the event's
//! entrants drawn and dressed as 0x5260C0 does it), their seating on the grid (`field`: the cars made into racers),
//! and the race built around the route (`start`: the race, its traffic, its racing speeds). The game's flow
//! (`flow/race_setup.rs`) runs these in the order the original's set-up runs them, with the audio load, the world
//! build and the render infos between the phases; a test runs them with none of those (`tests.rs`). What the set-up
//! reads from the game comes in as a [`Roster`], what it needs from outside the simulation as plain arguments.

mod field;
mod lineup;
mod start;
mod start_scene;
mod time_trial;

pub use field::{FieldPlan, load_rivals, plan_field, seat_rivals};
pub use lineup::{LineupExtras, Roster};
pub use start_scene::{StartScene, clear_scene_slots, start_scene};
pub use start::{drift_board, finish_order, load_traffic, new_race, racing_speeds};
pub use time_trial::{DIFFICULTY, Trial, TrialData, time_trial};

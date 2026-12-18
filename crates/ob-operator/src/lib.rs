//! The server's game data, read from the operator's own copy of the game (docs/developing/operator-data.md).
//!
//! No original game data ships with the server or goes over the wire: the operator names a folder with their own copy
//! ([`OperatorCopy::open`] checks it against the known edition and says in plain words what is missing or different),
//! [`OperatorData::load`] reads the tables the simulation needs from it with no window, graphics or audio, and
//! [`OperatorSource`] builds the world a recorded time trial starts in for the re-simulation library
//! ([`ob_verify::WorldSource`]).

mod copy;
mod data;
mod source;

pub use copy::{CopyError, OperatorCopy, OWN_DATA};
pub use data::{OperatorData, TrackFacts};
pub use source::{OperatorSource, OwnedOperatorSource, trial_id, parse_trial_id};

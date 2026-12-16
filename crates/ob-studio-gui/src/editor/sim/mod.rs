//! Simulate: the game races the current custom race (or runs the traffic
//! around the camera) headless with the AI driving every car, streaming
//! each tick (`format`); the editor records the stream, plays it back
//! over the 3D view and the map, lists results and events, and turns the
//! problems the AI met (stuck, wrong way, crashes) into validation
//! warnings. The game runs as a child process (`run`); nothing here waits
//! on it.

pub mod cams;
pub mod cars;
pub mod difference;
pub mod graphs;
use ob_studio::runs::ai;
pub use ob_studio::runs::library;
pub mod panel;
pub mod perf;
use ob_studio::runs::record;
pub mod run;
use ob_studio::runs::findings as summary;
#[cfg(test)]
pub(crate) mod summary_tests;
use ob_studio::runs::telemetry;
pub mod timeline;

// The stream's format and its detectors live in the library, which the
// game writes the stream with (`tools::map::sim`).
use ob_map::tools::map::sim::format;
pub use panel::{ISSUE_PREFIX, Sim, SimHook, SimOverlay, SimTab, SimTool, TAB, issues};
pub use timeline::Timeline;

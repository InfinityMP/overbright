//! The application shell: start, command line, window, frame loop and cadence.
pub(crate) mod cadence;
pub mod cli;
pub mod command;
pub mod debug_env;
pub(crate) mod exit;
pub(crate) mod first_run;
pub(crate) mod frame_loop;
#[cfg(feature = "mimalloc")]
pub mod oom;
pub(crate) mod prepare;
pub(crate) mod probe;
pub(crate) mod start_ahead;
pub mod startup;
pub mod studio_link;
pub mod support;
pub(crate) mod waits;
pub mod window;

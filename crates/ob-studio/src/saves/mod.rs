//! The save editor without a window: a profile read into typed parts ([`view`]), edits as a draft that is shown,
//! applied or discarded ([`edit`]), the game's parts a car record names
//! ([`parts`]), and working copies that keep the player's own saves untouched ([`copy`]).
//! The window is `studio::saves`, the command line `saves …`.

pub mod compare;
pub mod copy;
pub mod sets;
pub mod edit;
pub mod locked;
pub mod parts;
pub mod risk;
pub mod view;

#[cfg(test)]
mod tests;

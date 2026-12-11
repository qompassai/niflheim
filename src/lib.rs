//! Niflheim — a descent RPG that teaches deep Rust, from ownership
//! down to the kernel boundary, by making the player write, build,
//! and verify real Rust inside the fiction.
//!
//! Floor 1 is complete — The Lending Vaults (Domain 1,
//! Ownership) — and Floor 2, the Menagerie Grounds, stands on it:
//! the chart square, the hub door, the hub with its roster, save
//! format v2, all five chambers playable (Traits and impls;
//! Generics and bounds; Associated types; Trait objects and the
//! Wide Door; Coherence), the Herald's letters at the hub desk,
//! and the FOE — the Menagerie at its admission desk: the audit
//! on its own table, the brazier calibration, and the Admission
//! Desk judged by the second cargo gate. Floor 2 is complete:
//! its integration pass and driven playthrough evidence landed
//! as the build's final step. Floor 3, the Gatehouse, stands
//! scaffolded on it — its door, its hub, and save format v3;
//! its chambers and its FOE land in their own steps.
//!
//! The crate is layered so the game logic never depends on the
//! engine: `core` (bounded text machinery), `content` (authored
//! Floor 1 data), `puzzles` (pure proof validators), `state` (the
//! campaign state machine and the save format), `gate` (the bounded
//! cargo gate runner), `combat` (the dynamic combat layer over the
//! judges' verdicts), and `game` (screens, input, layout) are all
//! engine-independent. Only `shell` (Bevy UI) and `platform` (save
//! paths, clock, logging) touch the outside world.
#![forbid(unsafe_code)]

#[cfg(feature = "gui")]
pub mod anim;
pub mod battle;
pub mod combat;
pub mod content;
pub mod core;
pub mod game;
pub mod gate;
pub mod platform;
pub mod present;
pub mod puzzles;
#[cfg(feature = "gui")]
pub mod scene;
#[cfg(feature = "gui")]
pub mod shell;
#[cfg(feature = "gui")]
pub mod sprites;
#[cfg(feature = "gui")]
pub mod stage;
pub mod state;
#[cfg(feature = "tui")]
pub mod tui;

#[cfg(feature = "gui")]
use bevy::prelude::*;

/// Mobile entry point (Android `android_main` via `#[bevy_main]`).
#[cfg(feature = "gui")]
#[bevy_main]
pub fn main() {
    shell::run_app();
}

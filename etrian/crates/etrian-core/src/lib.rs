#![forbid(unsafe_code)]
//! `etrian-core` — the renderer-agnostic simulation kernel of the
//! Etrian clean-room rebuild (programme SPEC section 4).
//!
//! Owned systems (SPEC section 1): grid traversal and charting,
//! FOE simulation, and battle resolution — all as a pure function
//! of (tick, seed, inputs). This crate has no rendering and no
//! platform dependencies; presentation crates consume it, and it
//! never calls back into them, so the engine decision stays
//! reversible (SPEC section 4).
//!
//! Determinism law (SPEC section 4): no wall-clock reads, no
//! floats in any resolution path — integer and fixed-point math
//! only. The same seed and input transcript always produce the
//! same state hash, on any machine, at any wall-clock pace.
//!
//! S3 rung 1 state: the tick kernel, the deterministic RNG, the
//! transcript / replay substrate, the versioned save envelope, and
//! the traversal system ([`traversal`]) — the S0 placeholder walker
//! replaced by the real step/turn state machine and the DgMap
//! chart, implemented from `etrian/specs/traversal-charting.md`.
//! S3 rung 2 adds doors to the traversal system (the two serialized
//! timing classes, a door-wait phase, door state in the hash and
//! the save envelope). FOE simulation and battle resolution land
//! at their own stages against their written specs.

pub mod rng;
pub mod save;
pub mod sim;
pub mod transcript;
pub mod traversal;

pub use rng::Rng64;
pub use save::{
    CoreSave, PhaseKind, PhaseSave, SAVE_FORMAT_VERSION, SaveEnvelope, SaveError, TraversalSave,
    WalkerSave,
};
pub use sim::{Input, Sim, StateHash};
pub use transcript::{MAX_TRANSCRIPT_TICKS, Transcript, TranscriptError};
pub use traversal::{
    Chart, ChartCell, DOOR_WAIT_TICKS_CLASS_A, DOOR_WAIT_TICKS_CLASS_B, Direction, DoorClass, Grid,
    GridError, InputOutcome, MOVE_WAIT_TICKS, PLACEHOLDER_GRID_HEIGHT_TILES,
    PLACEHOLDER_GRID_WIDTH_TILES, RejectReason, STEP_TICKS_PER_TILE, TICKS_PER_SECOND,
    TURN_ROTATE_TICKS, TURN_SETTLE_TICKS, Traversal, Turn,
};

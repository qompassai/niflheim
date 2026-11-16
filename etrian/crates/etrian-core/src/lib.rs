#![forbid(unsafe_code)]
//! `etrian-core` — the renderer-agnostic simulation kernel of the Etrian
//! clean-room rebuild (programme SPEC section 4).
//!
//! Owned systems (SPEC section 1): grid traversal and charting, FOE
//! simulation, and battle resolution — all as a pure function of
//! (tick, seed, inputs). This crate has no rendering and no platform
//! dependencies; presentation crates consume it, and it never calls back
//! into them, so the engine decision stays reversible (SPEC section 4).
//!
//! Determinism law (SPEC section 4): no wall-clock reads, no floats in
//! any resolution path — integer and fixed-point math only. The same
//! seed and input transcript always produce the same state hash, on any
//! machine, at any wall-clock pace.
//!
//! S0 state: the tick kernel, the deterministic RNG, the transcript /
//! replay substrate, the versioned save envelope, and one placeholder
//! system (a grid walker, [`walker`]) proving the loop end to end. Real
//! systems land in S3+ against their written specs (`etrian/specs/`).

pub mod rng;
pub mod save;
pub mod sim;
pub mod transcript;
pub mod walker;

pub use rng::Rng64;
pub use save::{CoreSave, SAVE_FORMAT_VERSION, SaveEnvelope, SaveError, WalkerSave};
pub use sim::{Input, Sim, StateHash};
pub use transcript::{MAX_TRANSCRIPT_TICKS, Transcript, TranscriptError};
pub use walker::{Direction, GLIDE_TICKS_PER_TILE, GridWalker};

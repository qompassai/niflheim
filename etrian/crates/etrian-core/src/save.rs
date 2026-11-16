//! The versioned save envelope (SPEC section 4): an original format,
//! owned by this programme. Compatibility discipline: additive fields
//! carry serde defaults, so a save written before a field existed
//! still loads; the format version is bumped only by format changes,
//! never by content stages. No attempt is made to read the originals'
//! save files (SPEC section 3.1, out of scope).

use serde::{Deserialize, Serialize};

use crate::rng::Rng64;
use crate::sim::Sim;
use crate::walker::{Direction, GridWalker};

/// The save format version this build writes and the newest it reads.
pub const SAVE_FORMAT_VERSION: u32 = 1;

/// The save file: a format version plus the core snapshot. Every field
/// below the version carries a serde default (additive discipline).
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct SaveEnvelope {
    /// Format version of the writer. Required: a save without one is
    /// not a save of this programme.
    pub format_version: u32,
    /// The simulation snapshot.
    #[serde(default)]
    pub core: CoreSave,
}

impl SaveEnvelope {
    /// Wraps a core snapshot at the current format version.
    pub fn new(core: CoreSave) -> Self {
        Self {
            format_version: SAVE_FORMAT_VERSION,
            core,
        }
    }

    /// Validates the envelope's version against this build. A version
    /// from a newer build is rejected (never silently downgraded); 0
    /// is not a version this programme has ever written.
    pub fn validate_version(&self) -> Result<(), SaveError> {
        if self.format_version == 0 {
            return Err(SaveError::InvalidVersion { found: 0 });
        }
        if self.format_version > SAVE_FORMAT_VERSION {
            return Err(SaveError::UnsupportedVersion {
                found: self.format_version,
                supported: SAVE_FORMAT_VERSION,
            });
        }
        Ok(())
    }
}

/// The simulation snapshot inside the envelope. All fields default, so
/// saves from earlier S-stages load whole as fields are added.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct CoreSave {
    /// Simulation seed.
    pub seed: u64,
    /// Ticks elapsed.
    pub tick: u64,
    /// Raw RNG state (never 0 in a save this build wrote).
    pub rng_state: u64,
    /// Kernel entropy trace.
    pub rng_trace: u64,
    /// Placeholder walker snapshot.
    pub walker: WalkerSave,
}

/// The walker portion of a snapshot (mirrors `GridWalker`'s parts).
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct WalkerSave {
    /// Cell x.
    pub cell_x: i32,
    /// Cell y.
    pub cell_y: i32,
    /// Facing direction.
    pub facing: Direction,
    /// In-flight glide direction, if any.
    pub glide_dir: Option<Direction>,
    /// Ticks elapsed in the in-flight glide.
    pub glide_progress_ticks: u32,
}

/// Ways a save can fail to restore.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveError {
    /// Version 0 — never written by this programme.
    InvalidVersion {
        /// The version found in the save.
        found: u32,
    },
    /// The save was written by a newer format than this build reads.
    UnsupportedVersion {
        /// The version found in the save.
        found: u32,
        /// The newest version this build reads.
        supported: u32,
    },
    /// The stored RNG state is the invalid zero state.
    InvalidRngState,
    /// The walker snapshot violates the walker's invariants
    /// (out-of-grid cell, impossible glide).
    InvalidWalkerState,
}

impl Sim {
    /// Snapshots the simulation into a save envelope at the current
    /// format version.
    pub fn to_save(&self) -> SaveEnvelope {
        let (cell_x, cell_y) = self.walker().cell();
        SaveEnvelope::new(CoreSave {
            seed: self.seed(),
            tick: self.tick(),
            rng_state: self.rng_state(),
            rng_trace: self.rng_trace(),
            walker: WalkerSave {
                cell_x,
                cell_y,
                facing: self.walker().facing(),
                glide_dir: self.walker().glide_direction(),
                glide_progress_ticks: self.walker().glide_progress_ticks(),
            },
        })
    }

    /// Restores a simulation from an envelope. Every part is validated
    /// before any state is built: a corrupt save is a typed error,
    /// never a panic and never a half-restored simulation.
    pub fn from_save(envelope: &SaveEnvelope) -> Result<Self, SaveError> {
        envelope.validate_version()?;
        let core = &envelope.core;
        let rng = Rng64::from_state(core.rng_state).ok_or(SaveError::InvalidRngState)?;
        let walker = GridWalker::from_parts(
            core.walker.cell_x,
            core.walker.cell_y,
            core.walker.facing,
            core.walker.glide_dir,
            core.walker.glide_progress_ticks,
        )
        .ok_or(SaveError::InvalidWalkerState)?;
        Ok(Self::from_parts(
            core.seed,
            core.tick,
            rng,
            core.rng_trace,
            walker,
        ))
    }
}

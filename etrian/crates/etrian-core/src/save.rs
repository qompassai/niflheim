//! The versioned save envelope (SPEC section 4): an original
//! format, owned by this programme. Compatibility discipline:
//! additive fields carry serde defaults, so a save written before a
//! field existed still loads; the format version is bumped only by
//! format changes, never by content stages. No attempt is made to
//! read the originals' save files (SPEC section 3.1, out of scope).
//!
//! S3 rung 1 adds the traversal snapshot as an additive field — the
//! discipline working as designed, so the version stays 1. The S0
//! walker snapshot remains as a legacy section: it is no longer
//! written, and a save that carries only it (an S0-era save)
//! restores by conversion into the traversal model.
//!
//! S3 rung 2 adds the door words to the traversal snapshot, again
//! additively: a rung-1 save carries none of them (empty vectors),
//! which restores as a world without doors — exactly the world
//! that save was written in.

use serde::{Deserialize, Serialize};

use crate::rng::Rng64;
use crate::sim::Sim;
use crate::traversal::{Chart, Direction, Grid, MAX_GRID_TILES, Phase, Traversal, TraversalParts};

/// The save format version this build writes and the newest it
/// reads.
pub const SAVE_FORMAT_VERSION: u32 = 1;

/// The S0 placeholder grid edge, in tiles: the bounds a legacy
/// walker snapshot was written against.
const LEGACY_GRID_TILES: i32 = 8;
/// The S0 placeholder glide length, in ticks: the bound a legacy
/// walker snapshot's glide progress was written against.
const LEGACY_GLIDE_TICKS: u32 = 16;

/// The save file: a format version plus the core snapshot. Every
/// field below the version carries a serde default (additive
/// discipline).
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct SaveEnvelope {
    /// Format version of the writer. Required: a save without one
    /// is not a save of this programme.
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

    /// Validates the envelope's version against this build. A
    /// version from a newer build is rejected (never silently
    /// downgraded); 0 is not a version this programme has ever
    /// written.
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

/// The simulation snapshot inside the envelope. All fields default,
/// so saves from earlier S-stages load whole as fields are added.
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
    /// Legacy S0 walker snapshot. Read only for conversion (see
    /// the module docs); saves this build writes leave it
    /// defaulted and carry the traversal snapshot instead.
    pub walker: WalkerSave,
    /// Traversal snapshot (S3 rung 1, additive).
    pub traversal: TraversalSave,
}

/// The S0 walker portion of a snapshot (mirrors the retired
/// placeholder walker's parts). Retained so S0-era saves still
/// load: the restore path validates it under the S0 invariants and
/// converts it (see [`restore_legacy_walker`]).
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

/// The traversal portion of a snapshot (mirrors the traversal
/// system's parts). `present` distinguishes a save this build
/// wrote (snapshot authoritative) from an S0-era save (walker
/// section authoritative, converted at restore).
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct TraversalSave {
    /// Whether this snapshot was written by an S3+ build.
    pub present: bool,
    /// Grid width, in tiles.
    pub grid_width_tiles: u32,
    /// Grid height, in tiles.
    pub grid_height_tiles: u32,
    /// Wall bitset words (64 for a maximal grid).
    pub wall_bits: Vec<u64>,
    /// Door bitset words (64 for a maximal grid). Empty in saves
    /// written before doors existed (S3 rung 1); empty reads as a
    /// world without doors.
    pub door_bits: Vec<u64>,
    /// Door-class bitset words (set = class B). Same vintage rule
    /// as `door_bits`.
    pub door_class_b_bits: Vec<u64>,
    /// Door open-state bitset words. Same vintage rule as
    /// `door_bits`.
    pub door_open_bits: Vec<u64>,
    /// Party cell x.
    pub cell_x: i32,
    /// Party cell y.
    pub cell_y: i32,
    /// Party facing (the pre-turn facing while a turn is in
    /// flight).
    pub facing: Direction,
    /// The phase in flight.
    pub phase: PhaseSave,
    /// Chart bytes: one code per grid cell, row-major.
    pub chart: Vec<u8>,
}

/// The phase portion of a traversal snapshot: a kind tag plus the
/// fields the kind carries (the restore path validates the
/// combination; surplus fields are ignored).
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct PhaseSave {
    /// Which phase this snapshot holds.
    pub kind: PhaseKind,
    /// Stepping: the glide direction. Turning: the target facing.
    /// Door-wait: the pending step's direction.
    pub dir: Direction,
    /// Stepping / turning: ticks elapsed in the phase.
    pub progress_ticks: u32,
    /// Move-wait / settling / door-wait: ticks remaining in the
    /// phase.
    pub remaining_ticks: u32,
}

/// The phase kinds a [`PhaseSave`] can name.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum PhaseKind {
    /// At rest.
    #[default]
    Idle,
    /// Gliding.
    Stepping,
    /// Post-glide wait.
    MoveWait,
    /// Rotating.
    Turning,
    /// Post-rotate settle.
    Settling,
    /// Waiting out a closed door's timing class.
    DoorWait,
}

impl PhaseSave {
    /// Maps the snapshot to the machine's phase (the combination
    /// is validated by the traversal restore, not here).
    fn to_phase(&self) -> Phase {
        match self.kind {
            PhaseKind::Idle => Phase::Idle,
            PhaseKind::Stepping => Phase::Stepping {
                dir: self.dir,
                progress_ticks: self.progress_ticks,
            },
            PhaseKind::MoveWait => Phase::MoveWait {
                remaining_ticks: self.remaining_ticks,
            },
            PhaseKind::Turning => Phase::Turning {
                target: self.dir,
                progress_ticks: self.progress_ticks,
            },
            PhaseKind::Settling => Phase::Settling {
                remaining_ticks: self.remaining_ticks,
            },
            PhaseKind::DoorWait => Phase::DoorWait {
                dir: self.dir,
                remaining_ticks: self.remaining_ticks,
            },
        }
    }

    /// Snapshots the machine's phase.
    fn from_phase(phase: Phase) -> Self {
        match phase {
            Phase::Idle => Self {
                kind: PhaseKind::Idle,
                ..Self::default()
            },
            Phase::Stepping {
                dir,
                progress_ticks,
            } => Self {
                kind: PhaseKind::Stepping,
                dir,
                progress_ticks,
                remaining_ticks: 0,
            },
            Phase::MoveWait { remaining_ticks } => Self {
                kind: PhaseKind::MoveWait,
                dir: Direction::default(),
                progress_ticks: 0,
                remaining_ticks,
            },
            Phase::Turning {
                target,
                progress_ticks,
            } => Self {
                kind: PhaseKind::Turning,
                dir: target,
                progress_ticks,
                remaining_ticks: 0,
            },
            Phase::Settling { remaining_ticks } => Self {
                kind: PhaseKind::Settling,
                dir: Direction::default(),
                progress_ticks: 0,
                remaining_ticks,
            },
            Phase::DoorWait {
                dir,
                remaining_ticks,
            } => Self {
                kind: PhaseKind::DoorWait,
                dir,
                progress_ticks: 0,
                remaining_ticks,
            },
        }
    }
}

/// Ways a save can fail to restore.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveError {
    /// Version 0 — never written by this programme.
    InvalidVersion {
        /// The version found in the save.
        found: u32,
    },
    /// The save was written by a newer format than this build
    /// reads.
    UnsupportedVersion {
        /// The version found in the save.
        found: u32,
        /// The newest version this build reads.
        supported: u32,
    },
    /// The stored RNG state is the invalid zero state.
    InvalidRngState,
    /// The legacy walker snapshot violates the S0 invariants
    /// (out-of-grid cell, impossible glide), or names a cell the
    /// S3 placeholder world has since walled.
    InvalidWalkerState,
    /// The traversal snapshot violates the traversal invariants
    /// (bad dimensions, corrupt bitset or chart, impossible
    /// phase).
    InvalidTraversalState,
}

impl Sim {
    /// Snapshots the simulation into a save envelope at the
    /// current format version.
    pub fn to_save(&self) -> SaveEnvelope {
        let traversal = self.traversal();
        let grid = traversal.grid();
        let (cell_x, cell_y) = traversal.cell();
        SaveEnvelope::new(CoreSave {
            seed: self.seed(),
            tick: self.tick(),
            rng_state: self.rng_state(),
            rng_trace: self.rng_trace(),
            walker: WalkerSave::default(),
            traversal: TraversalSave {
                present: true,
                grid_width_tiles: grid.width_tiles(),
                grid_height_tiles: grid.height_tiles(),
                wall_bits: grid.wall_bits().to_vec(),
                door_bits: grid.door_bits().to_vec(),
                door_class_b_bits: grid.door_class_b_bits().to_vec(),
                door_open_bits: traversal.door_open_bits().to_vec(),
                cell_x,
                cell_y,
                facing: traversal.facing(),
                phase: PhaseSave::from_phase(traversal.phase()),
                chart: traversal.chart().bytes().to_vec(),
            },
        })
    }

    /// Restores a simulation from an envelope. Every part is
    /// validated before any state is built: a corrupt save is a
    /// typed error, never a panic and never a half-restored
    /// simulation.
    pub fn from_save(envelope: &SaveEnvelope) -> Result<Self, SaveError> {
        envelope.validate_version()?;
        let core = &envelope.core;
        let rng = Rng64::from_state(core.rng_state).ok_or(SaveError::InvalidRngState)?;
        let traversal = if core.traversal.present {
            restore_traversal(&core.traversal).ok_or(SaveError::InvalidTraversalState)?
        } else {
            restore_legacy_walker(&core.walker).ok_or(SaveError::InvalidWalkerState)?
        };
        Ok(Self::from_parts(
            core.seed,
            core.tick,
            rng,
            core.rng_trace,
            traversal,
        ))
    }
}

/// Rebuilds the traversal system from its snapshot, validating the
/// grid, the chart, and the phase combination.
fn restore_traversal(save: &TraversalSave) -> Option<Traversal> {
    if save.wall_bits.len() != MAX_GRID_TILES / 64 {
        return None;
    }
    let mut wall_bits = [0u64; MAX_GRID_TILES / 64];
    wall_bits.copy_from_slice(&save.wall_bits);
    let door_bits = door_words(&save.door_bits)?;
    let door_class_b_bits = door_words(&save.door_class_b_bits)?;
    let door_open_bits = door_words(&save.door_open_bits)?;
    let grid = Grid::from_bits(
        save.grid_width_tiles,
        save.grid_height_tiles,
        wall_bits,
        door_bits,
        door_class_b_bits,
    )?;
    let chart = Chart::from_bytes(save.grid_width_tiles, save.grid_height_tiles, &save.chart)?;
    Traversal::from_parts(TraversalParts {
        grid,
        chart,
        cell_x: save.cell_x,
        cell_y: save.cell_y,
        facing: save.facing,
        phase: save.phase.to_phase(),
        door_open_bits,
    })
}

/// Reads one door word vector under the additive-vintage rule: an
/// empty vector (a save written before doors existed) reads as
/// all-zero words; a full 64-word vector is taken as written; any
/// other length is corrupt.
fn door_words(words: &[u64]) -> Option<[u64; MAX_GRID_TILES / 64]> {
    if words.is_empty() {
        return Some([0; MAX_GRID_TILES / 64]);
    }
    if words.len() != MAX_GRID_TILES / 64 {
        return None;
    }
    let mut out = [0u64; MAX_GRID_TILES / 64];
    out.copy_from_slice(words);
    Some(out)
}

/// Converts an S0-era walker snapshot into the traversal model.
/// The snapshot is first validated under the S0 invariants it was
/// written against (cell inside the wall-less 8 x 8 placeholder
/// grid; glide progress below the 16-tick placeholder glide; a
/// glide's target inside the grid). Conversion then places the
/// party standing at the saved cell with its saved facing in the
/// S3 placeholder world, spawn reveal applied: the placeholder
/// glide has no counterpart in the real model, so an in-flight
/// legacy glide restores as standing (the cell is the glide's
/// origin — no partial crossing is invented), and a legacy cell
/// the S3 world has since walled (its perimeter) is rejected.
fn restore_legacy_walker(save: &WalkerSave) -> Option<Traversal> {
    if !(0..LEGACY_GRID_TILES).contains(&save.cell_x)
        || !(0..LEGACY_GRID_TILES).contains(&save.cell_y)
    {
        return None;
    }
    match save.glide_dir {
        None => {
            if save.glide_progress_ticks != 0 {
                return None;
            }
        }
        Some(dir) => {
            if save.glide_progress_ticks >= LEGACY_GLIDE_TICKS {
                return None;
            }
            let (dx, dy) = dir.delta();
            if !(0..LEGACY_GRID_TILES).contains(&(save.cell_x + dx))
                || !(0..LEGACY_GRID_TILES).contains(&(save.cell_y + dy))
            {
                return None;
            }
        }
    }
    let grid = Grid::placeholder();
    if !grid.is_free(save.cell_x, save.cell_y) {
        return None;
    }
    Some(Traversal::new(grid, save.cell_x, save.cell_y, save.facing))
}

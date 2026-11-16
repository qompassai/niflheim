//! The simulation kernel: owns the placeholder walker and the RNG and
//! advances strictly by explicit tick calls. A `Sim` is a pure function
//! of (seed, inputs): it reads no clock, no environment, and no global
//! state, so a transcript replay is exact on any machine (SPEC
//! sections 4-5).

use serde::{Deserialize, Serialize};

use crate::rng::Rng64;
use crate::walker::{Direction, GridWalker};

/// Placeholder spawn cell (the real traversal system owns spawning
/// from S3; S0 needs one fixed, central cell).
const SPAWN_CELL: (i32, i32) = (3, 3);

/// One tick of player intent. A transcript is a sequence of these, one
/// per tick (SPEC section 5 replay substrate).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum Input {
    /// No action this tick.
    Wait,
    /// Attempt to step one tile in the given direction.
    Step(Direction),
}

/// A 64-bit FNV-1a fingerprint of the full simulation state, over the
/// canonical byte layout documented on [`Sim::state_hash`]. Two states
/// with the same hash are treated as identical by the replay gates.
pub type StateHash = u64;

/// FNV-1a 64 offset basis.
const FNV_OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
/// FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// The deterministic simulation.
///
/// Tick contract, in order, per [`Sim::step`] call:
/// 1. the input is applied (an accepted step starts a glide);
/// 2. the walker advances one tick (a glide started this tick advances
///    too, so a crossing consumes exactly `GLIDE_TICKS_PER_TILE` ticks
///    including the issuing tick);
/// 3. one RNG draw folds into the kernel entropy trace — S0's proof
///    that the RNG stream is part of the deterministic state (future
///    systems draw from the same stream);
/// 4. the tick counter increments.
pub struct Sim {
    seed: u64,
    tick: u64,
    rng: Rng64,
    rng_trace: u64,
    walker: GridWalker,
}

impl Sim {
    /// Creates a simulation at tick 0 from `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            tick: 0,
            rng: Rng64::new(seed),
            rng_trace: 0,
            walker: GridWalker::new(SPAWN_CELL.0, SPAWN_CELL.1),
        }
    }

    /// Restores a simulation from validated parts (the save layer's
    /// constructor; all parts were validated by the caller).
    pub(crate) fn from_parts(
        seed: u64,
        tick: u64,
        rng: Rng64,
        rng_trace: u64,
        walker: GridWalker,
    ) -> Self {
        Self {
            seed,
            tick,
            rng,
            rng_trace,
            walker,
        }
    }

    /// The seed this simulation was created (or restored) with.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Ticks elapsed since creation.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The placeholder walker (read-only; systems mutate via `step`).
    pub fn walker(&self) -> &GridWalker {
        &self.walker
    }

    /// Raw RNG state, for save snapshots.
    pub(crate) fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// The kernel entropy trace, for save snapshots.
    pub(crate) fn rng_trace(&self) -> u64 {
        self.rng_trace
    }

    /// Advances the simulation by exactly one tick under `input`
    /// (see the type-level contract for the per-tick order).
    pub fn step(&mut self, input: Input) {
        if let Input::Step(dir) = input {
            self.walker.try_step(dir);
        }
        self.walker.advance_tick();
        self.rng_trace = self.rng_trace.wrapping_add(self.rng.next_u64());
        self.tick += 1;
    }

    /// Runs a whole input slice, one input per tick, and returns the
    /// final state hash.
    pub fn run(&mut self, inputs: &[Input]) -> StateHash {
        for &input in inputs {
            self.step(input);
        }
        self.state_hash()
    }

    /// The state hash: FNV-1a 64 over this canonical byte layout, in
    /// order, all integers little-endian — seed (8), tick (8), RNG
    /// state (8), RNG trace (8), walker cell x (4), cell y (4),
    /// facing code (1), glide direction code (1, 0xFF when standing),
    /// glide progress ticks (4). The layout is a contract: changing it
    /// changes every recorded transcript hash.
    pub fn state_hash(&self) -> StateHash {
        let mut bytes = [0u8; 46];
        bytes[0..8].copy_from_slice(&self.seed.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.tick.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.rng.state().to_le_bytes());
        bytes[24..32].copy_from_slice(&self.rng_trace.to_le_bytes());
        let (cell_x, cell_y) = self.walker.cell();
        bytes[32..36].copy_from_slice(&cell_x.to_le_bytes());
        bytes[36..40].copy_from_slice(&cell_y.to_le_bytes());
        bytes[40] = self.walker.facing().code();
        bytes[41] = self.walker.glide_direction().map_or(0xFF, Direction::code);
        bytes[42..46].copy_from_slice(&self.walker.glide_progress_ticks().to_le_bytes());
        fnv1a(&bytes)
    }
}

/// FNV-1a 64 over `bytes`. Chosen for stability, not collision
/// resistance: replay gates compare states inside one programme, and
/// the algorithm must never change under a recorded transcript.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

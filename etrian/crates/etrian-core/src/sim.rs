//! The simulation kernel: owns the traversal system, the FOE
//! system, and the RNG and advances strictly by explicit tick
//! calls. A `Sim` is a pure function of (seed, inputs): it reads
//! no clock, no environment, and no global state, so a transcript
//! replay is exact on any machine (SPEC sections 4-5).

use serde::{Deserialize, Serialize};

use crate::foe::{Encounter, FoePhaseReport, Foes};
use crate::rng::Rng64;
use crate::traversal::{Direction, Grid, InputOutcome, Phase, Traversal, Turn};

/// Placeholder spawn cell (the real traversal system owns spawning
/// from data at later stages; S3 rung 1 needs one fixed, central
/// cell of the placeholder world).
const SPAWN_CELL: (i32, i32) = (3, 3);

/// One tick of player intent. A transcript is a sequence of these,
/// one per tick (SPEC section 5 replay substrate).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum Input {
    /// No action this tick.
    Wait,
    /// Attempt to step one tile in the given (absolute) direction.
    /// Stepping never changes facing.
    Step(Direction),
    /// Attempt a quarter turn in the given direction.
    Turn(Turn),
}

/// A 64-bit FNV-1a fingerprint of the full simulation state, over
/// the canonical byte layout documented on [`Sim::state_hash`].
/// Two states with the same hash are treated as identical by the
/// replay gates.
pub type StateHash = u64;

/// FNV-1a 64 offset basis.
const FNV_OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
/// FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// The deterministic simulation.
///
/// Tick contract, in order, per [`Sim::step`] call:
/// 1. the input is evaluated against the traversal machine (an
///    accepted action starts its phase; a blocked or rejected
///    action changes nothing) and its typed outcome is returned;
/// 2. the traversal machine advances one tick (a phase started this
///    tick advances too, so a crossing consumes exactly
///    `STEP_TICKS_PER_TILE` ticks including the issuing tick);
/// 3. if that advance returned the step cycle to rest after a tile
///    change (the post-glide wait expiring), the FOE phase resolves
///    once, against the settled party cell (the FOE spec's step
///    clock) — turns, blocked steps, and rejected inputs never
///    reach this step;
/// 4. one RNG draw folds into the kernel entropy trace — S0's proof
///    that the RNG stream is part of the deterministic state
///    (future systems draw from the same stream);
/// 5. the tick counter increments.
pub struct Sim {
    seed: u64,
    tick: u64,
    rng: Rng64,
    rng_trace: u64,
    traversal: Traversal,
    foes: Foes,
    encounters: Vec<Encounter>,
    last_foe_phase: Option<FoePhaseReport>,
}

impl Sim {
    /// Creates a simulation at tick 0 from `seed`, the party
    /// standing at the placeholder world's spawn cell, facing
    /// north, with the placeholder world's FOEs (the FOE spec's
    /// fixture assignment).
    pub fn new(seed: u64) -> Self {
        let traversal = Traversal::new(
            Grid::placeholder(),
            SPAWN_CELL.0,
            SPAWN_CELL.1,
            Direction::North,
        );
        // The fixture is authored against this exact grid and
        // validated by the FOE spec's tests; a failure here is a
        // broken fixture, not external data.
        let foes = Foes::new(&Foes::placeholder_specs(), &traversal)
            .expect("placeholder FOE fixture validates against the placeholder world");
        Self {
            seed,
            tick: 0,
            rng: Rng64::new(seed),
            rng_trace: 0,
            traversal,
            foes,
            encounters: Vec::new(),
            last_foe_phase: None,
        }
    }

    /// Restores a simulation from validated parts (the save layer's
    /// constructor; all parts were validated by the caller). The
    /// encounter log and the latest phase report are run history,
    /// not state: a restored simulation starts both empty.
    pub(crate) fn from_parts(
        seed: u64,
        tick: u64,
        rng: Rng64,
        rng_trace: u64,
        traversal: Traversal,
        foes: Foes,
    ) -> Self {
        Self {
            seed,
            tick,
            rng,
            rng_trace,
            traversal,
            foes,
            encounters: Vec::new(),
            last_foe_phase: None,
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

    /// The traversal system (read-only; systems mutate via `step`).
    pub fn traversal(&self) -> &Traversal {
        &self.traversal
    }

    /// The FOE system (read-only; it advances via `step`).
    pub fn foes(&self) -> &Foes {
        &self.foes
    }

    /// Every encounter this run has triggered, in tick order.
    pub fn encounters(&self) -> &[Encounter] {
        &self.encounters
    }

    /// The most recent FOE phase's report, if a phase has resolved.
    pub fn last_foe_phase(&self) -> Option<&FoePhaseReport> {
        self.last_foe_phase.as_ref()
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
    /// (see the type-level contract for the per-tick order) and
    /// returns the input's typed outcome.
    pub fn step(&mut self, input: Input) -> InputOutcome {
        let outcome = match input {
            Input::Wait => InputOutcome::Accepted,
            Input::Step(dir) => self.traversal.try_step(dir),
            Input::Turn(turn) => self.traversal.try_turn(turn),
        };
        // The step cycle returns to rest after a tile change exactly
        // when a post-glide wait with one tick left expires (the
        // wait is entered only from a completed glide, and a door
        // step's glide ends in the same wait — one phase per step,
        // however the step was composed).
        let step_completes = matches!(
            self.traversal.phase(),
            Phase::MoveWait { remaining_ticks: 1 }
        );
        self.traversal.advance_tick();
        if step_completes {
            debug_assert!(!self.traversal.is_busy());
            let report = self.foes.resolve_phase(&self.traversal, self.tick);
            if let Some(encounter) = report.encounter {
                self.encounters.push(encounter);
            }
            self.last_foe_phase = Some(report);
        }
        self.rng_trace = self.rng_trace.wrapping_add(self.rng.next_u64());
        self.tick += 1;
        outcome
    }

    /// Runs a whole input slice, one input per tick, and returns
    /// the final state hash.
    pub fn run(&mut self, inputs: &[Input]) -> StateHash {
        for &input in inputs {
            self.step(input);
        }
        self.state_hash()
    }

    /// The state hash: FNV-1a 64 over this canonical byte layout,
    /// in order, all integers little-endian — seed (8), tick (8),
    /// RNG state (8), RNG trace (8), grid width (4), grid height
    /// (4), wall bitset (512), door bitset (512), door-class
    /// bitset (512), party cell x (4), cell y (4), facing code
    /// (1), phase tag (1: 0 idle, 1 stepping, 2 move-wait,
    /// 3 turning, 4 settling, 5 door-wait) plus the phase payload
    /// (stepping: direction code (1) + progress ticks (4);
    /// move-wait: remaining ticks (4); turning: target code (1) +
    /// progress ticks (4); settling: remaining ticks (4);
    /// door-wait: direction code (1) + remaining ticks (4); idle:
    /// none), then the chart bytes (one code per cell, row-major),
    /// then the door open-state bitset (512), then the FOE section
    /// (S4 rung 1): phase count (4), clock hour (1), clock step
    /// (1), FOE count (4), then per FOE in index order — id (4),
    /// cell (4 + 4), old cell (4 + 4), born cell (4 + 4), facing
    /// code (1), route length (1) and each waypoint (4 + 4),
    /// route index (1), chasing (1), asleep (1), engaged (1),
    /// total turn (4), AI mode turn (4), speed code (1), schedule
    /// present (1) and, when present, sleep hour (1) + wake hour
    /// (1), born hour (1), born minute (1). The layout is a
    /// contract: changing it changes every recorded transcript
    /// hash. (The S0 placeholder layout was superseded when S3
    /// rung 1 replaced the placeholder walker with the traversal
    /// system, and extended with the door words at S3 rung 2 and
    /// the FOE section at S4 rung 1; earlier transcripts were
    /// programme-internal test fixtures, not shipped data.)
    pub fn state_hash(&self) -> StateHash {
        let mut hash = Fnv1a::new();
        hash.write_u64(self.seed);
        hash.write_u64(self.tick);
        hash.write_u64(self.rng.state());
        hash.write_u64(self.rng_trace);
        let grid = self.traversal.grid();
        hash.write_u32(grid.width_tiles());
        hash.write_u32(grid.height_tiles());
        for word in grid.wall_bits() {
            hash.write_u64(*word);
        }
        for word in grid.door_bits() {
            hash.write_u64(*word);
        }
        for word in grid.door_class_b_bits() {
            hash.write_u64(*word);
        }
        let (cell_x, cell_y) = self.traversal.cell();
        hash.write_i32(cell_x);
        hash.write_i32(cell_y);
        hash.write_u8(self.traversal.facing().code());
        match self.traversal.phase() {
            Phase::Idle => hash.write_u8(0),
            Phase::Stepping {
                dir,
                progress_ticks,
            } => {
                hash.write_u8(1);
                hash.write_u8(dir.code());
                hash.write_u32(progress_ticks);
            }
            Phase::MoveWait { remaining_ticks } => {
                hash.write_u8(2);
                hash.write_u32(remaining_ticks);
            }
            Phase::Turning {
                target,
                progress_ticks,
            } => {
                hash.write_u8(3);
                hash.write_u8(target.code());
                hash.write_u32(progress_ticks);
            }
            Phase::Settling { remaining_ticks } => {
                hash.write_u8(4);
                hash.write_u32(remaining_ticks);
            }
            Phase::DoorWait {
                dir,
                remaining_ticks,
            } => {
                hash.write_u8(5);
                hash.write_u8(dir.code());
                hash.write_u32(remaining_ticks);
            }
        }
        hash.write(self.traversal.chart().bytes());
        for word in self.traversal.door_open_bits() {
            hash.write_u64(*word);
        }
        hash.write_u32(self.foes.phase_count());
        let clock = self.foes.clock();
        hash.write_u8(clock.hour());
        hash.write_u8(clock.step());
        hash.write_u32(self.foes.len() as u32);
        for foe in self.foes.iter() {
            hash.write_u32(foe.id());
            let (x, y) = foe.cell();
            hash.write_i32(x);
            hash.write_i32(y);
            let (x, y) = foe.old_cell();
            hash.write_i32(x);
            hash.write_i32(y);
            let (x, y) = foe.born_cell();
            hash.write_i32(x);
            hash.write_i32(y);
            hash.write_u8(foe.facing().code());
            hash.write_u8(foe.route().len() as u8);
            for &(x, y) in foe.route() {
                hash.write_i32(x);
                hash.write_i32(y);
            }
            hash.write_u8(foe.route_index() as u8);
            hash.write_u8(u8::from(foe.is_chasing()));
            hash.write_u8(u8::from(foe.is_asleep()));
            hash.write_u8(u8::from(foe.is_engaged()));
            hash.write_u32(foe.total_turn());
            hash.write_u32(foe.ai_mode_turn());
            hash.write_u8(foe.speed().code());
            match foe.sleep_schedule() {
                Some(schedule) => {
                    hash.write_u8(1);
                    hash.write_u8(schedule.sleep_hour);
                    hash.write_u8(schedule.wake_hour);
                }
                None => hash.write_u8(0),
            }
            hash.write_u8(foe.born_hour());
            hash.write_u8(foe.born_min());
        }
        hash.finish()
    }
}

/// FNV-1a 64, fed incrementally. Chosen for stability, not
/// collision resistance: replay gates compare states inside one
/// programme, and the algorithm must never change under a recorded
/// transcript.
struct Fnv1a {
    hash: u64,
}

impl Fnv1a {
    fn new() -> Self {
        Self {
            hash: FNV_OFFSET_BASIS,
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(FNV_PRIME);
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write(&value.to_le_bytes());
    }

    fn write_u32(&mut self, value: u32) {
        self.write(&value.to_le_bytes());
    }

    fn write_i32(&mut self, value: i32) {
        self.write(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.write(&value.to_le_bytes());
    }

    fn finish(self) -> u64 {
        self.hash
    }
}

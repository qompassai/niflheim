//! FOE simulation (S4 rung 1), implemented from
//! `etrian/specs/foe-simulation.md`: routes, chase, sleep, A* over
//! chips, and the encounter trigger.
//!
//! The FOE phase resolves once per completed party tile-step (the
//! spec's step clock, INFERENCE): the kernel calls
//! [`Foes::resolve_phase`] on the tick the traversal step cycle
//! returns to rest after a tile change. Turns and blocked steps never
//! reach it. Everything here is integer-only and bounded: at most
//! [`MAX_FOES`] FOEs, at most [`MAX_ROUTE_POINTS`] waypoints each, and
//! every A* search closes each grid cell at most once.
//!
//! Evidence classes (spec): the FOE fields are SERIALIZED names; the
//! rules are INFERENCE; the three numbers the rules need are PROXY
//! (`proxies.md` rows 8-10) and are asserted as proxies in the tests.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};

use crate::traversal::{Direction, MAX_GRID_TILES, Traversal};

/// FOEs per world: the serialized FoeManager template carries 16
/// `EnemyObj` slots (SERIALIZED; spec, "The FOE state model").
pub const MAX_FOES: usize = 16;

/// Waypoints per route: an engineering bound of the core
/// (PLACEHOLDER; the originals' route records are variable-length).
pub const MAX_ROUTE_POINTS: usize = 32;

/// FOE sight range along a shared row or column, in tiles.
/// PROXY (`proxies.md` row 8) — a tuned stand-in, not a measured value.
pub const FOE_SIGHT_RANGE_TILES: i32 = 4;

/// Consecutive FOE phases without sight after which a chase is
/// abandoned. PROXY (`proxies.md` row 9).
pub const FOE_LOSE_SIGHT_PHASES: u32 = 3;

/// Completed party steps per game hour. PROXY (`proxies.md` row 10).
pub const STEPS_PER_GAME_HOUR: u8 = 6;

/// Hours in a game day.
pub const HOURS_PER_DAY: u8 = 24;

/// Minutes in a game hour (bound for the carried `BornMin`).
const MINUTES_PER_HOUR: u8 = 60;

/// A* node flags, mirroring the census enum `FEnemyAStar.AStarFlag`
/// (`FG_NONE = 0`, `FG_OPEN = 1`, `FG_CLOSE = 2`, CODE-IMMEDIATE).
const FG_NONE: u8 = 0;
const FG_OPEN: u8 = 1;
const FG_CLOSE: u8 = 2;

/// Sentinel for "no parent" in the A* scratch arrays.
const NO_NODE: u16 = u16::MAX;

/// The fixed A* neighbour expansion order (spec, "A* over chips").
const NEIGHBOUR_ORDER: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// A FOE's speed: authored data (spec, "Speed").
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum FoeSpeed {
    /// One tile per FOE phase.
    #[default]
    Normal,
    /// Two tiles per FOE phase.
    Double,
}

impl FoeSpeed {
    /// Tiles moved per FOE phase.
    pub fn tiles_per_phase(self) -> u8 {
        match self {
            FoeSpeed::Normal => 1,
            FoeSpeed::Double => 2,
        }
    }

    /// Stable byte code for the canonical state-hash layout.
    pub(crate) fn code(self) -> u8 {
        match self {
            FoeSpeed::Normal => 0,
            FoeSpeed::Double => 1,
        }
    }
}

/// A FOE's sleep schedule: when the clock enters `wake_hour` a
/// sleeping FOE wakes; when it enters `sleep_hour` an awake FOE falls
/// asleep (spec, "Sleep"). The hours are distinct, each 0-23.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct SleepSchedule {
    /// The hour at which the FOE falls asleep.
    pub sleep_hour: u8,
    /// The hour at which the FOE wakes.
    pub wake_hour: u8,
}

impl SleepSchedule {
    /// Whether both hours are in range and distinct.
    fn is_valid(self) -> bool {
        self.sleep_hour < HOURS_PER_DAY
            && self.wake_hour < HOURS_PER_DAY
            && self.sleep_hour != self.wake_hour
    }
}

/// The game clock: an hour of the day and a step within the hour.
/// One FOE phase advances it one step (spec, "The step clock").
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GameClock {
    hour: u8,
    step: u8,
}

impl GameClock {
    /// Hour of the day, 0-23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// Completed steps within the hour, `0..STEPS_PER_GAME_HOUR`.
    pub fn step(self) -> u8 {
        self.step
    }

    /// Restores a clock; `None` out of range.
    pub(crate) fn from_parts(hour: u8, step: u8) -> Option<Self> {
        (hour < HOURS_PER_DAY && step < STEPS_PER_GAME_HOUR).then_some(Self { hour, step })
    }

    /// Advances one step; returns the hour entered when the hour
    /// rolls over.
    fn advance(&mut self) -> Option<u8> {
        self.step += 1;
        if self.step < STEPS_PER_GAME_HOUR {
            return None;
        }
        self.step = 0;
        self.hour = (self.hour + 1) % HOURS_PER_DAY;
        Some(self.hour)
    }
}

/// One FOE as authored for a world (the construction route; every
/// field is validated by [`Foes::new`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FoeSpec {
    /// `UniqueId`: distinct per world.
    pub id: u32,
    /// Spawn cell (`BornIdx`).
    pub cell: (i32, i32),
    /// Route waypoints; empty makes a stander.
    pub route: Vec<(i32, i32)>,
    /// Tiles per phase.
    pub speed: FoeSpeed,
    /// `SleepFg` at spawn.
    pub asleep: bool,
    /// Optional wake / sleep schedule.
    pub sleep_schedule: Option<SleepSchedule>,
    /// `BornHour`, carried as data (0-23).
    pub born_hour: u8,
    /// `BornMin`, carried as data (0-59).
    pub born_min: u8,
}

impl FoeSpec {
    /// An awake, normal-speed stander at `cell`, born at 00:00.
    pub fn new(id: u32, cell: (i32, i32)) -> Self {
        Self {
            id,
            cell,
            route: Vec::new(),
            speed: FoeSpeed::Normal,
            asleep: false,
            sleep_schedule: None,
            born_hour: 0,
            born_min: 0,
        }
    }
}

/// Ways world construction can fail (spec, "Construction
/// validation"). Every variant names the offending FOE by id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FoeError {
    /// The party's spawn cell is not a free cell of the grid.
    PartySpawnNotFree {
        /// The cell asked for.
        cell: (i32, i32),
    },
    /// More FOEs than the world can hold.
    TooManyFoes {
        /// FOEs asked for.
        count: usize,
        /// The capacity.
        max: usize,
    },
    /// Two FOEs share a `UniqueId`.
    DuplicateId {
        /// The repeated id.
        id: u32,
    },
    /// A spawn outside the grid.
    SpawnOutOfBounds {
        /// The FOE.
        id: u32,
        /// The spawn cell.
        cell: (i32, i32),
    },
    /// A spawn on a wall cell.
    SpawnOnWall {
        /// The FOE.
        id: u32,
        /// The spawn cell.
        cell: (i32, i32),
    },
    /// A spawn on a door cell.
    SpawnOnDoor {
        /// The FOE.
        id: u32,
        /// The spawn cell.
        cell: (i32, i32),
    },
    /// A spawn on the party's cell.
    SpawnOnParty {
        /// The FOE.
        id: u32,
        /// The spawn cell.
        cell: (i32, i32),
    },
    /// Two FOEs spawned on one cell.
    DuplicateSpawn {
        /// The second FOE on the cell.
        id: u32,
        /// The shared cell.
        cell: (i32, i32),
    },
    /// A route longer than [`MAX_ROUTE_POINTS`].
    RouteTooLong {
        /// The FOE.
        id: u32,
        /// Waypoints asked for.
        len: usize,
        /// The capacity.
        max: usize,
    },
    /// A waypoint outside the grid.
    WaypointOutOfBounds {
        /// The FOE.
        id: u32,
        /// The waypoint's index in the route.
        index: usize,
        /// The waypoint.
        cell: (i32, i32),
    },
    /// A waypoint on a wall cell.
    WaypointOnWall {
        /// The FOE.
        id: u32,
        /// The waypoint's index in the route.
        index: usize,
        /// The waypoint.
        cell: (i32, i32),
    },
    /// A sleep schedule with an hour out of range or equal hours.
    InvalidSleepSchedule {
        /// The FOE.
        id: u32,
    },
    /// A born time out of range.
    InvalidBornTime {
        /// The FOE.
        id: u32,
    },
}

/// One FOE's live state (spec, "The FOE state model"; the template
/// field each core field maps to is named on its accessor).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Foe {
    id: u32,
    cell: (i32, i32),
    old_cell: (i32, i32),
    born_cell: (i32, i32),
    facing: Direction,
    route: [(i32, i32); MAX_ROUTE_POINTS],
    route_len: u8,
    route_idx: u8,
    chasing: bool,
    asleep: bool,
    engaged: bool,
    total_turn: u32,
    ai_mode_turn: u32,
    speed: FoeSpeed,
    sleep_schedule: Option<SleepSchedule>,
    born_hour: u8,
    born_min: u8,
}

/// Validated parts for restoring one [`Foe`] (the save layer's
/// route; checked by [`Foes::from_parts`]).
#[derive(Clone, Debug)]
pub(crate) struct FoeParts {
    pub id: u32,
    pub cell: (i32, i32),
    pub old_cell: (i32, i32),
    pub born_cell: (i32, i32),
    pub facing: Direction,
    pub route: Vec<(i32, i32)>,
    pub route_idx: u32,
    pub chasing: bool,
    pub asleep: bool,
    pub engaged: bool,
    pub total_turn: u32,
    pub ai_mode_turn: u32,
    pub speed: FoeSpeed,
    pub sleep_schedule: Option<SleepSchedule>,
    pub born_hour: u8,
    pub born_min: u8,
}

impl Foe {
    /// `UniqueId`.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// `NowIdxX` / `NowIdxY`.
    pub fn cell(&self) -> (i32, i32) {
        self.cell
    }

    /// `OldIdxX` / `OldIdxY`: the cell before the latest tile move.
    pub fn old_cell(&self) -> (i32, i32) {
        self.old_cell
    }

    /// `BornIdxX` / `BornIdxY`.
    pub fn born_cell(&self) -> (i32, i32) {
        self.born_cell
    }

    /// `DirType`: the direction of the latest tile move.
    pub fn facing(&self) -> Direction {
        self.facing
    }

    /// The authored route.
    pub fn route(&self) -> &[(i32, i32)] {
        &self.route[..self.route_len as usize]
    }

    /// `RouteIdx`: the waypoint the FOE is heading for.
    pub fn route_index(&self) -> usize {
        self.route_idx as usize
    }

    /// `ChaseFg`.
    pub fn is_chasing(&self) -> bool {
        self.chasing
    }

    /// `SleepFg`.
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// `Status` = `E_STAT_BATTLE`: engaged by an encounter, inert
    /// until battle resolution (S5).
    pub fn is_engaged(&self) -> bool {
        self.engaged
    }

    /// `TotalTurn`: FOE phases taken part in.
    pub fn total_turn(&self) -> u32 {
        self.total_turn
    }

    /// `AiModeTurn`: phases in the current mode (in chase mode, the
    /// consecutive phases without sight).
    pub fn ai_mode_turn(&self) -> u32 {
        self.ai_mode_turn
    }

    /// Tiles per phase.
    pub fn speed(&self) -> FoeSpeed {
        self.speed
    }

    /// The sleep schedule, if any.
    pub fn sleep_schedule(&self) -> Option<SleepSchedule> {
        self.sleep_schedule
    }

    /// `BornHour`.
    pub fn born_hour(&self) -> u8 {
        self.born_hour
    }

    /// `BornMin`.
    pub fn born_min(&self) -> u8 {
        self.born_min
    }

    /// This FOE as restore parts (the save layer's route).
    fn to_parts(&self) -> FoeParts {
        FoeParts {
            id: self.id,
            cell: self.cell,
            old_cell: self.old_cell,
            born_cell: self.born_cell,
            facing: self.facing,
            route: self.route().to_vec(),
            route_idx: u32::from(self.route_idx),
            chasing: self.chasing,
            asleep: self.asleep,
            engaged: self.engaged,
            total_turn: self.total_turn,
            ai_mode_turn: self.ai_mode_turn,
            speed: self.speed,
            sleep_schedule: self.sleep_schedule,
            born_hour: self.born_hour,
            born_min: self.born_min,
        }
    }

    /// The route target, advancing `route_idx` first when the FOE
    /// stands on its current waypoint (loop wrap). A route-less FOE
    /// targets its born cell.
    fn route_target(&mut self) -> (i32, i32) {
        if self.route_len == 0 {
            return self.born_cell;
        }
        if self.cell == self.route[self.route_idx as usize] {
            self.route_idx = (self.route_idx + 1) % self.route_len;
        }
        self.route[self.route_idx as usize]
    }

    /// The route point nearest the FOE (least Manhattan distance,
    /// ties to the lowest index); 0 for a route-less FOE.
    fn nearest_route_index(&self) -> u8 {
        let mut best = 0u8;
        let mut best_distance = i32::MAX;
        for (index, &point) in self.route().iter().enumerate() {
            let distance = manhattan(self.cell, point);
            if distance < best_distance {
                best_distance = distance;
                best = index as u8;
            }
        }
        best
    }
}

/// Which side made contact (spec, "The encounter trigger").
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum ContactKind {
    /// The party's completed step landed on the FOE's cell.
    PartySteppedIn,
    /// A FOE's tile move landed on the party's cell.
    FoeSteppedOn,
}

/// A typed encounter: the trigger S5's battle resolution will
/// consume. Recorded in transcripts and re-derived on verify.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct Encounter {
    /// The tick (0-based) whose FOE phase triggered it.
    pub tick: u64,
    /// The FOE's `UniqueId`.
    pub foe_id: u32,
    /// The shared cell.
    pub cell: (i32, i32),
    /// Which side made contact.
    pub contact: ContactKind,
}

/// A sleep-state transition in a phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SleepChange {
    /// The clock entered the FOE's wake hour.
    Woke,
    /// The clock entered the FOE's sleep hour.
    FellAsleep,
}

/// A chase-state transition in a phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChaseChange {
    /// The FOE saw the party and left its route.
    Started,
    /// The FOE went [`FOE_LOSE_SIGHT_PHASES`] phases without sight
    /// and returned to its route.
    Abandoned,
}

/// Why a FOE stopped short of its full tiles this phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HoldReason {
    /// Asleep: no sight, no movement.
    Asleep,
    /// Standing on its target (a post, a stander at home).
    Arrived,
    /// A* found no path to the target: the FOE holds position.
    Unreachable {
        /// The target it could not reach.
        target: (i32, i32),
    },
    /// The path's next cell holds another active FOE.
    BlockedByFoe {
        /// The occupied cell.
        cell: (i32, i32),
    },
}

/// One FOE's part in a phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FoeTurn {
    /// The FOE's `UniqueId`.
    pub foe_id: u32,
    /// A chase transition this phase, if any.
    pub chase_change: Option<ChaseChange>,
    /// Tiles moved this phase.
    pub tiles_moved: u8,
    /// Why it stopped short, if it did.
    pub hold: Option<HoldReason>,
}

/// What one FOE phase did. Derived by replay (not part of the state
/// hash); the kernel keeps the latest one for observers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FoePhaseReport {
    /// The tick (0-based) the phase resolved on.
    pub tick: u64,
    /// The phase's number in this world (1-based).
    pub phase: u32,
    /// Sleep transitions applied at the start of the phase.
    pub sleep_changes: Vec<(u32, SleepChange)>,
    /// The FOEs that took a turn, in index order (engaged FOEs and
    /// FOEs after an encounter take none).
    pub turns: Vec<FoeTurn>,
    /// The encounter that stopped the phase, if any.
    pub encounter: Option<Encounter>,
}

/// All FOEs of a world plus the per-world FOE state (`FoeCtrl`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Foes {
    foes: Vec<Foe>,
    clock: GameClock,
    phase_count: u32,
}

impl Foes {
    /// A world without FOEs (and a clock at 00:00).
    pub fn empty() -> Self {
        Self {
            foes: Vec::new(),
            clock: GameClock::default(),
            phase_count: 0,
        }
    }

    /// Builds a world's FOEs from authored specs, validating every
    /// spec against the traversal's grid and party (spec,
    /// "Construction validation"). Never panics on bad input.
    pub fn new(specs: &[FoeSpec], traversal: &Traversal) -> Result<Self, FoeError> {
        if specs.len() > MAX_FOES {
            return Err(FoeError::TooManyFoes {
                count: specs.len(),
                max: MAX_FOES,
            });
        }
        let grid = traversal.grid();
        let mut foes = Vec::with_capacity(MAX_FOES);
        for spec in specs {
            let id = spec.id;
            let cell = spec.cell;
            if foes.iter().any(|foe: &Foe| foe.id == id) {
                return Err(FoeError::DuplicateId { id });
            }
            if spec.born_hour >= HOURS_PER_DAY || spec.born_min >= MINUTES_PER_HOUR {
                return Err(FoeError::InvalidBornTime { id });
            }
            if spec.sleep_schedule.is_some_and(|s| !s.is_valid()) {
                return Err(FoeError::InvalidSleepSchedule { id });
            }
            if !grid.in_bounds(cell.0, cell.1) {
                return Err(FoeError::SpawnOutOfBounds { id, cell });
            }
            if grid.is_wall(cell.0, cell.1) {
                return Err(FoeError::SpawnOnWall { id, cell });
            }
            if grid.door_class(cell.0, cell.1).is_some() {
                return Err(FoeError::SpawnOnDoor { id, cell });
            }
            if cell == traversal.cell() {
                return Err(FoeError::SpawnOnParty { id, cell });
            }
            if foes.iter().any(|foe: &Foe| foe.cell == cell) {
                return Err(FoeError::DuplicateSpawn { id, cell });
            }
            if spec.route.len() > MAX_ROUTE_POINTS {
                return Err(FoeError::RouteTooLong {
                    id,
                    len: spec.route.len(),
                    max: MAX_ROUTE_POINTS,
                });
            }
            let mut route = [(0, 0); MAX_ROUTE_POINTS];
            for (index, &point) in spec.route.iter().enumerate() {
                if !grid.in_bounds(point.0, point.1) {
                    return Err(FoeError::WaypointOutOfBounds {
                        id,
                        index,
                        cell: point,
                    });
                }
                if grid.is_wall(point.0, point.1) {
                    return Err(FoeError::WaypointOnWall {
                        id,
                        index,
                        cell: point,
                    });
                }
                route[index] = point;
            }
            foes.push(Foe {
                id,
                cell,
                old_cell: cell,
                born_cell: cell,
                facing: Direction::North,
                route,
                route_len: spec.route.len() as u8,
                route_idx: 0,
                chasing: false,
                asleep: spec.asleep,
                engaged: false,
                total_turn: 0,
                ai_mode_turn: 0,
                speed: spec.speed,
                sleep_schedule: spec.sleep_schedule,
                born_hour: spec.born_hour,
                born_min: spec.born_min,
            });
        }
        Ok(Self {
            foes,
            clock: GameClock::default(),
            phase_count: 0,
        })
    }

    /// The placeholder world's FOEs (spec, "Placeholder FOE
    /// assignment" — a test fixture, not evidence): a router on a
    /// south-west loop and an asleep stander in the north-east.
    pub fn placeholder_specs() -> Vec<FoeSpec> {
        let router = FoeSpec {
            route: vec![(2, 5), (2, 6), (1, 6), (1, 5)],
            ..FoeSpec::new(1, (1, 5))
        };
        let sleeper = FoeSpec {
            asleep: true,
            ..FoeSpec::new(2, (6, 1))
        };
        vec![router, sleeper]
    }

    /// Restores FOE state from snapshot parts, validating every
    /// invariant against the restored traversal. `None` on any
    /// violation (corrupt save data is an expected failure).
    pub(crate) fn from_parts(
        parts: Vec<FoeParts>,
        clock: GameClock,
        phase_count: u32,
        traversal: &Traversal,
    ) -> Option<Self> {
        if parts.len() > MAX_FOES {
            return None;
        }
        let grid = traversal.grid();
        let standable = |cell: (i32, i32)| foe_passable(traversal, cell);
        let mut foes: Vec<Foe> = Vec::with_capacity(MAX_FOES);
        for part in parts {
            if foes.iter().any(|foe| foe.id == part.id) {
                return None;
            }
            if !standable(part.cell) || !standable(part.old_cell) {
                return None;
            }
            if manhattan(part.cell, part.old_cell) > 1 {
                return None;
            }
            let born = part.born_cell;
            if !grid.is_free(born.0, born.1) || grid.door_class(born.0, born.1).is_some() {
                return None;
            }
            if part.route.len() > MAX_ROUTE_POINTS {
                return None;
            }
            let route_len = part.route.len() as u32;
            if (route_len == 0 && part.route_idx != 0)
                || (route_len > 0 && part.route_idx >= route_len)
            {
                return None;
            }
            let mut route = [(0, 0); MAX_ROUTE_POINTS];
            for (index, &point) in part.route.iter().enumerate() {
                if !grid.is_free(point.0, point.1) {
                    return None;
                }
                route[index] = point;
            }
            if part.chasing && part.asleep {
                return None;
            }
            if part.sleep_schedule.is_some_and(|s| !s.is_valid()) {
                return None;
            }
            if part.born_hour >= HOURS_PER_DAY || part.born_min >= MINUTES_PER_HOUR {
                return None;
            }
            if !part.engaged && foes.iter().any(|foe| !foe.engaged && foe.cell == part.cell) {
                return None;
            }
            foes.push(Foe {
                id: part.id,
                cell: part.cell,
                old_cell: part.old_cell,
                born_cell: born,
                facing: part.facing,
                route,
                route_len: route_len as u8,
                route_idx: part.route_idx as u8,
                chasing: part.chasing,
                asleep: part.asleep,
                engaged: part.engaged,
                total_turn: part.total_turn,
                ai_mode_turn: part.ai_mode_turn,
                speed: part.speed,
                sleep_schedule: part.sleep_schedule,
                born_hour: part.born_hour,
                born_min: part.born_min,
            });
        }
        Some(Self {
            foes,
            clock,
            phase_count,
        })
    }

    /// Snapshot parts for every FOE, in index order (the save
    /// layer's route; restored through [`Foes::from_parts`]).
    pub(crate) fn foe_parts(&self) -> Vec<FoeParts> {
        self.foes.iter().map(Foe::to_parts).collect()
    }

    /// The FOEs, in index order.
    pub fn iter(&self) -> impl Iterator<Item = &Foe> {
        self.foes.iter()
    }

    /// The FOE at `index`, if any.
    pub fn get(&self, index: usize) -> Option<&Foe> {
        self.foes.get(index)
    }

    /// The FOE with `UniqueId` `id`, if any.
    pub fn by_id(&self, id: u32) -> Option<&Foe> {
        self.foes.iter().find(|foe| foe.id == id)
    }

    /// Number of FOEs.
    pub fn len(&self) -> usize {
        self.foes.len()
    }

    /// Whether the world has no FOEs.
    pub fn is_empty(&self) -> bool {
        self.foes.is_empty()
    }

    /// The game clock.
    pub fn clock(&self) -> GameClock {
        self.clock
    }

    /// `FoeCtrl.Turn`: FOE phases resolved in this world.
    pub fn phase_count(&self) -> u32 {
        self.phase_count
    }

    /// Resolves one FOE phase against the party at rest (spec, in
    /// order): clock advance and sleep transitions; the
    /// party-stepped-in contact check; then each FOE in index order
    /// — sight, chase bookkeeping, and up to its speed in tile
    /// moves, each encounter-checked. An encounter stops the phase.
    /// Bounded: at most `MAX_FOES * 2` A* searches, each closing a
    /// grid cell at most once.
    ///
    /// The kernel ([`crate::Sim`]) is the caller in production: it
    /// invokes this exactly once per completed party tile-step.
    /// The method is public so the differential tests can drive
    /// phases against authored worlds directly.
    pub fn resolve_phase(&mut self, traversal: &Traversal, tick: u64) -> FoePhaseReport {
        self.phase_count = self.phase_count.saturating_add(1);
        let mut report = FoePhaseReport {
            tick,
            phase: self.phase_count,
            sleep_changes: Vec::new(),
            turns: Vec::with_capacity(self.foes.len()),
            encounter: None,
        };

        if let Some(hour) = self.clock.advance() {
            for foe in self.foes.iter_mut().filter(|foe| !foe.engaged) {
                let Some(schedule) = foe.sleep_schedule else {
                    continue;
                };
                if foe.asleep && hour == schedule.wake_hour {
                    foe.asleep = false;
                    foe.ai_mode_turn = 0;
                    report.sleep_changes.push((foe.id, SleepChange::Woke));
                } else if !foe.asleep && hour == schedule.sleep_hour {
                    foe.asleep = true;
                    foe.chasing = false;
                    foe.ai_mode_turn = 0;
                    report.sleep_changes.push((foe.id, SleepChange::FellAsleep));
                }
            }
        }

        let party = traversal.cell();
        if let Some(foe) = self
            .foes
            .iter_mut()
            .find(|foe| !foe.engaged && foe.cell == party)
        {
            foe.engaged = true;
            report.encounter = Some(Encounter {
                tick,
                foe_id: foe.id,
                cell: party,
                contact: ContactKind::PartySteppedIn,
            });
            return report;
        }

        for index in 0..self.foes.len() {
            if self.foes[index].engaged {
                continue;
            }
            let turn = self.take_turn(index, traversal, party);
            report.turns.push(turn);
            let foe = &mut self.foes[index];
            if foe.cell == party {
                foe.engaged = true;
                report.encounter = Some(Encounter {
                    tick,
                    foe_id: foe.id,
                    cell: party,
                    contact: ContactKind::FoeSteppedOn,
                });
                return report;
            }
        }
        report
    }

    /// One FOE's turn: sight and chase bookkeeping, then up to its
    /// speed in tile moves. Stops early on landing on the party's
    /// cell (the caller records the encounter).
    fn take_turn(&mut self, index: usize, traversal: &Traversal, party: (i32, i32)) -> FoeTurn {
        let foe = &mut self.foes[index];
        foe.total_turn = foe.total_turn.saturating_add(1);
        let mut turn = FoeTurn {
            foe_id: foe.id,
            chase_change: None,
            tiles_moved: 0,
            hold: None,
        };
        if foe.asleep {
            turn.hold = Some(HoldReason::Asleep);
            return turn;
        }

        let sees = sees_party(traversal, foe.cell, party);
        if foe.chasing {
            if sees {
                foe.ai_mode_turn = 0;
            } else {
                foe.ai_mode_turn = foe.ai_mode_turn.saturating_add(1);
                if foe.ai_mode_turn >= FOE_LOSE_SIGHT_PHASES {
                    foe.chasing = false;
                    foe.ai_mode_turn = 0;
                    foe.route_idx = foe.nearest_route_index();
                    turn.chase_change = Some(ChaseChange::Abandoned);
                }
            }
        } else if sees {
            foe.chasing = true;
            foe.ai_mode_turn = 0;
            turn.chase_change = Some(ChaseChange::Started);
        } else {
            foe.ai_mode_turn = foe.ai_mode_turn.saturating_add(1);
        }

        for _ in 0..foe_tiles(&self.foes[index]) {
            let foe = &mut self.foes[index];
            let target = if foe.chasing {
                party
            } else {
                foe.route_target()
            };
            let from = foe.cell;
            let dir = match astar_first_step(traversal, from, target) {
                PathStep::Arrived => {
                    turn.hold = Some(HoldReason::Arrived);
                    break;
                }
                PathStep::Unreachable => {
                    turn.hold = Some(HoldReason::Unreachable { target });
                    break;
                }
                PathStep::Step(dir) => dir,
            };
            let (dx, dy) = dir.delta();
            let next = (from.0 + dx, from.1 + dy);
            let occupied = self
                .foes
                .iter()
                .enumerate()
                .any(|(other, foe)| other != index && !foe.engaged && foe.cell == next);
            if occupied {
                turn.hold = Some(HoldReason::BlockedByFoe { cell: next });
                break;
            }
            let foe = &mut self.foes[index];
            foe.old_cell = from;
            foe.cell = next;
            foe.facing = dir;
            turn.tiles_moved += 1;
            if next == party {
                break;
            }
        }
        turn
    }
}

/// Tiles a FOE may move this phase.
fn foe_tiles(foe: &Foe) -> u8 {
    foe.speed.tiles_per_phase()
}

/// Manhattan distance between two cells.
fn manhattan(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
}

/// FOE passability (spec, "A* over chips"): inside the grid, not a
/// wall, and no door or an open door.
pub(crate) fn foe_passable(traversal: &Traversal, cell: (i32, i32)) -> bool {
    let (x, y) = cell;
    traversal.grid().is_free(x, y)
        && (traversal.door_class(x, y).is_none() || traversal.is_door_open(x, y))
}

/// The sight rule (spec, "Chase"): a shared row or column, within
/// [`FOE_SIGHT_RANGE_TILES`], every cell strictly between
/// FOE-passable.
fn sees_party(traversal: &Traversal, foe: (i32, i32), party: (i32, i32)) -> bool {
    if foe.0 != party.0 && foe.1 != party.1 {
        return false;
    }
    let distance = manhattan(foe, party);
    if distance == 0 || distance > FOE_SIGHT_RANGE_TILES {
        return false;
    }
    let step = ((party.0 - foe.0).signum(), (party.1 - foe.1).signum());
    let mut cell = (foe.0 + step.0, foe.1 + step.1);
    while cell != party {
        if !foe_passable(traversal, cell) {
            return false;
        }
        cell = (cell.0 + step.0, cell.1 + step.1);
    }
    true
}

/// The result of a first-step search.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathStep {
    /// The FOE already stands on the target.
    Arrived,
    /// No path exists over FOE-passable chips.
    Unreachable,
    /// The first step of the found path.
    Step(Direction),
}

/// A* over chips (spec, "A* over chips"): Manhattan heuristic, unit
/// costs, neighbours expanded North, East, South, West, the lowest
/// f expanded next with ties to the node pushed first. Each cell is
/// closed at most once (bounded by the grid area); an unreachable
/// target is a typed result, never a hang.
pub(crate) fn astar_first_step(
    traversal: &Traversal,
    start: (i32, i32),
    goal: (i32, i32),
) -> PathStep {
    if start == goal {
        return PathStep::Arrived;
    }
    if !foe_passable(traversal, goal) {
        return PathStep::Unreachable;
    }
    let grid = traversal.grid();
    let width = grid.width_tiles() as i32;
    let area = (grid.width_tiles() * grid.height_tiles()) as usize;
    let index_of = |cell: (i32, i32)| (cell.1 * width + cell.0) as usize;
    let cell_of = |index: usize| ((index as i32) % width, (index as i32) / width);

    let mut g = [u16::MAX; MAX_GRID_TILES];
    let mut parent = [NO_NODE; MAX_GRID_TILES];
    let mut flag = [FG_NONE; MAX_GRID_TILES];
    // (f, push sequence, node): the min-heap pops the lowest f, ties
    // to the earliest push — the first-found tie-break.
    let mut open: BinaryHeap<Reverse<(u32, u32, u16)>> = BinaryHeap::with_capacity(4 * area + 1);
    let mut sequence = 0u32;

    let start_index = index_of(start);
    let goal_index = index_of(goal);
    g[start_index] = 0;
    flag[start_index] = FG_OPEN;
    open.push(Reverse((
        manhattan(start, goal) as u32,
        sequence,
        start_index as u16,
    )));

    let mut closed = 0usize;
    while let Some(Reverse((_, _, node))) = open.pop() {
        let node = node as usize;
        if flag[node] == FG_CLOSE {
            continue;
        }
        flag[node] = FG_CLOSE;
        closed += 1;
        assert!(closed <= area, "A* closed more cells than the grid holds");
        if node == goal_index {
            let mut step = node;
            while parent[step] as usize != start_index {
                step = parent[step] as usize;
            }
            let (sx, sy) = cell_of(step);
            let delta = (sx - start.0, sy - start.1);
            let dir = NEIGHBOUR_ORDER
                .into_iter()
                .find(|dir| dir.delta() == delta)
                .expect("a path's first node is adjacent to its start");
            return PathStep::Step(dir);
        }
        let cell = cell_of(node);
        for dir in NEIGHBOUR_ORDER {
            let (dx, dy) = dir.delta();
            let next = (cell.0 + dx, cell.1 + dy);
            if !foe_passable(traversal, next) {
                continue;
            }
            let next_index = index_of(next);
            if flag[next_index] == FG_CLOSE {
                continue;
            }
            let cost = g[node] + 1;
            if cost < g[next_index] {
                g[next_index] = cost;
                parent[next_index] = node as u16;
                flag[next_index] = FG_OPEN;
                sequence += 1;
                let f = u32::from(cost) + manhattan(next, goal) as u32;
                open.push(Reverse((f, sequence, next_index as u16)));
            }
        }
    }
    PathStep::Unreachable
}

#[cfg(test)]
mod tests {
    use super::{PathStep, astar_first_step};
    use crate::traversal::{Direction, Grid, Traversal};

    /// A perimeter-walled `w` x `h` room with extra interior walls.
    fn room(w: u32, h: u32, extra: &[(i32, i32)]) -> Grid {
        let mut walls: Vec<(i32, i32)> = extra.to_vec();
        for x in 0..w as i32 {
            walls.push((x, 0));
            walls.push((x, h as i32 - 1));
        }
        for y in 0..h as i32 {
            walls.push((0, y));
            walls.push((w as i32 - 1, y));
        }
        Grid::new(w, h, &walls).expect("room is valid")
    }

    /// Validation: on a tie between two shortest paths the first
    /// found wins — (1, 1) to (2, 2) expands East before South, so
    /// the first step is East (hand-traced in the spec's order).
    #[test]
    fn tie_break_is_first_found_in_neighbour_order() {
        let traversal = Traversal::new(room(8, 8, &[]), 6, 6, Direction::North);
        assert_eq!(
            astar_first_step(&traversal, (1, 1), (2, 2)),
            PathStep::Step(Direction::East)
        );
        assert_eq!(
            astar_first_step(&traversal, (2, 2), (1, 1)),
            PathStep::Step(Direction::North)
        );
        assert_eq!(
            astar_first_step(&traversal, (3, 3), (3, 3)),
            PathStep::Arrived
        );
    }

    /// Validation: the path detours around a wall.
    #[test]
    fn path_detours_around_a_wall() {
        // A wall column at x = 3 from y = 1 to 5 leaves only y = 6
        // open; from (2, 1) to (4, 1) the path must go south first.
        let walls = [(3, 1), (3, 2), (3, 3), (3, 4), (3, 5)];
        let traversal = Traversal::new(room(8, 8, &walls), 6, 6, Direction::North);
        assert_eq!(
            astar_first_step(&traversal, (2, 1), (4, 1)),
            PathStep::Step(Direction::South)
        );
    }

    /// Adversarial: an enclosed target, a wall target, and a
    /// largest-grid unreachable search all return Unreachable.
    #[test]
    fn unreachable_targets_are_typed() {
        let walls = [(4, 5), (6, 5), (5, 4), (5, 6)];
        let traversal = Traversal::new(room(8, 8, &walls), 1, 1, Direction::North);
        assert_eq!(
            astar_first_step(&traversal, (1, 1), (5, 5)),
            PathStep::Unreachable
        );
        assert_eq!(
            astar_first_step(&traversal, (1, 1), (0, 0)),
            PathStep::Unreachable
        );

        // 64 x 64 world, target sealed in a corner: the search
        // closes the whole open region and ends.
        let traversal = Traversal::new(room(64, 64, &[(61, 62), (62, 61)]), 1, 1, Direction::North);
        assert_eq!(
            astar_first_step(&traversal, (1, 1), (62, 62)),
            PathStep::Unreachable
        );
    }
}

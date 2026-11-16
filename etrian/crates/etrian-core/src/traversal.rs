//! The traversal system (S3 rung 1): the grid world, the party, and
//! the step/turn state machine, implemented from
//! `etrian/specs/traversal-charting.md`.
//!
//! The machine is a pure function of (tick, inputs): it reads no
//! clock and no environment, and its arithmetic is integer-only —
//! positions are fixed-point thirty-seconds of a tile, the rebuild's
//! tick quantization of the original's deltaTime lerp at the
//! programme's 60 Hz tick (SPEC section 4 determinism law).
//!
//! Tick budgets (spec, with evidence classes):
//! - a step glides for [`STEP_TICKS_PER_TILE`] ticks, then waits
//!   [`MOVE_WAIT_TICKS`] before the machine rests — a 33-tick cycle;
//! - a quarter turn rotates for [`TURN_ROTATE_TICKS`] ticks, then
//!   settles for [`TURN_SETTLE_TICKS`] — a 30-tick cycle;
//! - while any phase is in flight, further actions are rejected with
//!   a typed reason (the dossier's ForbidInput skeleton, section
//!   2.4); a step into a wall or off the grid is blocked in its own
//!   tick and enters no phase.

use serde::{Deserialize, Serialize};

/// Programme tick rate: the dossier's constants are frame counts at
/// 60 fps (DOSSIER section 2.1).
pub const TICKS_PER_SECOND: u32 = 60;

/// Ticks a step spends gliding across one tile: the recovered step
/// duration 32/60 s (CODE-POOL-corroborated, DECODER-REPORT section
/// 4.3), linear, no easing. Not the FOE glide — the 16-frame value
/// in DOSSIER section 3.1 is the FOE presentation idiom (S4) and
/// must never drive the party step (traversal spec, "The step").
pub const STEP_TICKS_PER_TILE: u32 = 32;

/// Ticks the machine waits after a glide before resting: the named
/// getter's floor, 1/60 s. The serialized MoveWaitTime field reads
/// 0; the traversal spec records both values, and the core
/// implements the getter's effective value per the Owner's ruling
/// of 2026-11-15.
pub const MOVE_WAIT_TICKS: u32 = 1;

/// Ticks a quarter turn spends rotating: RotateTime 0.3 s
/// (SERIALIZED, DOSSIER section 2.1).
pub const TURN_ROTATE_TICKS: u32 = 18;

/// Ticks a quarter turn spends settling after the rotate:
/// RotateWaitTime 0.2 s (SERIALIZED, DOSSIER section 2.1).
pub const TURN_SETTLE_TICKS: u32 = 12;

/// Largest grid width, in tiles (bounded world, Tiger Style).
pub const MAX_GRID_WIDTH_TILES: u32 = 64;
/// Largest grid height, in tiles.
pub const MAX_GRID_HEIGHT_TILES: u32 = 64;
/// Largest grid area, in tiles (64 x 64).
pub const MAX_GRID_TILES: usize = (MAX_GRID_WIDTH_TILES * MAX_GRID_HEIGHT_TILES) as usize;
/// Wall bitset words for a maximal grid.
const WALL_WORDS: usize = MAX_GRID_TILES / 64;

/// Placeholder world width, in tiles: the rung-1 test world (a
/// perimeter-walled room). Real floor layouts replace it at the
/// data stages.
pub const PLACEHOLDER_GRID_WIDTH_TILES: u32 = 8;
/// Placeholder world height, in tiles.
pub const PLACEHOLDER_GRID_HEIGHT_TILES: u32 = 8;

/// A cardinal direction on the grid. North is -y (chart convention).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum Direction {
    /// Towards decreasing y.
    #[default]
    North,
    /// Towards increasing x.
    East,
    /// Towards increasing y.
    South,
    /// Towards decreasing x.
    West,
}

impl Direction {
    /// Grid delta `(dx, dy)` of one tile in this direction.
    pub fn delta(self) -> (i32, i32) {
        match self {
            Direction::North => (0, -1),
            Direction::East => (1, 0),
            Direction::South => (0, 1),
            Direction::West => (-1, 0),
        }
    }

    /// Stable byte code for the canonical state-hash layout.
    pub fn code(self) -> u8 {
        match self {
            Direction::North => 0,
            Direction::East => 1,
            Direction::South => 2,
            Direction::West => 3,
        }
    }

    /// The direction 90 degrees to the given side of this one.
    pub fn turned(self, turn: Turn) -> Direction {
        match (self, turn) {
            (Direction::North, Turn::Left) => Direction::West,
            (Direction::North, Turn::Right) => Direction::East,
            (Direction::East, Turn::Left) => Direction::North,
            (Direction::East, Turn::Right) => Direction::South,
            (Direction::South, Turn::Left) => Direction::East,
            (Direction::South, Turn::Right) => Direction::West,
            (Direction::West, Turn::Left) => Direction::South,
            (Direction::West, Turn::Right) => Direction::North,
        }
    }

    /// The direction opposite this one (a 180-degree turn).
    pub fn opposite(self) -> Direction {
        match self {
            Direction::North => Direction::South,
            Direction::East => Direction::West,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
        }
    }
}

/// The side a quarter turn rotates towards.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum Turn {
    /// Counterclockwise (north -> west).
    Left,
    /// Clockwise (north -> east).
    Right,
}

/// Ways grid construction can fail.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GridError {
    /// Width or height outside `1..=MAX_GRID_*_TILES`.
    DimensionsOutOfBounds {
        /// The width asked for.
        width_tiles: u32,
        /// The height asked for.
        height_tiles: u32,
    },
    /// A wall cell outside the grid.
    WallOutOfBounds {
        /// The wall's x.
        x: i32,
        /// The wall's y.
        y: i32,
    },
}

/// The tile world: dimensions plus a wall bitset of fixed capacity
/// ([`MAX_GRID_TILES`] bits). Cells outside the rectangle are not
/// cells at all — movement treats them as walls (see [`Grid::is_free`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Grid {
    width_tiles: u32,
    height_tiles: u32,
    wall_bits: [u64; WALL_WORDS],
}

impl Grid {
    /// Builds a grid from dimensions and a wall list. Validates
    /// before allocating anything beyond the fixed bitset: bad
    /// dimensions or an out-of-grid wall are typed errors.
    pub fn new(
        width_tiles: u32,
        height_tiles: u32,
        walls: &[(i32, i32)],
    ) -> Result<Self, GridError> {
        if !(1..=MAX_GRID_WIDTH_TILES).contains(&width_tiles)
            || !(1..=MAX_GRID_HEIGHT_TILES).contains(&height_tiles)
        {
            return Err(GridError::DimensionsOutOfBounds {
                width_tiles,
                height_tiles,
            });
        }
        let mut grid = Self {
            width_tiles,
            height_tiles,
            wall_bits: [0; WALL_WORDS],
        };
        for &(x, y) in walls {
            if !grid.in_bounds(x, y) {
                return Err(GridError::WallOutOfBounds { x, y });
            }
            grid.set_wall(x, y);
        }
        Ok(grid)
    }

    /// The rung-1 placeholder world: an 8 x 8 room whose perimeter
    /// is wall and whose interior is open floor.
    pub fn placeholder() -> Self {
        let mut grid = Self {
            width_tiles: PLACEHOLDER_GRID_WIDTH_TILES,
            height_tiles: PLACEHOLDER_GRID_HEIGHT_TILES,
            wall_bits: [0; WALL_WORDS],
        };
        let right = PLACEHOLDER_GRID_WIDTH_TILES as i32 - 1;
        let bottom = PLACEHOLDER_GRID_HEIGHT_TILES as i32 - 1;
        for x in 0..=right {
            grid.set_wall(x, 0);
            grid.set_wall(x, bottom);
        }
        for y in 0..=bottom {
            grid.set_wall(0, y);
            grid.set_wall(right, y);
        }
        grid
    }

    /// Restores a grid from a wall bitset (the save layer's route).
    /// Returns `None` on bad dimensions or on bits set beyond the
    /// grid's area (a canonical bitset has none).
    pub(crate) fn from_bits(
        width_tiles: u32,
        height_tiles: u32,
        wall_bits: [u64; WALL_WORDS],
    ) -> Option<Self> {
        if !(1..=MAX_GRID_WIDTH_TILES).contains(&width_tiles)
            || !(1..=MAX_GRID_HEIGHT_TILES).contains(&height_tiles)
        {
            return None;
        }
        let grid = Self {
            width_tiles,
            height_tiles,
            wall_bits,
        };
        let area = grid.area();
        for index in area..MAX_GRID_TILES {
            if grid.bit(index) {
                return None;
            }
        }
        Some(grid)
    }

    /// Grid width, in tiles.
    pub fn width_tiles(&self) -> u32 {
        self.width_tiles
    }

    /// Grid height, in tiles.
    pub fn height_tiles(&self) -> u32 {
        self.height_tiles
    }

    /// Number of cells in the grid.
    fn area(&self) -> usize {
        (self.width_tiles * self.height_tiles) as usize
    }

    /// Whether (`x`, `y`) names a cell of the grid.
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width_tiles as i32 && y < self.height_tiles as i32
    }

    /// Whether (`x`, `y`) is a wall cell. Out-of-grid reads as wall:
    /// nothing outside the world can be entered.
    pub fn is_wall(&self, x: i32, y: i32) -> bool {
        if !self.in_bounds(x, y) {
            return true;
        }
        self.bit(self.index(x, y))
    }

    /// Whether (`x`, `y`) is a cell the party can stand in.
    pub fn is_free(&self, x: i32, y: i32) -> bool {
        self.in_bounds(x, y) && !self.bit(self.index(x, y))
    }

    /// The wall bitset, for the state hash and save snapshots.
    pub fn wall_bits(&self) -> &[u64; WALL_WORDS] {
        &self.wall_bits
    }

    /// Flat cell index (`y * width + x`); callers guarantee bounds.
    fn index(&self, x: i32, y: i32) -> usize {
        (y as usize) * (self.width_tiles as usize) + (x as usize)
    }

    /// Reads bit `index` of the wall bitset.
    fn bit(&self, index: usize) -> bool {
        self.wall_bits[index / 64] & (1u64 << (index % 64)) != 0
    }

    /// Sets the wall bit at (`x`, `y`); callers guarantee bounds.
    fn set_wall(&mut self, x: i32, y: i32) {
        let index = self.index(x, y);
        self.wall_bits[index / 64] |= 1u64 << (index % 64);
    }
}

/// One cell's chart state. Reveal is monotone: a cell only ever
/// moves Unseen -> Seen -> Charted (traversal spec, "Charting").
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ChartCell {
    /// Never revealed.
    #[default]
    Unseen,
    /// Revealed by facing, not yet occupied.
    Seen,
    /// Occupied by the party; committed to the chart.
    Charted,
}

impl ChartCell {
    /// Stable byte code for save files and the state hash.
    fn code(self) -> u8 {
        match self {
            ChartCell::Unseen => 0,
            ChartCell::Seen => 1,
            ChartCell::Charted => 2,
        }
    }

    /// Decodes a byte code; `None` on a code no chart state has.
    fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(ChartCell::Unseen),
            1 => Some(ChartCell::Seen),
            2 => Some(ChartCell::Charted),
            _ => None,
        }
    }
}

/// The chart: one [`ChartCell`] code per grid cell, fixed capacity.
/// Indexing uses the chart's own dimensions, which construction and
/// restore keep equal to the owning grid's.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chart {
    width_tiles: u32,
    height_tiles: u32,
    cells: [u8; MAX_GRID_TILES],
}

impl Chart {
    /// An all-Unseen chart over a `width_tiles` x `height_tiles`
    /// grid (dimensions already validated by the grid).
    fn new(width_tiles: u32, height_tiles: u32) -> Self {
        Self {
            width_tiles,
            height_tiles,
            cells: [0; MAX_GRID_TILES],
        }
    }

    /// Restores a chart from its serialized bytes (the save layer's
    /// route). Returns `None` unless the length is exactly the grid
    /// area and every byte is a chart code.
    pub(crate) fn from_bytes(width_tiles: u32, height_tiles: u32, bytes: &[u8]) -> Option<Self> {
        if bytes.len() != (width_tiles * height_tiles) as usize {
            return None;
        }
        if bytes
            .iter()
            .any(|&byte| ChartCell::from_code(byte).is_none())
        {
            return None;
        }
        let mut chart = Self::new(width_tiles, height_tiles);
        chart.cells[..bytes.len()].copy_from_slice(bytes);
        Some(chart)
    }

    /// Chart width, in tiles.
    pub fn width_tiles(&self) -> u32 {
        self.width_tiles
    }

    /// Chart height, in tiles.
    pub fn height_tiles(&self) -> u32 {
        self.height_tiles
    }

    /// The state of cell (`x`, `y`); out-of-grid reads as Unseen
    /// (nothing outside the world is charted).
    pub fn cell(&self, x: i32, y: i32) -> ChartCell {
        if x < 0 || y < 0 || x >= self.width_tiles as i32 || y >= self.height_tiles as i32 {
            return ChartCell::Unseen;
        }
        let index = (y as usize) * (self.width_tiles as usize) + (x as usize);
        ChartCell::from_code(self.cells[index]).unwrap_or(ChartCell::Unseen)
    }

    /// The serialized chart bytes: one code per cell, row-major,
    /// exactly the grid area long.
    pub fn bytes(&self) -> &[u8] {
        &self.cells[..(self.width_tiles * self.height_tiles) as usize]
    }

    /// Raises cell (`x`, `y`) to `cell` if that is a higher state
    /// (reveal never lowers a state). Out-of-grid is ignored.
    fn raise(&mut self, x: i32, y: i32, cell: ChartCell) {
        if x < 0 || y < 0 || x >= self.width_tiles as i32 || y >= self.height_tiles as i32 {
            return;
        }
        let index = (y as usize) * (self.width_tiles as usize) + (x as usize);
        if cell.code() > self.cells[index] {
            self.cells[index] = cell.code();
        }
    }
}

/// The machine's phase. Exactly one phase is active; `Idle` is the
/// only phase that accepts actions. This enum is also the save /
/// hash snapshot shape (`pub(crate)`: the kernel and the save layer
/// read it, presentation never does).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    /// At rest; actions are accepted.
    Idle,
    /// Gliding towards the adjacent cell in `dir`;
    /// `progress_ticks` in `0..STEP_TICKS_PER_TILE`.
    Stepping {
        /// Glide direction (target = cell + delta).
        dir: Direction,
        /// Ticks elapsed in the glide.
        progress_ticks: u32,
    },
    /// The post-glide wait; `remaining_ticks` in
    /// `1..=MOVE_WAIT_TICKS`.
    MoveWait {
        /// Ticks left in the wait.
        remaining_ticks: u32,
    },
    /// Rotating towards `target`; `progress_ticks` in
    /// `0..TURN_ROTATE_TICKS`. The party's facing still reads as
    /// the pre-turn direction until the rotate completes.
    Turning {
        /// The facing the rotate lands on.
        target: Direction,
        /// Ticks elapsed in the rotate.
        progress_ticks: u32,
    },
    /// The post-rotate settle; `remaining_ticks` in
    /// `1..=TURN_SETTLE_TICKS`.
    Settling {
        /// Ticks left in the settle.
        remaining_ticks: u32,
    },
}

/// Why an action was refused: the phase in flight when it arrived.
/// The typed rendering of the dossier's ForbidInput behaviour
/// (traversal spec, "Input lock and blocked steps").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RejectReason {
    /// A step glide is in flight.
    SteppingInFlight,
    /// The post-step wait is in flight.
    MoveWaitInFlight,
    /// A turn's rotate is in flight.
    TurningInFlight,
    /// A turn's settle is in flight.
    SettlingInFlight,
}

/// The typed outcome of one action input, returned by
/// [`Traversal::try_step`] / [`Traversal::try_turn`] (and by the
/// kernel's `step`). Outcomes are derivable by replay, so the
/// transcript substrate does not store them; callers and tests
/// observe them per tick.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputOutcome {
    /// The action started its phase.
    Accepted,
    /// The step's target is a wall or outside the grid: the attempt
    /// resolved in its own tick, entered no phase, changed nothing.
    Blocked,
    /// The machine was busy; the action was refused, not queued.
    Rejected {
        /// The phase that refused it.
        reason: RejectReason,
    },
}

/// Validated parts for restoring a [`Traversal`] (the save layer's
/// construction route; every field is checked by
/// [`Traversal::from_parts`]).
#[derive(Clone, Debug)]
pub(crate) struct TraversalParts {
    /// The world.
    pub grid: Grid,
    /// The chart (dimensions must match the grid).
    pub chart: Chart,
    /// Party cell x.
    pub cell_x: i32,
    /// Party cell y.
    pub cell_y: i32,
    /// Party facing (the pre-turn facing while a turn is in flight).
    pub facing: Direction,
    /// The phase in flight.
    pub phase: Phase,
}

/// Party state: a cell, a facing, a phase, and the chart, over a
/// grid world.
///
/// Invariants (asserted at construction, validated at restore):
/// the cell is a free cell of the grid; a stepping phase's target
/// is a free cell and its progress is below
/// [`STEP_TICKS_PER_TILE`]; a turning phase's target is a quarter
/// turn from the facing; wait/settle remainders are in range; the
/// chart's dimensions match the grid's and the occupied cell is
/// Charted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Traversal {
    grid: Grid,
    chart: Chart,
    cell_x: i32,
    cell_y: i32,
    facing: Direction,
    phase: Phase,
}

impl Traversal {
    /// Creates a traversal at rest on (`cell_x`, `cell_y`) of
    /// `grid`, facing `facing`, with the spawn reveal applied
    /// (occupied Charted, faced Seen).
    ///
    /// # Panics
    /// Panics if the spawn cell is not a free cell of the grid — a
    /// caller bug, not external data (external data enters via
    /// [`Traversal::from_parts`], which validates).
    pub fn new(grid: Grid, cell_x: i32, cell_y: i32, facing: Direction) -> Self {
        assert!(
            grid.is_free(cell_x, cell_y),
            "party spawn is not a free cell: ({cell_x}, {cell_y})"
        );
        let mut traversal = Self {
            chart: Chart::new(grid.width_tiles(), grid.height_tiles()),
            grid,
            cell_x,
            cell_y,
            facing,
            phase: Phase::Idle,
        };
        traversal.reveal_at_rest();
        traversal
    }

    /// Restores a traversal from snapshot parts, validating every
    /// invariant. Returns `None` on any violation (corrupt save
    /// data is an expected failure, never a panic).
    pub(crate) fn from_parts(parts: TraversalParts) -> Option<Self> {
        let TraversalParts {
            grid,
            chart,
            cell_x,
            cell_y,
            facing,
            phase,
        } = parts;
        if chart.width_tiles() != grid.width_tiles() || chart.height_tiles() != grid.height_tiles()
        {
            return None;
        }
        if !grid.is_free(cell_x, cell_y) {
            return None;
        }
        if chart.cell(cell_x, cell_y) != ChartCell::Charted {
            return None;
        }
        match phase {
            Phase::Idle => {}
            Phase::Stepping {
                dir,
                progress_ticks,
            } => {
                if progress_ticks >= STEP_TICKS_PER_TILE {
                    return None;
                }
                let (dx, dy) = dir.delta();
                if !grid.is_free(cell_x + dx, cell_y + dy) {
                    return None;
                }
            }
            Phase::MoveWait { remaining_ticks } => {
                if remaining_ticks == 0 || remaining_ticks > MOVE_WAIT_TICKS {
                    return None;
                }
            }
            Phase::Turning {
                target,
                progress_ticks,
            } => {
                if progress_ticks >= TURN_ROTATE_TICKS {
                    return None;
                }
                if target != facing.turned(Turn::Left) && target != facing.turned(Turn::Right) {
                    return None;
                }
            }
            Phase::Settling { remaining_ticks } => {
                if remaining_ticks == 0 || remaining_ticks > TURN_SETTLE_TICKS {
                    return None;
                }
            }
        }
        Some(Self {
            grid,
            chart,
            cell_x,
            cell_y,
            facing,
            phase,
        })
    }

    /// The world.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The chart.
    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    /// The cell the party stands in (its glide origin while
    /// stepping).
    pub fn cell(&self) -> (i32, i32) {
        (self.cell_x, self.cell_y)
    }

    /// The party's facing (the pre-turn facing while a turn is in
    /// flight; it flips when the rotate completes).
    pub fn facing(&self) -> Direction {
        self.facing
    }

    /// Whether any phase is in flight (the machine is not at rest).
    pub fn is_busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// The in-flight glide direction, if stepping.
    pub fn stepping_direction(&self) -> Option<Direction> {
        match self.phase {
            Phase::Stepping { dir, .. } => Some(dir),
            _ => None,
        }
    }

    /// Ticks elapsed in the in-flight glide (0 when not stepping).
    pub fn step_progress_ticks(&self) -> u32 {
        match self.phase {
            Phase::Stepping { progress_ticks, .. } => progress_ticks,
            _ => 0,
        }
    }

    /// The phase snapshot, for the state hash and save snapshots.
    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// Position in fixed-point thirty-seconds of a tile:
    /// `cell * 32 + glide_dir * progress`. Presentation interpolates
    /// from this; the core never refines it further.
    pub fn position_thirtyseconds(&self) -> (i32, i32) {
        let (mut px, mut py) = (
            self.cell_x * STEP_TICKS_PER_TILE as i32,
            self.cell_y * STEP_TICKS_PER_TILE as i32,
        );
        if let Phase::Stepping {
            dir,
            progress_ticks,
        } = self.phase
        {
            let (dx, dy) = dir.delta();
            let progress = progress_ticks as i32;
            px += dx * progress;
            py += dy * progress;
        }
        (px, py)
    }

    /// The chart state of cell (`x`, `y`); out-of-grid reads as
    /// Unseen.
    pub fn chart_cell(&self, x: i32, y: i32) -> ChartCell {
        self.chart.cell(x, y)
    }

    /// Attempts to start a step in `dir` (an absolute direction;
    /// stepping never changes facing). At rest: [`InputOutcome::Accepted`]
    /// if the target is a free cell (the glide starts), or
    /// [`InputOutcome::Blocked`] if it is a wall or outside the grid
    /// (nothing changes). While busy: [`InputOutcome::Rejected`].
    pub fn try_step(&mut self, dir: Direction) -> InputOutcome {
        if let Some(reason) = self.reject_reason() {
            return InputOutcome::Rejected { reason };
        }
        let (dx, dy) = dir.delta();
        if !self.grid.is_free(self.cell_x + dx, self.cell_y + dy) {
            return InputOutcome::Blocked;
        }
        self.phase = Phase::Stepping {
            dir,
            progress_ticks: 0,
        };
        InputOutcome::Accepted
    }

    /// Attempts to start a quarter turn towards `turn`. At rest the
    /// turn always starts ([`InputOutcome::Accepted`]); while busy
    /// the action is [`InputOutcome::Rejected`].
    pub fn try_turn(&mut self, turn: Turn) -> InputOutcome {
        if let Some(reason) = self.reject_reason() {
            return InputOutcome::Rejected { reason };
        }
        self.phase = Phase::Turning {
            target: self.facing.turned(turn),
            progress_ticks: 0,
        };
        InputOutcome::Accepted
    }

    /// Advances the in-flight phase by one tick. A glide completes
    /// into its target cell when its progress reaches
    /// [`STEP_TICKS_PER_TILE`], so a crossing consumes exactly that
    /// many ticks including the tick that issued the step (the
    /// kernel accepts the input and advances the machine in the
    /// same tick). The rotate flips the facing when its progress
    /// reaches [`TURN_ROTATE_TICKS`]. When a wait or settle expires
    /// the machine comes to rest and the chart reveal applies.
    /// A machine at rest ignores the call.
    pub fn advance_tick(&mut self) {
        match self.phase {
            Phase::Idle => {}
            Phase::Stepping {
                dir,
                progress_ticks,
            } => {
                let progress_ticks = progress_ticks + 1;
                if progress_ticks >= STEP_TICKS_PER_TILE {
                    let (dx, dy) = dir.delta();
                    self.cell_x += dx;
                    self.cell_y += dy;
                    self.phase = Phase::MoveWait {
                        remaining_ticks: MOVE_WAIT_TICKS,
                    };
                } else {
                    self.phase = Phase::Stepping {
                        dir,
                        progress_ticks,
                    };
                }
            }
            Phase::MoveWait { remaining_ticks } => {
                if remaining_ticks <= 1 {
                    self.phase = Phase::Idle;
                    self.reveal_at_rest();
                } else {
                    self.phase = Phase::MoveWait {
                        remaining_ticks: remaining_ticks - 1,
                    };
                }
            }
            Phase::Turning {
                target,
                progress_ticks,
            } => {
                let progress_ticks = progress_ticks + 1;
                if progress_ticks >= TURN_ROTATE_TICKS {
                    self.facing = target;
                    self.phase = Phase::Settling {
                        remaining_ticks: TURN_SETTLE_TICKS,
                    };
                } else {
                    self.phase = Phase::Turning {
                        target,
                        progress_ticks,
                    };
                }
            }
            Phase::Settling { remaining_ticks } => {
                if remaining_ticks <= 1 {
                    self.phase = Phase::Idle;
                    self.reveal_at_rest();
                } else {
                    self.phase = Phase::Settling {
                        remaining_ticks: remaining_ticks - 1,
                    };
                }
            }
        }
    }

    /// The rejection reason if the machine is busy, else `None`.
    fn reject_reason(&self) -> Option<RejectReason> {
        match self.phase {
            Phase::Idle => None,
            Phase::Stepping { .. } => Some(RejectReason::SteppingInFlight),
            Phase::MoveWait { .. } => Some(RejectReason::MoveWaitInFlight),
            Phase::Turning { .. } => Some(RejectReason::TurningInFlight),
            Phase::Settling { .. } => Some(RejectReason::SettlingInFlight),
        }
    }

    /// The chart reveal, applied whenever the machine is at rest:
    /// the occupied cell becomes Charted and the faced adjacent
    /// cell becomes at least Seen (traversal spec, "Charting").
    fn reveal_at_rest(&mut self) {
        self.chart
            .raise(self.cell_x, self.cell_y, ChartCell::Charted);
        let (dx, dy) = self.facing.delta();
        let (fx, fy) = (self.cell_x + dx, self.cell_y + dy);
        if self.grid.in_bounds(fx, fy) {
            self.chart.raise(fx, fy, ChartCell::Seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Chart, ChartCell, Direction, Grid, GridError, Phase, Traversal, TraversalParts, Turn,
    };

    /// Validation: the turn table is a consistent quarter-turn
    /// cycle, and two quarter turns make the opposite.
    #[test]
    fn turning_cycles_through_the_cardinals() {
        let mut facing = Direction::North;
        for expected in [
            Direction::East,
            Direction::South,
            Direction::West,
            Direction::North,
        ] {
            facing = facing.turned(Turn::Right);
            assert_eq!(facing, expected);
        }
        assert_eq!(
            Direction::North.turned(Turn::Left).turned(Turn::Left),
            Direction::North.opposite()
        );
        assert_eq!(Direction::East.opposite(), Direction::West);
    }

    /// Validation: the placeholder world is a walled room with an
    /// open interior.
    #[test]
    fn placeholder_grid_is_a_walled_room() {
        let grid = Grid::placeholder();
        assert!(grid.is_wall(0, 0));
        assert!(grid.is_wall(7, 7));
        assert!(grid.is_wall(3, 0));
        assert!(grid.is_free(3, 3));
        assert!(grid.is_free(6, 6));
        assert!(!grid.in_bounds(8, 3));
        assert!(grid.is_wall(8, 3));
        assert!(!grid.is_free(-1, 3));
    }

    /// Adversarial: grid construction rejects bad dimensions and
    /// out-of-grid walls with typed errors.
    #[test]
    fn grid_construction_rejects_bad_input() {
        assert_eq!(
            Grid::new(0, 8, &[]),
            Err(GridError::DimensionsOutOfBounds {
                width_tiles: 0,
                height_tiles: 8,
            })
        );
        assert_eq!(
            Grid::new(65, 8, &[]),
            Err(GridError::DimensionsOutOfBounds {
                width_tiles: 65,
                height_tiles: 8,
            })
        );
        assert_eq!(
            Grid::new(8, 8, &[(8, 0)]),
            Err(GridError::WallOutOfBounds { x: 8, y: 0 })
        );
        assert!(Grid::new(8, 8, &[(7, 7)]).is_ok());
    }

    /// Validation: spawn reveal charts the occupied cell and sees
    /// the faced one — including a faced wall.
    #[test]
    fn spawn_reveal_charts_occupied_and_sees_faced() {
        let traversal = Traversal::new(Grid::placeholder(), 1, 1, Direction::West);
        assert_eq!(traversal.chart_cell(1, 1), ChartCell::Charted);
        assert_eq!(traversal.chart_cell(0, 1), ChartCell::Seen);
        assert_eq!(traversal.chart_cell(2, 1), ChartCell::Unseen);
        assert_eq!(traversal.chart_cell(99, 99), ChartCell::Unseen);
    }

    /// Adversarial: chart reveal never lowers a state.
    #[test]
    fn chart_reveal_is_monotone() {
        let mut chart = Chart::new(4, 4);
        chart.raise(1, 1, ChartCell::Charted);
        chart.raise(1, 1, ChartCell::Seen);
        assert_eq!(chart.cell(1, 1), ChartCell::Charted);
        chart.raise(1, 1, ChartCell::Unseen);
        assert_eq!(chart.cell(1, 1), ChartCell::Charted);
    }

    /// A valid parts set for restore tests: standing at (3, 3) of
    /// the placeholder world, facing north, spawn reveal applied.
    fn standing_parts() -> TraversalParts {
        let built = Traversal::new(Grid::placeholder(), 3, 3, Direction::North);
        TraversalParts {
            grid: built.grid().clone(),
            chart: built.chart().clone(),
            cell_x: 3,
            cell_y: 3,
            facing: Direction::North,
            phase: Phase::Idle,
        }
    }

    /// Validation: a well-formed snapshot restores.
    #[test]
    fn from_parts_accepts_a_standing_snapshot() {
        assert!(Traversal::from_parts(standing_parts()).is_some());
    }

    /// Adversarial: corrupt snapshots are rejected — cell in a
    /// wall, impossible glide progress, a turn target that is not
    /// a quarter turn, a zero settle remainder, an uncharted
    /// occupied cell.
    #[test]
    fn from_parts_rejects_corruption() {
        let mut parts = standing_parts();
        parts.cell_x = 0;
        parts.cell_y = 0;
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.phase = Phase::Stepping {
            dir: Direction::East,
            progress_ticks: 32,
        };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.phase = Phase::Stepping {
            dir: Direction::West,
            progress_ticks: 0,
        };
        parts.cell_x = 1;
        // (1, 3) is free, but its west target (0, 3) is a wall.
        parts.chart = Traversal::new(Grid::placeholder(), 1, 3, Direction::North)
            .chart()
            .clone();
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.phase = Phase::Turning {
            target: Direction::South,
            progress_ticks: 0,
        };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.phase = Phase::Settling { remaining_ticks: 0 };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.chart = Chart::new(8, 8);
        assert!(Traversal::from_parts(parts).is_none());
    }
}

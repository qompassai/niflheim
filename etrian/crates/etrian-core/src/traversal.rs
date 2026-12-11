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
//! - a step into a closed door waits out the door's timing class
//!   ([`DOOR_WAIT_TICKS_CLASS_A`] / [`DOOR_WAIT_TICKS_CLASS_B`])
//!   with input locked, then the door opens and the pending step
//!   runs as a normal step (S3 rung 2);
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

/// Ticks a class-A door wait lasts: `waitTime` 0.35 s (SERIALIZED,
/// DOSSIER section 2.3) at the 60 Hz tick — 21 ticks exactly.
pub const DOOR_WAIT_TICKS_CLASS_A: u32 = 21;

/// Ticks a class-B door wait lasts: `waitTime` 0.61 s (SERIALIZED,
/// DOSSIER section 2.3) is not a whole number of ticks. Under the
/// original's deltaTime-wait mechanism (WaitForSeconds stores the
/// value verbatim, DECODER-REPORT), the wait ends on the first
/// frame whose accumulated time reaches 0.61 s: 36 frames accumulate
/// 0.600 s, 37 frames 0.6167 s — so 37 ticks (INFERENCE from the
/// mechanism; traversal spec, "Doors").
pub const DOOR_WAIT_TICKS_CLASS_B: u32 = 37;

/// A door's timing class: which of the two serialized `waitTime`
/// values (DOSSIER section 2.3) the door carries. Which door models
/// take which class is not distinguished in the serialized data
/// alone — the class is a property of each placed door, recorded
/// with it, and no model-to-class mapping is asserted anywhere.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DoorClass {
    /// `waitTime` 0.35 s — 11 of the 17 serialized instances.
    A,
    /// `waitTime` 0.61 s — 6 of the 17 serialized instances.
    B,
}

impl DoorClass {
    /// The class's wait, in ticks at the programme's 60 Hz tick.
    pub fn wait_ticks(self) -> u32 {
        match self {
            DoorClass::A => DOOR_WAIT_TICKS_CLASS_A,
            DoorClass::B => DOOR_WAIT_TICKS_CLASS_B,
        }
    }
}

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

/// The placeholder world's class-A door cell: a doorway in its
/// north perimeter. A test-fixture assignment (one door of each
/// class, per the S3 rung-2 brief), not evidence about any
/// original floor.
const PLACEHOLDER_DOOR_CLASS_A_CELL: (i32, i32) = (5, 0);
/// The placeholder world's class-B door cell: a doorway in its
/// south perimeter. Same fixture status as the class-A cell.
const PLACEHOLDER_DOOR_CLASS_B_CELL: (i32, i32) = (5, 7);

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
    /// A door cell outside the grid.
    DoorOutOfBounds {
        /// The door's x.
        x: i32,
        /// The door's y.
        y: i32,
    },
    /// A door placed on a wall cell: a cell is floor, wall, or
    /// door, never two of those.
    DoorOnWall {
        /// The door's x.
        x: i32,
        /// The door's y.
        y: i32,
    },
    /// Two doors placed on the same cell.
    DuplicateDoor {
        /// The door's x.
        x: i32,
        /// The door's y.
        y: i32,
    },
}

/// The tile world: dimensions plus fixed-capacity bitsets
/// ([`MAX_GRID_TILES`] bits each) for walls and for doors — a door
/// bitset (a door occupies the cell) and a door-class bitset (set
/// = class B, clear = class A; meaningful only where a door bit is
/// set). A cell is floor, wall, or door, never two of those. Cells
/// outside the rectangle are not cells at all — movement treats
/// them as walls (see [`Grid::is_free`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Grid {
    width_tiles: u32,
    height_tiles: u32,
    wall_bits: [u64; WALL_WORDS],
    door_bits: [u64; WALL_WORDS],
    door_class_b_bits: [u64; WALL_WORDS],
}

impl Grid {
    /// Builds a grid from dimensions and a wall list. Validates
    /// before allocating anything beyond the fixed bitsets: bad
    /// dimensions or an out-of-grid wall are typed errors.
    pub fn new(
        width_tiles: u32,
        height_tiles: u32,
        walls: &[(i32, i32)],
    ) -> Result<Self, GridError> {
        Self::build(width_tiles, height_tiles, walls, &[])
    }

    /// Builds a grid from dimensions, a wall list, and a door
    /// list (cell + timing class). Same validation as
    /// [`Grid::new`], plus: a door outside the grid, on a wall
    /// cell, or duplicating another door is a typed error.
    pub fn with_doors(
        width_tiles: u32,
        height_tiles: u32,
        walls: &[(i32, i32)],
        doors: &[(i32, i32, DoorClass)],
    ) -> Result<Self, GridError> {
        Self::build(width_tiles, height_tiles, walls, doors)
    }

    /// Shared construction: dimensions first, then every wall,
    /// then every door against the finished wall set.
    fn build(
        width_tiles: u32,
        height_tiles: u32,
        walls: &[(i32, i32)],
        doors: &[(i32, i32, DoorClass)],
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
            door_bits: [0; WALL_WORDS],
            door_class_b_bits: [0; WALL_WORDS],
        };
        for &(x, y) in walls {
            if !grid.in_bounds(x, y) {
                return Err(GridError::WallOutOfBounds { x, y });
            }
            grid.set_wall(x, y);
        }
        for &(x, y, class) in doors {
            if !grid.in_bounds(x, y) {
                return Err(GridError::DoorOutOfBounds { x, y });
            }
            if grid.is_wall(x, y) {
                return Err(GridError::DoorOnWall { x, y });
            }
            if grid.door_class(x, y).is_some() {
                return Err(GridError::DuplicateDoor { x, y });
            }
            grid.set_door(x, y, class);
        }
        Ok(grid)
    }

    /// The placeholder world: an 8 x 8 room whose perimeter is
    /// wall and whose interior is open floor, with one door of
    /// each timing class set into the perimeter (the class-A cell
    /// in the north wall, the class-B cell in the south wall).
    pub fn placeholder() -> Self {
        let mut grid = Self {
            width_tiles: PLACEHOLDER_GRID_WIDTH_TILES,
            height_tiles: PLACEHOLDER_GRID_HEIGHT_TILES,
            wall_bits: [0; WALL_WORDS],
            door_bits: [0; WALL_WORDS],
            door_class_b_bits: [0; WALL_WORDS],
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
        let (ax, ay) = PLACEHOLDER_DOOR_CLASS_A_CELL;
        grid.set_door(ax, ay, DoorClass::A);
        let (bx, by) = PLACEHOLDER_DOOR_CLASS_B_CELL;
        grid.set_door(bx, by, DoorClass::B);
        grid
    }

    /// Restores a grid from its bitsets (the save layer's route).
    /// Returns `None` on bad dimensions or on any non-canonical
    /// bit: bits set beyond the grid's area, a door bit on a wall
    /// cell, or a class bit with no door under it.
    pub(crate) fn from_bits(
        width_tiles: u32,
        height_tiles: u32,
        wall_bits: [u64; WALL_WORDS],
        door_bits: [u64; WALL_WORDS],
        door_class_b_bits: [u64; WALL_WORDS],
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
            door_bits,
            door_class_b_bits,
        };
        let area = grid.area();
        for index in area..MAX_GRID_TILES {
            if grid.bit(index) || grid.door_bit(index) || grid.door_class_b_bit(index) {
                return None;
            }
        }
        for index in 0..area {
            if grid.door_bit(index) && grid.bit(index) {
                return None;
            }
            if grid.door_class_b_bit(index) && !grid.door_bit(index) {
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

    /// The timing class of the door on (`x`, `y`), or `None` when
    /// the cell carries no door (out-of-grid carries none).
    pub fn door_class(&self, x: i32, y: i32) -> Option<DoorClass> {
        if !self.in_bounds(x, y) {
            return None;
        }
        let index = self.index(x, y);
        if !self.door_bit(index) {
            return None;
        }
        if self.door_class_b_bit(index) {
            Some(DoorClass::B)
        } else {
            Some(DoorClass::A)
        }
    }

    /// The door bitset, for the state hash and save snapshots.
    pub fn door_bits(&self) -> &[u64; WALL_WORDS] {
        &self.door_bits
    }

    /// The door-class bitset, for the state hash and save
    /// snapshots.
    pub fn door_class_b_bits(&self) -> &[u64; WALL_WORDS] {
        &self.door_class_b_bits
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

    /// Reads bit `index` of the door bitset.
    fn door_bit(&self, index: usize) -> bool {
        self.door_bits[index / 64] & (1u64 << (index % 64)) != 0
    }

    /// Reads bit `index` of the door-class bitset.
    fn door_class_b_bit(&self, index: usize) -> bool {
        self.door_class_b_bits[index / 64] & (1u64 << (index % 64)) != 0
    }

    /// Places a door of `class` at (`x`, `y`); callers guarantee
    /// bounds. A door cell is not a wall cell, so the wall bit is
    /// cleared (the placeholder's perimeter loops wall the doorway
    /// cells before the doors are set into them).
    fn set_door(&mut self, x: i32, y: i32, class: DoorClass) {
        let index = self.index(x, y);
        self.wall_bits[index / 64] &= !(1u64 << (index % 64));
        self.door_bits[index / 64] |= 1u64 << (index % 64);
        if class == DoorClass::B {
            self.door_class_b_bits[index / 64] |= 1u64 << (index % 64);
        }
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
    /// Waiting out a closed door's timing class before the
    /// pending step; `remaining_ticks` in `1..=` the class's wait
    /// ticks. The door is on the target cell (`cell + dir`'s
    /// delta) and is still closed; when the wait expires the door
    /// opens and the pending step starts as a glide.
    DoorWait {
        /// Pending step direction (the door is on the target
        /// cell).
        dir: Direction,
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
    /// A door wait is in flight.
    DoorWaitInFlight,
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
    /// Door open-state bitset (bit set = that cell's door is
    /// open; canonical form has bits only where the grid has
    /// doors, and none beyond the grid's area).
    pub door_open_bits: [u64; WALL_WORDS],
}

/// Party state: a cell, a facing, a phase, the chart, and the
/// doors' open state, over a grid world.
///
/// Invariants (asserted at construction, validated at restore):
/// the cell is a free cell of the grid; a stepping phase's target
/// is a free cell and its progress is below
/// [`STEP_TICKS_PER_TILE`] (and a door on the target is open — the
/// glide starts only once the door has opened); a door-wait
/// phase's target carries a still-closed door and its remainder
/// is within the door class's wait; a turning phase's target is a
/// quarter turn from the facing; wait/settle remainders are in
/// range; the chart's dimensions match the grid's and the
/// occupied cell is Charted; door open bits sit only on door
/// cells, and none beyond the grid's area.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Traversal {
    grid: Grid,
    chart: Chart,
    cell_x: i32,
    cell_y: i32,
    facing: Direction,
    phase: Phase,
    door_open_bits: [u64; WALL_WORDS],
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
            door_open_bits: [0; WALL_WORDS],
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
            door_open_bits,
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
        // The open bitset is canonical: bits only on door cells,
        // none beyond the grid's area.
        let restored = Self {
            grid,
            chart,
            cell_x,
            cell_y,
            facing,
            phase,
            door_open_bits,
        };
        let area = (restored.grid.width_tiles() * restored.grid.height_tiles()) as usize;
        for index in 0..MAX_GRID_TILES {
            if !restored.door_open_bit(index) {
                continue;
            }
            if index >= area || !restored.grid.door_bit(index) {
                return None;
            }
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
                let (tx, ty) = (cell_x + dx, cell_y + dy);
                if !restored.grid.is_free(tx, ty) {
                    return None;
                }
                // A glide into a door cell starts only once the
                // door has opened (the door wait precedes it).
                if restored.grid.door_class(tx, ty).is_some() && !restored.is_door_open(tx, ty) {
                    return None;
                }
            }
            Phase::MoveWait { remaining_ticks } => {
                if remaining_ticks == 0 || remaining_ticks > MOVE_WAIT_TICKS {
                    return None;
                }
            }
            Phase::DoorWait {
                dir,
                remaining_ticks,
            } => {
                let (dx, dy) = dir.delta();
                let (tx, ty) = (cell_x + dx, cell_y + dy);
                let class = restored.grid.door_class(tx, ty)?;
                if restored.is_door_open(tx, ty) {
                    return None;
                }
                if remaining_ticks == 0 || remaining_ticks > class.wait_ticks() {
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
        Some(restored)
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

    /// Ticks left in the in-flight door wait (0 when not waiting
    /// on a door).
    pub fn door_wait_remaining_ticks(&self) -> u32 {
        match self.phase {
            Phase::DoorWait {
                remaining_ticks, ..
            } => remaining_ticks,
            _ => 0,
        }
    }

    /// The timing class of the door on (`x`, `y`), or `None` when
    /// the cell carries no door.
    pub fn door_class(&self, x: i32, y: i32) -> Option<DoorClass> {
        self.grid.door_class(x, y)
    }

    /// Whether the door on (`x`, `y`) is open (false when the
    /// cell carries no door).
    pub fn is_door_open(&self, x: i32, y: i32) -> bool {
        if self.grid.door_class(x, y).is_none() {
            return false;
        }
        self.door_open_bit(self.grid.index(x, y))
    }

    /// The door open-state bitset, for the state hash and save
    /// snapshots.
    pub(crate) fn door_open_bits(&self) -> &[u64; WALL_WORDS] {
        &self.door_open_bits
    }

    /// Reads bit `index` of the door open-state bitset.
    fn door_open_bit(&self, index: usize) -> bool {
        self.door_open_bits[index / 64] & (1u64 << (index % 64)) != 0
    }

    /// Opens the door on (`x`, `y`); callers guarantee a door is
    /// there (the door wait's target, validated when the wait
    /// started and again at restore).
    fn open_door(&mut self, x: i32, y: i32) {
        let index = self.grid.index(x, y);
        self.door_open_bits[index / 64] |= 1u64 << (index % 64);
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
    /// stepping never changes facing). At rest:
    /// [`InputOutcome::Accepted`] if the target is a free cell (the
    /// glide starts) or carries a door — a closed door starts its
    /// wait phase instead of the glide, an open door is stepped
    /// through like floor; [`InputOutcome::Blocked`] if the target
    /// is a wall or outside the grid (nothing changes). A door
    /// cell is never Blocked: walls block, doors wait. While busy:
    /// [`InputOutcome::Rejected`].
    pub fn try_step(&mut self, dir: Direction) -> InputOutcome {
        if let Some(reason) = self.reject_reason() {
            return InputOutcome::Rejected { reason };
        }
        let (dx, dy) = dir.delta();
        let (tx, ty) = (self.cell_x + dx, self.cell_y + dy);
        if !self.grid.is_free(tx, ty) {
            return InputOutcome::Blocked;
        }
        if let Some(class) = self.grid.door_class(tx, ty)
            && !self.is_door_open(tx, ty)
        {
            self.phase = Phase::DoorWait {
                dir,
                remaining_ticks: class.wait_ticks(),
            };
            return InputOutcome::Accepted;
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
            Phase::DoorWait {
                dir,
                remaining_ticks,
            } => {
                if remaining_ticks <= 1 {
                    let (dx, dy) = dir.delta();
                    self.open_door(self.cell_x + dx, self.cell_y + dy);
                    self.phase = Phase::Stepping {
                        dir,
                        progress_ticks: 0,
                    };
                } else {
                    self.phase = Phase::DoorWait {
                        dir,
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
            Phase::DoorWait { .. } => Some(RejectReason::DoorWaitInFlight),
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
        Chart, ChartCell, Direction, DoorClass, Grid, GridError, Phase, Traversal, TraversalParts,
        Turn,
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
            door_open_bits: [0; 64],
        }
    }

    /// The open-bitset word holding cell (`x`, `y`) of the 8 x 8
    /// placeholder world, with that cell's bit set.
    fn open_word(x: i32, y: i32) -> [u64; 64] {
        let mut words = [0u64; 64];
        words[0] = 1u64 << (y * 8 + x);
        words
    }

    /// A valid door-wait parts set: standing at (5, 1) of the
    /// placeholder world, waiting on its closed class-A door.
    fn door_wait_parts() -> TraversalParts {
        let built = Traversal::new(Grid::placeholder(), 5, 1, Direction::North);
        TraversalParts {
            grid: built.grid().clone(),
            chart: built.chart().clone(),
            cell_x: 5,
            cell_y: 1,
            facing: Direction::North,
            phase: Phase::DoorWait {
                dir: Direction::North,
                remaining_ticks: 21,
            },
            door_open_bits: [0; 64],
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

    /// Validation: the placeholder world carries one door of each
    /// class in its perimeter, and a door cell is not a wall cell.
    #[test]
    fn placeholder_grid_has_one_door_of_each_class() {
        let grid = Grid::placeholder();
        assert_eq!(grid.door_class(5, 0), Some(DoorClass::A));
        assert_eq!(grid.door_class(5, 7), Some(DoorClass::B));
        assert!(!grid.is_wall(5, 0));
        assert!(!grid.is_wall(5, 7));
        assert!(grid.is_free(5, 0));
        assert_eq!(grid.door_class(3, 3), None);
        assert_eq!(grid.door_class(3, 0), None);
        assert!(grid.is_wall(3, 0));
        assert_eq!(grid.door_class(99, 99), None);
        assert_eq!(DoorClass::A.wait_ticks(), 21);
        assert_eq!(DoorClass::B.wait_ticks(), 37);
    }

    /// Adversarial: door construction rejects an off-grid door, a
    /// door on a wall cell, and a duplicated door, with typed
    /// errors; a door on a free cell is accepted.
    #[test]
    fn door_construction_rejects_bad_doors() {
        assert_eq!(
            Grid::with_doors(8, 8, &[], &[(8, 0, DoorClass::A)]),
            Err(GridError::DoorOutOfBounds { x: 8, y: 0 })
        );
        assert_eq!(
            Grid::with_doors(8, 8, &[(2, 2)], &[(2, 2, DoorClass::A)]),
            Err(GridError::DoorOnWall { x: 2, y: 2 })
        );
        assert_eq!(
            Grid::with_doors(8, 8, &[], &[(2, 2, DoorClass::A), (2, 2, DoorClass::B)]),
            Err(GridError::DuplicateDoor { x: 2, y: 2 })
        );
        let grid = Grid::with_doors(8, 8, &[], &[(2, 2, DoorClass::B)])
            .expect("a door on a free cell is valid");
        assert_eq!(grid.door_class(2, 2), Some(DoorClass::B));
        assert!(grid.is_free(2, 2));
    }

    /// Validation: a well-formed door-wait snapshot restores.
    #[test]
    fn from_parts_accepts_a_door_wait_snapshot() {
        assert!(Traversal::from_parts(door_wait_parts()).is_some());
    }

    /// Adversarial: corrupt door snapshots are rejected — a zero
    /// or over-long door wait, a wait whose target carries no
    /// door, a wait on an already-open door, an open bit with no
    /// door under it, and a glide into a still-closed door.
    #[test]
    fn from_parts_rejects_corrupt_door_state() {
        let mut parts = door_wait_parts();
        parts.phase = Phase::DoorWait {
            dir: Direction::North,
            remaining_ticks: 0,
        };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = door_wait_parts();
        parts.phase = Phase::DoorWait {
            dir: Direction::North,
            remaining_ticks: 22,
        };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = door_wait_parts();
        parts.phase = Phase::DoorWait {
            dir: Direction::South,
            remaining_ticks: 5,
        };
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = door_wait_parts();
        parts.door_open_bits = open_word(5, 0);
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = standing_parts();
        parts.door_open_bits = open_word(3, 3);
        assert!(Traversal::from_parts(parts).is_none());

        let mut parts = door_wait_parts();
        parts.phase = Phase::Stepping {
            dir: Direction::North,
            progress_ticks: 0,
        };
        assert!(Traversal::from_parts(parts).is_none());
    }
}

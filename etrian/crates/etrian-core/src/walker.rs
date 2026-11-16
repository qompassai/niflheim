//! Placeholder system: a grid walker — the S0 proof that the tick loop
//! runs end to end. It is replaced by the real traversal system in S3
//! (SPEC section 3); nothing outside this module may depend on its
//! details beyond the glide constant.
//!
//! Movement model: the dossier's measured FOE glide — one tile per
//! [`GLIDE_TICKS_PER_TILE`] ticks, linear, no easing (DOSSIER section
//! 3.1, SERIALIZED: `FoeObjMove` advances `t += 0.0625` per frame
//! through Clamp01 into a plain lerp, and 0.0625 = 1/16). Positions are
//! fixed-point sixteenths of a tile, so the core never touches a float.

use serde::{Deserialize, Serialize};

/// Ticks a walker spends crossing one tile (DOSSIER section 3.1,
/// SERIALIZED).
pub const GLIDE_TICKS_PER_TILE: u32 = 16;
/// Placeholder grid width, in tiles.
pub const GRID_WIDTH_TILES: i32 = 8;
/// Placeholder grid height, in tiles.
pub const GRID_HEIGHT_TILES: i32 = 8;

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
}

/// Walker state: a cell plus an optional in-flight glide.
///
/// Invariants (asserted at construction, validated at restore):
/// the cell is inside the grid; `glide_progress_ticks` is 0 when no
/// glide is in flight and below [`GLIDE_TICKS_PER_TILE`] while one is;
/// a glide's target cell is inside the grid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GridWalker {
    cell_x: i32,
    cell_y: i32,
    facing: Direction,
    glide_dir: Option<Direction>,
    glide_progress_ticks: u32,
}

impl GridWalker {
    /// Creates a walker standing at (`cell_x`, `cell_y`), facing north.
    ///
    /// # Panics
    /// Panics if the cell is outside the placeholder grid — a caller
    /// bug, not external data (external data enters via
    /// [`GridWalker::from_parts`], which validates).
    pub fn new(cell_x: i32, cell_y: i32) -> Self {
        assert!(
            cell_in_grid(cell_x, cell_y),
            "walker spawn outside the grid: ({cell_x}, {cell_y})"
        );
        Self {
            cell_x,
            cell_y,
            facing: Direction::North,
            glide_dir: None,
            glide_progress_ticks: 0,
        }
    }

    /// Restores a walker from snapshot parts, validating every
    /// invariant. Returns `None` on any violation (corrupt save data is
    /// an expected failure, never a panic).
    pub fn from_parts(
        cell_x: i32,
        cell_y: i32,
        facing: Direction,
        glide_dir: Option<Direction>,
        glide_progress_ticks: u32,
    ) -> Option<Self> {
        if !cell_in_grid(cell_x, cell_y) {
            return None;
        }
        match glide_dir {
            None => {
                if glide_progress_ticks != 0 {
                    return None;
                }
            }
            Some(dir) => {
                if glide_progress_ticks >= GLIDE_TICKS_PER_TILE {
                    return None;
                }
                let (dx, dy) = dir.delta();
                if !cell_in_grid(cell_x + dx, cell_y + dy) {
                    return None;
                }
            }
        }
        Some(Self {
            cell_x,
            cell_y,
            facing,
            glide_dir,
            glide_progress_ticks,
        })
    }

    /// The cell the walker stands in (its glide origin while gliding).
    pub fn cell(&self) -> (i32, i32) {
        (self.cell_x, self.cell_y)
    }

    /// The direction of the last accepted step (spawn: north).
    pub fn facing(&self) -> Direction {
        self.facing
    }

    /// Whether a tile crossing is currently in flight.
    pub fn is_gliding(&self) -> bool {
        self.glide_dir.is_some()
    }

    /// The in-flight glide direction, if any.
    pub fn glide_direction(&self) -> Option<Direction> {
        self.glide_dir
    }

    /// Ticks elapsed in the in-flight glide (0 when standing).
    pub fn glide_progress_ticks(&self) -> u32 {
        self.glide_progress_ticks
    }

    /// Position in fixed-point sixteenths of a tile:
    /// `cell * 16 + glide_dir * progress`. Presentation interpolates
    /// from this; the core never refines it further.
    pub fn position_sixteenths(&self) -> (i32, i32) {
        let (mut px, mut py) = (
            self.cell_x * GLIDE_TICKS_PER_TILE as i32,
            self.cell_y * GLIDE_TICKS_PER_TILE as i32,
        );
        if let Some(dir) = self.glide_dir {
            let (dx, dy) = dir.delta();
            let progress = self.glide_progress_ticks as i32;
            px += dx * progress;
            py += dy * progress;
        }
        (px, py)
    }

    /// Attempts to start a glide in `dir`. Returns `true` if the glide
    /// started (and facing updated). Returns `false` — a bump — when a
    /// glide is already in flight (inputs during a glide are dropped,
    /// per the kernel contract) or the target cell is outside the grid.
    pub fn try_step(&mut self, dir: Direction) -> bool {
        if self.glide_dir.is_some() {
            return false;
        }
        let (dx, dy) = dir.delta();
        if !cell_in_grid(self.cell_x + dx, self.cell_y + dy) {
            return false;
        }
        self.facing = dir;
        self.glide_dir = Some(dir);
        self.glide_progress_ticks = 0;
        true
    }

    /// Advances an in-flight glide by one tick. A glide completes into
    /// its target cell when its progress reaches
    /// [`GLIDE_TICKS_PER_TILE`], so a crossing consumes exactly that
    /// many ticks including the tick that issued the step (the kernel
    /// advances the walker in the same tick it accepts the input).
    /// Standing walkers ignore the call.
    pub fn advance_tick(&mut self) {
        let Some(dir) = self.glide_dir else {
            return;
        };
        self.glide_progress_ticks += 1;
        if self.glide_progress_ticks >= GLIDE_TICKS_PER_TILE {
            let (dx, dy) = dir.delta();
            self.cell_x += dx;
            self.cell_y += dy;
            self.glide_dir = None;
            self.glide_progress_ticks = 0;
        }
    }
}

/// Whether (`x`, `y`) names a cell inside the placeholder grid.
fn cell_in_grid(x: i32, y: i32) -> bool {
    (0..GRID_WIDTH_TILES).contains(&x) && (0..GRID_HEIGHT_TILES).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::{Direction, GLIDE_TICKS_PER_TILE, GridWalker};

    /// Validation: a crossing takes exactly GLIDE_TICKS_PER_TILE
    /// advances and lands in the neighbouring cell.
    #[test]
    fn glide_completes_in_exactly_sixteen_ticks() {
        let mut walker = GridWalker::new(3, 3);
        assert!(walker.try_step(Direction::East));
        for _ in 0..GLIDE_TICKS_PER_TILE - 1 {
            walker.advance_tick();
            assert_eq!(walker.cell(), (3, 3));
            assert!(walker.is_gliding());
        }
        walker.advance_tick();
        assert_eq!(walker.cell(), (4, 3));
        assert!(!walker.is_gliding());
        assert_eq!(walker.position_sixteenths(), (64, 48));
    }

    /// Validation: mid-glide position is the fixed-point lerp point.
    #[test]
    fn mid_glide_position_is_linear() {
        let mut walker = GridWalker::new(3, 3);
        assert!(walker.try_step(Direction::South));
        for _ in 0..8 {
            walker.advance_tick();
        }
        assert_eq!(walker.position_sixteenths(), (48, 56));
    }

    /// Adversarial: steps at the grid edge bump and change nothing.
    #[test]
    fn wall_bump_changes_nothing() {
        let mut walker = GridWalker::new(0, 0);
        assert!(!walker.try_step(Direction::West));
        assert!(!walker.try_step(Direction::North));
        assert_eq!(walker.cell(), (0, 0));
        assert!(!walker.is_gliding());
    }

    /// Adversarial: inputs during a glide are dropped, not queued.
    #[test]
    fn step_during_glide_is_dropped() {
        let mut walker = GridWalker::new(3, 3);
        assert!(walker.try_step(Direction::East));
        assert!(!walker.try_step(Direction::South));
        assert_eq!(walker.facing(), Direction::East);
    }

    /// Adversarial: corrupt restore parts are rejected.
    #[test]
    fn from_parts_rejects_corruption() {
        assert!(GridWalker::from_parts(8, 0, Direction::North, None, 0).is_none());
        assert!(GridWalker::from_parts(0, 0, Direction::North, None, 3).is_none());
        assert!(GridWalker::from_parts(0, 0, Direction::North, Some(Direction::West), 0).is_none());
        assert!(
            GridWalker::from_parts(0, 0, Direction::North, Some(Direction::East), 16).is_none()
        );
        assert!(GridWalker::from_parts(0, 0, Direction::North, None, 0).is_some());
    }
}

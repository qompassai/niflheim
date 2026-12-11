//! Sprite sheets and cycle math (scene R2, animation first):
//! the delver's frame cycles as pure functions of folded
//! integers — a fixed tick for idle time, an accumulated
//! stride count for walking — so the same inputs always pick
//! the same frame and nothing here reads a clock.
//!
//! The sheet layout is DATA (this module's constants plus the
//! PNG's grid), shared with `tools/gen_delver_sheet.py`: the
//! sheet on disk today is a mechanically derived PLACEHOLDER
//! (token frames by translation, mirroring, and darkening);
//! the media lane's real sheet replaces the file, never the
//! code — same cell, same grid, same facing rows.

/// One frame's width in the sheet, in pixels (bible §4 grid).
pub const CELL_W: u32 = 48;
/// One frame's height in the sheet, in pixels.
pub const CELL_H: u32 = 64;
/// Columns per facing row: idle frames, then walk frames.
pub const COLS: u32 = 6;
/// Facing rows in the sheet (Down, Left, Right, Up).
pub const ROWS: u32 = 4;
/// Idle frames at the head of each row.
pub const IDLE_FRAMES: u64 = 2;
/// Walk frames after the idle frames.
pub const WALK_FRAMES: u64 = 4;
/// The first walk column.
pub const FIRST_WALK_COL: u64 = IDLE_FRAMES;
/// Ticks per idle frame: a slow breath, ~0.52 s at 25 ticks/s.
pub const IDLE_TICKS: u64 = 13;
/// Glide distance, in design units, per walk-cycle step: the
/// phase keys to the core's glide, so feet land with distance
/// travelled instead of sliding on a free-running clock.
pub const STRIDE_UNITS: f32 = 16.0;

/// A facing, as the sheet's rows. Eight-way input quantizes to
/// these four (design §2: 8-way facing is a render
/// quantization of the same four facings).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Facing {
    Down,
    Left,
    Right,
    Up,
}

impl Facing {
    /// The sheet row this facing occupies.
    pub fn row(self) -> u32 {
        match self {
            Facing::Down => 0,
            Facing::Left => 1,
            Facing::Right => 2,
            Facing::Up => 3,
        }
    }
}

/// Quantize a glide delta to a facing: the dominant axis wins,
/// a tie goes vertical (the descent's reading direction), and
/// a zero delta has no facing (the caller keeps the last one).
pub fn facing_from_delta(dx: f32, dy: f32) -> Option<Facing> {
    if dx.abs() < 0.01 && dy.abs() < 0.01 {
        return None;
    }
    if dx.abs() > dy.abs() {
        Some(if dx > 0.0 {
            Facing::Right
        } else {
            Facing::Left
        })
    } else if dy > 0.0 {
        Some(Facing::Down)
    } else {
        Some(Facing::Up)
    }
}

/// The idle frame column at a tick: a two-frame breath.
pub fn idle_col(tick: u64) -> usize {
    ((tick / IDLE_TICKS) % IDLE_FRAMES) as usize
}

/// The walk frame column after `stride_steps` stride steps.
pub fn walk_col(stride_steps: u64) -> usize {
    (FIRST_WALK_COL + stride_steps % WALK_FRAMES) as usize
}

/// The atlas index of a frame: row-major over the grid.
pub fn frame_index(facing: Facing, col: usize) -> usize {
    (facing.row() * COLS) as usize + col
}

/// The delver's atlas index while standing: the idle cycle.
pub fn idle_index(facing: Facing, tick: u64) -> usize {
    frame_index(facing, idle_col(tick))
}

/// The delver's atlas index while gliding: the walk cycle,
/// phased by distance travelled.
pub fn walk_index(facing: Facing, stride_steps: u64) -> usize {
    frame_index(facing, walk_col(stride_steps))
}

/// The Oathwarden's sheet (scene R3-S2, the NS1 pack): the
/// same 48x64 cell, two idle frames side by side, facing Down
/// only — she is a presence, not a walker, so her contract is
/// just the grid and the frame order. Frame 0 stands; frame 1
/// settles 1 px DOWN (the pack's own settle record, dy = 1,
/// measured on the shipped file).
pub const OATH_COLS: u32 = 2;
/// Rows in the Oathwarden's sheet.
pub const OATH_ROWS: u32 = 1;

/// The Oathwarden's atlas index for an idle frame (0 or 1).
pub fn oath_index(frame: u64) -> usize {
    (frame % u64::from(OATH_COLS)) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation: the grid the code assumes is the grid the
    /// sheet generator writes — 24 frames, indices 0..24.
    #[test]
    fn grid_indices_cover_the_sheet() {
        let mut seen = std::collections::HashSet::new();
        for facing in [Facing::Down, Facing::Left, Facing::Right, Facing::Up] {
            for col in 0..COLS as usize {
                let index = frame_index(facing, col);
                assert!(index < (COLS * ROWS) as usize);
                assert!(seen.insert(index), "index {index} twice");
            }
        }
        assert_eq!(seen.len(), 24);
    }

    /// Validation: facing follows the dominant axis, and a
    /// zero delta keeps no opinion.
    #[test]
    fn facing_follows_the_dominant_axis() {
        assert_eq!(facing_from_delta(3.0, 1.0), Some(Facing::Right));
        assert_eq!(facing_from_delta(-3.0, 1.0), Some(Facing::Left));
        assert_eq!(facing_from_delta(1.0, 3.0), Some(Facing::Down));
        assert_eq!(facing_from_delta(1.0, -3.0), Some(Facing::Up));
        assert_eq!(
            facing_from_delta(2.0, 2.0),
            Some(Facing::Down),
            "tie goes vertical"
        );
        assert_eq!(facing_from_delta(0.0, 0.0), None);
    }

    /// Validation: the idle breath alternates with its period
    /// and repeats exactly.
    #[test]
    fn idle_cycle_alternates_and_repeats() {
        assert_eq!(idle_col(0), 0);
        assert_eq!(idle_col(IDLE_TICKS - 1), 0);
        assert_eq!(idle_col(IDLE_TICKS), 1);
        assert_eq!(idle_col(2 * IDLE_TICKS), 0);
        assert_eq!(idle_index(Facing::Down, 0), 0);
        assert_eq!(idle_index(Facing::Down, IDLE_TICKS), 1);
    }

    /// Adversarial: the walk cycle actually advances with
    /// stride and wraps over exactly the walk columns — a
    /// frozen or idle-bleeding cycle fails here.
    #[test]
    fn walk_cycle_advances_over_walk_columns_only() {
        let cols: Vec<usize> = (0..8).map(walk_col).collect();
        assert_eq!(cols, vec![2, 3, 4, 5, 2, 3, 4, 5]);
        assert_eq!(walk_index(Facing::Up, 0), 3 * COLS as usize + 2);
        assert_eq!(walk_index(Facing::Up, 3), 3 * COLS as usize + 5);
    }

    /// Validation: stride steps are whole glide quanta — the
    /// shell accumulates distance and divides; the boundary
    /// belongs to the math, pinned here.
    #[test]
    fn stride_quanta_are_exact() {
        assert_eq!((STRIDE_UNITS * 4.0) as u64, 64);
        let steps = |glide: f32| (glide / STRIDE_UNITS) as u64;
        assert_eq!(steps(0.0), 0);
        assert_eq!(steps(15.9), 0);
        assert_eq!(steps(16.0), 1);
        assert_eq!(steps(64.0), 4);
    }
}

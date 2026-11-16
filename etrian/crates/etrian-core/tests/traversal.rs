//! The S3 rung 1 differential suite: the traversal state machine
//! run against the written spec's tick budgets
//! (`etrian/specs/traversal-charting.md`).
//!
//! Every number asserted here is a spec number: step 32 glide + 1
//! wait, turn 18 rotate + 12 settle, blocked steps resolving in
//! their own tick, and chart reveal landing at rest.
//!
//! Split per the estate's standing rule: validation (the budgets
//! and rules hold) and adversarial (rejections, edges, corruption
//! of the attempt itself).

use etrian_core::{
    ChartCell, Direction, Grid, Input, InputOutcome, RejectReason, Sim, Traversal, Turn,
};

/// A wall-less-free room of the given size: perimeter walls, open
/// interior (the placeholder world's shape at other sizes).
fn room(width_tiles: u32, height_tiles: u32) -> Grid {
    let mut walls = Vec::new();
    for x in 0..width_tiles as i32 {
        walls.push((x, 0));
        walls.push((x, height_tiles as i32 - 1));
    }
    for y in 0..height_tiles as i32 {
        walls.push((0, y));
        walls.push((width_tiles as i32 - 1, y));
    }
    Grid::new(width_tiles, height_tiles, &walls).expect("room grid is valid")
}

/// Drives a [`Traversal`] one tick at a time (input, then advance —
/// the kernel's per-tick order), counting ticks.
struct Drive {
    traversal: Traversal,
    ticks: u64,
}

impl Drive {
    fn new(traversal: Traversal) -> Self {
        Self {
            traversal,
            ticks: 0,
        }
    }

    fn step(&mut self, dir: Direction) -> InputOutcome {
        let outcome = self.traversal.try_step(dir);
        self.traversal.advance_tick();
        self.ticks += 1;
        outcome
    }

    fn wait(&mut self) {
        self.traversal.advance_tick();
        self.ticks += 1;
    }
}

// ---- Validation half -------------------------------------------------

/// A four-tile walk: each crossing lands exactly 32 ticks after
/// its step was issued, the waits interleave (arrivals on ticks
/// 32, 65, 98, 131), the cumulative glide is exactly the spec's
/// 128 ticks, and the machine rests after tick 132.
#[test]
fn four_tile_walk_arrivals_and_glide_budget() {
    let mut drive = Drive::new(Traversal::new(room(16, 8), 3, 3, Direction::North));
    let mut arrivals = Vec::new();
    for leg in 0..4 {
        assert_eq!(
            drive.step(Direction::East),
            InputOutcome::Accepted,
            "leg {leg} step accepted"
        );
        for _ in 0..32 {
            let before = drive.traversal.cell();
            drive.wait();
            if drive.traversal.cell() != before {
                arrivals.push(drive.ticks);
            }
        }
    }
    assert_eq!(arrivals, [32, 65, 98, 131]);
    assert_eq!(drive.traversal.cell(), (7, 3));
    assert!(!drive.traversal.is_busy());
    assert_eq!(drive.ticks, 132);
}

/// One step's full cycle: arrival on tick 32, the 1-tick wait
/// refusing actions on tick 33 (typed reason), rest by tick 34.
#[test]
fn step_cycle_is_33_ticks_with_a_1_tick_wait() {
    let mut sim = Sim::new(1);
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Accepted
    );
    for _ in 0..30 {
        sim.step(Input::Wait);
        assert_eq!(sim.traversal().cell(), (3, 3));
    }
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().cell(), (4, 3));
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Rejected {
            reason: RejectReason::MoveWaitInFlight,
        }
    );
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Accepted
    );
}

/// A quarter turn: 18 ticks rotating (facing flips on the 18th),
/// 12 settling (actions refused, typed reason), rest at tick 30 —
/// the next action is accepted on tick 31.
#[test]
fn quarter_turn_takes_thirty_ticks_and_flips_at_eighteen() {
    let mut sim = Sim::new(1);
    assert_eq!(sim.step(Input::Turn(Turn::Right)), InputOutcome::Accepted);
    for _ in 0..16 {
        sim.step(Input::Wait);
        assert_eq!(sim.traversal().facing(), Direction::North);
    }
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().facing(), Direction::East);
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Rejected {
            reason: RejectReason::SettlingInFlight,
        }
    );
    for _ in 0..11 {
        sim.step(Input::Wait);
    }
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.tick(), 30);
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Accepted
    );
}

/// A 180-degree turn is two chained quarter turns: facings flip on
/// ticks 18 and 48, the machine rests after tick 60.
#[test]
fn half_turn_is_two_quarter_turns() {
    let mut sim = Sim::new(1);
    assert_eq!(sim.step(Input::Turn(Turn::Left)), InputOutcome::Accepted);
    for _ in 0..29 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().facing(), Direction::West);
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.step(Input::Turn(Turn::Left)), InputOutcome::Accepted);
    for _ in 0..16 {
        sim.step(Input::Wait);
        assert_eq!(sim.traversal().facing(), Direction::West);
    }
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().facing(), Direction::South);
    for _ in 0..12 {
        sim.step(Input::Wait);
    }
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.tick(), 60);
}

/// Walk-turn-walk composite: step east, turn right, step south —
/// the step does not change the facing the turn set. Total budget
/// 33 + 30 + 33 = 96 ticks.
#[test]
fn walk_turn_walk_composite() {
    let mut sim = Sim::new(1);
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Accepted
    );
    for _ in 0..32 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.step(Input::Turn(Turn::Right)), InputOutcome::Accepted);
    for _ in 0..29 {
        sim.step(Input::Wait);
    }
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Accepted
    );
    for _ in 0..32 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (4, 4));
    assert_eq!(sim.traversal().facing(), Direction::East);
    assert_eq!(sim.tick(), 96);
}

/// Chart reveal lands at rest: occupied becomes Charted and the
/// faced cell Seen when the step's wait completes — not mid-glide —
/// and again for the newly faced cell when a turn settles.
#[test]
fn chart_reveals_on_rest() {
    let mut sim = Sim::new(1);
    assert_eq!(sim.traversal().chart_cell(3, 3), ChartCell::Charted);
    assert_eq!(sim.traversal().chart_cell(3, 2), ChartCell::Seen);
    assert_eq!(sim.traversal().chart_cell(4, 3), ChartCell::Unseen);

    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().chart_cell(4, 3), ChartCell::Unseen);
    for _ in 0..32 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().chart_cell(4, 3), ChartCell::Charted);
    assert_eq!(sim.traversal().chart_cell(4, 2), ChartCell::Seen);
    assert_eq!(sim.traversal().chart_cell(3, 3), ChartCell::Charted);

    assert_eq!(sim.step(Input::Turn(Turn::Right)), InputOutcome::Accepted);
    for _ in 0..29 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().chart_cell(5, 3), ChartCell::Seen);
}

/// Mid-glide position is the fixed-point lerp point, in
/// thirty-seconds: halfway across is exactly 16.
#[test]
fn position_thirtyseconds_is_linear_mid_glide() {
    let mut traversal = Traversal::new(Grid::placeholder(), 3, 3, Direction::North);
    assert_eq!(traversal.try_step(Direction::East), InputOutcome::Accepted);
    for _ in 0..16 {
        traversal.advance_tick();
    }
    assert_eq!(traversal.position_thirtyseconds(), (112, 96));
    for _ in 0..16 {
        traversal.advance_tick();
    }
    assert_eq!(traversal.cell(), (4, 3));
    assert_eq!(traversal.position_thirtyseconds(), (128, 96));
}

// ---- Adversarial half ------------------------------------------------

/// A step into the perimeter wall is Blocked: it resolves in its
/// own tick, enters no phase, and the next tick accepts an action
/// immediately — zero-tick resolution, no recovery tick.
#[test]
fn blocked_step_resolves_in_its_own_tick() {
    let mut sim = Sim::new(1);
    for _ in 0..2 {
        assert_eq!(
            sim.step(Input::Step(Direction::West)),
            InputOutcome::Accepted
        );
        for _ in 0..32 {
            sim.step(Input::Wait);
        }
    }
    assert_eq!(sim.traversal().cell(), (1, 3));
    let tick_before = sim.tick();
    assert_eq!(
        sim.step(Input::Step(Direction::West)),
        InputOutcome::Blocked
    );
    assert_eq!(sim.tick(), tick_before + 1);
    assert_eq!(sim.traversal().cell(), (1, 3));
    assert!(!sim.traversal().is_busy());
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Accepted
    );
}

/// A blocked step changes nothing else: facing stands, and the
/// wall cell it faced is not charted by the attempt.
#[test]
fn blocked_step_changes_nothing() {
    let mut traversal = Traversal::new(Grid::placeholder(), 1, 3, Direction::East);
    assert_eq!(traversal.try_step(Direction::West), InputOutcome::Blocked);
    assert_eq!(traversal.cell(), (1, 3));
    assert_eq!(traversal.facing(), Direction::East);
    assert!(!traversal.is_busy());
    assert_eq!(traversal.chart_cell(0, 3), ChartCell::Unseen);
}

/// Actions during a glide are rejected with the typed reason —
/// never queued: the glide completes east, the turn never happens,
/// and the facing is untouched (a step never changes facing).
#[test]
fn mid_glide_actions_are_rejected_with_typed_reasons() {
    let mut sim = Sim::new(1);
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Accepted
    );
    assert_eq!(
        sim.step(Input::Turn(Turn::Right)),
        InputOutcome::Rejected {
            reason: RejectReason::SteppingInFlight,
        }
    );
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Rejected {
            reason: RejectReason::SteppingInFlight,
        }
    );
    for _ in 0..29 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (4, 3));
    assert_eq!(sim.traversal().facing(), Direction::North);
}

/// A turn attempted during a rotate is rejected too.
#[test]
fn mid_turn_actions_are_rejected() {
    let mut sim = Sim::new(1);
    assert_eq!(sim.step(Input::Turn(Turn::Right)), InputOutcome::Accepted);
    assert_eq!(
        sim.step(Input::Turn(Turn::Left)),
        InputOutcome::Rejected {
            reason: RejectReason::TurningInFlight,
        }
    );
    assert_eq!(
        sim.step(Input::Step(Direction::East)),
        InputOutcome::Rejected {
            reason: RejectReason::TurningInFlight,
        }
    );
}

/// Steps off the edge of a wall-less world are Blocked, not
/// panics: outside the grid is not a cell.
#[test]
fn step_off_the_grid_edge_is_blocked() {
    let grid = Grid::new(4, 4, &[]).expect("open grid is valid");
    let mut traversal = Traversal::new(grid, 0, 0, Direction::North);
    assert_eq!(traversal.try_step(Direction::West), InputOutcome::Blocked);
    assert_eq!(traversal.try_step(Direction::North), InputOutcome::Blocked);
    assert_eq!(traversal.cell(), (0, 0));
    assert_eq!(traversal.try_step(Direction::East), InputOutcome::Accepted);
}

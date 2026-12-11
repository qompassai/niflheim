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
    ChartCell, Direction, DoorClass, Grid, Input, InputOutcome, RejectReason, Sim, Traversal, Turn,
};

/// Walks a [`Sim`] to the placeholder world's north doorstep:
/// spawn (3, 3) east twice and north twice, at rest on (5, 1)
/// facing north, the class-A door on (5, 0) ahead.
fn sim_at_north_doorstep() -> Sim {
    let mut sim = Sim::new(1);
    for dir in [
        Direction::East,
        Direction::East,
        Direction::North,
        Direction::North,
    ] {
        step_and_settle(&mut sim, dir);
    }
    assert_eq!(sim.traversal().cell(), (5, 1));
    sim
}

/// Issues one step and waits out whatever phase it starts,
/// returning with the machine at rest. Bounded: no phase chain
/// in this rung exceeds 70 ticks.
fn step_and_settle(sim: &mut Sim, dir: Direction) -> InputOutcome {
    let outcome = sim.step(Input::Step(dir));
    let mut waited = 0;
    while sim.traversal().is_busy() {
        sim.step(Input::Wait);
        waited += 1;
        assert!(waited <= 200, "machine never came to rest");
    }
    outcome
}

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

// ---- Doors (S3 rung 2) ----------------------------------------------

/// Class A: the step into the closed door starts a 21-tick wait
/// (the door opens on tick 21 of the sequence), the pending step
/// then glides as a normal step — arrival on tick 53, rest after
/// tick 54 (traversal spec, "Doors"). The faced door cell charts
/// Seen at rest before, and Charted once occupied; no reveal
/// lands mid-wait.
#[test]
fn door_class_a_wait_arrival_and_rest_budgets() {
    let mut sim = sim_at_north_doorstep();
    assert_eq!(sim.traversal().door_class(5, 0), Some(DoorClass::A));
    assert!(!sim.traversal().is_door_open(5, 0));
    assert_eq!(sim.traversal().chart_cell(5, 0), ChartCell::Seen);

    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Accepted
    );
    // Call 1 of the sequence: the wait has begun and advanced.
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 20);
    for _ in 0..9 {
        sim.step(Input::Wait);
    }
    // Mid-wait: door still closed, party still on the doorstep,
    // chart unchanged (reveal lands only at rest).
    assert!(!sim.traversal().is_door_open(5, 0));
    assert_eq!(sim.traversal().cell(), (5, 1));
    assert_eq!(sim.traversal().chart_cell(5, 0), ChartCell::Seen);
    for _ in 0..10 {
        sim.step(Input::Wait);
    }
    // 20 calls in: one tick of wait remains.
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 1);
    assert!(!sim.traversal().is_door_open(5, 0));
    // Call 21: the wait expires, the door opens, the glide starts.
    sim.step(Input::Wait);
    assert!(sim.traversal().is_door_open(5, 0));
    assert_eq!(sim.traversal().stepping_direction(), Some(Direction::North));
    assert_eq!(sim.traversal().cell(), (5, 1));
    for _ in 0..31 {
        sim.step(Input::Wait);
    }
    // 52 calls in: glide progress 31, not yet arrived.
    assert_eq!(sim.traversal().cell(), (5, 1));
    // Call 53: arrival on the door cell; the post-step wait runs.
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().cell(), (5, 0));
    assert!(sim.traversal().is_busy());
    // Call 54: rest, and the occupied door cell is Charted.
    sim.step(Input::Wait);
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.traversal().chart_cell(5, 0), ChartCell::Charted);
}

/// Class B: the 37-tick wait (the 0.61 s quantization, traversal
/// spec, "Doors") — the door opens on tick 37 of the sequence,
/// arrival on tick 69, rest after tick 70.
#[test]
fn door_class_b_wait_arrival_and_rest_budgets() {
    let mut sim = Sim::new(1);
    for dir in [
        Direction::East,
        Direction::East,
        Direction::South,
        Direction::South,
        Direction::South,
    ] {
        step_and_settle(&mut sim, dir);
    }
    assert_eq!(sim.traversal().cell(), (5, 6));
    assert_eq!(sim.traversal().door_class(5, 7), Some(DoorClass::B));

    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 36);
    for _ in 0..35 {
        sim.step(Input::Wait);
    }
    // 36 calls in: one tick of wait remains, door still closed.
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 1);
    assert!(!sim.traversal().is_door_open(5, 7));
    // Call 37: the wait expires, the door opens, the glide starts.
    sim.step(Input::Wait);
    assert!(sim.traversal().is_door_open(5, 7));
    assert_eq!(sim.traversal().stepping_direction(), Some(Direction::South));
    for _ in 0..31 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (5, 6));
    // Call 69: arrival; call 70: rest.
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().cell(), (5, 7));
    assert!(sim.traversal().is_busy());
    sim.step(Input::Wait);
    assert!(!sim.traversal().is_busy());
}

/// An open door is floor: stepping back out of the doorway and
/// back in again is the plain 33-tick step cycle — no wait phase
/// is entered at all.
#[test]
fn open_door_pass_through_is_the_plain_step_cycle() {
    let mut sim = sim_at_north_doorstep();
    assert_eq!(
        step_and_settle(&mut sim, Direction::North),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().cell(), (5, 0));
    assert!(sim.traversal().is_door_open(5, 0));

    // Back out through the open door: arrival on tick 32, rest 33.
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 0);
    for _ in 0..31 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (5, 1));
    assert!(sim.traversal().is_busy());
    sim.step(Input::Wait);
    assert!(!sim.traversal().is_busy());

    // And back in, the same plain cycle.
    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().stepping_direction(), Some(Direction::North));
    for _ in 0..31 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (5, 0));
    sim.step(Input::Wait);
    assert!(!sim.traversal().is_busy());
}

/// The wait is a property of the door, not of the approach side:
/// crossing a divided room's class-A door from the north and its
/// class-B door from the south runs both waits in full.
#[test]
fn door_wait_is_bidirectional() {
    // An 8 x 8 room split by a wall row at y = 3, pierced by a
    // class-A door at (2, 3) and a class-B door at (5, 3).
    let mut walls = Vec::new();
    for x in 0..8 {
        walls.push((x, 0));
        walls.push((x, 7));
    }
    for y in 0..8 {
        walls.push((0, y));
        walls.push((7, y));
    }
    for x in 1..=6 {
        if x != 2 && x != 5 {
            walls.push((x, 3));
        }
    }
    let grid = Grid::with_doors(8, 8, &walls, &[(2, 3, DoorClass::A), (5, 3, DoorClass::B)])
        .expect("divided room is valid");
    let mut drive = Drive::new(Traversal::new(grid, 2, 2, Direction::South));

    // North side into the class-A door: arrival 53, rest 54.
    let leg_start = drive.ticks;
    assert_eq!(drive.step(Direction::South), InputOutcome::Accepted);
    drive.wait_until(100, |t| t.cell() == (2, 3));
    assert_eq!(drive.ticks - leg_start, 53);
    drive.wait_until(100, |t| !t.is_busy());
    assert_eq!(drive.ticks - leg_start, 54);
    assert!(drive.traversal.is_door_open(2, 3));

    // South across the room to the class-B door's south side.
    assert_eq!(drive.step(Direction::South), InputOutcome::Accepted);
    drive.wait_until(100, |t| !t.is_busy());
    for _ in 0..3 {
        assert_eq!(drive.step(Direction::East), InputOutcome::Accepted);
        drive.wait_until(100, |t| !t.is_busy());
    }
    assert_eq!(drive.traversal.cell(), (5, 4));

    // South side into the class-B door: arrival 69, rest 70.
    let leg_start = drive.ticks;
    assert_eq!(drive.step(Direction::North), InputOutcome::Accepted);
    drive.wait_until(100, |t| t.cell() == (5, 3));
    assert_eq!(drive.ticks - leg_start, 69);
    drive.wait_until(100, |t| !t.is_busy());
    assert_eq!(drive.ticks - leg_start, 70);
    assert!(drive.traversal.is_door_open(5, 3));
}

impl Drive {
    /// Waits until `condition` holds, failing the test if it does
    /// not hold within `max_ticks` waits.
    fn wait_until(&mut self, max_ticks: u64, mut condition: impl FnMut(&Traversal) -> bool) {
        let mut waited = 0;
        while !condition(&self.traversal) {
            self.wait();
            waited += 1;
            assert!(waited <= max_ticks, "drive condition never held");
        }
    }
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

/// During a door wait, step and turn actions are rejected with
/// the door-wait reason — the ForbidInput lock names the phase
/// that owns it.
#[test]
fn door_wait_rejections_carry_the_typed_reason() {
    let mut sim = sim_at_north_doorstep();
    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Accepted
    );
    assert_eq!(
        sim.step(Input::Step(Direction::South)),
        InputOutcome::Rejected {
            reason: RejectReason::DoorWaitInFlight,
        }
    );
    assert_eq!(
        sim.step(Input::Turn(Turn::Left)),
        InputOutcome::Rejected {
            reason: RejectReason::DoorWaitInFlight,
        }
    );
}

/// Rejected inputs during a door wait neither shorten nor
/// restart it: firing a step input on every tick of the wait
/// still lands the arrival on tick 53 exactly.
#[test]
fn door_wait_rejections_do_not_restart_the_wait() {
    let mut sim = sim_at_north_doorstep();
    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Accepted
    );
    // Calls 2..=21: the wait is in flight for every evaluation,
    // so every firing is rejected with the door-wait reason (the
    // door opens in call 21's advance, after the evaluation).
    for _ in 0..20 {
        assert_eq!(
            sim.step(Input::Step(Direction::North)),
            InputOutcome::Rejected {
                reason: RejectReason::DoorWaitInFlight,
            }
        );
    }
    assert!(sim.traversal().is_door_open(5, 0));
    for _ in 0..31 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().cell(), (5, 1));
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().cell(), (5, 0));
    sim.step(Input::Wait);
    assert!(!sim.traversal().is_busy());
}

/// A step towards a door attempted mid-turn is rejected with the
/// turning reason — the in-flight phase owns the lock, not the
/// door. Once the turn settles, the same step starts the wait.
#[test]
fn door_step_during_a_turn_is_rejected_with_the_turning_reason() {
    let mut sim = sim_at_north_doorstep();
    assert_eq!(sim.step(Input::Turn(Turn::Right)), InputOutcome::Accepted);
    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Rejected {
            reason: RejectReason::TurningInFlight,
        }
    );
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 0);
    assert!(!sim.traversal().is_door_open(5, 0));
    for _ in 0..28 {
        sim.step(Input::Wait);
    }
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.traversal().facing(), Direction::East);
    assert_eq!(
        sim.step(Input::Step(Direction::North)),
        InputOutcome::Accepted
    );
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 20);
}

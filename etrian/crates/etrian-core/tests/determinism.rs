//! The determinism harness (SPEC sections 4-5): the programme's
//! exit gate for every stage. A scripted input sequence must
//! replay byte-identical — same final state hash — on every run,
//! and the hash must not move when the same inputs are delivered
//! at a different wall-clock pace (the simulation reads no clock).
//!
//! Split per the estate's standing rule: half validation (the
//! contract holds), half adversarial (boundaries, edge seeds,
//! corruption).

use std::thread::sleep;
use std::time::Duration;

use etrian_core::{Direction, Input, MAX_TRANSCRIPT_TICKS, Sim, Transcript, TranscriptError, Turn};

/// One step leg: the step plus the 32 waits its glide (32 ticks)
/// and post-step wait (1 tick) consume, so the next leg starts at
/// rest. S3 rung 1 budgets (traversal spec).
fn leg_step(inputs: &mut Vec<Input>, dir: Direction) {
    inputs.push(Input::Step(dir));
    for _ in 0..32 {
        inputs.push(Input::Wait);
    }
}

/// One turn leg: the turn plus the 29 waits its rotate (18 ticks)
/// and settle (12 ticks) consume.
fn leg_turn(inputs: &mut Vec<Input>, turn: Turn) {
    inputs.push(Input::Turn(turn));
    for _ in 0..29 {
        inputs.push(Input::Wait);
    }
}

/// The scripted sequence the harness replays: steps in every
/// direction, quarter turns (including a 180 in two turns), a
/// blocked step against the placeholder world's perimeter wall,
/// and an idle tail — every traversal behaviour in one fixed
/// script, starting and ending at rest.
fn script() -> Vec<Input> {
    let mut inputs = Vec::new();
    leg_step(&mut inputs, Direction::East);
    leg_step(&mut inputs, Direction::East);
    leg_turn(&mut inputs, Turn::Right);
    leg_step(&mut inputs, Direction::South);
    leg_turn(&mut inputs, Turn::Right);
    leg_step(&mut inputs, Direction::West);
    leg_step(&mut inputs, Direction::West);
    leg_step(&mut inputs, Direction::West);
    leg_step(&mut inputs, Direction::West);
    // At (1, 4) facing south: one more west step is blocked by the
    // perimeter wall and resolves in its own tick.
    inputs.push(Input::Step(Direction::West));
    leg_turn(&mut inputs, Turn::Left);
    leg_turn(&mut inputs, Turn::Left);
    leg_step(&mut inputs, Direction::North);
    for _ in 0..40 {
        inputs.push(Input::Wait);
    }
    inputs
}

// ---- Validation half -------------------------------------------------

/// The same seed + inputs produce the same final hash, twice.
#[test]
fn replay_is_byte_identical() {
    let inputs = script();
    let first = Transcript::record(0xE721, &inputs).expect("script within bound");
    let second = Transcript::record(0xE721, &inputs).expect("script within bound");
    assert_eq!(first, second);
    assert_eq!(first.verify(), Ok(first.final_hash));
}

/// The hash does not move when inputs arrive at a different pace:
/// one burst run vs a run that sleeps between chunks.
#[test]
fn hash_is_independent_of_wall_clock_pace() {
    let inputs = script();
    let mut burst = Sim::new(99);
    let burst_hash = burst.run(&inputs);

    let mut paced = Sim::new(99);
    for chunk in inputs.chunks(17) {
        paced.run(chunk);
        sleep(Duration::from_millis(2));
    }
    assert_eq!(paced.state_hash(), burst_hash);
    assert_eq!(paced.tick(), burst.tick());
}

/// A tile crossing lands after exactly 32 ticks of input, per the
/// recovered step duration (traversal spec; DECODER-REPORT
/// section 4.3).
#[test]
fn crossing_lands_on_the_thirtysecond_tick() {
    let mut sim = Sim::new(1);
    let (start_x, start_y) = sim.traversal().cell();
    sim.step(Input::Step(Direction::East));
    for _ in 0..30 {
        sim.step(Input::Wait);
        assert_eq!(sim.traversal().cell(), (start_x, start_y));
    }
    sim.step(Input::Wait);
    assert_eq!(sim.traversal().cell(), (start_x + 1, start_y));
}

/// One door leg: the step into a closed door plus the waits its
/// wait phase (class ticks), glide (32), and post-step wait (1)
/// consume, so the next leg starts at rest. S3 rung 2 budgets
/// (traversal spec, "Doors").
fn leg_door(inputs: &mut Vec<Input>, dir: Direction, wait_ticks: usize) {
    inputs.push(Input::Step(dir));
    for _ in 0..(wait_ticks + 32) {
        inputs.push(Input::Wait);
    }
}

/// A transcript that opens both of the placeholder world's doors
/// (class A north, class B south) replays byte-identical, and the
/// run ends standing in the south doorway with both doors open.
#[test]
fn door_transcript_replays_byte_identical() {
    let mut inputs = Vec::new();
    leg_step(&mut inputs, Direction::East);
    leg_step(&mut inputs, Direction::East);
    leg_step(&mut inputs, Direction::North);
    leg_step(&mut inputs, Direction::North);
    leg_door(&mut inputs, Direction::North, 21);
    leg_step(&mut inputs, Direction::South);
    leg_step(&mut inputs, Direction::South);
    leg_step(&mut inputs, Direction::South);
    leg_step(&mut inputs, Direction::South);
    leg_step(&mut inputs, Direction::South);
    leg_step(&mut inputs, Direction::South);
    leg_door(&mut inputs, Direction::South, 37);

    let first = Transcript::record(0xD002, &inputs).expect("script within bound");
    let second = Transcript::record(0xD002, &inputs).expect("script within bound");
    assert_eq!(first, second);
    assert_eq!(first.verify(), Ok(first.final_hash));

    let mut sim = Sim::new(0xD002);
    sim.run(&inputs);
    assert_eq!(sim.traversal().cell(), (5, 7));
    assert!(sim.traversal().is_door_open(5, 0));
    assert!(sim.traversal().is_door_open(5, 7));
    assert!(!sim.traversal().is_busy());
}

/// Transcripts survive a serde round trip and still verify.
#[test]
fn transcript_survives_serialization() {
    let recorded = Transcript::record(7, &script()).expect("script within bound");
    let json = serde_json::to_string(&recorded).expect("transcript serializes");
    let decoded: Transcript = serde_json::from_str(&json).expect("transcript deserializes");
    assert_eq!(decoded, recorded);
    assert_eq!(decoded.verify(), Ok(recorded.final_hash));
}

// ---- Adversarial half ------------------------------------------------

/// An empty transcript is valid and hashes to the initial state.
#[test]
fn empty_transcript_hashes_initial_state() {
    let recorded = Transcript::record(5, &[]).expect("empty is within bound");
    assert_eq!(recorded.final_hash, Sim::new(5).state_hash());
    assert_eq!(recorded.verify(), Ok(recorded.final_hash));
}

/// Edge seeds (0, u64::MAX) replay deterministically and
/// distinctly.
#[test]
fn edge_seeds_replay_deterministically() {
    let inputs = script();
    for seed in [0u64, u64::MAX] {
        let a = Transcript::record(seed, &inputs).expect("within bound");
        let b = Transcript::record(seed, &inputs).expect("within bound");
        assert_eq!(a.final_hash, b.final_hash);
        assert_eq!(a.verify(), Ok(a.final_hash));
    }
    let zero = Transcript::record(0, &inputs).expect("within bound");
    let max = Transcript::record(u64::MAX, &inputs).expect("within bound");
    assert_ne!(zero.final_hash, max.final_hash);
}

/// A transcript with one input flipped is rejected, not repaired.
/// The flipped input is the final one: the script's patrol legs
/// can reroute the party yet converge to the same final state, so
/// the tamper must be one that provably moves the end state — a
/// south step on the last tick starts a glide the recorded run
/// never made (the script ends at rest, so it is accepted).
#[test]
fn corrupted_input_is_rejected() {
    let mut tampered = Transcript::record(3, &script()).expect("within bound");
    let last = tampered.inputs.len() - 1;
    assert_eq!(tampered.inputs[last], Input::Wait);
    tampered.inputs[last] = Input::Step(Direction::South);
    match tampered.verify() {
        Err(TranscriptError::HashMismatch { .. }) => {}
        other => panic!("expected HashMismatch, got {other:?}"),
    }
}

/// A transcript with a tampered final hash is rejected.
#[test]
fn corrupted_hash_is_rejected() {
    let mut tampered = Transcript::record(3, &script()).expect("within bound");
    tampered.final_hash ^= 0x1;
    assert!(matches!(
        tampered.verify(),
        Err(TranscriptError::HashMismatch { .. })
    ));
}

/// An over-long transcript is refused before any simulation runs —
/// on the record path and on the verify path alike.
#[test]
fn overlong_transcript_is_refused() {
    let inputs = vec![Input::Wait; MAX_TRANSCRIPT_TICKS + 1];
    assert!(matches!(
        Transcript::record(1, &inputs),
        Err(TranscriptError::TooLong { .. })
    ));
    let hostile = Transcript {
        seed: 1,
        inputs,
        final_hash: 0,
        encounters: Vec::new(),
    };
    assert!(matches!(
        hostile.verify(),
        Err(TranscriptError::TooLong { .. })
    ));
}

/// A long run (100k idle ticks) stays deterministic end to end.
#[test]
fn long_run_stays_deterministic() {
    let inputs = vec![Input::Wait; 100_000];
    let a = Transcript::record(11, &inputs).expect("within bound");
    assert_eq!(a.verify(), Ok(a.final_hash));
}

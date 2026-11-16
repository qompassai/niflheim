//! Save envelope gates (SPEC section 4): round-trip fidelity, the
//! additive-default discipline, the S0 legacy conversion, and
//! corrupt-save rejection. Half validation, half adversarial, per
//! the estate's standing rule.

use etrian_core::{
    ChartCell, Direction, DoorClass, Input, PhaseKind, SAVE_FORMAT_VERSION, SaveEnvelope,
    SaveError, Sim, WalkerSave,
};

/// Issues one step and waits out whatever phase it starts,
/// returning with the machine at rest. Bounded: no phase chain
/// in this rung exceeds 70 ticks.
fn step_and_settle(sim: &mut Sim, dir: Direction) {
    sim.step(Input::Step(dir));
    let mut waited = 0;
    while sim.traversal().is_busy() {
        sim.step(Input::Wait);
        waited += 1;
        assert!(waited <= 200, "machine never came to rest");
    }
}

/// A sim standing mid-door-wait: walked to the placeholder
/// world's north doorstep (5, 1), stepped into the class-A door,
/// and waited 5 more ticks (15 of the 21 wait ticks remain).
fn mid_door_wait_sim() -> Sim {
    let mut sim = Sim::new(0xD00D);
    for dir in [
        Direction::East,
        Direction::East,
        Direction::North,
        Direction::North,
    ] {
        step_and_settle(&mut sim, dir);
    }
    sim.step(Input::Step(Direction::North));
    for _ in 0..5 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.traversal().door_wait_remaining_ticks(), 15);
    sim
}

/// Runs a sim partway through a step glide so the snapshot carries
/// every field class (seed, tick, RNG state, trace, glide state).
fn mid_glide_sim() -> Sim {
    let mut sim = Sim::new(0xBEEF);
    sim.step(Input::Step(Direction::East));
    for _ in 0..5 {
        sim.step(Input::Wait);
    }
    sim
}

// ---- Validation half -------------------------------------------------

/// A snapshot restores to a bit-identical simulation: same hash,
/// and the restored sim stays in lockstep with the original
/// afterwards.
#[test]
fn round_trip_restores_identical_state() {
    let mut original = mid_glide_sim();
    let envelope = original.to_save();
    let json = serde_json::to_string(&envelope).expect("envelope serializes");
    let decoded: SaveEnvelope = serde_json::from_str(&json).expect("envelope deserializes");
    let mut restored = Sim::from_save(&decoded).expect("own save restores");
    assert_eq!(restored.state_hash(), original.state_hash());
    for _ in 0..40 {
        original.step(Input::Wait);
        restored.step(Input::Wait);
    }
    assert_eq!(restored.state_hash(), original.state_hash());
}

/// The additive discipline: a save holding only the version field
/// loads with every core field defaulted.
#[test]
fn minimal_save_loads_with_defaults() {
    let json = format!("{{\"format_version\":{SAVE_FORMAT_VERSION}}}");
    let envelope: SaveEnvelope = serde_json::from_str(&json).expect("minimal save deserializes");
    // The defaulted core has rng_state 0, which the restore
    // boundary rejects as a typed error — defaults load,
    // validation still bites.
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidRngState)
    );
    let mut envelope = envelope;
    envelope.core.rng_state = 1;
    // The defaulted legacy walker cell (0, 0) was a valid cell of
    // S0's wall-less grid but is a perimeter wall in the S3 world,
    // so the conversion rejects it; name a free cell and the
    // defaulted save loads whole.
    envelope.core.walker.cell_x = 3;
    envelope.core.walker.cell_y = 3;
    assert!(Sim::from_save(&envelope).is_ok());
}

/// An S0-era save (no traversal section) restores by conversion:
/// the party stands at the saved cell with the saved facing, the
/// spawn reveal applied.
#[test]
fn legacy_save_restores_via_conversion() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.present = false;
    envelope.core.walker = WalkerSave {
        cell_x: 4,
        cell_y: 3,
        facing: Direction::South,
        glide_dir: None,
        glide_progress_ticks: 0,
    };
    let restored = Sim::from_save(&envelope).expect("legacy save converts");
    assert_eq!(restored.traversal().cell(), (4, 3));
    assert_eq!(restored.traversal().facing(), Direction::South);
    assert!(!restored.traversal().is_busy());
    assert_eq!(restored.traversal().chart_cell(4, 3), ChartCell::Charted);
    assert_eq!(restored.traversal().chart_cell(4, 4), ChartCell::Seen);
}

/// Door state is snapshot state in both its states and mid-wait:
/// a closed door restores closed (hash-identical), a save taken
/// inside the wait restores with the wait's remainder intact and
/// both sims finish the crossing in lockstep, and an opened door
/// restores open and passes as floor.
#[test]
fn door_state_survives_round_trip_in_both_states() {
    // Closed.
    let fresh = Sim::new(0xD00D);
    let envelope = fresh.to_save();
    let restored = Sim::from_save(&envelope).expect("own save restores");
    assert_eq!(restored.state_hash(), fresh.state_hash());
    assert_eq!(restored.traversal().door_class(5, 0), Some(DoorClass::A));
    assert!(!restored.traversal().is_door_open(5, 0));

    // Mid-wait.
    let mut original = mid_door_wait_sim();
    let envelope = original.to_save();
    assert_eq!(envelope.core.traversal.phase.kind, PhaseKind::DoorWait);
    let mut restored = Sim::from_save(&envelope).expect("mid-wait save restores");
    assert_eq!(restored.state_hash(), original.state_hash());
    assert_eq!(restored.traversal().door_wait_remaining_ticks(), 15);
    for _ in 0..60 {
        original.step(Input::Wait);
        restored.step(Input::Wait);
    }
    assert_eq!(restored.state_hash(), original.state_hash());
    assert_eq!(restored.traversal().cell(), (5, 0));
    assert!(restored.traversal().is_door_open(5, 0));

    // Open.
    let envelope = original.to_save();
    let mut restored = Sim::from_save(&envelope).expect("open-door save restores");
    assert_eq!(restored.state_hash(), original.state_hash());
    assert!(restored.traversal().is_door_open(5, 0));
    // Back out through the open door: the plain step cycle,
    // arrival on tick 32 of the sequence.
    restored.step(Input::Step(Direction::South));
    assert_eq!(restored.traversal().door_wait_remaining_ticks(), 0);
    for _ in 0..31 {
        restored.step(Input::Wait);
    }
    assert_eq!(restored.traversal().cell(), (5, 1));
}

/// A rung-1 save (traversal section present, no door words —
/// the additive fields had not been written yet) restores whole:
/// its world is the world it was written in, one without doors.
#[test]
fn rung1_save_without_door_words_restores() {
    let original = Sim::new(0xD00D);
    let mut envelope = original.to_save();
    envelope.core.traversal.door_bits = Vec::new();
    envelope.core.traversal.door_class_b_bits = Vec::new();
    envelope.core.traversal.door_open_bits = Vec::new();
    let restored = Sim::from_save(&envelope).expect("rung-1 save restores");
    assert_eq!(restored.traversal().cell(), (3, 3));
    assert_eq!(restored.traversal().door_class(5, 0), None);
    assert_ne!(restored.state_hash(), original.state_hash());
}

/// Chart state is snapshot state: a save taken after a step leg
/// restores the chart exactly.
#[test]
fn chart_state_survives_round_trip() {
    let mut sim = Sim::new(7);
    sim.step(Input::Step(Direction::East));
    for _ in 0..32 {
        sim.step(Input::Wait);
    }
    let envelope = sim.to_save();
    let restored = Sim::from_save(&envelope).expect("own save restores");
    assert_eq!(restored.state_hash(), sim.state_hash());
    assert_eq!(restored.traversal().chart_cell(3, 3), ChartCell::Charted);
    assert_eq!(restored.traversal().chart_cell(4, 3), ChartCell::Charted);
    assert_eq!(restored.traversal().chart_cell(4, 2), ChartCell::Seen);
    assert_eq!(restored.traversal().chart_cell(5, 3), ChartCell::Unseen);
}

// ---- Adversarial half ------------------------------------------------

/// A save from a newer format version is rejected, never
/// downgraded.
#[test]
fn future_version_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.format_version = SAVE_FORMAT_VERSION + 1;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::UnsupportedVersion {
            found: SAVE_FORMAT_VERSION + 1,
            supported: SAVE_FORMAT_VERSION,
        })
    );
}

/// Version 0 is not a version this programme has ever written.
#[test]
fn zero_version_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.format_version = 0;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidVersion { found: 0 })
    );
}

/// A traversal snapshot outside the grid is rejected at restore.
#[test]
fn out_of_grid_traversal_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.cell_x = 99;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );
}

/// A step snapshot with impossible progress (a full glide that
/// never landed) is rejected at restore.
#[test]
fn impossible_step_progress_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    assert_eq!(envelope.core.traversal.phase.kind, PhaseKind::Stepping);
    envelope.core.traversal.phase.progress_ticks = 32;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );
}

/// A chart byte that is not a chart code is rejected at restore.
#[test]
fn corrupt_chart_byte_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.chart[0] = 9;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );
}

/// Corrupt door words are rejected at restore, never panicked
/// on and never half-read: a door bit on a wall cell, a class bit
/// or an open bit with no door under it, a truncated word vector,
/// and door-wait snapshots with impossible remainders.
#[test]
fn corrupt_door_words_are_rejected() {
    // A door bit on the wall cell (0, 0).
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.door_bits[0] |= 1;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );

    // A class bit on (3, 3), which carries no door.
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.door_class_b_bits[0] |= 1 << 27;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );

    // An open bit on (3, 3), which carries no door.
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.door_open_bits[0] |= 1 << 27;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );

    // A truncated door word vector (neither empty nor 64 words).
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.door_bits.truncate(3);
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );

    // A door wait with no ticks left, and one longer than the
    // class-A wait it names.
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.phase.remaining_ticks = 0;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );
    let mut envelope = mid_door_wait_sim().to_save();
    envelope.core.traversal.phase.remaining_ticks = 22;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidTraversalState)
    );
}

/// A legacy walker snapshot outside the S0 grid is rejected at
/// restore, under the legacy error.
#[test]
fn legacy_out_of_grid_walker_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.present = false;
    envelope.core.walker.cell_x = 99;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidWalkerState)
    );
}

/// A legacy glide snapshot with impossible progress (the S0 bound
/// was a 16-tick glide) is rejected at restore.
#[test]
fn legacy_impossible_glide_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.present = false;
    envelope.core.walker.glide_dir = Some(Direction::East);
    envelope.core.walker.glide_progress_ticks = 16;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidWalkerState)
    );
}

/// A legacy cell that the S3 world has since walled (its
/// perimeter) is rejected at conversion, not restored into a wall.
#[test]
fn legacy_walled_cell_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.traversal.present = false;
    envelope.core.walker.cell_x = 0;
    envelope.core.walker.cell_y = 0;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidWalkerState)
    );
}

/// Malformed JSON never reaches the restore path at all.
#[test]
fn malformed_json_is_rejected() {
    assert!(serde_json::from_str::<SaveEnvelope>("{\"format_version\":").is_err());
    assert!(serde_json::from_str::<SaveEnvelope>("not json").is_err());
}

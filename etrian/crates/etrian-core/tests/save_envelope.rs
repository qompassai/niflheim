//! Save envelope gates (SPEC section 4): round-trip fidelity, the
//! additive-default discipline, the S0 legacy conversion, and
//! corrupt-save rejection. Half validation, half adversarial, per
//! the estate's standing rule.

use etrian_core::{
    ChartCell, Direction, Input, PhaseKind, SAVE_FORMAT_VERSION, SaveEnvelope, SaveError, Sim,
    WalkerSave,
};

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

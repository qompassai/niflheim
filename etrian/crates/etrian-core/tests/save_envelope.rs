//! Save envelope gates (SPEC section 4): round-trip fidelity, the
//! additive-default discipline, and corrupt-save rejection. Half
//! validation, half adversarial, per the estate's standing rule.

use etrian_core::{Direction, Input, SAVE_FORMAT_VERSION, SaveEnvelope, SaveError, Sim};

/// Runs a sim partway through a glide so the snapshot carries every
/// field class (seed, tick, RNG state, trace, glide state).
fn mid_glide_sim() -> Sim {
    let mut sim = Sim::new(0xBEEF);
    sim.step(Input::Step(Direction::East));
    for _ in 0..5 {
        sim.step(Input::Wait);
    }
    sim
}

// ---- Validation half -------------------------------------------------

/// A snapshot restores to a bit-identical simulation: same hash, and
/// the restored sim stays in lockstep with the original afterwards.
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
    // The defaulted core has rng_state 0, which the restore boundary
    // rejects as a typed error — defaults load, validation still bites.
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidRngState)
    );
    let mut envelope = envelope;
    envelope.core.rng_state = 1;
    assert!(Sim::from_save(&envelope).is_ok());
}

// ---- Adversarial half ------------------------------------------------

/// A save from a newer format version is rejected, never downgraded.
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

/// A walker snapshot outside the grid is rejected at restore.
#[test]
fn out_of_grid_walker_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.walker.cell_x = 99;
    assert_eq!(
        Sim::from_save(&envelope).err(),
        Some(SaveError::InvalidWalkerState)
    );
}

/// A glide snapshot with impossible progress is rejected at restore.
#[test]
fn impossible_glide_is_rejected() {
    let mut envelope = mid_glide_sim().to_save();
    envelope.core.walker.glide_progress_ticks = 16;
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

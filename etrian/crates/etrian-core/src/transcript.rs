//! Input transcripts: the replay substrate of SPEC section 5. A
//! transcript records a seed, the exact input of every tick, the
//! state hash the run ended at, and (S4 rung 1, additively) the
//! encounters the run triggered. Verification re-runs the
//! simulation from the seed and compares hashes and encounters
//! alike — a transcript that does not reproduce is rejected,
//! never repaired.

use serde::{Deserialize, Serialize};

use crate::foe::Encounter;
use crate::sim::{Input, Sim, StateHash};

/// Maximum ticks a transcript may hold. Verification re-runs the whole
/// transcript, so its length is a work bound: one million ticks is far
/// beyond any S0 session and keeps a corrupt or hostile transcript
/// from demanding unbounded replay time.
pub const MAX_TRANSCRIPT_TICKS: usize = 1_000_000;

/// A recorded run: seed + per-tick inputs + the final state hash
/// + the encounters the run triggered.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct Transcript {
    /// The seed the run started from.
    pub seed: u64,
    /// One input per tick, in tick order.
    pub inputs: Vec<Input>,
    /// The state hash the recorded run ended at.
    pub final_hash: StateHash,
    /// The encounters the run triggered, in tick order (S4 rung
    /// 1, additive: transcripts recorded before encounters existed
    /// deserialize with an empty log — and verify against a world
    /// whose runs trigger none only if the replay agrees).
    #[serde(default)]
    pub encounters: Vec<Encounter>,
}

/// Ways a transcript can fail to record or verify.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TranscriptError {
    /// The transcript exceeds [`MAX_TRANSCRIPT_TICKS`].
    TooLong {
        /// Ticks the transcript tried to carry.
        ticks: usize,
        /// The bound it exceeded.
        max: usize,
    },
    /// Re-running the inputs does not reproduce the recorded hash
    /// (the transcript was altered, or recorded by a different build).
    HashMismatch {
        /// The hash stored in the transcript.
        recorded: StateHash,
        /// The hash the verification run computed.
        recomputed: StateHash,
    },
    /// Re-running the inputs does not reproduce the recorded
    /// encounter log (the transcript was altered, or recorded by
    /// a different build).
    EncounterMismatch {
        /// The encounters stored in the transcript.
        recorded: Vec<Encounter>,
        /// The encounters the verification run re-derived.
        recomputed: Vec<Encounter>,
    },
}

impl Transcript {
    /// Records a run: executes `inputs` from `seed` and stores the
    /// resulting final hash. Fails with
    /// [`TranscriptError::TooLong`] past the tick bound, before running
    /// anything.
    pub fn record(seed: u64, inputs: &[Input]) -> Result<Self, TranscriptError> {
        check_length(inputs.len())?;
        let mut sim = Sim::new(seed);
        let final_hash = sim.run(inputs);
        Ok(Self {
            seed,
            inputs: inputs.to_vec(),
            final_hash,
            encounters: sim.encounters().to_vec(),
        })
    }

    /// Re-runs the transcript from its seed and checks the final hash.
    /// On success returns the recomputed hash (equal to
    /// `self.final_hash`). The length bound is checked before any
    /// simulation runs, so a deserialized transcript cannot demand
    /// unbounded verification work.
    pub fn verify(&self) -> Result<StateHash, TranscriptError> {
        check_length(self.inputs.len())?;
        let mut sim = Sim::new(self.seed);
        let recomputed = sim.run(&self.inputs);
        if recomputed != self.final_hash {
            return Err(TranscriptError::HashMismatch {
                recorded: self.final_hash,
                recomputed,
            });
        }
        if sim.encounters() != self.encounters.as_slice() {
            return Err(TranscriptError::EncounterMismatch {
                recorded: self.encounters.clone(),
                recomputed: sim.encounters().to_vec(),
            });
        }
        Ok(recomputed)
    }
}

/// The shared length bound for record and verify.
fn check_length(ticks: usize) -> Result<(), TranscriptError> {
    if ticks > MAX_TRANSCRIPT_TICKS {
        return Err(TranscriptError::TooLong {
            ticks,
            max: MAX_TRANSCRIPT_TICKS,
        });
    }
    Ok(())
}

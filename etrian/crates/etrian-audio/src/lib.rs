#![forbid(unsafe_code)]
//! `etrian-audio` — original score/SE playback (SPEC section 4).
//!
//! Owned: the playback rules (track assignment, loop points) and the
//! playback-engine binding. All audio in the rebuild is original
//! composition (Owner ruling DP-4: original score brief, per-title
//! themes); this crate never touches the originals' audio assets.
//! Production obeys the estate audio-silence rule: audio exists as
//! files, and nothing is played aloud without the Owner.
//!
//! S0 state: contract only. Playback lands at S11.

/// Maximum simultaneous voices the playback layer will ever mix — a
/// named bound so S11's engine work starts from a contract, not a
/// discovery.
pub const MAX_VOICES: u32 = 32;

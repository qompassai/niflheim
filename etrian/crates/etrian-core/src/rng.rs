//! Deterministic 64-bit RNG: splitmix64 seeding over an xorshift64*
//! stream — the estate pattern (Niflheim's TUI animation uses the same
//! hash family). The generator is a pure function of its state: no
//! clock, no OS entropy. Two generators with the same seed produce
//! identical streams on every platform, which is what makes transcript
//! replay (SPEC section 5) possible.

/// SplitMix64 increment (the golden-gamma constant).
const SPLITMIX_INCREMENT: u64 = 0x9E37_79B9_7F4A_7C15;
/// SplitMix64 first mix multiplier.
const SPLITMIX_MIX_A: u64 = 0xBF58_476D_1CE4_E5B9;
/// SplitMix64 second mix multiplier.
const SPLITMIX_MIX_B: u64 = 0x94D0_49BB_1331_11EB;
/// xorshift64* output multiplier.
const XORSHIFT_MULTIPLIER: u64 = 0x2545_F491_4F6C_DD1D;

/// A deterministic 64-bit generator with a single-word state.
///
/// Contract: `next_u64` is the only mutator. The raw state is exposed
/// for state hashing and save snapshots; restoring a state resumes the
/// stream exactly where it left off.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rng64 {
    state: u64,
}

impl Rng64 {
    /// Creates a generator from `seed`. The seed passes through one
    /// splitmix64 round so adjacent seeds produce decorrelated streams.
    /// Every seed is valid, including 0.
    pub fn new(seed: u64) -> Self {
        let mut rng = Self { state: seed };
        rng.state = rng.splitmix_next();
        // xorshift requires a non-zero state. The splitmix round maps
        // exactly one seed to zero; substitute the increment constant
        // for that seed so the invariant holds for every input.
        if rng.state == 0 {
            rng.state = SPLITMIX_INCREMENT;
        }
        rng
    }

    /// The current raw state, for hashing and save snapshots.
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Restores a generator from a raw state previously taken from
    /// [`Rng64::state`]. Returns `None` for the invalid zero state.
    pub fn from_state(state: u64) -> Option<Self> {
        if state == 0 {
            None
        } else {
            Some(Self { state })
        }
    }

    /// Advances the state by one splitmix64 round and returns the mixed
    /// value. Used once at seeding; the stream itself is xorshift64*.
    fn splitmix_next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(SPLITMIX_INCREMENT);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(SPLITMIX_MIX_A);
        z = (z ^ (z >> 27)).wrapping_mul(SPLITMIX_MIX_B);
        z ^ (z >> 31)
    }

    /// Advances the generator and returns the next 64-bit value
    /// (xorshift64*: shifts 12/25/27, star multiplier).
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(XORSHIFT_MULTIPLIER)
    }
}

#[cfg(test)]
mod tests {
    use super::Rng64;

    /// Validation: the same seed reproduces the same stream, twice.
    #[test]
    fn same_seed_same_stream() {
        let mut a = Rng64::new(42);
        let mut b = Rng64::new(42);
        for _ in 0..1_000 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_eq!(a.state(), b.state());
    }

    /// Adversarial: edge seeds stay valid and decorrelated.
    #[test]
    fn edge_seeds_are_valid_and_distinct() {
        let mut zero = Rng64::new(0);
        let mut max = Rng64::new(u64::MAX);
        assert_ne!(zero.state(), 0);
        assert_ne!(max.state(), 0);
        assert_ne!(zero.next_u64(), max.next_u64());
    }

    /// Validation: a state snapshot resumes the stream exactly.
    #[test]
    fn state_round_trip_resumes_stream() {
        let mut a = Rng64::new(7);
        for _ in 0..10 {
            a.next_u64();
        }
        let mut resumed = Rng64::from_state(a.state()).expect("non-zero state");
        for _ in 0..100 {
            assert_eq!(a.next_u64(), resumed.next_u64());
        }
    }

    /// Adversarial: the zero state is rejected at the boundary.
    #[test]
    fn zero_state_is_rejected() {
        assert!(Rng64::from_state(0).is_none());
    }
}

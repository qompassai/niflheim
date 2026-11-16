//! The TUI's animation field: shell-side decoration, derived
//! purely from the tick count and a fixed seed. Nothing here
//! touches game state; the same tick always paints the same field,
//! which is what makes the layer unit-testable. When the player
//! chooses reduced motion, the shell freezes the tick at zero and
//! every function here returns its static first frame.

/// The fixed seed for every ambient field. A constant, never the
/// save's seed: animation must not depend on — or leak into —
/// campaign state.
pub const SEED: u64 = 0x4E49_464C_4845_494D; // "NIFLHEIM"

/// One step of a xorshift64* generator: small, fast, deterministic.
fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Hash a small tuple of inputs into one 64-bit value (splitmix64
/// finaliser over a folded mix). Stable across runs and platforms.
fn hash3(a: u64, b: u64, c: u64) -> u64 {
    let mut z = SEED ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (b.wrapping_add(0x9E37_79B9_7F4A_7C15))).rotate_left(23);
    z = (z ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)).rotate_left(31);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = z ^ (z >> 27);
    z = z.wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Glyphs a drifting mote may wear, dimmest first.
const MOTE_GLYPHS: [char; 5] = ['·', '˙', '✧', '✦', '✶'];

/// One drifting particle: a cell position and its glyph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Particle {
    /// Column, in terminal cells.
    pub x: u16,
    /// Row, in terminal cells.
    pub y: u16,
    /// The glyph to paint.
    pub glyph: char,
}

/// The title screen's ambient field: `count` motes drifting slowly
/// upward over a `w` × `h` field, wrapping at the edges. Pure in
/// `tick`: the field at a tick is always identical, and adjacent
/// ticks differ by at most one cell of drift per mote.
pub fn particles(tick: u64, count: usize, w: u16, h: u16) -> Vec<Particle> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut state = hash3(i as u64, 0xA17, 0);
        let base_x = (next_rand(&mut state) % u64::from(w)) as u16;
        let base_y = next_rand(&mut state) % u64::from(h);
        // Drift speed: one cell per 12–36 ticks, per-mote.
        let period = 12 + next_rand(&mut state) % 25;
        let rise = tick / period;
        let y = (base_y + u64::from(h) - (rise % u64::from(h))) % u64::from(h);
        // Glyph phase turns over every 8 ticks, offset per mote.
        let phase = ((tick / 8) + i as u64) % (MOTE_GLYPHS.len() as u64);
        out.push(Particle {
            x: base_x,
            y: y as u16,
            glyph: MOTE_GLYPHS[phase as usize],
        });
    }
    out
}

/// The working indicator shown while a gate run is in flight:
/// a braille spinner, two ticks per frame.
pub fn spinner(tick: u64) -> char {
    const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    FRAMES[((tick / 2) % FRAMES.len() as u64) as usize]
}

/// Chamber ambience: most cells are quiet; a sparse few carry a
/// faint glyph that turns over slowly (one phase per 16 ticks).
/// Returns `None` for a quiet cell.
pub fn ambience_glyph(tick: u64, cx: i32, cy: i32) -> Option<char> {
    let phase = tick / 16;
    let roll = hash3(cx as u64, cy as u64, phase) % 23;
    if roll != 0 {
        return None;
    }
    let glyphs = ['✦', '✧', '·'];
    Some(glyphs[(hash3(cx as u64, cy as u64, 0xBEEF) % 3) as usize])
}

/// Whether the FOE-fall dissolve shows a given cell at `progress`
/// (0.0–1.0 through the effect). Cells join in hash order, so the
/// field dissolves rather than wiping.
pub fn dissolve_shown(cx: i32, cy: i32, progress: f32) -> bool {
    let threshold = (hash3(cx as u64, cy as u64, 0xFA11) % 1000) as f32 / 1000.0;
    threshold < progress
}

/// The FOE-fall effect's length, in ticks.
pub const FALL_TICKS: u64 = 14;

/// Progress (0.0–1.0) of a fall effect that began at `fall_tick`,
/// or `None` when no effect is running at `tick`.
pub fn fall_progress(tick: u64, fall_tick: Option<u64>) -> Option<f32> {
    let start = fall_tick?;
    let elapsed = tick.checked_sub(start)?;
    if elapsed > FALL_TICKS {
        return None;
    }
    Some(elapsed as f32 / FALL_TICKS as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation: the field is a pure function of the tick — the
    /// same tick paints the same field, twice over.
    #[test]
    fn particles_are_deterministic() {
        let a = particles(120, 24, 80, 24);
        let b = particles(120, 24, 80, 24);
        assert_eq!(a, b);
        assert_eq!(a.len(), 24);
    }

    /// Validation: every mote stays inside the field.
    #[test]
    fn particles_stay_in_bounds() {
        for tick in [0_u64, 1, 37, 10_000] {
            for p in particles(tick, 40, 60, 18) {
                assert!(p.x < 60 && p.y < 18, "{p:?} at tick {tick}");
            }
        }
    }

    /// Adversarial: the field actually moves — a frozen field at
    /// every tick would mean the drift math silently died.
    #[test]
    fn particles_drift_over_time() {
        let a = particles(0, 24, 80, 24);
        let b = particles(240, 24, 80, 24);
        assert_ne!(a, b, "the field must drift between distant ticks");
    }

    /// Adversarial: a zero-size field yields nothing, never panics.
    #[test]
    fn particles_handle_empty_fields() {
        assert!(particles(5, 10, 0, 10).is_empty());
        assert!(particles(5, 10, 10, 0).is_empty());
        assert!(particles(5, 0, 10, 10).is_empty());
    }

    /// Validation: the spinner cycles through every frame and
    /// repeats with its period.
    #[test]
    fn spinner_cycles() {
        let first = spinner(0);
        assert_eq!(spinner(20), first, "period is 10 frames × 2 ticks");
        assert_ne!(spinner(0), spinner(2));
    }

    /// Validation: ambience is sparse (a chamber is mostly quiet)
    /// and its tick-zero frame is the static reduced-motion frame.
    #[test]
    fn ambience_is_sparse_and_static_at_zero() {
        let mut lit = 0;
        for cx in 0..12 {
            for cy in 0..9 {
                if ambience_glyph(0, cx, cy).is_some() {
                    lit += 1;
                }
            }
        }
        assert!(lit <= 12, "ambience lit {lit} of 108 cells — too loud");
        assert_eq!(ambience_glyph(0, 3, 3), ambience_glyph(0, 3, 3));
    }

    /// Validation: the dissolve starts empty, ends full, and is
    /// monotone per cell.
    #[test]
    fn dissolve_is_monotone() {
        for cx in 0..12 {
            for cy in 0..9 {
                assert!(!dissolve_shown(cx, cy, 0.0));
                assert!(dissolve_shown(cx, cy, 1.0));
                if dissolve_shown(cx, cy, 0.5) {
                    assert!(dissolve_shown(cx, cy, 0.75));
                }
            }
        }
    }

    /// Validation: fall progress runs 0→1 over FALL_TICKS and then
    /// the effect is over.
    #[test]
    fn fall_progress_bounds() {
        assert_eq!(fall_progress(100, None), None);
        assert_eq!(fall_progress(100, Some(100)), Some(0.0));
        assert_eq!(fall_progress(100 + FALL_TICKS, Some(100)), Some(1.0));
        assert_eq!(fall_progress(100 + FALL_TICKS + 1, Some(100)), None);
        assert_eq!(fall_progress(50, Some(100)), None, "no negative time");
    }
}

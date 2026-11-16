//! The GUI shell's animation field (scene R2, animation
//! first): shell-side decoration derived purely from a folded
//! fixed tick and a fixed seed — the TUI's discipline
//! (`tui::anim`), carried to the Bevy shell. Nothing here
//! touches game state; the same tick always paints the same
//! field. When the player chooses reduced motion, the shell
//! freezes the effective tick at zero and every function here
//! returns its static first frame — a frame that is
//! semantically complete, never a blank.
//!
//! The one exception is the room-transition veil: it masks a
//! scene swap, so it runs on the raw tick even under reduced
//! motion — as a plain fade, without its drift (OE-1b: slow,
//! single, flicker-free, always).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::game::{Overlay, Rect, Screen};
use crate::sprites::Facing;
use crate::stage::{CameraRig, Glide, StageHit};

/// The animation tick rate: 25 ticks per second, the TUI's.
pub const TICKS_PER_SEC: u64 = 25;
/// Seconds per tick.
pub const TICK_SECS: f32 = 1.0 / TICKS_PER_SEC as f32;
/// The fixed seed for every ambient field — the TUI's seed,
/// shared so both shells' fields are the same field. A
/// constant, never the save's seed.
pub const SEED: u64 = 0x4E49_464C_4845_494D; // "NIFLHEIM"

/// The transition veil's length in ticks: 20 ticks = 800 ms,
/// above OE-1b's 600 ms floor for dynamic-stage transitions.
pub const TRANSITION_TICKS: u64 = 20;
/// A door leaf's open/close run, in ticks (~0.5 s).
pub const DOOR_TICKS: u64 = 12;

/// How many motes drift in a scene room.
/// Motes in the far layer of a room's dust (scene R2).
pub const MOTE_FAR_COUNT: usize = 16;
/// Total motes per room: the far layer plus a near layer
/// (indices MOTE_FAR_COUNT..MOTE_COUNT) that drifts slower
/// and shines brighter — parallax inside the dust itself
/// (scene R3-S2).
pub const MOTE_COUNT: usize = 24;
/// The field the motes drift through: the room's interior.
pub const MOTE_FIELD: Rect = Rect::new(32.0, 92.0, 728.0, 542.0);

/// One step of a xorshift64* generator (the TUI's, verbatim).
fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Hash a small tuple of inputs into one 64-bit value (the
/// TUI's splitmix64 folding, verbatim).
fn hash3(a: u64, b: u64, c: u64) -> u64 {
    let mut z = SEED ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (b.wrapping_add(0x9E37_79B9_7F4A_7C15))).rotate_left(23);
    z = (z ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)).rotate_left(31);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = z ^ (z >> 27);
    z = z.wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A triangle wave over `period` ticks, in permille 0..1000:
/// rises for half the period, falls for the other half.
fn triangle_permille(tick: u64, period: u64) -> u32 {
    let phase = tick % period;
    let half = period / 2;
    if phase < half {
        (phase * 1000 / half) as u32
    } else {
        ((period - phase) * 1000 / half) as u32
    }
}

// ---------------------------------------------------------------------------
// Ambient fields (pure functions of the tick).
// ---------------------------------------------------------------------------

/// One dust mote: a position in design coordinates and the
/// alpha it wears at this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mote {
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
}

/// Dust motes drifting slowly upward through a room's light,
/// wrapping at the field's edges. Pure in `tick`: adjacent
/// ticks move a mote by a fraction of a unit, and the whole
/// field repeats only over thousands of ticks.
pub fn motes(tick: u64, field: Rect, count: usize) -> Vec<Mote> {
    if field.w <= 0.0 || field.h <= 0.0 || count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let near = i >= MOTE_FAR_COUNT;
        let mut state = hash3(i as u64, 0xA17, 0);
        let x_permille = next_rand(&mut state) % 1000;
        let base_y = next_rand(&mut state) % 1000;
        // Crossing period per mote: 600–1200 ticks (24–48 s);
        // the near layer crosses ~1.7x slower (it is closer,
        // so its drift against the room reads larger per unit
        // — the rates, not the sizes, carry the depth).
        let base_period = 600 + next_rand(&mut state) % 600;
        let period = if near {
            base_period * 17 / 10
        } else {
            base_period
        };
        let rise = (tick % period) * 1000 / period;
        let y_permille = (base_y + 1000 - rise) % 1000;
        // A slow side sway, ±3 units, phased per mote.
        let sway = sway_offset(tick + i as u64 * 17).0 * 3.0;
        let twinkle = triangle_permille(tick + i as u64 * 37, 80);
        out.push(Mote {
            x: field.x + x_permille as f32 * field.w / 1000.0 + sway,
            y: field.y + y_permille as f32 * field.h / 1000.0,
            alpha: (0.18 + 0.5 * twinkle as f32 / 1000.0) * if near { 1.35 } else { 1.0 },
        });
    }
    out
}

/// A glow's alpha at a tick: a slow pulse, period 50 ticks,
/// between embers and a soft bloom. Never near 0 or 1 — a
/// glow breathes, it does not blink (OE-1b).
pub fn glow_alpha(tick: u64, phase: u64) -> f32 {
    let wave = triangle_permille(tick + phase, 50);
    0.3 + 0.35 * wave as f32 / 1000.0
}

/// A lamp's flicker factor at a tick: gentle variance around
/// 1.0 (±7%), value noise smoothed over 9-tick cells so the
/// light breathes unevenly rather than buzzing. The band and
/// the smoothing are the OE-1b discipline: variance, never
/// strobing (scene R3-S2).
pub fn flicker(tick: u64, phase: u64) -> f32 {
    let t = tick + phase;
    let cell = t / 9;
    let frac = (t % 9) as f32 / 9.0;
    let a = hash3(cell, 0xF11C, phase) % 1000;
    let b = hash3(cell + 1, 0xF11C, phase) % 1000;
    let v = a as f32 + (b as f32 - a as f32) * frac;
    0.93 + 0.14 * v / 1000.0
}

/// The keeper's idle sway: a one-unit rock and bob on a
/// ~4-second loop of held phases. Bounded by construction —
/// a figure sways in place, it never wanders.
pub fn sway_offset(tick: u64) -> (f32, f32) {
    const PHASES: [(f32, f32); 8] = [
        (0.0, 0.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 0.0),
        (-1.0, -1.0),
        (0.0, -1.0),
        (0.0, 0.0),
    ];
    PHASES[((tick / 13) % PHASES.len() as u64) as usize]
}

/// The Hoard's breath, as a size permille: a 60-tick swell to
/// +3% and back, in held steps.
pub fn breath_permille(tick: u64) -> u32 {
    const STEPS: [u32; 12] = [
        1000, 1006, 1012, 1018, 1024, 1028, 1030, 1028, 1024, 1018, 1012, 1006,
    ];
    STEPS[((tick / 5) % STEPS.len() as u64) as usize]
}

/// The veil's alpha at `elapsed` ticks into a transition:
/// fully veiled at the swap, dissolving linearly to clear.
/// `None` once the transition is over.
pub fn veil_alpha(elapsed: u64) -> Option<f32> {
    if elapsed >= TRANSITION_TICKS {
        return None;
    }
    Some(1.0 - elapsed as f32 / TRANSITION_TICKS as f32)
}

// ---------------------------------------------------------------------------
// Marker components the scene builders attach; the shell's
// animation system animates whatever carries them.
// ---------------------------------------------------------------------------

/// A dust mote node; the value is its index in the field.
#[derive(Component)]
pub struct MoteNode(pub usize);

/// A node whose background glows with `glow_alpha`: the base
/// colour is kept, its alpha is the pulse's.
#[derive(Component)]
pub struct GlowPulse {
    pub phase: u64,
    pub color: Color,
}

/// A node that sways with its figure: its resting position,
/// restored every frame before the sway offset is applied.
#[derive(Component)]
pub struct SwayNode {
    pub base_left: f32,
    pub base_top: f32,
    pub phase: u64,
}

/// Which door a leaf belongs to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DoorKey {
    Chamber(u8),
    Foe,
    Stairs,
    Floor(u8),
}

/// A door's leaf: the slab that stands in the doorway while
/// the door is shut and rises — portcullis-wise, its top edge
/// pinned — as the door opens. `base` is the recess it fills.
#[derive(Component)]
pub struct DoorLeafNode {
    pub key: DoorKey,
    pub base: Rect,
}

/// The Hoard's breathing core (Standing only; the Exposed
/// and Fallen figures are static builds and never carry it).
#[derive(Component)]
pub struct HoardNode {
    pub base: Rect,
}

/// The persistent room-transition veil.
#[derive(Component)]
pub struct TransitionVeil;

// ---------------------------------------------------------------------------
// Shell animation state.
// ---------------------------------------------------------------------------

/// Everything the animation layer remembers between frames:
/// the folded tick, the veil's run, each door's last known
/// openness, and the delver's facing/stride (presentation
/// only — none of this is saved or read by the core).
/// Scene R3-S stage state: the camera rig, the current hit
/// map, and the tick-stamped edges the stage systems read.
/// Accumulated exactly like the door table — stamps are tick
/// values, so every stage motion stays a pure function of the
/// folded tick and the game's discrete history.
pub struct StageState {
    pub camera: CameraRig,
    pub hits: Vec<StageHit>,
    pub screen_since: u64,
    pub overlay_since: u64,
    pub last_screen: Option<Screen>,
    pub last_overlay: Option<Overlay>,
    pub moving: bool,
    pub move_start: Option<u64>,
    pub move_stop: Option<u64>,
    pub last_px: (f32, f32),
    pub beat: Option<u64>,
    /// The delver's presentation glide (scene R3-S2): chained
    /// linear segments, cell to cell at the step rhythm, in
    /// core design space. Seeded on the first stage frame.
    pub glide: Glide,
    /// The core cell the glide last targeted.
    pub glide_cell: Option<(i32, i32)>,
    /// The tick the current walk's first segment began.
    pub walk_began: Option<u64>,
    /// The tick the glide last came to rest.
    pub rest_since: Option<u64>,
    /// The facing the glide last travelled in (kept at rest).
    pub face: Facing,
    /// The last turn or stop event: (tick, signed direction).
    pub turn: Option<(u64, f32)>,
    /// A look target's facing for this frame, when a look
    /// beat overrides the kept facing (the FOE lamp glance).
    pub look: Option<Facing>,
    /// The foe-room entry look (scene R3-S3): the glance
    /// generalises — on first resting in the foe room each
    /// visit the delver pauses and looks at the Hoard
    /// before the periodic glance takes over. Cleared on
    /// every screen change by the track system.
    pub foe_looked: bool,
    /// The keeper's acknowledge (scene R3-S3): (start tick,
    /// signed direction toward the delver) when she notices
    /// him enter or cross her room.
    pub ack: Option<(u64, f32)>,
    /// The delver's side of the keeper's ground point at the
    /// last acknowledge check, for the crossing trigger.
    pub ack_side: f32,
}

impl Default for StageState {
    fn default() -> Self {
        Self {
            camera: CameraRig::REST,
            hits: Vec::new(),
            screen_since: 0,
            overlay_since: 0,
            last_screen: None,
            last_overlay: None,
            moving: false,
            move_start: None,
            move_stop: None,
            last_px: (0.0, 0.0),
            beat: None,
            glide: Glide::REST,
            glide_cell: None,
            walk_began: None,
            rest_since: None,
            face: Facing::Down,
            turn: None,
            look: None,
            foe_looked: false,
            ack: None,
            ack_side: 0.0,
        }
    }
}

#[derive(Resource)]
pub struct AnimState {
    /// The folded tick: advances at exactly 25 per second of
    /// presented time, however the frames arrive.
    pub tick: u64,
    /// Unfolded remainder, in whole microseconds — integer
    /// bookkeeping, so the fold never drifts on float dust.
    accum_us: u64,
    /// The screen the last rebuild composed.
    pub last_screen: Option<Screen>,
    /// The tick the current veil run began, if one is running.
    pub veil_start: Option<u64>,
    /// Whether the current veil run drifts (floor changes do;
    /// reduced motion and room changes do not).
    pub veil_drift: bool,
    /// Per door: (open, the tick that state began).
    pub doors: HashMap<DoorKey, (bool, u64)>,
    /// The delver's current facing (kept while stationary).
    pub facing: Facing,
    /// Glide distance accumulated toward walk-cycle steps.
    pub stride_units: f32,
    /// The last presented player position.
    pub last_px: Option<(f32, f32)>,
    /// The settings' reduced-motion flag, refreshed per frame.
    pub reduced_motion: bool,
    /// The Stage idiom's state (Scene R3-S).
    pub stage: StageState,
}

impl Default for AnimState {
    fn default() -> Self {
        AnimState {
            tick: 0,
            accum_us: 0,
            last_screen: None,
            veil_start: None,
            veil_drift: false,
            doors: HashMap::new(),
            facing: Facing::Down,
            stride_units: 0.0,
            last_px: None,
            reduced_motion: false,
            stage: StageState::default(),
        }
    }
}

impl AnimState {
    /// Fold presented time into whole ticks. A single frame
    /// never advances more than a tenth of a second of
    /// animation, however long it really took (the Hands-On
    /// fold: a stall advances the idle by at most a breath,
    /// never a teleport).
    pub fn fold(&mut self, dt_secs: f32) {
        const TICK_US: u64 = 40_000; // 1/25 s in microseconds.
        self.accum_us += (dt_secs.min(0.1) * 1_000_000.0) as u64;
        while self.accum_us >= TICK_US {
            self.accum_us -= TICK_US;
            self.tick += 1;
        }
    }

    /// The effective tick for decoration: frozen at zero
    /// under reduced motion, so every cycle shows its rest
    /// frame.
    pub fn etick(&self) -> u64 {
        if self.reduced_motion { 0 } else { self.tick }
    }

    /// A door's openness in permille (0 shut, 1000 open),
    /// registering first sightings as settled and stamping
    /// changes so the leaf runs its course from the change.
    pub fn door_openness(&mut self, key: DoorKey, open: bool) -> u32 {
        let tick = self.tick;
        match self.doors.get(&key).copied() {
            None => {
                self.doors.insert(key, (open, tick));
                if open { 1000 } else { 0 }
            }
            Some((current, _)) if current != open => {
                self.doors.insert(key, (open, tick));
                if open { 0 } else { 1000 }
            }
            Some((_, since)) => {
                let elapsed = tick.saturating_sub(since);
                if elapsed >= DOOR_TICKS {
                    return if open { 1000 } else { 0 };
                }
                let from: i64 = if open { 0 } else { 1000 };
                let to: i64 = if open { 1000 } else { 0 };
                (from + (to - from) * elapsed as i64 / DOOR_TICKS as i64) as u32
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> Rect {
        Rect::new(24.0, 84.0, 744.0, 558.0)
    }

    /// Validation: the fold advances at the tick rate and a
    /// stall folds to at most a tenth of a second.
    #[test]
    fn fold_advances_at_rate_and_caps_stalls() {
        let mut state = AnimState::default();
        state.fold(0.04);
        assert_eq!(state.tick, 1);
        // One second presented as frame slices is 25 ticks; a
        // single one-second call is a stall and folds capped.
        for _ in 0..24 {
            state.fold(0.04);
        }
        assert_eq!(state.tick, 25, "one second of frames is 25 ticks");
        let before = state.tick;
        state.fold(30.0);
        assert!(state.tick - before <= 3, "a stall folds capped");
    }

    /// Validation: reduced motion freezes the effective tick;
    /// the raw tick (the veil's) still runs.
    #[test]
    fn etick_freezes_under_reduced_motion() {
        let mut state = AnimState::default();
        for _ in 0..25 {
            state.fold(0.04);
        }
        assert_eq!(state.etick(), 25);
        state.reduced_motion = true;
        assert_eq!(state.etick(), 0);
        assert_eq!(state.tick, 25);
    }

    /// Validation: the mote field is a pure function of the
    /// tick, stays in its field, and actually drifts.
    #[test]
    fn motes_are_deterministic_bounded_and_drifting() {
        let a = motes(120, field(), 16);
        assert_eq!(a, motes(120, field(), 16));
        assert_eq!(a.len(), 16);
        for m in &a {
            assert!(m.x >= 24.0 - 3.0 && m.x <= 24.0 + 744.0 + 3.0, "{m:?}");
            assert!(m.y >= 84.0 && m.y < 84.0 + 558.0, "{m:?}");
            assert!(m.alpha > 0.0 && m.alpha < 1.0, "{m:?}");
        }
        assert_ne!(a, motes(600, field(), 16), "the field must drift");
        assert!(motes(0, Rect::new(0.0, 0.0, 0.0, 0.0), 4).is_empty());
    }

    /// Validation: the glow pulses inside its band and
    /// repeats with its period; it never blinks out.
    #[test]
    fn glow_pulses_in_band_and_repeats() {
        for tick in 0..200 {
            let a = glow_alpha(tick, 0);
            assert!((0.3..=0.65).contains(&a), "{a} at {tick}");
        }
        assert_eq!(glow_alpha(7, 0), glow_alpha(57, 0), "period 50");
        assert_ne!(glow_alpha(0, 0), glow_alpha(25, 0), "the pulse moves");
    }

    /// Validation: the sway is bounded to a unit and periodic.
    #[test]
    fn sway_is_bounded_and_periodic() {
        for tick in 0..500 {
            let (dx, dy) = sway_offset(tick);
            assert!(dx.abs() <= 1.0 && dy.abs() <= 1.0, "{dx},{dy} at {tick}");
        }
        assert_eq!(sway_offset(3), sway_offset(3 + 104), "8 phases x 13 ticks");
        assert_ne!(sway_offset(0), sway_offset(13), "the sway moves");
    }

    /// Validation: the breath swells gently and repeats over
    /// its 60-tick period.
    #[test]
    fn breath_swells_and_repeats() {
        for tick in 0..300 {
            let p = breath_permille(tick);
            assert!((1000..=1030).contains(&p), "{p} at {tick}");
        }
        assert_eq!(breath_permille(30), 1030, "the swell peaks mid-period");
        assert_eq!(breath_permille(0), breath_permille(60));
    }

    /// Validation: the veil lasts at least OE-1b's 600 ms,
    /// starts fully veiled, and dissolves monotonically.
    #[test]
    fn veil_dissolves_monotonically_over_a_safe_duration() {
        const { assert!(TRANSITION_TICKS * 1000 / TICKS_PER_SEC >= 600) };
        assert_eq!(veil_alpha(0), Some(1.0));
        let mut last = 1.0;
        for elapsed in 1..TRANSITION_TICKS {
            let a = veil_alpha(elapsed).expect("still running");
            assert!(a < last, "monotone at {elapsed}");
            last = a;
        }
        assert_eq!(veil_alpha(TRANSITION_TICKS), None);
    }

    /// Validation: a door first seen is settled; a change
    /// runs DOOR_TICKS from the old pose to the new one.
    #[test]
    fn door_openness_snaps_first_sight_and_runs_changes() {
        let mut state = AnimState::default();
        assert_eq!(state.door_openness(DoorKey::Stairs, false), 0);
        state.tick = 25;
        assert_eq!(
            state.door_openness(DoorKey::Stairs, true),
            0,
            "the run begins shut"
        );
        state.tick = 31; // 6 ticks in: half the run
        assert_eq!(state.door_openness(DoorKey::Stairs, true), 500);
        state.tick = 37; // 12 ticks in: the run completes
        assert_eq!(state.door_openness(DoorKey::Stairs, true), 1000);
        assert_eq!(state.door_openness(DoorKey::Stairs, true), 1000, "settled");
    }
}

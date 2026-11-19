//! Scene R3-S: the STAGE idiom — codeanim-class performance for
//! Floor 1's rooms.
//!
//! The evaluator model ports from the Hands-On E1 codeanim
//! evaluator (authored part sets, pivot affines, spring tables
//! warmed into steady state, expression cross-fades): model
//! only, no content crosses lanes. Every pose is a pure function
//! of the folded tick and discrete behaviour inputs, so the
//! twin-render discipline holds for stage scenes exactly as it
//! does for the core.
//!
//! Placeholder part sets: figures are code-drawn layered boxes,
//! named PLACEHOLDER in the part tables. The Oathwarden's
//! identity anchors to canon N1a (amber accent, wax seal); the
//! delver derives from the slice token. Canon part sets are a
//! factory-lane data change behind these same tables.
//!
//! Figure space: origin at the ground point (feet centre), x
//! right, y DOWN (head at negative y), units are design units at
//! depth scale 1. Stage space: room-local design units inside
//! `rects::ROOM`.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use bevy::prelude::Component;

use crate::anim;
use crate::game::{self, El, Game, Rect, Screen};
use crate::sprites::{self, Facing};

// ----------------------------------------------------------------
// Easing and segment helpers (the E1 model's seg/sstep pair).
// ----------------------------------------------------------------

/// Smoothstep on 0..1, clamped.
pub fn sstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Segment window: 0 before `a`, 1 after `b`, smoothstep between.
pub fn seg(t: f32, a: f32, b: f32) -> f32 {
    if b <= a {
        return if t >= b { 1.0 } else { 0.0 };
    }
    sstep((t - a) / (b - a))
}

/// easeOutBack: travels past the mark, then settles onto it.
pub fn ease_out_back(x: f32) -> f32 {
    const C1: f32 = 1.701_58;
    const C3: f32 = C1 + 1.0;
    let u = x.clamp(0.0, 1.0) - 1.0;
    1.0 + C3 * u * u * u + C1 * u * u
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A periodic wave in 0..1 with the given tick period.
fn wave(tick: u64, period: u64) -> f32 {
    let phase = (tick % period) as f32 / period as f32;
    0.5 - 0.5 * (phase * TAU).cos()
}

/// A symmetric bump: 0 at both ends of `a..b`, 1 at the middle.
fn bump(t: f32, a: f32, b: f32) -> f32 {
    seg(t, a, (a + b) / 2.0) * (1.0 - seg(t, (a + b) / 2.0, b))
}

// ----------------------------------------------------------------
// Affine: T(t) * T(pivot) * R * S * T(-pivot), y-down, degrees
// clockwise-positive (the UI convention). Used to carry part
// anchors through articulated channel chains (hips -> torso ->
// head) exactly as the E1 evaluator composes pivot affines.
// ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// Rotation/scale about `pivot`, then translation.
    pub fn about_pivot(
        pivot: (f32, f32),
        sx: f32,
        sy: f32,
        rot_deg: f32,
        tx: f32,
        ty: f32,
    ) -> Self {
        let rad = rot_deg.to_radians();
        let (s, c) = (rad.sin(), rad.cos());
        // R in y-down clockwise-positive form.
        let (ra, rb, rc, rd) = (c, s, -s, c);
        let a = ra * sx;
        let b = rc * sy;
        let cc = rb * sx;
        let d = rd * sy;
        // T(pivot) * R * S * T(-pivot): e/f carry the pivot terms.
        let e = pivot.0 - (a * pivot.0 + b * pivot.1) + tx;
        let f = pivot.1 - (cc * pivot.0 + d * pivot.1) + ty;
        Self {
            a,
            b,
            c: cc,
            d,
            e,
            f,
        }
    }

    /// `self` after `inner` (inner applies first).
    pub fn compose(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.b * inner.c,
            b: self.a * inner.b + self.b * inner.d,
            c: self.c * inner.a + self.d * inner.c,
            d: self.c * inner.b + self.d * inner.d,
            e: self.a * inner.e + self.b * inner.f + self.e,
            f: self.c * inner.e + self.d * inner.f + self.f,
        }
    }

    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.b * y + self.e,
            self.c * x + self.d * y + self.f,
        )
    }
}

// ----------------------------------------------------------------
// SpringTable: the E1 spring model. A damped spring driven by a
// periodic signal, integrated at a fixed 200 Hz substep (8 per
// 25 Hz tick), warmed through SPRING_WARMUP_PERIODS periods so
// the recorded period is the steady state, then sampled purely
// by tick. The seam residual is the wrap discontinuity.
// ----------------------------------------------------------------

pub const SPRING_SUBSTEPS: u32 = 8;
pub const SPRING_WARMUP_PERIODS: u32 = 12;

pub struct SpringTable {
    values: Vec<f32>,
    period_ticks: u64,
}

impl SpringTable {
    pub fn new(k: f32, c: f32, period_ticks: u64, drive: &dyn Fn(f32) -> f32) -> Self {
        assert!(period_ticks > 0, "spring period must be positive");
        let dt = 1.0 / (anim::TICKS_PER_SEC as f32 * SPRING_SUBSTEPS as f32);
        let period_s = period_ticks as f32 / anim::TICKS_PER_SEC as f32;
        let steps_per_period = (period_ticks * u64::from(SPRING_SUBSTEPS)) as usize;
        let mut x = drive(0.0);
        let mut v = 0.0f32;
        let total_steps = steps_per_period * (SPRING_WARMUP_PERIODS as usize + 1);
        let mut values = Vec::with_capacity(period_ticks as usize);
        for step in 0..total_steps {
            let t = step as f32 * dt;
            let target = drive(t % period_s);
            // Semi-implicit Euler, as in the E1 port.
            v += (k * (target - x) - c * v) * dt;
            x += v * dt;
            if step >= steps_per_period * SPRING_WARMUP_PERIODS as usize
                && step % SPRING_SUBSTEPS as usize == 0
            {
                values.push(x);
            }
        }
        // The final step lands exactly on the period boundary;
        // drop it so the table holds one value per tick.
        if values.len() > period_ticks as usize {
            values.truncate(period_ticks as usize);
        }
        Self {
            values,
            period_ticks,
        }
    }

    pub fn at_tick(&self, tick: u64) -> f32 {
        self.values[(tick % self.period_ticks) as usize]
    }

    /// Wrap discontinuity between the last recorded value and
    /// the first: the loop seam. Small by construction (the
    /// warmup runs the spring into its steady state).
    pub fn seam_residual(&self) -> f32 {
        match (self.values.first(), self.values.last()) {
            (Some(first), Some(last)) => (last - first).abs(),
            _ => 0.0,
        }
    }
}

// ----------------------------------------------------------------
// Blink schedule: deterministic per-figure blink windows, plus
// the punctuation blink a beat change earns.
// ----------------------------------------------------------------

/// Blink amount 0..1 at `tick` for a figure seeded by `seed`.
/// Cycles run 97..131 ticks by seed hash; a blink closes over
/// one tick, holds two, opens over one.
pub fn blink_amount(tick: u64, seed: u64) -> f32 {
    let cycle = 97 + (seed % 3) * 17;
    let offset = (seed.wrapping_mul(2_654_435_761) >> 8) % (cycle - 12);
    let local = tick % cycle;
    let rel = local as i64 - offset as i64;
    match rel {
        0 => 0.5,
        1 | 2 => 1.0,
        3 => 0.5,
        _ => 0.0,
    }
}

/// A punctuation blink centred a beat after `beat` starts.
pub fn beat_blink(tick: u64, beat: Option<u64>) -> f32 {
    let Some(start) = beat else { return 0.0 };
    let rel = tick as i64 - start as i64;
    match rel {
        2 => 0.5,
        3 | 4 => 1.0,
        5 => 0.5,
        _ => 0.0,
    }
}

// ----------------------------------------------------------------
// Part sets (PLACEHOLDER art, code-drawn). Rects are figure
// space: (x, y, w, h) with y down from the ground point.
// ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartRole {
    Robe,
    RobeDark,
    Skin,
    Hair,
    Accent,
    Wax,
    Ink,
    Cloth,
    ClothDark,
    Metal,
    Housing,
    Glow,
    Lamp,
}

#[derive(Clone, Copy, Debug)]
pub struct PartDef {
    pub name: &'static str,
    pub rect: (f32, f32, f32, f32),
    pub pivot: (f32, f32),
    pub role: PartRole,
    pub radius: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FigureKind {
    Keeper,
    Delver,
    Hoard,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FigureSlot {
    Keeper,
    ChamberKeeper,
    Delver,
    Hoard,
}

const fn part(
    name: &'static str,
    rect: (f32, f32, f32, f32),
    pivot: (f32, f32),
    role: PartRole,
    radius: f32,
) -> PartDef {
    PartDef {
        name,
        rect,
        pivot,
        role,
        radius,
    }
}

/// The Oathwarden, 248 units tall. Identity anchors per canon
/// N1a: amber accent, wax seal at the chest.
pub const KEEPER_PARTS: &[PartDef] = &[
    part(
        "robe_back",
        (-27.0, -146.0, 54.0, 146.0),
        (0.0, -140.0),
        PartRole::RobeDark,
        10.0,
    ),
    part(
        "leg_l",
        (-15.0, -26.0, 12.0, 26.0),
        (-9.0, -24.0),
        PartRole::ClothDark,
        3.0,
    ),
    part(
        "leg_r",
        (3.0, -26.0, 12.0, 26.0),
        (9.0, -24.0),
        PartRole::ClothDark,
        3.0,
    ),
    part(
        "robe",
        (-25.0, -160.0, 50.0, 160.0),
        (0.0, -158.0),
        PartRole::Robe,
        12.0,
    ),
    part(
        "arm_l",
        (-37.0, -152.0, 13.0, 64.0),
        (-30.0, -148.0),
        PartRole::RobeDark,
        6.0,
    ),
    part(
        "arm_r",
        (24.0, -152.0, 13.0, 64.0),
        (30.0, -148.0),
        PartRole::RobeDark,
        6.0,
    ),
    part(
        "torso",
        (-21.0, -172.0, 42.0, 34.0),
        (0.0, -140.0),
        PartRole::Cloth,
        8.0,
    ),
    part(
        "seal",
        (-5.0, -158.0, 10.0, 10.0),
        (0.0, -153.0),
        PartRole::Wax,
        5.0,
    ),
    part(
        "head",
        (-17.0, -214.0, 34.0, 40.0),
        (0.0, -174.0),
        PartRole::Skin,
        10.0,
    ),
    part(
        "hair",
        (-20.0, -222.0, 40.0, 26.0),
        (0.0, -176.0),
        PartRole::Hair,
        10.0,
    ),
    part(
        "eye_l_open",
        (-12.0, -196.0, 7.0, 4.0),
        (-8.0, -194.0),
        PartRole::Ink,
        2.0,
    ),
    part(
        "eye_r_open",
        (5.0, -196.0, 7.0, 4.0),
        (8.0, -194.0),
        PartRole::Ink,
        2.0,
    ),
    part(
        "eye_l_half",
        (-12.0, -195.0, 7.0, 2.0),
        (-8.0, -194.0),
        PartRole::Ink,
        1.0,
    ),
    part(
        "eye_r_half",
        (5.0, -195.0, 7.0, 2.0),
        (8.0, -194.0),
        PartRole::Ink,
        1.0,
    ),
    part(
        "eye_l_shut",
        (-12.0, -194.5, 7.0, 2.0),
        (-8.0, -194.0),
        PartRole::Ink,
        1.0,
    ),
    part(
        "eye_r_shut",
        (5.0, -194.5, 7.0, 2.0),
        (8.0, -194.0),
        PartRole::Ink,
        1.0,
    ),
    part(
        "mouth_rest",
        (-5.0, -183.0, 10.0, 2.0),
        (0.0, -182.0),
        PartRole::Ink,
        1.0,
    ),
    part(
        "mouth_open",
        (-4.0, -184.0, 8.0, 5.0),
        (0.0, -182.0),
        PartRole::Ink,
        2.0,
    ),
    part(
        "brow_l",
        (-13.0, -203.0, 9.0, 2.5),
        (-8.0, -202.0),
        PartRole::Hair,
        1.0,
    ),
    part(
        "brow_r",
        (4.0, -203.0, 9.0, 2.5),
        (8.0, -202.0),
        PartRole::Hair,
        1.0,
    ),
];

/// The delver, 234 units tall, derived from the slice token.
pub const DELVER_PARTS: &[PartDef] = &[
    part(
        "cloak",
        (-21.0, -138.0, 42.0, 132.0),
        (0.0, -132.0),
        PartRole::ClothDark,
        10.0,
    ),
    part(
        "leg_l",
        (-14.0, -66.0, 12.0, 66.0),
        (-8.0, -62.0),
        PartRole::ClothDark,
        4.0,
    ),
    part(
        "leg_r",
        (2.0, -66.0, 12.0, 66.0),
        (8.0, -62.0),
        PartRole::ClothDark,
        4.0,
    ),
    part(
        "pack",
        (-27.0, -150.0, 16.0, 34.0),
        (-19.0, -148.0),
        PartRole::RobeDark,
        5.0,
    ),
    part(
        "body",
        (-19.0, -144.0, 38.0, 86.0),
        (0.0, -60.0),
        PartRole::Cloth,
        8.0,
    ),
    part(
        "belt",
        (-19.0, -106.0, 38.0, 9.0),
        (0.0, -101.0),
        PartRole::Accent,
        2.0,
    ),
    part(
        "arm_l",
        (-30.0, -140.0, 11.0, 56.0),
        (-24.0, -136.0),
        PartRole::Cloth,
        5.0,
    ),
    part(
        "arm_r",
        (19.0, -140.0, 11.0, 56.0),
        (24.0, -136.0),
        PartRole::Cloth,
        5.0,
    ),
    part(
        "scarf",
        (-18.0, -158.0, 36.0, 11.0),
        (0.0, -152.0),
        PartRole::Wax,
        4.0,
    ),
    part(
        "head",
        (-15.0, -190.0, 30.0, 36.0),
        (0.0, -154.0),
        PartRole::Skin,
        9.0,
    ),
    part(
        "hair",
        (-17.0, -197.0, 34.0, 18.0),
        (0.0, -156.0),
        PartRole::Hair,
        8.0,
    ),
    part(
        "hair_back",
        (-18.0, -198.0, 36.0, 52.0),
        (0.0, -156.0),
        PartRole::Hair,
        9.0,
    ),
    part(
        "eye_l",
        (-10.0, -172.0, 6.0, 3.5),
        (-7.0, -170.0),
        PartRole::Ink,
        1.5,
    ),
    part(
        "eye_r",
        (4.0, -172.0, 6.0, 3.5),
        (7.0, -170.0),
        PartRole::Ink,
        1.5,
    ),
];

/// The Borrowed Hoard as a mechanism figure, 380 wide, 318
/// tall: a presence at stage scale, not a panel prop.
pub const HOARD_PARTS: &[PartDef] = &[
    part(
        "housing",
        (-190.0, -284.0, 380.0, 284.0),
        (0.0, 0.0),
        PartRole::Housing,
        18.0,
    ),
    part(
        "housing_trim",
        (-190.0, -284.0, 380.0, 26.0),
        (0.0, -271.0),
        PartRole::Accent,
        10.0,
    ),
    part(
        "leg_l",
        (-178.0, -40.0, 26.0, 40.0),
        (-165.0, -40.0),
        PartRole::ClothDark,
        4.0,
    ),
    part(
        "leg_r",
        (152.0, -40.0, 26.0, 40.0),
        (165.0, -40.0),
        PartRole::ClothDark,
        4.0,
    ),
    part(
        "core",
        (-54.0, -200.0, 108.0, 124.0),
        (0.0, -76.0),
        PartRole::Glow,
        16.0,
    ),
    part(
        "core_inner",
        (-30.0, -176.0, 60.0, 76.0),
        (0.0, -100.0),
        PartRole::Accent,
        12.0,
    ),
    part(
        "seam_l",
        (-64.0, -206.0, 10.0, 136.0),
        (-59.0, -138.0),
        PartRole::Wax,
        4.0,
    ),
    part(
        "seam_r",
        (54.0, -206.0, 10.0, 136.0),
        (59.0, -138.0),
        PartRole::Wax,
        4.0,
    ),
    part(
        "lamp_arm",
        (-166.0, -296.0, 12.0, 14.0),
        (-160.0, -289.0),
        PartRole::Metal,
        3.0,
    ),
    part(
        "lamp",
        (-172.0, -312.0, 24.0, 24.0),
        (-160.0, -300.0),
        PartRole::Lamp,
        9.0,
    ),
];

pub fn part_defs(kind: FigureKind) -> &'static [PartDef] {
    match kind {
        FigureKind::Keeper => KEEPER_PARTS,
        FigureKind::Delver => DELVER_PARTS,
        FigureKind::Hoard => HOARD_PARTS,
    }
}

/// Part indices, named once so evaluators never index blind.
pub mod keeper_part {
    pub const ROBE_BACK: usize = 0;
    pub const LEG_L: usize = 1;
    pub const LEG_R: usize = 2;
    pub const ROBE: usize = 3;
    pub const ARM_L: usize = 4;
    pub const ARM_R: usize = 5;
    pub const TORSO: usize = 6;
    pub const SEAL: usize = 7;
    pub const HEAD: usize = 8;
    pub const HAIR: usize = 9;
    pub const EYE_L_OPEN: usize = 10;
    pub const EYE_R_OPEN: usize = 11;
    pub const EYE_L_HALF: usize = 12;
    pub const EYE_R_HALF: usize = 13;
    pub const EYE_L_SHUT: usize = 14;
    pub const EYE_R_SHUT: usize = 15;
    pub const MOUTH_REST: usize = 16;
    pub const MOUTH_OPEN: usize = 17;
    pub const BROW_L: usize = 18;
    pub const BROW_R: usize = 19;
}

pub mod delver_part {
    pub const CLOAK: usize = 0;
    pub const LEG_L: usize = 1;
    pub const LEG_R: usize = 2;
    pub const PACK: usize = 3;
    pub const BODY: usize = 4;
    pub const BELT: usize = 5;
    pub const ARM_L: usize = 6;
    pub const ARM_R: usize = 7;
    pub const SCARF: usize = 8;
    pub const HEAD: usize = 9;
    pub const HAIR: usize = 10;
    pub const HAIR_BACK: usize = 11;
    pub const EYE_L: usize = 12;
    pub const EYE_R: usize = 13;
}

pub mod hoard_part {
    pub const HOUSING: usize = 0;
    pub const HOUSING_TRIM: usize = 1;
    pub const LEG_L: usize = 2;
    pub const LEG_R: usize = 3;
    pub const CORE: usize = 4;
    pub const CORE_INNER: usize = 5;
    pub const SEAM_L: usize = 6;
    pub const SEAM_R: usize = 7;
    pub const LAMP_ARM: usize = 8;
    pub const LAMP: usize = 9;
}

// ----------------------------------------------------------------
// Poses. A part pose places the part's pivot at `anchor` (figure
// space), rotated/scaled about that pivot; the shell converts it
// to a node transform about the part's own centre. The figure
// root carries bob and squash, applied by the shell at the
// ground point.
// ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartPose {
    pub anchor: (f32, f32),
    pub rot_deg: f32,
    pub sx: f32,
    pub sy: f32,
    pub opacity: f32,
}

impl PartPose {
    pub const REST: Self = Self {
        anchor: (0.0, 0.0),
        rot_deg: 0.0,
        sx: 1.0,
        sy: 1.0,
        opacity: 1.0,
    };

    fn at(def: &PartDef) -> Self {
        Self {
            anchor: def.pivot,
            ..Self::REST
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FigurePose {
    /// Root offset from the ground point (bob, weight shift).
    pub root_dx: f32,
    pub root_dy: f32,
    /// Root scale: depth scale is the shell's; this is the
    /// performed squash-and-stretch, volume-conserving.
    pub root_sx: f32,
    pub root_sy: f32,
    pub parts: Vec<PartPose>,
}

impl FigurePose {
    fn blank(defs: &[PartDef]) -> Self {
        Self {
            root_dx: 0.0,
            root_dy: 0.0,
            root_sx: 1.0,
            root_sy: 1.0,
            parts: defs.iter().map(PartPose::at).collect(),
        }
    }
}

/// Behaviour inputs for one figure evaluation. Everything is
/// discrete or tick-derived; nothing reads a wall clock.
#[derive(Clone, Copy, Debug)]
pub struct Perform {
    pub tick: u64,
    /// Stride phase within the current gait cycle, 0..1000.
    pub gait_permille: u32,
    pub moving: bool,
    pub since_move_start: Option<u64>,
    pub since_move_stop: Option<u64>,
    pub facing: Facing,
    /// A reaction beat (dialogue opened, a state changed).
    pub beat: Option<u64>,
    /// Diagnosed mechanism (chamber keeper's second job).
    pub diagnosed: bool,
    /// A turn or stop event: (ticks since it happened, its
    /// signed direction, +1 for a turn toward the east).
    /// Secondary motion (cloak drag, lantern swing) answers
    /// this channel (scene R3-S2).
    pub turn: Option<(u64, f32)>,
    /// A mutual-acknowledge beat (scene R3-S3): (ticks since
    /// it began, signed direction toward the other figure,
    /// +1 east). The keeper's head leads her answer on this
    /// channel — she notices the delver before her posture
    /// does.
    pub ack: Option<(u64, f32)>,
}

impl Perform {
    pub fn idle(tick: u64) -> Self {
        Self {
            tick,
            gait_permille: 0,
            moving: false,
            since_move_start: None,
            since_move_stop: None,
            facing: Facing::Down,
            beat: None,
            diagnosed: false,
            turn: None,
            ack: None,
        }
    }
}

// ----------------------------------------------------------------
// Spring tables, built once. The keeper's hair answers her head
// channel over the job cycle; the Hoard's housing answers its
// core breath; the delver's cloak answers the gait cycle.
// ----------------------------------------------------------------

/// The keeper's job cycle: 300 ticks (12 s at 25 ticks/sec).
pub const JOB_TICKS: u64 = 300;
/// The Hoard's breath cycle.
pub const BREATH_TICKS: u64 = 75;
/// Ticks in one performed gait cycle at full glide speed.
pub const GAIT_CYCLE_TICKS: u64 = 6;
/// Design units of glide per full gait cycle (two steps).
pub const GAIT_UNITS: f32 = 104.0;

/// Keeper head pitch over the job cycle, in degrees — the
/// closed-form channel the hair spring is driven by.
fn keeper_head_pitch(t: f32) -> f32 {
    let attend = 1.0 - seg(t, 62.0, 78.0) + seg(t, 258.0, 278.0);
    let look = seg(t, 74.0, 88.0) - seg(t, 132.0, 146.0);
    5.0 * attend - 1.5 * look + 1.0 * (seg(t, 140.0, 154.0) - seg(t, 208.0, 224.0))
}

fn hair_spring() -> &'static SpringTable {
    static TABLE: OnceLock<SpringTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        SpringTable::new(55.0, 6.5, JOB_TICKS, &|t| {
            keeper_head_pitch(t * anim::TICKS_PER_SEC as f32) * 0.4
        })
    })
}

fn housing_spring() -> &'static SpringTable {
    static TABLE: OnceLock<SpringTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        SpringTable::new(90.0, 9.0, BREATH_TICKS, &|t| {
            let tick = (t * anim::TICKS_PER_SEC as f32) as u64;
            (wave(tick, BREATH_TICKS) - 0.5) * 2.0
        })
    })
}

fn cloak_spring() -> &'static SpringTable {
    static TABLE: OnceLock<SpringTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        SpringTable::new(120.0, 8.0, GAIT_CYCLE_TICKS, &|t| {
            let phase = t * anim::TICKS_PER_SEC as f32 / GAIT_CYCLE_TICKS as f32;
            -(phase * TAU).sin() * 7.0
        })
    })
}

// ----------------------------------------------------------------
// The keeper. Her idle is a JOB (the Séraphine standard: posture
// AND expression change), scripted from her record's beat: she
// attends the camp stone, looks out, demonstrates, returns.
// ----------------------------------------------------------------

/// Job beat weights over the cycle, each 0..1.
struct JobWeights {
    attend: f32,
    look: f32,
    demo: f32,
    ret: f32,
}

fn job_weights(t: f32) -> JobWeights {
    JobWeights {
        attend: (1.0 - seg(t, 62.0, 78.0) + seg(t, 258.0, 278.0)).clamp(0.0, 1.0),
        look: seg(t, 74.0, 88.0) - seg(t, 132.0, 146.0),
        demo: seg(t, 140.0, 154.0) - seg(t, 208.0, 224.0),
        ret: bump(t, 215.0, 258.0),
    }
}

/// Shared keeper rig evaluation from channel values, so the hub
/// and chamber jobs can never drift apart mechanically.
#[allow(clippy::too_many_arguments)]
fn keeper_rig(
    tick: u64,
    torso_dy: f32,
    torso_rot: f32,
    head_dy: f32,
    head_rot: f32,
    head_dx: f32,
    arm_l_rot: f32,
    arm_r_rot: f32,
    eyes_half_w: f32,
    mouth_open_w: f32,
    pupil_dx: f32,
    pupil_dy: f32,
    brow_raise: f32,
    weight_dx: f32,
    beat: Option<u64>,
) -> FigurePose {
    use keeper_part as kp;
    let defs = KEEPER_PARTS;
    let mut pose = FigurePose::blank(defs);
    let breath = 1.0 + 0.018 * wave(tick, 75);
    let blink = blink_amount(tick, 3).max(beat_blink(tick, beat));

    // Hips channel: weight shift and a slow sway (period 150,
    // dividing the job cycle so the loop closes exactly).
    let sway = (tick % 150) as f32 / 150.0;
    pose.root_dx = weight_dx + 1.5 * (sway * TAU).sin();
    let hips_rot = -1.6 * (weight_dx / 4.0);

    // Torso channel, about the hip pivot.
    let torso = Affine::about_pivot((0.0, -140.0), 1.0, breath, torso_rot, 0.0, torso_dy);
    // Head channel, composed on the torso's.
    let head_local = Affine::about_pivot((0.0, -174.0), 1.0, 1.0, head_rot, head_dx, head_dy);
    let head = torso.compose(head_local);
    let hair_rot = hair_spring().at_tick(tick % JOB_TICKS) + head_rot * 0.4;

    for (i, p) in pose.parts.iter_mut().enumerate() {
        let def = &defs[i];
        match i {
            kp::ROBE_BACK => {
                p.anchor = torso.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot * 0.5;
            }
            kp::LEG_L | kp::LEG_R => {
                p.rot_deg = hips_rot * 0.4;
            }
            kp::ROBE => {
                p.anchor = torso.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot * 0.35;
            }
            kp::ARM_L => {
                p.anchor = torso.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + arm_l_rot;
            }
            kp::ARM_R => {
                p.anchor = torso.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + arm_r_rot;
            }
            kp::TORSO | kp::SEAL => {
                p.anchor = torso.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot;
                p.sy = breath;
            }
            kp::HEAD => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + head_rot;
            }
            kp::HAIR => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + head_rot + hair_rot;
            }
            kp::EYE_L_OPEN | kp::EYE_R_OPEN => {
                p.anchor = head.apply(def.pivot.0 + pupil_dx, def.pivot.1 + pupil_dy);
                p.rot_deg = torso_rot + head_rot;
                p.opacity = (1.0 - eyes_half_w) * (1.0 - blink);
            }
            kp::EYE_L_HALF | kp::EYE_R_HALF => {
                p.anchor = head.apply(def.pivot.0 + pupil_dx, def.pivot.1 + pupil_dy);
                p.rot_deg = torso_rot + head_rot;
                p.opacity = eyes_half_w * (1.0 - blink);
            }
            kp::EYE_L_SHUT | kp::EYE_R_SHUT => {
                p.anchor = head.apply(def.pivot.0 + pupil_dx, def.pivot.1 + pupil_dy);
                p.rot_deg = torso_rot + head_rot;
                p.opacity = blink;
            }
            kp::MOUTH_REST => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + head_rot;
                p.opacity = 1.0 - mouth_open_w;
            }
            kp::MOUTH_OPEN => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = torso_rot + head_rot;
                p.opacity = mouth_open_w;
            }
            kp::BROW_L | kp::BROW_R => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1 - 2.0 * brow_raise);
                p.rot_deg = torso_rot + head_rot;
            }
            _ => {}
        }
    }
    pose
}

/// The hub job: attend the stone, look out at the viewer,
/// demonstrate (the gesture overshoots its mark and settles),
/// return, one deep breath, settle into the loop.
pub fn evaluate_keeper_hub(input: &Perform) -> FigurePose {
    let tick = input.tick;
    let t = (tick % JOB_TICKS) as f32;
    let w = job_weights(t);
    // The demonstration gesture: rise with easeOutBack so the
    // arm travels past its mark, hold, lower.
    // Arm rotations follow the Affine convention (clockwise
    // on screen for positive angles): a hanging arm turns
    // NEGATIVE to rise up and out on her east (right) side.
    let raise = ease_out_back(seg(t, 146.0, 168.0)) * (1.0 - seg(t, 200.0, 218.0));
    let arm_r = lerp(-6.0, -24.0, w.attend) + raise * -104.0 + w.look * 4.0;
    let arm_l = 6.0 + w.look * 16.0 - w.attend * 4.0 + raise * -6.0;
    // A reaction beat (the FloorIntro dialogue) turns her head
    // to the delver and lifts the demonstrating arm briefly.
    let beat_env = input.beat.map_or(0.0, |b| {
        let rel = (tick as i64 - b as i64) as f32;
        bump(rel, 0.0, 40.0)
    });
    keeper_rig(
        tick,
        7.0 * w.attend - 2.0 * w.look + 2.0 * w.demo + 3.0 * w.ret,
        1.5 * w.attend - 0.5 * w.look + 1.0 * w.ret,
        8.0 * w.attend - 3.0 * w.look + 4.0 * w.ret - 2.0 * beat_env,
        keeper_head_pitch(t) + 2.0 * beat_env,
        3.0 * w.demo + 2.0 * beat_env,
        arm_l,
        arm_r - 14.0 * beat_env,
        0.85 * w.attend + 0.3 * w.ret,
        w.demo * (0.55 + 0.45 * ((t - 140.0) / 10.0 * TAU).sin().abs()),
        2.0 * w.demo,
        1.5 * w.attend,
        w.look,
        -4.0 * w.look + 3.0 * w.demo,
        input.beat,
    )
}

/// The chamber job: the same keeper at work on a mechanism —
/// inspect it, demonstrate at it (at the state plate once the
/// chamber is Diagnosed), check the plate, return to inspect.
pub fn evaluate_keeper_chamber(input: &Perform) -> FigurePose {
    let tick = input.tick;
    let t = (tick % JOB_TICKS) as f32;
    let inspect = (1.0 - seg(t, 72.0, 88.0) + seg(t, 262.0, 282.0)).clamp(0.0, 1.0);
    let demo = seg(t, 80.0, 96.0) - seg(t, 160.0, 178.0);
    let plate = seg(t, 172.0, 188.0) - seg(t, 224.0, 242.0);
    let raise = ease_out_back(seg(t, 92.0, 114.0)) * (1.0 - seg(t, 152.0, 170.0));
    // Diagnosed: the gesture's target is the plate, higher and
    // further; the head follows it.
    let (raise_target, head_dx) = if input.diagnosed {
        (-138.0, 4.0)
    } else {
        (-112.0, 2.0)
    };
    let arm_r = lerp(-8.0, -26.0, inspect) + raise * raise_target + plate * -30.0;
    let arm_l = 5.0 + inspect * -3.0 + plate * 10.0;
    keeper_rig(
        tick,
        6.0 * inspect + 1.0 * demo - 1.0 * plate,
        1.2 * inspect + 0.5 * demo,
        7.0 * inspect + 2.0 * demo - 4.0 * plate,
        4.5 * inspect + 1.5 * demo - 2.0 * plate,
        head_dx * demo + 3.5 * plate,
        arm_l,
        arm_r,
        0.8 * inspect + 0.4 * plate,
        demo * (0.5 + 0.5 * ((t - 80.0) / 9.0 * TAU).sin().abs()),
        2.5 * demo + 3.0 * plate,
        1.5 * inspect - 1.0 * plate,
        plate,
        -3.0 * inspect + 2.0 * plate,
        input.beat,
    )
}

// ----------------------------------------------------------------
// The delver: a performed gait — anticipation crouch, scissoring
// legs, counter-swinging arms, a spring-lagged cloak, footfall
// squash — and an idle with breath, weight shift and blinks.
// Evaluated in facing-canonical space (facing right), then
// mirrored for Left; Up swaps in the back of the head.
// ----------------------------------------------------------------

/// Settle bob after a stop, indexed by ticks since the stop:
/// a dip, a small overshoot, rest. Deterministic by table.
const SETTLE_BOB: [f32; 9] = [3.0, 2.6, 1.2, -0.8, -1.0, -0.5, 0.0, 0.2, 0.0];
const SETTLE_SY: [f32; 9] = [0.94, 0.96, 0.99, 1.02, 1.015, 1.0, 1.0, 1.0, 1.0];

pub fn evaluate_delver(input: &Perform) -> FigurePose {
    use delver_part as dp;
    let defs = DELVER_PARTS;
    let mut pose = FigurePose::blank(defs);
    let tick = input.tick;
    let mw = if input.moving { 1.0 } else { 0.0 };
    let theta = input.gait_permille as f32 / 1000.0 * TAU;

    // Idle channels: breath (period 83, detuned from every
    // other cycle in the room) and a slow weight shift.
    let breath = 1.0 + 0.02 * wave(tick, 83);
    let shift = (tick % 211) as f32 / 211.0;
    let weight_dx = 2.2 * (shift * TAU).sin() * (1.0 - mw);
    let hips_rot = 1.2 * (shift * TAU + 0.6).sin() * (1.0 - mw);

    // Gait channels.
    let bob = -(0.5 - 0.5 * (2.0 * theta).cos()) * 5.0 * mw;
    let footfall = ((2.0 * theta).cos() * 0.5 + 0.5) * mw;
    let leg_swing = 26.0 * theta.sin();
    let arm_swing = 18.0 * theta.sin();

    // Anticipation: a crouch in the first ticks of a move.
    let crouch = input
        .since_move_start
        .map_or(0.0, |s| if s < 6 { 1.0 - s as f32 / 6.0 } else { 0.0 });
    // Settle on arrival.
    let (settle_bob, settle_sy) = input.since_move_stop.map_or((0.0, 1.0), |s| {
        let i = (s as usize).min(SETTLE_BOB.len() - 1);
        if s < SETTLE_BOB.len() as u64 {
            (SETTLE_BOB[i], SETTLE_SY[i])
        } else {
            (0.0, 1.0)
        }
    });

    pose.root_dx = weight_dx;
    pose.root_dy = bob + 4.0 * crouch + settle_bob;
    pose.root_sy = (1.0 - 0.07 * footfall) * (1.0 - 0.06 * crouch) * settle_sy;
    // Volume conservation: x answers y.
    pose.root_sx = 1.0 + (1.0 - pose.root_sy) * 0.9;

    // Cloak: the gait spring, sampled by stride phase, trailing
    // the direction of travel; settles to a slow sway at rest.
    let phase_tick = (input.gait_permille as u64 * GAIT_CYCLE_TICKS) / 1000;
    let cloak_spring = cloak_spring().at_tick(phase_tick);
    let settle_k = input
        .since_move_stop
        .map_or(1.0, |s| (1.0 - s as f32 / 9.0).clamp(0.0, 1.0));
    let cloak_rot = (cloak_spring * mw * settle_k) + 1.8 * (shift * TAU).sin() * (1.0 - mw);

    let back = input.facing == Facing::Up;
    let blink = blink_amount(tick, 7).max(beat_blink(tick, input.beat));
    let head_rot = hips_rot * 0.6;
    let head = Affine::about_pivot((0.0, -154.0), 1.0, 1.0, head_rot, 0.0, bob * 0.4);

    for (i, p) in pose.parts.iter_mut().enumerate() {
        let def = &defs[i];
        match i {
            dp::CLOAK => {
                p.rot_deg = cloak_rot - 4.0 * mw;
            }
            dp::LEG_L => {
                p.rot_deg = leg_swing * mw + 10.0 * crouch + hips_rot * 0.4;
            }
            dp::LEG_R => {
                p.rot_deg = -leg_swing * mw + 10.0 * crouch + hips_rot * 0.4;
            }
            dp::PACK => {
                p.rot_deg = -arm_swing * 0.4 * mw + hips_rot * 0.5;
            }
            dp::BODY | dp::BELT => {
                p.sy = breath;
                p.rot_deg = hips_rot * 0.5;
            }
            dp::ARM_L => {
                p.rot_deg = arm_swing * mw + 3.0 * (1.0 - mw) + 8.0 * crouch;
            }
            dp::ARM_R => {
                p.rot_deg = -arm_swing * mw - 3.0 * (1.0 - mw) + 8.0 * crouch;
            }
            dp::SCARF => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = head_rot;
            }
            dp::HEAD => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = head_rot;
            }
            dp::HAIR => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = head_rot - cloak_rot * 0.15;
                p.opacity = if back { 0.0 } else { 1.0 };
            }
            dp::HAIR_BACK => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = head_rot;
                p.opacity = if back { 1.0 } else { 0.0 };
            }
            dp::EYE_L | dp::EYE_R => {
                p.anchor = head.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = head_rot;
                p.opacity = if back { 0.0 } else { 1.0 - blink };
            }
            _ => {}
        }
    }

    // Mirror for Left: anchors and rotations flip about x = 0.
    if input.facing == Facing::Left {
        for p in pose.parts.iter_mut() {
            p.anchor.0 = -p.anchor.0;
            p.rot_deg = -p.rot_deg;
        }
        pose.root_dx = -pose.root_dx;
    }
    pose
}

// ----------------------------------------------------------------
// The Borrowed Hoard: volume breathing with a lagging housing,
// a signal lamp on a readable cadence, threat posture when
// Exposed, stillness when Fallen.
// ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HoardState {
    Standing,
    Exposed,
    Fallen,
}

/// Lamp amount 0..1 at `tick` for a blink `period` with `on`
/// ticks lit and one-tick ramps: clearly on or off, never a
/// shimmer.
pub fn lamp_amount(tick: u64, period: u64, on: u64) -> f32 {
    let local = tick % period;
    if local < on {
        1.0
    } else if local == on || local + 1 == period {
        0.5
    } else {
        0.0
    }
}

pub fn evaluate_hoard(state: HoardState, tick: u64) -> FigurePose {
    use hoard_part as hp;
    let defs = HOARD_PARTS;
    let mut pose = FigurePose::blank(defs);
    let fallen = state == HoardState::Fallen;
    let exposed = state == HoardState::Exposed;
    // The housing's own transform about the ground pivot: a
    // lagged answer to the core's breath while Standing, a
    // threat lean when Exposed, a slump when Fallen. Every
    // upper part rides it, so the assembly moves as one body.
    let breath_w = if fallen {
        0.0
    } else {
        wave(tick, BREATH_TICKS)
    };
    let housing_lag = if fallen {
        0.0
    } else {
        housing_spring().at_tick(tick)
    };
    let housing_sy = if fallen {
        0.45
    } else {
        // R3-S2: the housing's answer deepened (0.02 -> 0.038)
        // so the breath reads at viewing size, per the rung's
        // visibility rule; the lag itself is unchanged.
        1.0 + 0.038 * housing_lag
    };
    let housing_rot = if exposed { 1.5 } else { 0.0 };
    let housing_dy = if exposed { 6.0 } else { 0.0 };
    let housing = Affine::about_pivot((0.0, 0.0), 1.0, housing_sy, housing_rot, 0.0, housing_dy);
    let core_s = if fallen {
        1.0
    } else {
        // R3-S2: the swell deepened (0.055 -> 0.09) on the
        // same visibility rule as the housing's answer.
        1.0 + 0.09 * breath_w + if exposed { 0.06 } else { 0.0 }
    };
    let lamp = if fallen {
        0.0
    } else if exposed {
        lamp_amount(tick, 24, 7)
    } else {
        lamp_amount(tick, 50, 9)
    };
    for (i, p) in pose.parts.iter_mut().enumerate() {
        let def = &defs[i];
        match i {
            hp::HOUSING => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy;
            }
            hp::HOUSING_TRIM => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy;
            }
            hp::CORE => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy * core_s;
                p.sx = 1.0 - (core_s - 1.0) * 0.9;
                if fallen {
                    p.opacity = 0.3;
                }
            }
            hp::CORE_INNER => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy * core_s;
                p.sx = 1.0 - (core_s - 1.0) * 0.9;
                p.opacity = if fallen {
                    0.15
                } else {
                    0.55 + 0.45 * wave(tick, 37)
                };
            }
            hp::SEAM_L | hp::SEAM_R => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy;
                p.opacity = if fallen {
                    0.2
                } else if exposed {
                    1.0
                } else {
                    0.25
                };
            }
            hp::LAMP_ARM => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.sy = housing_sy;
            }
            hp::LAMP => {
                p.anchor = housing.apply(def.pivot.0, def.pivot.1);
                p.rot_deg = housing_rot;
                p.opacity = if fallen { 0.08 } else { 0.12 + 0.88 * lamp };
                let s = 0.9 + 0.25 * lamp;
                p.sx = s;
                p.sy = s;
            }
            _ => {}
        }
    }
    pose
}

// ----------------------------------------------------------------
// Sheet figures (scene R3-S2): the NS1 sheets, performed whole.
// The part sets were placeholders for this art; the performance
// now rides whole-sprite channels — root offset, squash, lean —
// plus the one piece of true secondary motion the art supports:
// the delver's lantern, lifted from the estate token as a cell
// overlay and swung on a lagged spring. What the art cannot
// carry is named, not faked: the faces are ~5 px with hair over
// them (measured on the shipped sheets), so there is no blink
// channel; looking is done with facing beats and leans.
// ----------------------------------------------------------------

/// Ticks per tile of glide. The step rhythm is the Etrian
/// spec's (S3): 32 ticks per tile at 60 ticks/sec, 0.533 s.
/// Folded onto this game's 25 ticks/sec that is 13.3; the
/// glide runs at 13 ticks per tile, linear.
pub const STEP_TICKS: u64 = 13;

/// One tile-to-tile glide segment, in core design space (the
/// shell projects through `delver_ground`). Linear by spec:
/// the interpolation is the motion; the gait rides it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub start: u64,
    pub dur: u64,
    pub active: bool,
}

impl Glide {
    /// A glide at rest at the origin; the shell seeds it with
    /// the delver's first observed position.
    pub const REST: Self = Self {
        from: (0.0, 0.0),
        to: (0.0, 0.0),
        start: 0,
        dur: 0,
        active: false,
    };

    /// The glide's position at a tick: linear between the
    /// segment ends, clamped at both.
    pub fn at(&self, tick: u64) -> (f32, f32) {
        if !self.active || self.dur == 0 {
            return self.to;
        }
        let p = (tick.saturating_sub(self.start) as f32 / self.dur as f32).clamp(0.0, 1.0);
        (
            lerp(self.from.0, self.to.0, p),
            lerp(self.from.1, self.to.1, p),
        )
    }

    /// Segment progress 0..1 (1 once arrived or at rest).
    pub fn progress(&self, tick: u64) -> f32 {
        if !self.active || self.dur == 0 {
            return 1.0;
        }
        (tick.saturating_sub(self.start) as f32 / self.dur as f32).clamp(0.0, 1.0)
    }

    /// Whether the segment has run its course by a tick.
    pub fn done(&self, tick: u64) -> bool {
        !self.active || tick >= self.start + self.dur
    }
}

/// The lantern's performed pose: the overlay cell is rotated
/// about the hand pivot by `rot_deg`; `flip` mirrors the cell
/// for the Left facing, whose hand is on the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LanternPose {
    pub pivot: (f32, f32),
    pub rot_deg: f32,
    pub flip: bool,
}

/// A sheet figure's pose for one tick: the atlas cell to show
/// and the whole-sprite transform to show it with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetPose {
    pub root_dx: f32,
    pub root_dy: f32,
    pub root_sx: f32,
    pub root_sy: f32,
    pub root_rot_deg: f32,
    pub cell: usize,
    pub lantern: Option<LanternPose>,
    /// In-figure band offsets (scene R3-S3): the motion that
    /// happens inside the sprite, per horizontal slice.
    pub bands: BandPose,
}

/// The delver's performed height on stage, in room units: the
/// same stature his part figure had, so the staging (grounds,
/// camera framings) carries over unchanged.
pub const DELVER_SHEET_H: f32 = 234.0;
/// The keeper's performed height: her part figure's stature.
pub const KEEPER_SHEET_H: f32 = 248.0;

/// A sheet figure's cell size on stage for a performed
/// height: the cell is 48x64 px, so width follows height.
pub fn sheet_cell_size(kind: FigureKind) -> (f32, f32) {
    let h = match kind {
        FigureKind::Keeper => KEEPER_SHEET_H,
        _ => DELVER_SHEET_H,
    };
    (h * 48.0 / 64.0, h)
}

// ----------------------------------------------------------------
// In-figure bands (scene R3-S3): a sheet figure is drawn as
// horizontal slices of its cell, so motion can happen INSIDE
// the figure — the cloak's hem trails the gait, the legs
// alternate under it, the head rides its own phase — instead
// of only being applied TO the whole sprite. Every band
// offset is a pure function of the same folded inputs as the
// root pose, quantized to whole sheet pixels in the
// evaluator; the shell scales pixels to stage units. The
// twin-render discipline holds exactly as for the root.
// ----------------------------------------------------------------

/// One tick's in-figure offsets, in whole sheet pixels
/// (rotation in degrees). Zero is the drawn cell, untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPose {
    /// The head slice: its own counter-bob and turn lead.
    pub head_dx: f32,
    pub head_dy: f32,
    pub head_rot_deg: f32,
    /// The keeper's hair mass, trailing her sway.
    pub hair_dx: f32,
    pub torso_dx: f32,
    pub cloak_dx: f32,
    /// The cloak's lower slices: sway grows and lags downward.
    pub hem1_dx: f32,
    pub hem2_dx: f32,
    /// The two leg columns below the hem, in opposition.
    pub leg_l_dx: f32,
    pub leg_l_dy: f32,
    pub leg_r_dx: f32,
    pub leg_r_dy: f32,
}

impl BandPose {
    pub const REST: Self = Self {
        head_dx: 0.0,
        head_dy: 0.0,
        head_rot_deg: 0.0,
        hair_dx: 0.0,
        torso_dx: 0.0,
        cloak_dx: 0.0,
        hem1_dx: 0.0,
        hem2_dx: 0.0,
        leg_l_dx: 0.0,
        leg_l_dy: 0.0,
        leg_r_dx: 0.0,
        leg_r_dy: 0.0,
    };
}

/// Which slice of a sheet cell a band node draws.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Band {
    Head,
    Hair,
    Torso,
    Cloak,
    Hem1,
    Hem2,
    LegL,
    LegR,
}

/// One band's rect within a sheet cell (cell pixels, y down).
#[derive(Clone, Copy, Debug)]
pub struct BandDef {
    pub band: Band,
    pub x0: u32,
    pub x1: u32,
    pub y0: u32,
    pub y1: u32,
}

const fn band(band: Band, x0: u32, x1: u32, y0: u32, y1: u32) -> BandDef {
    BandDef {
        band,
        x0,
        x1,
        y0,
        y1,
    }
}

/// The delver's bands, measured on the shipped NS1 sheet:
/// hood and head to y18, shoulders and cloak widening to the
/// hem at y49, and below the hem two leg columns split at
/// the cell centre (Down/Up draw both legs, opaque runs at
/// x 18..21 and 25..28; the profile rows draw one column,
/// which the centre split halves into front and back).
pub const DELVER_BANDS: &[BandDef] = &[
    band(Band::Head, 0, 48, 0, 18),
    band(Band::Torso, 0, 48, 18, 33),
    band(Band::Cloak, 0, 48, 33, 40),
    band(Band::Hem1, 0, 48, 40, 45),
    band(Band::Hem2, 0, 48, 45, 49),
    band(Band::LegL, 0, 24, 49, 64),
    band(Band::LegR, 24, 48, 49, 64),
];

/// The Oathwarden's bands, measured the same way: hair mass
/// over the face, shoulders and the book/belt run at torso,
/// and her robe reaching the ground in two hem slices. She
/// has no legs to alternate — the robe is the figure's base.
pub const KEEPER_BANDS: &[BandDef] = &[
    band(Band::Hair, 0, 48, 0, 14),
    band(Band::Head, 0, 48, 14, 26),
    band(Band::Torso, 0, 48, 26, 44),
    band(Band::Hem1, 0, 48, 44, 54),
    band(Band::Hem2, 0, 48, 54, 64),
];

/// A figure kind's band table.
pub fn band_defs(kind: FigureKind) -> &'static [BandDef] {
    match kind {
        FigureKind::Keeper => KEEPER_BANDS,
        _ => DELVER_BANDS,
    }
}

/// One band's texture rect within a cell, WITH the seam
/// overlap: a band that has another band directly below it
/// extends one sheet pixel into that band's first row, and
/// its node is taller by exactly that pixel — so stacked
/// bands share one identical row of content and a raster
/// hairline between their rects can never open onto the
/// background. (The delver's leg halves sit side by side at
/// the cell's foot; nothing is below them, so they do not
/// extend.) The shell's atlas layout and the scene's node
/// spawn both take their rects from here, so they cannot
/// drift.
pub fn band_rect(kind: FigureKind, band_ix: usize) -> (u32, u32, u32, u32) {
    let defs = band_defs(kind);
    let def = defs[band_ix];
    let has_below = defs.iter().any(|other| other.y0 == def.y1);
    let y1 = if has_below { def.y1 + 1 } else { def.y1 };
    (def.x0, def.x1, def.y0, y1)
}

/// The atlas index of one band of one cell: the grid cells
/// keep their R3-S2 indices (0..cells) and band rects follow,
/// cell-major, in table order. The shell builds its layout
/// in exactly this order.
pub fn band_index(kind: FigureKind, cell: usize, band_ix: usize) -> usize {
    let cells = match kind {
        FigureKind::Keeper => (sprites::OATH_COLS * sprites::OATH_ROWS) as usize,
        _ => (sprites::COLS * sprites::ROWS) as usize,
    };
    cells + cell * band_defs(kind).len() + band_ix
}

/// One band's (dx, dy, rot_deg) under a pose.
pub fn band_offset(pose: &BandPose, band: Band) -> (f32, f32, f32) {
    match band {
        Band::Head => (pose.head_dx, pose.head_dy, pose.head_rot_deg),
        Band::Hair => (pose.hair_dx, 0.0, 0.0),
        Band::Torso => (pose.torso_dx, 0.0, 0.0),
        Band::Cloak => (pose.cloak_dx, 0.0, 0.0),
        Band::Hem1 => (pose.hem1_dx, 0.0, 0.0),
        Band::Hem2 => (pose.hem2_dx, 0.0, 0.0),
        Band::LegL => (pose.leg_l_dx, pose.leg_l_dy, 0.0),
        Band::LegR => (pose.leg_r_dx, pose.leg_r_dy, 0.0),
    }
}

/// Quantize an in-figure offset to whole sheet pixels: the
/// art is pixels, so its motion is pixels — no sub-pixel
/// smear, and the value a gate reads is the value drawn.
fn qpx(x: f32) -> f32 {
    x.round()
}

/// The long idle variation (scene R3-S3): on a hashed
/// ~18 s cycle the delver raises his lantern a little and
/// shifts his weight toward it, over ~2 s — so rest is not
/// a perfect loop at viewing timescales. The window's start
/// inside each 449-tick block is a splitmix hash of the
/// block index: deterministic, irregular, identical on
/// every run and machine.
pub const IDLE_VAR_PERIOD: u64 = 449;
/// The variation's length in ticks (~2 s).
pub const IDLE_VAR_LEN: u64 = 48;

/// The variation's envelope at a tick: 0 outside the
/// window, a smooth bump inside it.
pub fn idle_variation_env(tick: u64) -> f32 {
    let block = tick / IDLE_VAR_PERIOD;
    let mut h = block.wrapping_add(0x9E37_79B9_7F4A_7C15);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let start = 60 + h % 240;
    let rel = (tick % IDLE_VAR_PERIOD) as i64 - start as i64;
    if rel < 0 || rel >= IDLE_VAR_LEN as i64 {
        return 0.0;
    }
    bump(rel as f32, 0.0, IDLE_VAR_LEN as f32)
}

/// The lantern's hand pivot in delver figure space (origin at
/// the ground point, y up-negative): the token's lantern hangs
/// from cell px (40.5, 35) — its handle top — and the cell
/// maps to figure space at DELVER_SHEET_H / 64 units per px,
/// centred on the ground point.
const LANTERN_PIVOT: (f32, f32) = (16.5 * DELVER_SHEET_H / 64.0, -29.0 * DELVER_SHEET_H / 64.0);

/// The settle offsets (dip, squash) `s` ticks after a stop:
/// the part delver's table, shared so both gaits land alike.
fn settle_offsets(since: Option<u64>) -> (f32, f32) {
    since.map_or((0.0, 1.0), |s| {
        if s < SETTLE_BOB.len() as u64 {
            let i = s as usize;
            (SETTLE_BOB[i], SETTLE_SY[i])
        } else {
            (0.0, 1.0)
        }
    })
}

/// A damped oscillation answering a turn or stop event:
/// swings out, rings down over ~28 ticks, gone by then. The
/// closed form keeps it a pure function of the event stamp.
fn ring(age: u64, dir: f32, amp: f32) -> f32 {
    if age >= 28 {
        return 0.0;
    }
    let a = age as f32;
    dir * amp * (a * 0.85).sin() * (-a / 6.5).exp()
}

/// The delver performed from his sheet: a two-beat bob synced
/// to the tile glide (the pass frames crest it), anticipation
/// into the first step, the settle table on arrival, breath
/// and weight shift at rest, and the lantern swung on a lag
/// behind every channel that moves him.
pub fn evaluate_delver_sheet(input: &Perform) -> SheetPose {
    let tick = input.tick;
    let mw = if input.moving { 1.0 } else { 0.0 };
    let phase = input.gait_permille as f32 / 1000.0;

    // The cell: one full four-frame walk cycle per tile of
    // glide (stride, pass, stride, pass — two steps), the
    // two-frame idle breath at rest.
    let cell = if input.moving {
        let step = (u64::from(input.gait_permille) * sprites::WALK_FRAMES / 1000)
            .min(sprites::WALK_FRAMES - 1);
        sprites::frame_index(input.facing, (sprites::FIRST_WALK_COL + step) as usize)
    } else {
        sprites::idle_index(input.facing, tick)
    };

    // Two-beat bob: crests on the pass frames (phase .25/.75),
    // grounded on the stride frames between them.
    let bob_s = (TAU * phase).sin();
    let bob = -4.5 * bob_s * bob_s * mw;
    // Footfall squash on the stride frames (phase 0/.5).
    let footfall = (0.5 + 0.5 * (TAU * 2.0 * phase).cos()) * mw;
    // Anticipation: a crouch across the glide's first 3 ticks
    // (120 ms at 25 ticks/sec — inside the 100-200 ms band).
    let crouch = input
        .since_move_start
        .map_or(0.0, |s| if s < 3 { 1.0 - s as f32 / 3.0 } else { 0.0 });
    let (settle_bob, settle_sy) = settle_offsets(input.since_move_stop);
    // Idle channels: breath (period 83, as his part figure
    // breathed) and the slow weight shift (period 211).
    let breath_w = wave(tick, 83);
    let shift = (tick % 211) as f32 / 211.0;
    let mut sy = (1.0 - 0.045 * footfall) * (1.0 - 0.05 * crouch) * settle_sy;
    sy *= 1.0 + 0.02 * (breath_w - 0.5) * 2.0 * (1.0 - mw);
    let root_dy = bob + 3.5 * crouch + settle_bob + 1.9 * (breath_w - 0.5) * 2.0 * (1.0 - mw);
    let root_dx = 2.4 * (shift * TAU).sin() * (1.0 - mw);
    // Lean: the idle weight sway, plus the ring that answers
    // a turn or a stop — the cloak's mass, carried whole-
    // sprite because the cloak is baked into the sheet.
    let mut rot = 1.1 * (shift * TAU + 0.6).sin() * (1.0 - mw);
    if let Some((age, dir)) = input.turn {
        rot += ring(age, dir, 3.4);
    }

    // In-figure (scene R3-S3): the gait happens inside the
    // figure now. The cloak answers the steps as a lag
    // gradient — each slice down the figure follows the gait
    // phase later and larger, follow-through in the cloth.
    // At rest the same gradient trails the slow weight
    // shift, quieter. All values are whole sheet pixels.
    let sway = |lag: f32, amp: f32| {
        (TAU * phase - lag).sin() * amp * mw + (shift * TAU - lag).sin() * amp * 0.55 * (1.0 - mw)
    };
    let mut bands = BandPose {
        torso_dx: qpx(sway(0.30, 0.8)),
        cloak_dx: qpx(sway(0.55, 1.2)),
        hem1_dx: qpx(sway(0.85, 1.6)),
        hem2_dx: qpx(sway(1.15, 2.0)),
        ..BandPose::REST
    };
    // The legs alternate under the hem, phase-locked to the
    // stride frames: the planted leg presses a pixel down
    // as the other lifts a pixel clear. On the profile
    // facings the two half-columns also scissor — the front
    // half steps toward the facing as it plants.
    let plant = qpx((TAU * phase).cos()) * mw;
    bands.leg_l_dy = plant;
    bands.leg_r_dy = -plant;
    match input.facing {
        Facing::Right => {
            bands.leg_r_dx = plant;
            bands.leg_l_dx = -plant;
        }
        Facing::Left => {
            bands.leg_l_dx = -plant;
            bands.leg_r_dx = plant;
        }
        _ => {}
    }
    // The head rides its own phase: it counter-bobs against
    // the root (the root crests ~1.2 px; the head gives back
    // a pixel, so it reads as stabilising, not glued), and
    // it LEADS a turn — shifted and yawed toward the new
    // facing at full strength inside two ticks, while the
    // whole-figure ring is still rising, gone by ~14.
    bands.head_dy = qpx(0.75 * bob_s * bob_s * mw);
    if let Some((age, dir)) = input.turn {
        let env = (1.0 - age as f32 / 14.0).clamp(0.0, 1.0);
        bands.head_dx += dir * qpx(1.3 * env);
        bands.head_rot_deg += dir * 6.0 * env;
    }
    // The long idle variation: at rest, on its hashed cycle,
    // he raises the lantern and looks down at it.
    let var_env = if input.moving {
        0.0
    } else {
        idle_variation_env(tick)
    };
    bands.head_dy += qpx(var_env);

    // The lantern: swung on a lag behind the bob while
    // walking, dragged against travel on side facings, rung
    // harder by a turn, breathing faintly at rest.
    let mut swing = -6.0 * (TAU * 2.0 * phase - 1.05).sin() * mw;
    swing += match input.facing {
        Facing::Right => -5.0 * mw,
        Facing::Left => 5.0 * mw,
        _ => 0.0,
    };
    if let Some((age, dir)) = input.turn {
        swing += ring(age, dir, 9.0);
    }
    swing += 1.3 * ((tick % 89) as f32 / 89.0 * TAU).sin() * (1.0 - mw);
    // The idle variation raises the lantern on its pivot
    // and stills its swing toward upright.
    swing += -4.0 * var_env;
    let flip = input.facing == Facing::Left;
    let pivot = if flip {
        (-LANTERN_PIVOT.0, LANTERN_PIVOT.1 - 5.0 * var_env)
    } else {
        (LANTERN_PIVOT.0, LANTERN_PIVOT.1 - 5.0 * var_env)
    };

    SheetPose {
        root_dx: root_dx + if flip { -1.8 } else { 1.8 } * var_env,
        root_dy,
        root_sx: 1.0 + (1.0 - sy) * 0.9,
        root_sy: sy,
        root_rot_deg: rot,
        cell,
        lantern: Some(LanternPose {
            pivot,
            rot_deg: swing.clamp(-15.0, 15.0),
            flip,
        }),
        bands,
    }
}

/// The keeper's in-figure bands (scene R3-S3), shared by
/// her hub and chamber jobs: her hair and her robe's hem
/// trail her root sway on its 150-tick phase — the same lag
/// gradient as the delver's cloak, on her slower clock —
/// and her head leads two answers: a dialogue beat (it
/// turns before the root's beat rotation has risen) and
/// the acknowledge (it turns toward the delver who entered
/// or crossed her room, ahead of her posture).
fn keeper_bands(input: &Perform, lean: f32) -> BandPose {
    let tick = input.tick;
    let ph = (tick % 150) as f32 / 150.0 * TAU;
    let mut bands = BandPose {
        hair_dx: qpx(1.1 * (ph - 0.45).sin() + 0.7 * lean),
        hem1_dx: qpx(0.8 * (ph - 0.7).sin()),
        hem2_dx: qpx(1.2 * (ph - 1.0).sin()),
        ..BandPose::REST
    };
    if let Some(start) = input.beat {
        let age = tick.saturating_sub(start);
        if age < 22 {
            bands.head_rot_deg += -3.5 * bump(age as f32, 0.0, 22.0);
        }
    }
    if let Some((age, dir)) = input.ack {
        let env = (1.0 - age as f32 / 30.0).clamp(0.0, 1.0);
        bands.head_dx += dir * qpx(1.4 * env);
        bands.head_rot_deg += dir * 4.5 * env;
        bands.torso_dx += dir * qpx(0.7 * env);
    }
    bands
}

/// The keeper performed from the Oathwarden sheet: her
/// 300-tick job cycle retained — the same beat boundaries as
/// her part performance — with the channels a whole sprite
/// can carry: lean toward the work on attend, an upright look
/// out, a rise with overshoot on the demonstration, a weight
/// shift on the return. Frame 1 is her settled frame, frame 0
/// her standing frame; the breath rides both.
pub fn evaluate_keeper_sheet_hub(input: &Perform) -> SheetPose {
    let tick = input.tick;
    let t = (tick % JOB_TICKS) as f32;
    let w = job_weights(t);
    // The demonstration: a rise that travels past its mark
    // (easeOutBack) and settles, as her arm did.
    let raise = ease_out_back(seg(t, 146.0, 168.0)) * (1.0 - seg(t, 200.0, 218.0));
    // A reaction beat turns her out toward the delver.
    let beat_env = input.beat.map_or(0.0, |b| {
        let rel = (tick as i64 - b as i64) as f32;
        bump(rel, 0.0, 40.0)
    });
    let breath_w = wave(tick, 75);
    let sy = 1.0 + 0.022 * (breath_w - 0.5) * 2.0;
    let frame = if w.attend + w.ret > w.look + w.demo && beat_env < 0.5 {
        1
    } else {
        0
    };
    SheetPose {
        root_dx: 3.0 * w.demo - 4.0 * w.ret + 1.5 * ((tick % 150) as f32 / 150.0 * TAU).sin(),
        root_dy: 5.0 * w.attend - 2.0 * w.look + 2.5 * w.ret - 5.5 * raise
            + 1.9 * (breath_w - 0.5) * 2.0,
        root_sx: 1.0 + (1.0 - sy) * 0.9,
        root_sy: sy,
        root_rot_deg: 2.4 * w.attend - 0.8 * w.look - 1.2 * w.demo + 0.8 * w.ret - 2.2 * beat_env,
        cell: sprites::oath_index(frame),
        lantern: None,
        bands: keeper_bands(input, w.attend - w.ret),
    }
}

/// The chamber job on the sheet: inspect the mechanism (lean
/// in, settled frame), demonstrate at it (a rise; higher and
/// held longer once the chamber is Diagnosed, when her target
/// is the state plate), check the plate (a bow), return.
pub fn evaluate_keeper_sheet_chamber(input: &Perform) -> SheetPose {
    let tick = input.tick;
    let t = (tick % JOB_TICKS) as f32;
    let inspect = (1.0 - seg(t, 72.0, 88.0) + seg(t, 262.0, 282.0)).clamp(0.0, 1.0);
    let demo = seg(t, 80.0, 96.0) - seg(t, 160.0, 178.0);
    let plate = seg(t, 172.0, 188.0) - seg(t, 224.0, 242.0);
    let raise = ease_out_back(seg(t, 92.0, 114.0)) * (1.0 - seg(t, 152.0, 170.0));
    let (rise, lean) = if input.diagnosed {
        (-6.5, -1.8)
    } else {
        (-5.0, -1.2)
    };
    let breath_w = wave(tick, 75);
    let sy = 1.0 + 0.022 * (breath_w - 0.5) * 2.0;
    let frame = if inspect + plate > demo { 1 } else { 0 };
    SheetPose {
        root_dx: 2.0 * demo + 3.0 * plate - 2.5 * inspect,
        root_dy: 4.5 * inspect + rise * raise + 6.0 * plate + 1.9 * (breath_w - 0.5) * 2.0,
        root_sx: 1.0 + (1.0 - sy) * 0.9,
        root_sy: sy,
        root_rot_deg: 2.8 * inspect + lean * raise - 0.8 * demo + 1.6 * plate,
        cell: sprites::oath_index(frame),
        lantern: None,
        bands: keeper_bands(input, inspect - plate),
    }
}

// ----------------------------------------------------------------
// Stage layout: room-local coordinates shared by the composer,
// the camera and the hit map, so what is drawn, what is framed
// and what is clicked are one projection.
// ----------------------------------------------------------------

/// Ground line of the back lane (room-local y).
pub const BACK_Y: f32 = 318.0;
/// Ground line of the front lane.
pub const FRONT_Y: f32 = 512.0;
/// Doorway frame size on the back wall.
pub const DOOR_W: f32 = 96.0;
pub const DOOR_H: f32 = 168.0;

// ----------------------------------------------------------------
// The hub's projection (scene R3-S6, D-1671). The R3-S5 hub was
// drawn in elevation while its cast was staged in depth, and it
// never read as one volume. The hub is now one projected vault:
// a single one-point perspective — vanishing point on the room's
// centre line at HUB_VP_Y — shared by the floor, the walls,
// every door and every figure. A ground point's lateral scale
// is s(y) = HUB_S_FRONT * (y - HUB_VP_Y) / (FRONT_Y - HUB_VP_Y);
// figures and doors draw at s(y) / HUB_S_UNIT. The hub's room
// takes the full stage width: the Lending Vaults panel has left
// it (D-1672). Chamber and FOE rooms keep the flat R3-S5
// mapping, byte for byte.
// ----------------------------------------------------------------

/// The hub's stage room: the full stage width (16 → 1264).
pub const HUB_ROOM: Rect = Rect::new(16.0, 76.0, 1248.0, 588.0);
/// The hub's mote field (UI design units): the room's interior
/// at the full stage width.
pub const HUB_MOTE_FIELD: Rect = Rect::new(32.0, 92.0, 1216.0, 542.0);
/// The vanishing point's room-local y (x is the room's centre).
pub const HUB_VP_Y: f32 = -42.0;
/// Lateral scale (room units per core unit) on the front lane.
pub const HUB_S_FRONT: f32 = 1.45;
/// The lateral scale at which an authored height is its drawn
/// height: object scale is s(y) / HUB_S_UNIT.
pub const HUB_S_UNIT: f32 = 1.30;
/// The room grid's centre line, in core design x.
pub const CORE_CX: f32 = game::GRID_X + game::ROOM_COLS as f32 * game::CELL / 2.0;
/// The hub's half-width in core units: the side walls stand
/// just beyond the walkable grid (half-width 372).
pub const HUB_HALF: f32 = 400.0;
/// A hub door's authored size, in figure units (the delver is
/// 234 tall, the keeper 248: every door is taller than either).
pub const HUB_DOOR_W: f32 = 132.0;
pub const HUB_DOOR_H: f32 = 270.0;

/// The stage room a screen is drawn in: the hub's full-width
/// room, or the core's room (chambers, the FOE, all others).
pub fn stage_room(screen: Screen) -> Rect {
    if screen == Screen::Hub {
        HUB_ROOM
    } else {
        game::rects::ROOM
    }
}

/// Whether a room is the hub's projected room.
pub fn is_hub_room(room: Rect) -> bool {
    room == HUB_ROOM
}

/// The hub's lateral scale on ground line `y` (room-local).
pub fn hub_scale(y: f32) -> f32 {
    HUB_S_FRONT * (y - HUB_VP_Y) / (FRONT_Y - HUB_VP_Y)
}

/// A ground point's object scale: figures and doors standing
/// on ground line `y` draw at this factor of their authored
/// size. Flat rooms keep 1.0 (the R3-S5 law, unchanged).
pub fn depth_scale(room: Rect, y: f32) -> f32 {
    if is_hub_room(room) {
        hub_scale(y) / HUB_S_UNIT
    } else {
        1.0
    }
}

/// Project a core design x standing on ground line `y` to a
/// room-local x. Flat rooms pass x through (R3-S5).
pub fn project_x(room: Rect, core_x: f32, y: f32) -> f32 {
    if is_hub_room(room) {
        room.w / 2.0 + (core_x - CORE_CX) * hub_scale(y)
    } else {
        core_x - room.x
    }
}

/// The inverse of `project_x` on the same ground line.
pub fn unproject_x(room: Rect, local_x: f32, y: f32) -> f32 {
    if is_hub_room(room) {
        CORE_CX + (local_x - room.w / 2.0) / hub_scale(y)
    } else {
        local_x + room.x
    }
}

/// A core design y's ground line: the room grid compressed
/// into the two lanes.
pub fn lane_y(core_y: f32) -> f32 {
    let fr = ((core_y - game::GRID_Y) / (game::ROOM_ROWS as f32 * game::CELL)).clamp(0.0, 1.0);
    lerp(BACK_Y, FRONT_Y, fr)
}

/// A core design point's stage ground point for the delver:
/// y compresses the room grid into the two lanes; in flat rooms
/// x passes through, in the hub it is projected. Returns
/// (room-local ground point, depth scale).
pub fn delver_ground(player_px: (f32, f32), room: Rect) -> ((f32, f32), f32) {
    let fr = ((player_px.1 - game::GRID_Y) / (game::ROOM_ROWS as f32 * game::CELL)).clamp(0.0, 1.0);
    if is_hub_room(room) {
        let y = lerp(BACK_Y, FRONT_Y, fr);
        return ((project_x(room, player_px.0, y), y), depth_scale(room, y));
    }
    (
        (player_px.0 - room.x, lerp(BACK_Y, FRONT_Y, fr)),
        lerp(0.94, 1.03, fr),
    )
}

/// The camp stone's stage ground point (room-local). In the
/// hub it stands at its core depth (row 4 of 9: mid-floor),
/// not on the wall's foot line (R3-S6, conviction C6).
pub fn stone_ground(room: Rect) -> (f32, f32) {
    let stone = game::geom::camp_stone();
    if is_hub_room(room) {
        let y = lane_y(stone.cy());
        return (project_x(room, stone.cx(), y), y);
    }
    (stone.cx() - room.x, BACK_Y + 6.0)
}

/// The keeper's ground point beside the stone she attends: in
/// the hub, 110 core units west of it on the same ground line.
pub fn keeper_ground(room: Rect) -> (f32, f32) {
    if is_hub_room(room) {
        let stone = game::geom::camp_stone();
        let y = lane_y(stone.cy());
        return (project_x(room, stone.cx() - 110.0, y), y);
    }
    let (sx, sy) = stone_ground(room);
    (sx - 96.0, sy)
}

/// Where a hub door stands in the projected room (R3-S6): the
/// north row on the back wall; the south row's exits each in
/// the architecture — the stairs as a stairwell cut into the
/// near floor, Floor 2 in the left wall, the Hoard in the
/// right wall.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HubPlace {
    BackWall,
    Well,
    LeftWall,
    RightWall,
}

/// A hub door's place, from its core rect.
pub fn hub_place(core_rect: Rect) -> HubPlace {
    if core_rect.cy() < 300.0 {
        HubPlace::BackWall
    } else if core_rect == game::geom::door_stairs() {
        HubPlace::Well
    } else if core_rect == game::geom::door_foe() {
        HubPlace::RightWall
    } else {
        HubPlace::LeftWall
    }
}

/// A side-wall door's span: (far ground y, near ground y,
/// authored height). Its foot runs along the wall's floor edge
/// between the two ground lines.
pub fn hub_side_span(place: HubPlace) -> (f32, f32, f32) {
    match place {
        HubPlace::RightWall => (344.0, 456.0, 300.0),
        _ => (360.0, 440.0, HUB_DOOR_H),
    }
}

/// The room-local x of a side wall's floor edge on ground
/// line `y`.
pub fn hub_wall_x(left: bool, y: f32) -> f32 {
    let side = if left { -HUB_HALF } else { HUB_HALF };
    project_x(HUB_ROOM, CORE_CX + side, y)
}

/// The stairwell's ground lines (near floor, running out under
/// the frame's lower edge) and its core x span.
pub const WELL_Y0: f32 = 524.0;
pub const WELL_Y1: f32 = 588.0;

/// A hub door's stage rect (room-local): the back wall's
/// frontal doorway, or the bounding box of a side door's or the
/// stairwell's projected quad — the rect drawing and clicking
/// share.
fn hub_doorway_rect(core_rect: Rect) -> Rect {
    match hub_place(core_rect) {
        HubPlace::BackWall => {
            let k = depth_scale(HUB_ROOM, BACK_Y);
            let (w, h) = (HUB_DOOR_W * k, HUB_DOOR_H * k);
            let cx = project_x(HUB_ROOM, core_rect.cx(), BACK_Y);
            Rect::new(cx - w / 2.0, BACK_Y - h, w, h + 6.0)
        }
        HubPlace::Well => {
            let x0 = project_x(HUB_ROOM, core_rect.x, WELL_Y1);
            let x1 = project_x(HUB_ROOM, core_rect.x + core_rect.w, WELL_Y0);
            Rect::new(x0, WELL_Y0, x1 - x0, WELL_Y1 - WELL_Y0)
        }
        place => {
            let left = place == HubPlace::LeftWall;
            let (far, near, h) = hub_side_span(place);
            let (xf, xn) = (hub_wall_x(left, far), hub_wall_x(left, near));
            let top = near - h * depth_scale(HUB_ROOM, near);
            Rect::new(xf.min(xn), top, (xf - xn).abs(), near - top)
        }
    }
}

/// The doorway rect (room-local) for a door whose core rect
/// centre is `core_cx` (design x).
/// Foreground gate size on the front lane (nearer the viewer,
/// so larger).
pub const GATE_W: f32 = 110.0;
pub const GATE_H: f32 = 158.0;

/// The stage rect (room-local) for a door with the given core
/// rect. The hub's geography is honoured, not flattened: the
/// north row's doors stand on the back wall, and the doors
/// the core places along the south (the stairs, Floor 2, the
/// FOE) stand as foreground gates on the front lane — exits
/// toward the viewer. In the hub's projected room (R3-S6) the
/// rect comes from `hub_doorway_rect`.
pub fn doorway_rect(core_rect: Rect, room: Rect) -> Rect {
    if is_hub_room(room) {
        return hub_doorway_rect(core_rect);
    }
    if core_rect.cy() < 300.0 {
        Rect::new(
            core_rect.cx() - room.x - DOOR_W / 2.0,
            BACK_Y - DOOR_H,
            DOOR_W,
            DOOR_H + 8.0,
        )
    } else {
        Rect::new(
            core_rect.cx() - room.x - GATE_W / 2.0,
            FRONT_Y + 24.0 - GATE_H,
            GATE_W,
            GATE_H + 8.0,
        )
    }
}

/// The mechanism's stage ground point in a chamber/FOE room.
pub fn mechanism_ground(room: Rect) -> (f32, f32) {
    let desk = game::geom::desk();
    (desk.cx() - room.x, BACK_Y + 34.0)
}

/// The inscription stone's stage ground point and size.
pub fn inscription_ground(room: Rect) -> (f32, f32) {
    let stone = game::geom::stone();
    (stone.cx() - room.x, BACK_Y + 48.0)
}

pub const INSCRIPTION_W: f32 = 118.0;
pub const INSCRIPTION_H: f32 = 186.0;

// ----------------------------------------------------------------
// Camera: a tick-pure rig. The rendered transform maps the
// focus to the room centre at `scale`, applied about the room
// centre by the UI transform machinery.
// ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Room-local point framed at the room's centre.
    pub focus: (f32, f32),
    pub scale: f32,
}

impl Camera {
    pub const FULL: Self = Self {
        focus: (380.0, 294.0),
        scale: 1.0,
    };

    /// The whole room framed at scale 1 — `FULL` for the
    /// core's room, the hub's centre for the hub's (R3-S6).
    pub fn full(room: Rect) -> Self {
        Self {
            focus: (room.w / 2.0, room.h / 2.0),
            scale: 1.0,
        }
    }
}

/// Ease duration for camera moves, in ticks.
pub const CAMERA_TICKS: u64 = 20;

#[derive(Clone, Copy, Debug)]
pub struct CameraRig {
    pub from: Camera,
    pub to: Camera,
    pub since: u64,
}

impl CameraRig {
    pub const REST: Self = Self {
        from: Camera::FULL,
        to: Camera::FULL,
        since: 0,
    };

    pub fn at(&self, tick: u64, reduced_motion: bool) -> Camera {
        if reduced_motion {
            // The target itself: `desired_camera` already
            // frames the whole room under reduced motion, and
            // the hub's room is not the core's (R3-S6).
            return self.to;
        }
        let elapsed = tick.saturating_sub(self.since) as f32 / CAMERA_TICKS as f32;
        let k = sstep(elapsed);
        Camera {
            focus: (
                lerp(self.from.focus.0, self.to.focus.0, k),
                lerp(self.from.focus.1, self.to.focus.1, k),
            ),
            scale: lerp(self.from.scale, self.to.scale, k),
        }
    }
}

/// The UI translation for the world node under `cam`: the
/// transform applies about the room centre, so the translation
/// is scale * (centre - focus).
pub fn camera_translation(cam: Camera, room: Rect) -> (f32, f32) {
    let centre = (room.w / 2.0, room.h / 2.0);
    (
        cam.scale * (centre.0 - cam.focus.0),
        cam.scale * (centre.1 - cam.focus.1),
    )
}

/// Stage design point -> rendered design point under `cam`.
pub fn camera_apply(cam: Camera, room: Rect, p: (f32, f32)) -> (f32, f32) {
    let centre = (room.x + room.w / 2.0, room.y + room.h / 2.0);
    let (tx, ty) = camera_translation(cam, room);
    (
        centre.0 + cam.scale * (p.0 - centre.0) + tx,
        centre.1 + cam.scale * (p.1 - centre.1) + ty,
    )
}

/// Rendered design point -> stage design point under `cam`.
pub fn camera_unapply(cam: Camera, room: Rect, p: (f32, f32)) -> (f32, f32) {
    let centre = (room.x + room.w / 2.0, room.y + room.h / 2.0);
    let (tx, ty) = camera_translation(cam, room);
    (
        centre.0 + (p.0 - centre.0 - tx) / cam.scale,
        centre.1 + (p.1 - centre.1 - ty) / cam.scale,
    )
}

/// Clamp a camera so the scaled room always covers the room
/// viewport: no void at the edges, ever.
fn clamp_camera(cam: Camera, room: Rect) -> Camera {
    let half = (room.w / 2.0, room.h / 2.0);
    let slack = (
        half.0 * (cam.scale - 1.0) / cam.scale,
        half.1 * (cam.scale - 1.0) / cam.scale,
    );
    Camera {
        focus: (
            cam.focus.0.clamp(half.0 - slack.0, half.0 + slack.0),
            cam.focus.1.clamp(half.1 - slack.1, half.1 + slack.1),
        ),
        scale: cam.scale,
    }
}

/// The camera the current game state asks for. Pure in the
/// game; the shell eases the rig toward it.
pub fn desired_camera(game: &Game, room: Rect) -> Camera {
    if game.expedition.settings.reduced_motion {
        return Camera::full(room);
    }
    let (delver, _) = delver_ground(game.player_px(), room);
    let cam = match game.screen {
        Screen::Hub => {
            if game.overlay == game::Overlay::Reading(game::ReadingKind::FloorIntro) {
                let keeper = keeper_ground(room);
                Camera {
                    focus: (keeper.0 + 30.0, keeper.1 - 120.0),
                    scale: 1.32,
                }
            } else if is_hub_room(room) {
                // R3-S6 (C2): the projected vault is framed
                // whole — its corners, side walls and the well
                // are the volume's evidence, so the rest frame
                // never crops them.
                Camera::full(room)
            } else {
                let stone = stone_ground(room);
                Camera {
                    focus: (
                        (delver.0 + stone.0) / 2.0,
                        (delver.1 + stone.1) / 2.0 - 30.0,
                    ),
                    scale: 1.08,
                }
            }
        }
        Screen::Chamber(_) => {
            let mech = mechanism_ground(room);
            Camera {
                focus: (mech.0 - 60.0, mech.1 - 90.0),
                scale: 1.16,
            }
        }
        Screen::Foe => {
            let mech = mechanism_ground(room);
            Camera {
                focus: (mech.0 * 0.7 + delver.0 * 0.3, mech.1 - 80.0),
                scale: 1.2,
            }
        }
        _ => Camera::FULL,
    };
    clamp_camera(cam, room)
}

// ----------------------------------------------------------------
// The hit map: the stage is a projection of the core room, and
// pointer input inverts it. Doorways, the stone, the mechanism
// map to their core points; the floor inverts the lane mapping.
// ----------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct StageHit {
    pub el: El,
    /// Stage rect, in design coordinates.
    pub stage_rect: Rect,
    /// The core design point a click inside maps to.
    pub core: (f32, f32),
}

/// True for the screens R3-S recomposes as stages (Floor 1).
pub fn is_stage_screen(screen: Screen) -> bool {
    matches!(screen, Screen::Hub | Screen::Chamber(_) | Screen::Foe)
}

/// The stage hit map for the current Floor 1 screen.
pub fn hit_map(game: &Game) -> Vec<StageHit> {
    let room = stage_room(game.screen);
    let mut hits = Vec::new();
    let mut door_hit = |el: El, core_rect: Rect| {
        let stage = doorway_rect(core_rect, room);
        hits.push(StageHit {
            el,
            stage_rect: Rect::new(stage.x + room.x, stage.y + room.y, stage.w, stage.h),
            core: (core_rect.cx(), core_rect.cy()),
        });
    };
    match game.screen {
        Screen::Hub => {
            for i in 0..5 {
                door_hit(El::DoorChamber(i as u8), game::geom::door_chamber(i));
            }
            door_hit(El::DoorFoe, game::geom::door_foe());
            door_hit(El::DoorStairs, game::geom::door_stairs());
            door_hit(El::DoorFloor2, game::geom::door_floor2());
            door_hit(El::DoorFloor4, game::geom::door_floor4());
            let stone = game::geom::camp_stone();
            let (sx, sy) = stone_ground(room);
            let k = depth_scale(room, sy);
            hits.push(StageHit {
                el: El::CampStone,
                stage_rect: Rect::new(
                    sx - 52.0 * k + room.x,
                    sy - 64.0 * k + room.y,
                    104.0 * k,
                    72.0 * k,
                ),
                core: (stone.cx(), stone.cy()),
            });
        }
        Screen::Chamber(_) | Screen::Foe => {
            let desk = game::geom::desk();
            let (mx, my) = mechanism_ground(room);
            hits.push(StageHit {
                el: El::Desk,
                stage_rect: Rect::new(mx - 190.0 + room.x, my - 300.0 + room.y, 380.0, 308.0),
                core: (desk.cx(), desk.cy()),
            });
            let stone = game::geom::stone();
            let (sx, sy) = inscription_ground(room);
            hits.push(StageHit {
                el: El::Stone,
                stage_rect: Rect::new(
                    sx - INSCRIPTION_W / 2.0 + room.x,
                    sy - INSCRIPTION_H + room.y,
                    INSCRIPTION_W,
                    INSCRIPTION_H,
                ),
                core: (stone.cx(), stone.cy()),
            });
            if let Screen::Chamber(0) = game.screen {
                if game.expedition.battle_standing(1, 0) {
                    battle_station_hits(game, &mut hits);
                } else {
                    case_station_hits(game, &mut hits);
                }
            }
        }
        _ => {}
    }
    hits
}

/// The pilot case's station hits (chamber battle programme):
/// the stations are DRAWN at their design rects (shell UI,
/// not stage world), while pointer input arrives
/// camera-unprojected — so each station's hit rect is its
/// design rect carried through the chamber camera's inverse,
/// meaning its design centre. (The mechanism's hit is
/// authored in stage space because the mechanism is DRAWN in
/// stage space; the law is the same: the hit region tracks
/// the drawn region under the input transform.) Pushed after
/// the mechanism's broad hit, so a station wins where the
/// two overlap — the seal stands before the desk's housing.
/// Without these, a mouse click on a station falls through
/// to the floor mapping and merely walks the delver.
fn case_station_hits(game: &Game, hits: &mut Vec<StageHit>) {
    let room = stage_room(game.screen);
    let cam = desired_camera(game, room);
    let mut station = |el: El, rect: Rect| {
        let near = camera_unapply(cam, room, (rect.x, rect.y));
        let far = camera_unapply(cam, room, (rect.x + rect.w, rect.y + rect.h));
        hits.push(StageHit {
            el,
            stage_rect: Rect::new(near.0, near.1, far.0 - near.0, far.1 - near.1),
            core: (rect.cx(), rect.cy()),
        });
    };
    station(El::ResetChamber, game::geom::case_reset());
    station(El::PanelTab(0), game::geom::case_tab(0));
    station(El::PanelTab(1), game::geom::case_tab(1));
    if game.c1_view() == 0 {
        for item in 0..crate::content::PACK_ITEMS.len() {
            for porter in 0..crate::content::PORTERS.len() {
                station(
                    El::HolderToggle(item as u8, porter as u8),
                    game::geom::case_holder_btn(item, porter),
                );
            }
        }
    } else {
        for choice in 0..crate::content::TOLL_CANDIDATES.len() {
            station(
                El::TollChoice(choice as u8),
                game::geom::case_toll_btn(choice),
            );
        }
    }
    station(El::Seal, game::geom::case_seal());
    if game.seal_armed() {
        station(El::SealConfirm, game::geom::case_seal_confirm());
        station(El::SealCancel, game::geom::case_seal_cancel());
    }
}

/// The battle's station hits (chamber battle programme
/// v2): while Floor 1 Chamber 1's encounter stands, the
/// room's hits are the fight's — the monster and party
/// cards and the action rows, registered by the pilot
/// stations' own law (design rect through the chamber
/// camera's inverse, core = design centre), pushed after
/// the mechanism's broad hit so a card wins where they
/// overlap. Once the room clears, `case_station_hits`
/// stands in their place (see `hit_map`).
fn battle_station_hits(game: &Game, hits: &mut Vec<StageHit>) {
    let room = stage_room(game.screen);
    let cam = desired_camera(game, room);
    let mut station = |el: El, rect: Rect| {
        let near = camera_unapply(cam, room, (rect.x, rect.y));
        let far = camera_unapply(cam, room, (rect.x + rect.w, rect.y + rect.h));
        hits.push(StageHit {
            el,
            stage_rect: Rect::new(near.0, near.1, far.0 - near.0, far.1 - near.1),
            core: (rect.cx(), rect.cy()),
        });
    };
    station(El::BattleWithdraw, game::geom::case_reset());
    let (Some(encounter), Some(def)) = (
        game.expedition.battle_state(1, 0),
        crate::content::chamber_encounter(1, 0),
    ) else {
        return;
    };
    for index in 0..def.monsters.len() {
        if encounter.monsters[index] > 0 {
            station(
                El::BattleTarget(index as u8),
                game::geom::battle_monster(index),
            );
        }
    }
    for actor in 0..crate::state::PARTY_SIZE {
        station(El::BattleAlly(actor as u8), game::geom::battle_party(actor));
        for kind in 0..4u8 {
            station(
                El::BattleAction(actor as u8, kind),
                game::geom::battle_action(actor, kind as usize),
            );
        }
    }
}

/// Translate a rendered pointer position on a stage screen
/// back to the core design point it means. Returns None when
/// the point is outside the room (callers pass it through).
/// `room` is the screen's stage room (`stage_room`).
pub fn stage_to_core(
    hits: &[StageHit],
    cam: Camera,
    room: Rect,
    point: (f32, f32),
) -> Option<(f32, f32)> {
    if !room.contains(point.0, point.1) {
        return None;
    }
    let stage = camera_unapply(cam, room, point);
    // Later hits are drawn later (the camp stone stands in
    // front of the back wall's doorways), so the topmost
    // entry wins where stage rects overlap.
    for hit in hits.iter().rev() {
        if hit.stage_rect.contains(stage.0, stage.1) {
            return Some(hit.core);
        }
    }
    // Floor: invert the delver's lane mapping.
    let local_x = stage.0 - room.x;
    let local_y = stage.1 - room.y;
    if is_hub_room(room) {
        // The hub inverts its projection on the clamped lane.
        let fr = ((local_y - BACK_Y) / (FRONT_Y - BACK_Y)).clamp(0.0, 1.0);
        let core_x = unproject_x(room, local_x, lerp(BACK_Y, FRONT_Y, fr));
        let cell_x = ((core_x - game::GRID_X) / game::CELL)
            .floor()
            .clamp(0.0, (game::ROOM_COLS - 1) as f32);
        return Some((
            game::GRID_X + (cell_x + 0.5) * game::CELL,
            game::GRID_Y + fr * (game::ROOM_ROWS as f32 * game::CELL) + 20.0,
        ));
    }
    let cell_x = (local_x / room.w * game::ROOM_COLS as f32)
        .floor()
        .clamp(0.0, (game::ROOM_COLS - 1) as f32);
    let fr = ((local_y - BACK_Y) / (FRONT_Y - BACK_Y)).clamp(0.0, 1.0);
    Some((
        game::GRID_X + (cell_x + 0.5) * game::CELL,
        game::GRID_Y + fr * (game::ROOM_ROWS as f32 * game::CELL) + 20.0,
    ))
}

// ----------------------------------------------------------------
// Bevy components the shell's stage systems drive.
// ----------------------------------------------------------------

/// Marks the stage world node (the clipped room container).
#[derive(Component)]
pub struct WorldNode;

/// Marks a figure root; `ground` is its room-local ground
/// point, set at build and re-asserted by the stage system.
#[derive(Component, Clone, Copy)]
pub struct FigureRoot {
    pub kind: FigureKind,
    pub slot: FigureSlot,
    pub ground: (f32, f32),
}

/// Marks one part box of a figure.
#[derive(Component, Clone, Copy)]
pub struct PartNode {
    pub slot: FigureSlot,
    pub index: usize,
    pub base: bevy::color::Color,
}

/// Marks a figure root performed from a sprite sheet (scene
/// R3-S2): the sheet system, not the part system, drives it.
#[derive(Component, Clone, Copy)]
pub struct SheetFigure;

/// Which sheet layer a node carries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SheetRole {
    /// One in-figure band of the figure's sheet cell (scene
    /// R3-S3): its index into the kind's band table.
    Band(usize),
    /// The delver's lantern overlay cell.
    Lantern,
}

/// Marks one sheet layer node of a sheet figure.
#[derive(Component, Clone, Copy)]
pub struct SheetNode {
    pub slot: FigureSlot,
    pub role: SheetRole,
}

/// Marks the stage's vista (far wall) image: the camera
/// system drifts it at a fraction of the camera's own travel
/// so the room has depth against the wall (scene R3-S2).
#[derive(Component, Clone, Copy)]
pub struct VistaNode;

// ----------------------------------------------------------------
// Tests. Half validation, half adversarial: a frozen job, a
// sliding gait, a leaking loop seam or a hit map that drops a
// door must each fail here, not at the Owner's eye.
// ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn affine_pivot_is_fixed_under_rotation() {
        let pivot = (13.0, -87.0);
        let aff = Affine::about_pivot(pivot, 1.0, 1.0, 37.0, 0.0, 0.0);
        let (x, y) = aff.apply(pivot.0, pivot.1);
        assert!(close(x, pivot.0, 1e-4) && close(y, pivot.1, 1e-4));
    }

    #[test]
    fn affine_compose_applies_inner_first() {
        let outer = Affine::about_pivot((0.0, 0.0), 1.0, 1.0, 0.0, 10.0, 0.0);
        let inner = Affine::about_pivot((0.0, 0.0), 2.0, 2.0, 0.0, 0.0, 0.0);
        let both = outer.compose(inner);
        let (x, y) = both.apply(3.0, 4.0);
        assert!(close(x, 16.0, 1e-4) && close(y, 8.0, 1e-4));
    }

    #[test]
    fn spring_tables_wrap_with_a_small_seam() {
        // The seam proxy |last - first| also captures one tick
        // of genuine motion, so the fast cloak spring gets a
        // bound in degrees of swing, the slow springs a tight
        // one.
        assert!(hair_spring().seam_residual() < 0.05);
        assert!(housing_spring().seam_residual() < 0.05);
        assert!(cloak_spring().seam_residual() < 2.5);
    }

    #[test]
    fn spring_table_is_deterministic() {
        let drive = |t: f32| (t * TAU).sin() * 5.0;
        let a = SpringTable::new(80.0, 7.0, 40, &drive);
        let b = SpringTable::new(80.0, 7.0, 40, &drive);
        for tick in 0..40 {
            assert_eq!(a.at_tick(tick), b.at_tick(tick));
        }
    }

    #[test]
    fn blink_windows_are_bounded_and_brief() {
        let mut closed = 0u32;
        for tick in 0..10_000 {
            let amt = blink_amount(tick, 3);
            assert!((0.0..=1.0).contains(&amt));
            if amt > 0.0 {
                closed += 1;
            }
        }
        assert!(closed < 1_000, "eyes closed {closed}/10000 ticks");
        assert!(closed > 100, "no blinks at all in 10000 ticks");
    }

    #[test]
    fn keeper_job_closes_its_loop() {
        let a = evaluate_keeper_hub(&Perform::idle(0));
        let b = evaluate_keeper_hub(&Perform::idle(JOB_TICKS));
        for (i, (pa, pb)) in a.parts.iter().zip(b.parts.iter()).enumerate() {
            assert!(
                close(pa.anchor.0, pb.anchor.0, 1e-3) && close(pa.anchor.1, pb.anchor.1, 1e-3),
                "part {i} anchor drifts across the loop"
            );
            assert!(close(pa.rot_deg, pb.rot_deg, 1e-3), "part {i} rot drifts");
            // Eye opacities ride the blink schedule, which is
            // deliberately not job-periodic; anchors carry the
            // loop closure for those parts.
            if !(10..=15).contains(&i) {
                assert!(
                    close(pa.opacity, pb.opacity, 1e-3),
                    "part {i} opacity drifts across the loop"
                );
            }
        }
    }

    #[test]
    fn keeper_job_posture_visibly_changes_per_beat() {
        // The Séraphine standard as a floor: attend, look and
        // demonstrate must be three different performances.
        let attend = evaluate_keeper_hub(&Perform::idle(35));
        let look = evaluate_keeper_hub(&Perform::idle(112));
        let demo = evaluate_keeper_hub(&Perform::idle(185));
        for (name, x, y) in [
            ("attend/look", &attend, &look),
            ("look/demo", &look, &demo),
            ("attend/demo", &attend, &demo),
        ] {
            let mut moved = 0;
            for (pa, pb) in x.parts.iter().zip(y.parts.iter()) {
                if (pa.anchor.0 - pb.anchor.0).abs() > 0.5
                    || (pa.anchor.1 - pb.anchor.1).abs() > 0.5
                    || (pa.rot_deg - pb.rot_deg).abs() > 0.5
                    || (pa.opacity - pb.opacity).abs() > 0.1
                {
                    moved += 1;
                }
            }
            assert!(moved >= 6, "{name}: only {moved} parts changed");
        }
    }

    #[test]
    fn keeper_demonstration_overshoots_its_mark() {
        // The raised arm turns negative (up and out on her
        // east side): the overshoot is the minimum passing
        // beyond the held angle.
        let hold = evaluate_keeper_hub(&Perform::idle(190)).parts[keeper_part::ARM_R].rot_deg;
        let mut peak = f32::MAX;
        for t in 146..=168 {
            let rot = evaluate_keeper_hub(&Perform::idle(t)).parts[keeper_part::ARM_R].rot_deg;
            peak = peak.min(rot);
        }
        assert!(
            peak < hold - 2.0,
            "gesture peak {peak} does not overshoot hold {hold}"
        );
    }

    #[test]
    fn keeper_chamber_job_differs_from_hub_job() {
        let hub = evaluate_keeper_hub(&Perform::idle(100));
        let chamber = evaluate_keeper_chamber(&Perform::idle(100));
        let mut moved = 0;
        for (pa, pb) in hub.parts.iter().zip(chamber.parts.iter()) {
            if (pa.rot_deg - pb.rot_deg).abs() > 0.5 || (pa.opacity - pb.opacity).abs() > 0.1 {
                moved += 1;
            }
        }
        assert!(moved >= 4, "chamber job reads as the hub job ({moved})");
    }

    fn walking(tick: u64, gait: u32) -> Perform {
        Perform {
            tick,
            gait_permille: gait,
            moving: true,
            since_move_start: Some(30),
            since_move_stop: None,
            facing: Facing::Right,
            beat: None,
            diagnosed: false,
            turn: None,
            ack: None,
        }
    }

    #[test]
    fn delver_gait_conserves_volume() {
        for gait in (0..1000).step_by(37) {
            let pose = evaluate_delver(&walking(500, gait));
            let volume = pose.root_sx * pose.root_sy;
            assert!(
                (volume - 1.0).abs() < 0.03,
                "gait {gait}: volume {volume} not conserved"
            );
        }
    }

    #[test]
    fn delver_gait_is_not_a_slide() {
        // Legs scissor and the body bobs across the cycle: a
        // translating-sprite gait fails here.
        let a = evaluate_delver(&walking(500, 0));
        let b = evaluate_delver(&walking(500, 250));
        let leg_a = a.parts[delver_part::LEG_L].rot_deg;
        let leg_b = b.parts[delver_part::LEG_L].rot_deg;
        assert!(
            (leg_a - leg_b).abs() > 20.0,
            "legs barely move across the cycle: {leg_a} vs {leg_b}"
        );
        assert!((a.root_dy - b.root_dy).abs() > 1.0, "no bob in the gait");
    }

    #[test]
    fn delver_anticipates_then_settles() {
        let start = Perform {
            since_move_start: Some(0),
            ..walking(500, 0)
        };
        let crouch = evaluate_delver(&start);
        assert!(crouch.root_sy < 0.97, "no anticipation crouch");
        let stop = Perform {
            moving: false,
            since_move_start: None,
            since_move_stop: Some(0),
            ..walking(500, 0)
        };
        let settle = evaluate_delver(&stop);
        assert!(settle.root_dy > 2.0, "no settle dip on arrival");
        let later = Perform {
            since_move_stop: Some(40),
            ..stop
        };
        let rest = evaluate_delver(&later);
        assert!(rest.root_dy.abs() < 0.6, "settle never comes to rest");
    }

    #[test]
    fn delver_mirrors_for_left() {
        let right = evaluate_delver(&walking(500, 250));
        let left = evaluate_delver(&Perform {
            facing: Facing::Left,
            ..walking(500, 250)
        });
        for (pr, pl) in right.parts.iter().zip(left.parts.iter()) {
            assert!(close(pr.anchor.0, -pl.anchor.0, 1e-4));
            assert!(close(pr.rot_deg, -pl.rot_deg, 1e-4));
        }
    }

    #[test]
    fn delver_back_turn_hides_the_face() {
        let up = evaluate_delver(&Perform {
            facing: Facing::Up,
            ..Perform::idle(500)
        });
        assert_eq!(up.parts[delver_part::EYE_L].opacity, 0.0);
        assert_eq!(up.parts[delver_part::HAIR_BACK].opacity, 1.0);
        assert_eq!(up.parts[delver_part::HAIR].opacity, 0.0);
    }

    #[test]
    fn hoard_lamp_blinks_on_a_readable_cadence() {
        let mut lit = 0;
        for tick in 0..50 {
            if lamp_amount(tick, 50, 9) > 0.9 {
                lit += 1;
            }
        }
        assert_eq!(lit, 9, "standing lamp should be fully lit 9/50 ticks");
        // And in the pose: lit and dark frames both occur.
        let mut saw_lit = false;
        let mut saw_dark = false;
        for tick in 0..50 {
            let o = evaluate_hoard(HoardState::Standing, tick).parts[hoard_part::LAMP].opacity;
            if o > 0.9 {
                saw_lit = true;
            }
            if o < 0.2 {
                saw_dark = true;
            }
        }
        assert!(saw_lit && saw_dark, "lamp never clearly on or off");
    }

    #[test]
    fn hoard_breathes_and_fallen_is_still() {
        let mut core_min = f32::MAX;
        let mut core_max = f32::MIN;
        for tick in 0..BREATH_TICKS {
            let sy = evaluate_hoard(HoardState::Standing, tick).parts[hoard_part::CORE].sy;
            core_min = core_min.min(sy);
            core_max = core_max.max(sy);
        }
        assert!(core_max - core_min > 0.03, "the Hoard does not breathe");
        let fallen = evaluate_hoard(HoardState::Fallen, 33);
        assert!(close(fallen.parts[hoard_part::HOUSING].sy, 0.45, 1e-6));
        assert!(close(fallen.parts[hoard_part::LAMP].opacity, 0.08, 1e-6));
        let fallen2 = evaluate_hoard(HoardState::Fallen, 34);
        assert_eq!(fallen, fallen2, "Fallen must be perfectly still");
    }

    #[test]
    fn camera_focus_maps_to_the_room_centre() {
        let room = game::rects::ROOM;
        let cam = Camera {
            focus: (300.0, 260.0),
            scale: 1.25,
        };
        let focus_design = (room.x + 300.0, room.y + 260.0);
        let rendered = camera_apply(cam, room, focus_design);
        let centre = (room.x + room.w / 2.0, room.y + room.h / 2.0);
        assert!(
            close(rendered.0, centre.0, 1e-3) && close(rendered.1, centre.1, 1e-3),
            "focus renders at {rendered:?}, centre is {centre:?}"
        );
    }

    #[test]
    fn camera_round_trips() {
        let room = game::rects::ROOM;
        let cam = Camera {
            focus: (330.0, 280.0),
            scale: 1.18,
        };
        for p in [(100.0, 200.0), (700.0, 600.0), (396.0, 370.0)] {
            let back = camera_unapply(cam, room, camera_apply(cam, room, p));
            assert!(close(back.0, p.0, 1e-3) && close(back.1, p.1, 1e-3));
        }
    }

    #[test]
    fn desired_camera_never_shows_the_void() {
        let room = game::rects::ROOM;
        let mut game = Game::new();
        game.screen = Screen::Hub;
        let cam = desired_camera(&game, room);
        // Every room corner, rendered, must stay inside the
        // room viewport the world node clips to... the world
        // itself scales, so the check is that the focus clamp
        // held: focus within the slack bounds.
        let half = (room.w / 2.0, room.h / 2.0);
        let slack = (
            half.0 * (cam.scale - 1.0) / cam.scale,
            half.1 * (cam.scale - 1.0) / cam.scale,
        );
        assert!((cam.focus.0 - half.0).abs() <= slack.0 + 1e-3);
        assert!((cam.focus.1 - half.1).abs() <= slack.1 + 1e-3);
    }

    #[test]
    fn hit_map_covers_every_hub_door_and_round_trips() {
        let room = stage_room(Screen::Hub);
        let mut game = Game::new();
        game.screen = Screen::Hub;
        let hits = hit_map(&game);
        for el in [
            El::DoorChamber(0),
            El::DoorChamber(4),
            El::DoorFoe,
            El::DoorStairs,
            El::DoorFloor2,
            El::DoorFloor4,
            El::CampStone,
        ] {
            assert!(hits.iter().any(|h| h.el == el), "hit map is missing {el:?}");
        }
        let cam = desired_camera(&game, room);
        for hit in &hits {
            let centre = (
                hit.stage_rect.x + hit.stage_rect.w / 2.0,
                hit.stage_rect.y + hit.stage_rect.h / 2.0,
            );
            let rendered = camera_apply(cam, room, centre);
            let back = stage_to_core(&hits, cam, room, rendered)
                .expect("a rendered doorway centre must map back");
            assert!(
                close(back.0, hit.core.0, 1.0) && close(back.1, hit.core.1, 1.0),
                "{:?}: round trip gave {back:?}, want {:?}",
                hit.el,
                hit.core
            );
        }
    }

    /// Validation (chamber battle programme): every pilot
    /// station is on the chamber's hit map, and a click at
    /// the centre of the station as DRAWN (its design rect —
    /// the shell draws the stations in design space) maps
    /// back through the chamber camera to a core point the
    /// layout hit-tests as that station: a mouse player can
    /// reach every control the room shows.
    #[test]
    fn chamber_controls_round_trip_through_the_camera() {
        let room = stage_room(Screen::Chamber(0));
        let mut game = Game::new();
        game.screen = Screen::Chamber(0);
        // While the encounter stands (chamber battle
        // programme v2), the hit map carries the fight:
        // withdraw, the monsters, the party, and every
        // character's actions — each round-tripping through
        // the camera to its drawn element.
        let hits = hit_map(&game);
        let cam = desired_camera(&game, room);
        let layout = game::layout(&game);
        for el in [
            El::BattleWithdraw,
            El::BattleTarget(0),
            El::BattleTarget(1),
            El::BattleAlly(0),
            El::BattleAlly(1),
            El::BattleAction(0, 0),
            El::BattleAction(0, 2),
            El::BattleAction(1, 1),
            El::BattleAction(1, 3),
        ] {
            assert!(hits.iter().any(|h| h.el == el), "hit map is missing {el:?}");
            let drawn = layout
                .iter()
                .find(|(e, _)| *e == el)
                .unwrap_or_else(|| panic!("layout is missing {el:?}"))
                .1;
            let back = stage_to_core(&hits, cam, room, (drawn.cx(), drawn.cy()))
                .expect("a click on a drawn control must map back");
            assert_eq!(
                game::hit_test(&game, back.0, back.1),
                Some(el),
                "{el:?}: the mapped-back point hit-tests as another element"
            );
        }
        // The proof stations are barred while the room is
        // held: no station hit is registered at all.
        assert!(hits.iter().all(|h| h.el != El::HolderToggle(0, 0)));
        assert!(hits.iter().all(|h| h.el != El::Seal));
        // Victory returns the stations, and they round-trip
        // as the pilot established.
        if let Some(encounter) = game.expedition.battles.battle_mut(1, 0) {
            encounter.won = true;
            encounter.monsters = [0, 0, 0];
        }
        let hits = hit_map(&game);
        let layout = game::layout(&game);
        for el in [
            El::ResetChamber,
            El::PanelTab(0),
            El::PanelTab(1),
            El::HolderToggle(0, 1),
            El::HolderToggle(7, 2),
            El::Seal,
        ] {
            assert!(hits.iter().any(|h| h.el == el), "hit map is missing {el:?}");
            let drawn = layout
                .iter()
                .find(|(e, _)| *e == el)
                .unwrap_or_else(|| panic!("layout is missing {el:?}"))
                .1;
            let back = stage_to_core(&hits, cam, room, (drawn.cx(), drawn.cy()))
                .expect("a click on a drawn station must map back");
            assert_eq!(
                game::hit_test(&game, back.0, back.1),
                Some(el),
                "{el:?}: the mapped-back point hit-tests as another element"
            );
        }
        // The toll view swaps the rows for the candidates.
        game.activate(El::PanelTab(1));
        let hits = hit_map(&game);
        assert!(hits.iter().any(|h| h.el == El::TollChoice(1)));
        assert!(hits.iter().all(|h| h.el != El::HolderToggle(0, 0)));
    }

    #[test]
    fn evaluators_are_deterministic() {
        let input = walking(777, 333);
        assert_eq!(evaluate_delver(&input), evaluate_delver(&input));
        let idle = Perform::idle(1234);
        assert_eq!(evaluate_keeper_hub(&idle), evaluate_keeper_hub(&idle));
        assert_eq!(
            evaluate_hoard(HoardState::Exposed, 42),
            evaluate_hoard(HoardState::Exposed, 42)
        );
    }

    // ------------------------------------------------------------
    // Sheet figures (R3-S2). The same standard as the part
    // tests: a frozen job, a sliding gait or a lantern that
    // does not swing must fail here, not at the Owner's eye.
    // ------------------------------------------------------------

    #[test]
    fn glide_is_linear_and_arrives() {
        let g = Glide {
            from: (100.0, 200.0),
            to: (162.0, 200.0),
            start: 50,
            dur: STEP_TICKS,
            active: true,
        };
        assert!(close(g.at(50).0, 100.0, 1e-4));
        assert!(close(g.at(50 + STEP_TICKS).0, 162.0, 1e-4));
        // Linear: 6 of 13 ticks along the 62-unit segment.
        assert!(close(g.at(56).0, 100.0 + 62.0 * 6.0 / 13.0, 0.01));
        assert!(!g.done(50 + STEP_TICKS - 1));
        assert!(g.done(50 + STEP_TICKS));
        // A rested glide reports its target, never its origin.
        assert_eq!(Glide::REST.at(999), (0.0, 0.0));
    }

    #[test]
    fn sheet_walk_cycles_all_four_frames_per_tile() {
        let cols: Vec<usize> = [0u32, 250, 500, 750]
            .iter()
            .map(|&gait| {
                evaluate_delver_sheet(&Perform {
                    gait_permille: gait,
                    facing: Facing::Down,
                    ..walking(500, gait)
                })
                .cell
            })
            .collect();
        assert_eq!(cols, vec![2, 3, 4, 5], "one tile, four frames");
    }

    #[test]
    fn sheet_bob_crests_on_the_pass_frames() {
        let dy = |gait: u32| {
            evaluate_delver_sheet(&Perform {
                gait_permille: gait,
                ..walking(500, gait)
            })
            .root_dy
        };
        // Pass frames (gait 250/750) ride higher than the
        // stride frames between them (0/500).
        assert!(dy(250) < dy(0) - 2.0, "no crest at the pass: {}", dy(250));
        assert!(dy(750) < dy(500) - 2.0);
    }

    #[test]
    fn sheet_delver_anticipates_and_settles() {
        let start = Perform {
            since_move_start: Some(0),
            ..walking(500, 0)
        };
        let mid = Perform {
            since_move_start: Some(30),
            ..walking(500, 0)
        };
        assert!(
            evaluate_delver_sheet(&start).root_dy > evaluate_delver_sheet(&mid).root_dy + 1.5,
            "no anticipation crouch into the first step"
        );
        let rested = Perform {
            moving: false,
            since_move_start: None,
            since_move_stop: Some(40),
            ..walking(500, 0)
        };
        let stop = Perform {
            since_move_stop: Some(0),
            ..rested
        };
        assert!(
            evaluate_delver_sheet(&stop).root_dy > evaluate_delver_sheet(&rested).root_dy + 2.0,
            "no settle dip on arrival"
        );
        let pose = evaluate_delver_sheet(&rested);
        assert!(pose.root_dy.abs() < 2.6, "settle never comes to rest");
    }

    #[test]
    fn sheet_lantern_swings_and_mirrors() {
        let still = evaluate_delver_sheet(&Perform::idle(500));
        let turned = evaluate_delver_sheet(&Perform {
            turn: Some((3, 1.0)),
            ..Perform::idle(500)
        });
        let l_still = still.lantern.expect("the delver carries a lantern");
        let l_turn = turned.lantern.expect("the delver carries a lantern");
        assert!(
            (l_turn.rot_deg - l_still.rot_deg).abs() > 3.0,
            "the lantern does not answer a turn: {} vs {}",
            l_turn.rot_deg,
            l_still.rot_deg
        );
        let left = evaluate_delver_sheet(&Perform {
            facing: Facing::Left,
            ..Perform::idle(500)
        });
        let l_left = left.lantern.expect("lantern");
        assert!(l_left.flip, "left facing does not mirror the lantern");
        assert!(close(l_left.pivot.0, -l_still.pivot.0, 1e-4));
        // The swing is bounded: no tick of a hard ring may
        // throw it past the clamp.
        for age in 0..28 {
            let p = evaluate_delver_sheet(&Perform {
                turn: Some((age, 1.0)),
                ..Perform::idle(500)
            });
            assert!(p.lantern.expect("lantern").rot_deg.abs() <= 15.0);
        }
    }

    #[test]
    fn sheet_keeper_job_visibly_changes_per_beat() {
        // The Séraphine standard on the sheet: attend, look
        // and demonstrate are three different performances.
        let attend = evaluate_keeper_sheet_hub(&Perform::idle(35));
        let look = evaluate_keeper_sheet_hub(&Perform::idle(112));
        let demo = evaluate_keeper_sheet_hub(&Perform::idle(185));
        for (name, x, y) in [
            ("attend/look", &attend, &look),
            ("look/demo", &look, &demo),
            ("attend/demo", &attend, &demo),
        ] {
            let moved = (x.root_dy - y.root_dy).abs()
                + (x.root_rot_deg - y.root_rot_deg).abs()
                + (x.root_dx - y.root_dx).abs();
            assert!(moved > 4.0, "{name}: posture barely changes ({moved})");
        }
        // Attend is the settled frame; the look stands.
        assert_eq!(attend.cell, 1);
        assert_eq!(look.cell, 0);
        // The demonstration rises PAST its hold and settles.
        let hold = evaluate_keeper_sheet_hub(&Perform::idle(190)).root_dy;
        let mut peak = f32::MAX;
        for t in 146..=168 {
            peak = peak.min(evaluate_keeper_sheet_hub(&Perform::idle(t)).root_dy);
        }
        assert!(
            peak < hold - 1.5,
            "rise {peak} does not overshoot hold {hold}"
        );
    }

    #[test]
    fn sheet_keeper_job_closes_its_loop() {
        let a = evaluate_keeper_sheet_hub(&Perform::idle(0));
        let b = evaluate_keeper_sheet_hub(&Perform::idle(JOB_TICKS));
        assert!(close(a.root_dx, b.root_dx, 1e-3));
        assert!(close(a.root_dy, b.root_dy, 0.6), "breath phase may differ");
        assert!(close(a.root_rot_deg, b.root_rot_deg, 1e-3));
        assert_eq!(a.cell, b.cell);
    }

    #[test]
    fn sheet_keeper_chamber_differs_and_diagnosed_rises_higher() {
        let hub = evaluate_keeper_sheet_hub(&Perform::idle(100));
        let chamber = evaluate_keeper_sheet_chamber(&Perform::idle(100));
        let moved = (hub.root_dy - chamber.root_dy).abs()
            + (hub.root_rot_deg - chamber.root_rot_deg).abs()
            + (hub.root_dx - chamber.root_dx).abs();
        assert!(moved > 2.0, "chamber job reads as the hub job ({moved})");
        let plain = evaluate_keeper_sheet_chamber(&Perform::idle(150));
        let diagnosed = evaluate_keeper_sheet_chamber(&Perform {
            diagnosed: true,
            ..Perform::idle(150)
        });
        assert!(
            diagnosed.root_dy < plain.root_dy - 0.8,
            "Diagnosed does not raise the demonstration"
        );
    }

    // ------------------------------------------------------------
    // Scene R3-S3: the in-figure bands. A band channel that
    // freezes, a sway with no lag gradient, legs that move
    // together instead of in opposition, or a head glued to
    // the body must each fail here, not at the Owner's eye.
    // ------------------------------------------------------------

    #[test]
    fn band_tables_tile_the_cells() {
        // Validation: the full-width bands stack from y0 to
        // the hem without a gap, and the leg halves cover the
        // rest of the cell between them.
        for kind in [FigureKind::Delver, FigureKind::Keeper] {
            let defs = band_defs(kind);
            let mut y = 0;
            for def in defs.iter().filter(|d| d.x0 == 0 && d.x1 == 48) {
                assert_eq!(def.y0, y, "{kind:?}: band gap above {:?}", def.band);
                y = def.y1;
            }
            if kind == FigureKind::Keeper {
                assert_eq!(y, 64, "the keeper's robe reaches the ground");
            } else {
                assert_eq!(y, 49, "the delver's full-width bands end at the hem");
                let legs: Vec<_> = defs.iter().filter(|d| d.y0 == 49).collect();
                assert_eq!(legs.len(), 2);
                assert_eq!(legs[0].x0, 0);
                assert_eq!(legs[0].x1, 24);
                assert_eq!(legs[1].x0, 24);
                assert_eq!(legs[1].x1, 48);
                assert!(legs.iter().all(|d| d.y1 == 64));
            }
        }
    }

    #[test]
    fn band_rects_overlap_one_row_where_a_band_sits_below() {
        // The seam cure: a band with another band directly
        // below reaches exactly one row into it; a band with
        // nothing below (the keeper's hem, the delver's leg
        // halves) keeps its own rect; no rect escapes the
        // cell.
        for kind in [FigureKind::Delver, FigureKind::Keeper] {
            let defs = band_defs(kind);
            for (ix, def) in defs.iter().enumerate() {
                let (x0, x1, y0, y1) = band_rect(kind, ix);
                assert_eq!((x0, x1, y0), (def.x0, def.x1, def.y0));
                let has_below = defs.iter().any(|o| o.y0 == def.y1);
                if has_below {
                    assert_eq!(y1, def.y1 + 1, "{kind:?}: band {ix} has no overlap row");
                } else {
                    assert_eq!(y1, def.y1, "{kind:?}: band {ix} grew with nothing below");
                }
                assert!(y1 <= 64, "{kind:?}: rect escapes the cell");
            }
        }
    }

    #[test]
    fn band_indices_are_distinct_and_bounded() {
        // Adversarial: two bands of two cells sharing an
        // atlas index would smear one slice across another.
        for kind in [FigureKind::Delver, FigureKind::Keeper] {
            let cells = if kind == FigureKind::Keeper { 2 } else { 24 };
            let mut seen = std::collections::HashSet::new();
            for cell in 0..cells {
                for ix in 0..band_defs(kind).len() {
                    let index = band_index(kind, cell, ix);
                    assert!(index >= cells, "band index {index} eats a cell index");
                    assert!(seen.insert(index), "band index {index} twice");
                }
            }
            assert_eq!(seen.len(), cells * band_defs(kind).len());
        }
    }

    #[test]
    fn cloak_sway_grows_and_lags_down_the_figure() {
        // The hem's sway peaks AFTER the torso's (lag) and at
        // least as large (growth): sample the full cycle and
        // compare the positive-mass centroids of each slice.
        // Tick 10 puts the rest-sway phase at ~0.3 rad, so
        // the walk component carries the comparison.
        let centroid = |pick: &dyn Fn(&BandPose) -> f32| {
            let (mut num, mut den) = (0.0f32, 0.0f32);
            for gait in 0..1000u32 {
                let pose = evaluate_delver_sheet(&walking(10, gait));
                let v = pick(&pose.bands).max(0.0);
                num += gait as f32 * v;
                den += v;
            }
            num / den.max(1e-6)
        };
        let torso_c = centroid(&|b: &BandPose| b.torso_dx);
        let hem_c = centroid(&|b: &BandPose| b.hem2_dx);
        assert!(
            hem_c > torso_c + 40.0,
            "hem sway does not lag the torso: centroids {torso_c} vs {hem_c}"
        );
        let mut hem_max = 0.0f32;
        let mut torso_max = 0.0f32;
        for gait in 0..1000u32 {
            let pose = evaluate_delver_sheet(&walking(10, gait));
            hem_max = hem_max.max(pose.bands.hem2_dx.abs());
            torso_max = torso_max.max(pose.bands.torso_dx.abs());
        }
        assert!(hem_max >= 2.0, "hem sway never reaches 2 px: {hem_max}");
        assert!(
            hem_max > torso_max,
            "sway does not grow downward: hem {hem_max} vs torso {torso_max}"
        );
    }

    #[test]
    fn legs_alternate_in_opposition_locked_to_the_stride() {
        for gait in (0..1000u32).step_by(10) {
            let pose = evaluate_delver_sheet(&Perform {
                facing: Facing::Down,
                ..walking(500, gait)
            });
            assert_eq!(
                pose.bands.leg_l_dy, -pose.bands.leg_r_dy,
                "gait {gait}: legs not in opposition"
            );
        }
        let planted = evaluate_delver_sheet(&Perform {
            facing: Facing::Down,
            ..walking(500, 0)
        });
        assert_eq!(planted.bands.leg_l_dy, 1.0, "no plant at the stride frame");
        assert_eq!(planted.bands.leg_r_dy, -1.0);
        let swapped = evaluate_delver_sheet(&Perform {
            facing: Facing::Down,
            ..walking(500, 500)
        });
        assert_eq!(swapped.bands.leg_l_dy, -1.0, "legs never swap");
        // Profiles scissor toward the facing as the leg plants.
        let right = evaluate_delver_sheet(&walking(500, 0));
        assert_eq!(right.bands.leg_r_dx, 1.0, "right profile never scissors");
        assert_eq!(right.bands.leg_l_dx, -1.0);
        let left = evaluate_delver_sheet(&Perform {
            facing: Facing::Left,
            ..walking(500, 0)
        });
        assert_eq!(left.bands.leg_l_dx, -1.0, "left profile never scissors");
        // At rest the legs are still: no phantom stepping.
        let rest = evaluate_delver_sheet(&Perform::idle(500));
        assert_eq!(rest.bands.leg_l_dy, 0.0);
        assert_eq!(rest.bands.leg_r_dy, 0.0);
        assert_eq!(rest.bands.leg_l_dx, 0.0);
    }

    #[test]
    fn head_counterbobs_and_leads_a_turn() {
        // Counter-bob: at the pass crest the head gives back
        // a pixel against the root's rise; at the stride it
        // sits level.
        let crest = evaluate_delver_sheet(&walking(500, 250));
        assert_eq!(crest.bands.head_dy, 1.0, "head glued to the root's bob");
        let stride = evaluate_delver_sheet(&walking(500, 0));
        assert_eq!(stride.bands.head_dy, 0.0);
        // The lead: inside two ticks of a turn the head is
        // already shifted and yawed toward the new facing,
        // and the answer is over by ~14 ticks.
        let led = evaluate_delver_sheet(&Perform {
            turn: Some((1, 1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(led.bands.head_dx, 1.0, "head does not lead the turn");
        assert!(
            led.bands.head_rot_deg >= 4.0,
            "head yaw too small to read: {}",
            led.bands.head_rot_deg
        );
        let west = evaluate_delver_sheet(&Perform {
            turn: Some((1, -1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(west.bands.head_dx, -1.0);
        assert!(west.bands.head_rot_deg <= -4.0);
        let done = evaluate_delver_sheet(&Perform {
            turn: Some((16, 1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(done.bands.head_dx, 0.0, "head lead never ends");
        assert_eq!(done.bands.head_rot_deg, 0.0);
    }

    #[test]
    fn keeper_hair_and_hem_trail_her_sway() {
        // Over her 150-tick sway phase the hair and hem move,
        // and the hem's mass centroid falls after the hair's:
        // the lag gradient on her slower clock.
        let centroid = |pick: &dyn Fn(&BandPose) -> f32| {
            let (mut num, mut den) = (0.0f32, 0.0f32);
            for tick in 0..150u64 {
                let pose = evaluate_keeper_sheet_hub(&Perform::idle(tick));
                let v = pick(&pose.bands).max(0.0);
                num += tick as f32 * v;
                den += v;
            }
            num / den.max(1e-6)
        };
        let hair_c = centroid(&|b: &BandPose| b.hair_dx);
        let hem_c = centroid(&|b: &BandPose| b.hem2_dx);
        assert!(
            hem_c > hair_c + 2.0,
            "keeper hem does not trail her hair: {hair_c} vs {hem_c}"
        );
        let mut hem_moves = false;
        for tick in 0..150u64 {
            let pose = evaluate_keeper_sheet_hub(&Perform::idle(tick));
            if pose.bands.hem2_dx != 0.0 || pose.bands.hair_dx != 0.0 {
                hem_moves = true;
            }
        }
        assert!(hem_moves, "keeper bands never move on her cycle");
    }

    #[test]
    fn keeper_acknowledge_turns_her_head_first() {
        let plain = evaluate_keeper_sheet_hub(&Perform::idle(500));
        let acked = evaluate_keeper_sheet_hub(&Perform {
            ack: Some((2, 1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(
            acked.bands.head_dx, 1.0,
            "she does not turn to the east delver"
        );
        assert!(acked.bands.head_rot_deg > plain.bands.head_rot_deg + 2.0);
        let west = evaluate_keeper_sheet_hub(&Perform {
            ack: Some((2, -1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(
            west.bands.head_dx, -1.0,
            "she does not turn to the west delver"
        );
        // And it is a beat, not a pose: by 35 ticks her head
        // is her own again.
        let over = evaluate_keeper_sheet_hub(&Perform {
            ack: Some((35, 1.0)),
            ..Perform::idle(500)
        });
        assert_eq!(over.bands.head_dx, plain.bands.head_dx);
        assert_eq!(over.bands.head_rot_deg, plain.bands.head_rot_deg);
    }

    #[test]
    fn idle_variation_raises_the_lantern_on_a_long_cycle() {
        let base = evaluate_delver_sheet(&Perform::idle(30))
            .lantern
            .expect("lantern");
        // No window can open before tick 60 of a block.
        for tick in 0..60u64 {
            let pose = evaluate_delver_sheet(&Perform::idle(tick));
            assert_eq!(pose.lantern.expect("lantern").pivot, base.pivot);
            assert_eq!(idle_variation_env(tick), 0.0);
        }
        // Within the first three blocks a window opens, the
        // lantern rides up its pivot, and his head dips to it.
        let mut raised = false;
        for tick in 0..IDLE_VAR_PERIOD * 3 {
            let pose = evaluate_delver_sheet(&Perform::idle(tick));
            let l = pose.lantern.expect("lantern");
            if l.pivot.1 < base.pivot.1 - 2.0 {
                raised = true;
                assert!(pose.bands.head_dy >= 0.0);
            }
        }
        assert!(raised, "the variation never fires in three blocks");
        // Deterministic: the same tick folds to the same env.
        assert_eq!(idle_variation_env(777), idle_variation_env(777));
    }

    // ------------------------------------------------------------
    // R3-S6: the hub's projection.
    // ------------------------------------------------------------

    fn hub_game() -> Game {
        let mut game = Game::new();
        game.screen = Screen::Hub;
        game
    }

    /// Validation: the projection and its inverse agree at
    /// every lane, and the room centre line maps to the core
    /// grid's centre line.
    #[test]
    fn hub_projection_round_trips() {
        let room = HUB_ROOM;
        for y in [BACK_Y, 380.0, 415.0, 470.0, FRONT_Y] {
            for core_x in [game::GRID_X, 200.0, CORE_CX, 600.0, 768.0] {
                let local = project_x(room, core_x, y);
                assert!(close(unproject_x(room, local, y), core_x, 1e-3));
            }
            assert!(close(project_x(room, CORE_CX, y), room.w / 2.0, 1e-4));
        }
    }

    /// Validation: one scale law — nearer is larger, every hub
    /// door is taller than the delver and the keeper standing
    /// on its ground line, and the back lane's doors are drawn
    /// at that lane's scale (the R3-S5 contradictions C3).
    #[test]
    fn hub_has_one_scale_law() {
        let room = HUB_ROOM;
        let (kb, kf) = (depth_scale(room, BACK_Y), depth_scale(room, FRONT_Y));
        assert!(kf > kb * 1.4, "near must be clearly larger: {kb} -> {kf}");
        let door = doorway_rect(game::geom::door_chamber(2), room);
        assert!(close(door.h - 6.0, HUB_DOOR_H * kb, 1e-3));
        assert!(door.h - 6.0 > KEEPER_SHEET_H * kb);
        assert!(door.h - 6.0 > DELVER_SHEET_H * kb);
        let ((_, _), depth) = delver_ground((CORE_CX, game::GRID_Y), room);
        assert!(close(depth, kb, 1e-4), "the delver obeys the same law");
    }

    /// Adversarial: every hub doorway stands inside the hub's
    /// room and no two overlap — a side door may not collide
    /// with the back wall's, nor the well with Floor 2's.
    #[test]
    fn hub_doorways_are_inside_and_disjoint() {
        let room = HUB_ROOM;
        let game = hub_game();
        let rects: Vec<(El, Rect)> = hit_map(&game)
            .into_iter()
            .filter(|h| h.el != El::CampStone)
            .map(|h| (h.el, h.stage_rect))
            .collect();
        assert_eq!(rects.len(), 9);
        for (el, r) in &rects {
            assert!(
                r.x >= room.x && r.x + r.w <= room.x + room.w,
                "{el:?} escapes x"
            );
            assert!(
                r.y >= room.y && r.y + r.h <= room.y + room.h + 0.01,
                "{el:?} escapes y"
            );
        }
        for (i, (ea, a)) in rects.iter().enumerate() {
            for (eb, b) in rects.iter().skip(i + 1) {
                let apart =
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{ea:?} overlaps {eb:?}");
            }
        }
    }

    /// Adversarial: the walkable grid's extremes stay between
    /// the side walls at both lanes — the delver can never
    /// stand inside a wall.
    #[test]
    fn hub_walkable_floor_is_inside_the_walls() {
        let room = HUB_ROOM;
        let left = game::GRID_X;
        let right = game::GRID_X + game::ROOM_COLS as f32 * game::CELL;
        for y in [BACK_Y, FRONT_Y] {
            assert!(project_x(room, left, y) > hub_wall_x(true, y));
            assert!(project_x(room, right, y) < hub_wall_x(false, y));
        }
    }

    /// Adversarial: a click on any bare floor cell of the hub,
    /// rendered through the hub's camera, maps back to that
    /// cell — the projection's inverse, not the flat formula.
    #[test]
    fn hub_floor_clicks_invert_the_projection() {
        let room = HUB_ROOM;
        let game = hub_game();
        let hits = hit_map(&game);
        let cam = desired_camera(&game, room);
        let mut checked = 0;
        for row in 0..game::ROOM_ROWS {
            for col in 0..game::ROOM_COLS {
                let core = (
                    game::GRID_X + (col as f32 + 0.5) * game::CELL,
                    game::GRID_Y + (row as f32 + 0.5) * game::CELL,
                );
                let y = lane_y(core.1);
                let stage = (project_x(room, core.0, y) + room.x, y + room.y);
                if hits.iter().any(|h| h.stage_rect.contains(stage.0, stage.1)) {
                    continue;
                }
                let rendered = camera_apply(cam, room, stage);
                let back = stage_to_core(&hits, cam, room, rendered).expect("inside the room");
                assert!(close(back.0, core.0, 0.01), "col {col} row {row}: {back:?}");
                checked += 1;
            }
        }
        assert!(checked > 60, "too few bare cells checked: {checked}");
    }

    /// Validation: flat rooms keep the R3-S5 mapping byte for
    /// byte — the core's room, scale 1, x passed through.
    #[test]
    fn flat_rooms_keep_the_r3s5_mapping() {
        let room = game::rects::ROOM;
        assert_eq!(stage_room(Screen::Chamber(0)), room);
        assert_eq!(stage_room(Screen::Foe), room);
        assert_eq!(depth_scale(room, FRONT_Y), 1.0);
        let px = (300.0, 400.0);
        let fr = ((px.1 - game::GRID_Y) / (game::ROOM_ROWS as f32 * game::CELL)).clamp(0.0, 1.0);
        let want = (
            (px.0 - room.x, lerp(BACK_Y, FRONT_Y, fr)),
            lerp(0.94, 1.03, fr),
        );
        assert_eq!(delver_ground(px, room), want);
        assert_eq!(
            stone_ground(room),
            (game::geom::camp_stone().cx() - room.x, BACK_Y + 6.0)
        );
        assert_eq!(Camera::full(room), Camera::FULL);
    }
}

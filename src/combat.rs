//! The dynamic combat layer (D-1535 design, Rung 1 pilot):
//! verdicts from the game's existing judges, translated into
//! pressure and damage over integer combat ticks.
//!
//! The denomination is the design's crux (DESIGN.md §1): a gate
//! run is a real cargo subprocess whose wall-clock duration is
//! machine-dependent, so pressure is never a function of any
//! duration. Fights advance only through discrete events —
//! idle beats, a fixed filing cost, and failed-verdict surges —
//! and the tick clock freezes while a gate run is in flight, so
//! a compile of two seconds and a compile of three minutes cost
//! exactly the same: zero ticks. All math here is integers and
//! booleans; no floats, no durations, no randomness. A fight
//! persists a bounded transcript of its events, and replaying
//! that transcript over a fresh fight reproduces the fight
//! byte-for-byte.
//!
//! This module owns the rules. It never grades: gate verdicts
//! arrive already judged (see [`crate::gate::GateReport`]), and
//! referee verdicts arrive as single booleans from the pure
//! judges in [`crate::puzzles`]. Shells render [`FightSnapshot`]
//! and compute nothing.

use serde::{Deserialize, Serialize};

use crate::gate::GateReport;

/// The FOE's pressure meter capacity. At capacity the FOE
/// strikes and the meter resets to zero.
pub const ADVANCE_MAX: u16 = 100;
/// The player's health inside one fight. Poise exists only
/// inside a fight; there is deliberately no campaign health.
pub const POISE_MAX: u16 = 100;
/// Ward damage of a clean gate pass, before bonuses.
pub const STRIKE_PASS: u16 = 40;
/// Ward damage when the tests pass but a lantern (clippy, or
/// the format lantern where checked) refuses the draft.
pub const STRIKE_LANTERN_FAIL: u16 = 20;
/// Ward damage when the tests fail but some already stand
/// (DP-7: the glancing strike — progress the player can see).
pub const STRIKE_GLANCING: u16 = 5;
/// No single verdict deals more than this, bonuses included.
pub const STRIKE_CAP: u16 = 60;
/// Bonus when the attempt's first gate verdict is a pass and
/// no Driven Back has forfeited it (the clean strike).
pub const BONUS_CLEAN: u16 = 15;
/// Bonus when the pass lands with no FOE hint rung viewed.
pub const BONUS_UNHINTED: u16 = 15;
/// Bonus per lantern lit before the gate run (Floor 3 only).
pub const BONUS_PER_LANTERN: u16 = 10;
/// The lantern bonus never exceeds this, however many stand lit.
pub const BONUS_LANTERN_CAP: u16 = 20;
/// The fixed tick cost of filing a gate run, paid at filing,
/// before the freeze: committing to a verdict is the moment
/// the FOE can exploit. The same count denominates the filing's
/// pressure, at the behaviour's per-beat rate.
pub const FILING_COST_TICKS: u16 = 5;
/// How many times a FOE may embolden across consecutive Driven
/// Backs (DP-3: capped at ×2 — an uncapped spiral could
/// soft-lock a struggling learner against an unbreakable ward).
pub const EMBOLDEN_CAP: u8 = 2;
/// Beats of warning before a strike lands (DP-4: one beat,
/// always — the snapshot's `strike_imminent` is this constant
/// made visible).
pub const TELEGRAPH_BEATS: u16 = 1;
/// Most events a fight transcript keeps; the oldest fall away,
/// the expedition log's own discipline.
pub const TRANSCRIPT_CAP: usize = 256;

/// A FOE's pressure character. Posture is fiction and tuning
/// surface; the math reads only the numbers on
/// [`FoeBehaviour`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Posture {
    /// No idle advance; thinking is free, failing is not.
    Sitter,
    /// Slow idle advance, heavy surge.
    Examiner,
    /// Steady advance, moderate everything.
    Duelist,
    /// Steady advance; damage arrives case by case.
    Weaver,
    /// Mild first phase, hard second phase.
    Lurker,
}

/// One FOE's authored combat row. Content, not code: the table
/// itself lives in [`crate::content::FOE_BEHAVIOURS`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FoeBehaviour {
    /// The FOE's pressure character.
    pub posture: Posture,
    /// The FOE's health at a fresh attempt.
    pub ward_max: u16,
    /// Pressure per idle beat, first phase.
    pub advance_per_beat: u16,
    /// Pressure per idle beat at ward ≤ half (the Lurker's
    /// second phase; equals the first-phase value where a FOE
    /// has no second phase).
    pub advance_per_beat_phase2: u16,
    /// Pressure a failed verdict adds, first phase.
    pub surge: u16,
    /// Pressure a failed verdict adds, second phase.
    pub surge_phase2: u16,
    /// Poise the player loses when the FOE's strike lands.
    pub foe_damage: u16,
    /// Ward damage per correctly judged referee case
    /// (referee FOEs only; cargo FOEs carry 0).
    pub case_strike: u16,
    /// Extra per-beat pressure per embolden level after a
    /// Driven Back.
    pub embolden_step: u16,
    /// Ward a failed verdict restores (the Polymorph's
    /// re-seal; 0 for the twelve built FOEs).
    pub reseal_on_surge: u16,
}

/// One fight's whole state: per-attempt, saved verbatim, and
/// meaningless without its [`FoeBehaviour`] row. A fight is
/// suspend-and-resume (DP-5): leaving, quitting, or switching
/// shells freezes it exactly where it stood, and a save never
/// loads with a gate in flight — the verdict that never
/// arrived simply never happened, and the filing cost stays
/// paid.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FightState {
    /// The FOE's remaining health.
    pub ward: u16,
    /// The player's remaining health in this fight.
    pub poise: u16,
    /// The FOE's pressure meter, 0–[`ADVANCE_MAX`].
    pub advance: u16,
    /// Combat ticks consumed by this fight.
    pub tick: u64,
    /// The ward stands at zero: the FOE may be felled through
    /// the standing prove-and-seal arc.
    pub broken: bool,
    /// Any combat event has been applied: the fight has begun.
    /// The seal's Dynamic-mode ward condition reads this, so a
    /// fight that was never engaged is not a fight at all and
    /// the shipped arc stands untouched.
    pub engaged: bool,
    /// A gate run is in flight: the tick clock is frozen.
    pub gate_in_flight: bool,
    /// Embolden levels from consecutive Driven Backs, 0–2.
    pub emboldened: u8,
    /// Times this FOE has driven the player back. Permanent.
    pub driven_back: u16,
    /// Gate verdicts seen in the current attempt.
    pub verdicts_this_attempt: u16,
    /// A Driven Back has forfeited the clean-strike bonus for
    /// the rest of this FOE's attempt chain.
    pub clean_forfeited: bool,
    /// The fight's events as (tick, event code), oldest first,
    /// bounded at [`TRANSCRIPT_CAP`].
    pub transcript: Vec<(u64, u8)>,
}

impl FightState {
    /// A fresh fight against `behaviour`: full ward, full
    /// poise, no ticks spent, nothing recorded.
    pub fn fresh(behaviour: &FoeBehaviour) -> Self {
        Self {
            ward: behaviour.ward_max,
            poise: POISE_MAX,
            advance: 0,
            tick: 0,
            broken: false,
            engaged: false,
            gate_in_flight: false,
            emboldened: 0,
            driven_back: 0,
            verdicts_this_attempt: 0,
            clean_forfeited: false,
            transcript: Vec::new(),
        }
    }
}

/// Every fight in the campaign, indexed by floor − 1. One
/// cross-cutting record, so the layer lands without editing
/// twelve per-floor progress structs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CombatRecord {
    /// The twelve built FOEs' fights, in floor order.
    pub fights: [FightState; 12],
}

impl CombatRecord {
    /// A fresh record: every fight at its authored start.
    pub fn new() -> Self {
        Self {
            fights: std::array::from_fn(|index| {
                FightState::fresh(&crate::content::FOE_BEHAVIOURS[index])
            }),
        }
    }

    /// The fight for `floor` (1-based), if the floor is built.
    pub fn fight(&self, floor: usize) -> Option<&FightState> {
        floor
            .checked_sub(1)
            .and_then(|index| self.fights.get(index))
    }

    /// The fight for `floor` (1-based), writable.
    pub fn fight_mut(&mut self, floor: usize) -> Option<&mut FightState> {
        floor
            .checked_sub(1)
            .and_then(|index| self.fights.get_mut(index))
    }
}

impl Default for CombatRecord {
    fn default() -> Self {
        Self::new()
    }
}

/// A fight that does not exist: the state a chamber case holds
/// until its rung authors a behaviour row. Zero ward, full
/// poise, nothing recorded — inert by construction, since no
/// seam ever applies an event to a chamber without a row.
impl FightState {
    pub fn dormant() -> Self {
        Self {
            ward: 0,
            poise: POISE_MAX,
            advance: 0,
            tick: 0,
            broken: false,
            engaged: false,
            gate_in_flight: false,
            emboldened: 0,
            driven_back: 0,
            verdicts_this_attempt: 0,
            clean_forfeited: false,
            transcript: Vec::new(),
        }
    }
}

/// Every chamber case in the campaign, indexed by
/// `(floor − 1) * 5 + chamber` (chamber 0-based). The chamber
/// battle programme's record (Owner ruling 2026-11-18): a case
/// is a fight whose opponent is the chamber's own proof, struck
/// element by element through [`FightEvent::RefereeCase`].
/// Chambers without an authored row
/// ([`crate::content::case_behaviour`]) hold a dormant fight
/// forever; their rungs wake them one floor at a time.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CaseRecord {
    /// The sixty chambers' cases, in floor-then-chamber order.
    /// Serde's own array impls stop at 32 elements, so the
    /// field rides a slice/vec helper that checks the length
    /// on the way back in.
    #[serde(with = "case_fights")]
    pub fights: [FightState; 60],
}

/// Serde plumbing for the sixty-case array (see
/// [`CaseRecord::fights`]): out as a sequence, in through a
/// vec whose length must be exactly sixty.
mod case_fights {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::FightState;

    pub fn serialize<S: Serializer>(
        fights: &[FightState; 60],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        fights.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[FightState; 60], D::Error> {
        let fights = Vec::<FightState>::deserialize(deserializer)?;
        fights.try_into().map_err(|fights: Vec<FightState>| {
            serde::de::Error::invalid_length(fights.len(), &"the sixty chamber cases")
        })
    }
}

impl CaseRecord {
    /// A fresh record: rowed cases at their authored start
    /// (full ward — the state layer's pre-strike derivation,
    /// not this constructor, is what a case *rests* at), the
    /// rest dormant.
    pub fn new() -> Self {
        Self {
            fights: std::array::from_fn(|index| {
                match crate::content::case_behaviour(index / 5 + 1, index % 5) {
                    Some(behaviour) => FightState::fresh(behaviour),
                    None => FightState::dormant(),
                }
            }),
        }
    }

    /// The case for `floor` (1-based) and `chamber` (0-based).
    pub fn case(&self, floor: usize, chamber: usize) -> Option<&FightState> {
        let index = floor.checked_sub(1)?.checked_mul(5)?.checked_add(chamber)?;
        self.fights.get(index)
    }

    /// The case for `floor` (1-based) and `chamber` (0-based),
    /// writable.
    pub fn case_mut(&mut self, floor: usize, chamber: usize) -> Option<&mut FightState> {
        let index = floor.checked_sub(1)?.checked_mul(5)?.checked_add(chamber)?;
        self.fights.get_mut(index)
    }
}

impl Default for CaseRecord {
    fn default() -> Self {
        Self::new()
    }
}

/// Derive a case's ward from its proof's standing: the ward is
/// `case_strike` per unsatisfied element, never a bookkeeping
/// of clicks — so strikes cannot be farmed by toggling an
/// element off and on, and a Driven Back (which re-arms the
/// fight at full ward inside [`apply_event`]) costs pressure
/// and pride, never solving progress. A positive ward clears
/// `broken`: a case whose proof has come undone stands again.
/// (Setting `broken` remains the strike's own work, in
/// `apply_event`.)
pub fn sync_case_ward(fight: &mut FightState, behaviour: &FoeBehaviour, unsatisfied: usize) {
    let derived = behaviour
        .case_strike
        .saturating_mul(u16::try_from(unsatisfied).unwrap_or(u16::MAX));
    fight.ward = derived.min(behaviour.ward_max);
    if fight.ward > 0 {
        fight.broken = false;
    }
}

/// One discrete thing that can happen to a fight. The closed
/// set the transition function consumes; nothing else — no
/// duration, no float, no string — ever enters the math.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FightEvent {
    /// One idle beat of display time on the FOE screen.
    Beat,
    /// A gate run was filed: the filing cost is paid and the
    /// clock freezes until the verdict.
    GateFiled,
    /// A gate verdict arrived, already translated by
    /// [`strike_for_gate`]: either damage, or a surge.
    GateVerdict {
        /// Ward damage dealt (0 when the verdict surges).
        damage: u16,
        /// The verdict failed outright: the FOE surges.
        surge: bool,
    },
    /// One referee case was judged (referee FOEs).
    RefereeCase {
        /// The case was judged correct.
        correct: bool,
    },
}

impl FightEvent {
    /// The event's transcript code. Damage codes carry the
    /// damage itself (3 + damage, damage ≤ [`STRIKE_CAP`]), so
    /// a recorded verdict replays its exact strike. Codes
    /// 66+ are reserved for the later rungs' lantern verdicts
    /// and withdraw/resume events.
    pub fn code(self) -> u8 {
        match self {
            FightEvent::Beat => 0,
            FightEvent::GateFiled => 1,
            // A verdict that deals damage codes by its damage,
            // exactly as `apply_event` applies it; only a
            // damage-less verdict codes as the surge.
            FightEvent::GateVerdict { damage, surge } => {
                if surge && damage == 0 {
                    2
                } else {
                    3u8.saturating_add(u8::try_from(damage).unwrap_or(u8::MAX))
                }
            }
            FightEvent::RefereeCase { correct: true } => 64,
            FightEvent::RefereeCase { correct: false } => 65,
        }
    }

    /// Read an event back from its transcript code.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(FightEvent::Beat),
            1 => Some(FightEvent::GateFiled),
            2 => Some(FightEvent::GateVerdict {
                damage: 0,
                surge: true,
            }),
            3..=63 => Some(FightEvent::GateVerdict {
                damage: u16::from(code - 3),
                surge: false,
            }),
            64 => Some(FightEvent::RefereeCase { correct: true }),
            65 => Some(FightEvent::RefereeCase { correct: false }),
            _ => None,
        }
    }
}

/// What an applied event did, for the seams that announce it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FightEffect {
    /// Nothing the player needs told.
    Quiet,
    /// The FOE's strike landed: poise was lost.
    FoeStruck,
    /// The player was Driven Back: the attempt ended.
    DrivenBack,
}

/// Everything a shell may draw about a fight, computed here —
/// if a number appears on screen, it was computed in this
/// module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FightSnapshot {
    /// The FOE's remaining health.
    pub ward: u16,
    /// The FOE's full health.
    pub ward_max: u16,
    /// The player's remaining health in this fight.
    pub poise: u16,
    /// The FOE's pressure meter.
    pub advance: u16,
    /// The meter's capacity.
    pub advance_max: u16,
    /// The FOE's next beat lands its strike: the one-beat
    /// warning (DP-4), never colour alone.
    pub strike_imminent: bool,
    /// The ward stands at zero.
    pub broken: bool,
    /// Embolden levels from consecutive Driven Backs.
    pub emboldened: u8,
    /// Times this FOE has driven the player back.
    pub driven_back: u16,
    /// Combat ticks consumed by this fight.
    pub tick: u64,
}

/// The snapshot of `fight` against its `behaviour`.
pub fn snapshot(fight: &FightState, behaviour: &FoeBehaviour) -> FightSnapshot {
    let per_beat = effective_advance_per_beat(fight, behaviour);
    let strike_imminent = !fight.broken
        && per_beat > 0
        && fight.advance + per_beat.saturating_mul(TELEGRAPH_BEATS) >= ADVANCE_MAX;
    FightSnapshot {
        ward: fight.ward,
        ward_max: behaviour.ward_max,
        poise: fight.poise,
        advance: fight.advance,
        advance_max: ADVANCE_MAX,
        strike_imminent,
        broken: fight.broken,
        emboldened: fight.emboldened,
        driven_back: fight.driven_back,
        tick: fight.tick,
    }
}

/// Whether the FOE fights in its second phase: ward at or
/// below half.
fn phase2_active(fight: &FightState, behaviour: &FoeBehaviour) -> bool {
    u32::from(fight.ward) * 2 <= u32::from(behaviour.ward_max)
}

/// The per-beat pressure right now: the phase's rate plus the
/// embolden steps.
fn effective_advance_per_beat(fight: &FightState, behaviour: &FoeBehaviour) -> u16 {
    let base = if phase2_active(fight, behaviour) {
        behaviour.advance_per_beat_phase2
    } else {
        behaviour.advance_per_beat
    };
    base.saturating_add(
        behaviour
            .embolden_step
            .saturating_mul(u16::from(fight.emboldened)),
    )
}

/// The surge a failed verdict adds right now.
fn effective_surge(fight: &FightState, behaviour: &FoeBehaviour) -> u16 {
    if phase2_active(fight, behaviour) {
        behaviour.surge_phase2
    } else {
        behaviour.surge
    }
}

/// Record `event` in the transcript at the fight's current
/// tick, bounded: the oldest events fall away past the cap.
fn record(fight: &mut FightState, event: FightEvent) {
    fight.transcript.push((fight.tick, event.code()));
    if fight.transcript.len() > TRANSCRIPT_CAP {
        let excess = fight.transcript.len() - TRANSCRIPT_CAP;
        fight.transcript.drain(0..excess);
    }
}

/// Add pressure to the meter; at capacity the FOE strikes
/// (poise falls, meter resets), and at zero poise the player
/// is Driven Back.
fn advance_pressure(fight: &mut FightState, behaviour: &FoeBehaviour, amount: u16) -> FightEffect {
    fight.advance = fight.advance.saturating_add(amount);
    if fight.advance < ADVANCE_MAX {
        return FightEffect::Quiet;
    }
    fight.advance = 0;
    fight.poise = fight.poise.saturating_sub(behaviour.foe_damage);
    if fight.poise == 0 {
        drive_back(fight, behaviour);
        return FightEffect::DrivenBack;
    }
    FightEffect::FoeStruck
}

/// End the attempt: the FOE re-arms at full ward, emboldens
/// (capped), and the scar is recorded. Nothing outside the
/// fight is touched — chambers, facets, codex, loot,
/// reachability, and the editor draft are not this function's
/// to spend, and the state layer's invariant tests carry that.
fn drive_back(fight: &mut FightState, behaviour: &FoeBehaviour) {
    fight.ward = behaviour.ward_max;
    fight.advance = 0;
    fight.poise = POISE_MAX;
    fight.emboldened = fight.emboldened.saturating_add(1).min(EMBOLDEN_CAP);
    fight.driven_back = fight.driven_back.saturating_add(1);
    fight.verdicts_this_attempt = 0;
    fight.clean_forfeited = true;
    fight.broken = false;
    fight.gate_in_flight = false;
}

/// The fight transition: a pure function of the fight, its
/// behaviour row, and one discrete event. Applying a recorded
/// transcript to a fresh fight reproduces the fight exactly
/// (see [`replay`]).
pub fn apply_event(
    fight: &mut FightState,
    behaviour: &FoeBehaviour,
    event: FightEvent,
) -> FightEffect {
    // A broken FOE is decided: only the standing seal remains,
    // and no pressure accrues against a held ward.
    if fight.broken {
        return FightEffect::Quiet;
    }
    match event {
        FightEvent::Beat => {
            // The freeze: while a gate run is in flight, beats
            // are refused — cargo's duration costs 0 ticks on
            // every machine, always.
            if fight.gate_in_flight {
                return FightEffect::Quiet;
            }
            fight.engaged = true;
            fight.tick = fight.tick.saturating_add(1);
            record(fight, event);
            let amount = effective_advance_per_beat(fight, behaviour);
            advance_pressure(fight, behaviour, amount)
        }
        FightEvent::GateFiled => {
            if fight.gate_in_flight {
                return FightEffect::Quiet;
            }
            fight.engaged = true;
            fight.tick = fight.tick.saturating_add(u64::from(FILING_COST_TICKS));
            record(fight, event);
            let amount =
                effective_advance_per_beat(fight, behaviour).saturating_mul(FILING_COST_TICKS);
            let effect = advance_pressure(fight, behaviour, amount);
            fight.gate_in_flight = true;
            effect
        }
        FightEvent::GateVerdict { damage, surge } => {
            fight.engaged = true;
            fight.gate_in_flight = false;
            fight.verdicts_this_attempt = fight.verdicts_this_attempt.saturating_add(1);
            record(fight, event);
            if damage > 0 {
                fight.ward = fight.ward.saturating_sub(damage);
                if fight.ward == 0 {
                    fight.broken = true;
                }
                FightEffect::Quiet
            } else if surge {
                if behaviour.reseal_on_surge > 0 {
                    fight.ward = fight
                        .ward
                        .saturating_add(behaviour.reseal_on_surge)
                        .min(behaviour.ward_max);
                }
                let amount = effective_surge(fight, behaviour);
                advance_pressure(fight, behaviour, amount)
            } else {
                FightEffect::Quiet
            }
        }
        FightEvent::RefereeCase { correct } => {
            fight.engaged = true;
            record(fight, event);
            if correct {
                fight.ward = fight.ward.saturating_sub(behaviour.case_strike);
                if fight.ward == 0 {
                    fight.broken = true;
                }
                FightEffect::Quiet
            } else {
                let amount = effective_surge(fight, behaviour);
                advance_pressure(fight, behaviour, amount)
            }
        }
    }
}

/// The context a gate verdict's strike is judged in: only
/// integers and booleans, assembled by the state seam from the
/// expedition's own records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StrikeContext {
    /// The attempt's first gate verdict is this one, and no
    /// Driven Back has forfeited the clean strike.
    pub clean_strike_available: bool,
    /// The deepest FOE hint rung the player has viewed.
    pub foe_hints_used: u8,
    /// Lanterns lit before the gate run (Floor 3 only).
    pub lanterns_lit: u8,
}

/// A gate verdict translated: the ward damage it deals, or
/// the surge it raises.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GateStrike {
    /// Ward damage dealt (0 when the verdict surges).
    pub damage: u16,
    /// The verdict failed outright: the FOE surges.
    pub surge: bool,
}

/// Translate a gate verdict into its strike (DESIGN.md §2).
/// The report's discrete fields only — never its strings,
/// never any duration (the struct carries none).
pub fn strike_for_gate(report: &GateReport, context: &StrikeContext) -> GateStrike {
    if report.passed() {
        let mut damage = STRIKE_PASS;
        if context.clean_strike_available {
            damage = damage.saturating_add(BONUS_CLEAN);
        }
        if context.foe_hints_used == 0 {
            damage = damage.saturating_add(BONUS_UNHINTED);
        }
        let lantern_bonus = u16::from(context.lanterns_lit)
            .saturating_mul(BONUS_PER_LANTERN)
            .min(BONUS_LANTERN_CAP);
        damage = damage.saturating_add(lantern_bonus).min(STRIKE_CAP);
        GateStrike {
            damage,
            surge: false,
        }
    } else if report.tests_passed {
        // The code works; the lanterns burn it.
        GateStrike {
            damage: STRIKE_LANTERN_FAIL,
            surge: false,
        }
    } else if report.timed_out || report.tests_run == 0 {
        GateStrike {
            damage: 0,
            surge: true,
        }
    } else {
        // Something in the draft is already true.
        GateStrike {
            damage: STRIKE_GLANCING,
            surge: false,
        }
    }
}

/// Replay a recorded transcript over a fresh fight. Returns
/// the reproduced fight, or `None` when the transcript cannot
/// be a fresh fight's history (an unknown code, or ticks that
/// do not line up — a transcript trimmed by the cap no longer
/// replays from fresh, and says so rather than approximating).
pub fn replay(behaviour: &FoeBehaviour, transcript: &[(u64, u8)]) -> Option<FightState> {
    let mut fight = FightState::fresh(behaviour);
    for &(tick, code) in transcript {
        let event = FightEvent::from_code(code)?;
        apply_event(&mut fight, behaviour, event);
        if fight.tick != tick {
            return None;
        }
    }
    Some(fight)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic Examiner: slow idle advance, heavy surge.
    const EXAMINER: FoeBehaviour = FoeBehaviour {
        posture: Posture::Examiner,
        ward_max: 70,
        advance_per_beat: 1,
        advance_per_beat_phase2: 1,
        surge: 20,
        surge_phase2: 20,
        foe_damage: 10,
        case_strike: 0,
        embolden_step: 1,
        reseal_on_surge: 0,
    };

    /// A synthetic Duelist: steady advance, quick to strike.
    const DUELIST: FoeBehaviour = FoeBehaviour {
        posture: Posture::Duelist,
        ward_max: 70,
        advance_per_beat: 10,
        advance_per_beat_phase2: 10,
        surge: 10,
        surge_phase2: 10,
        foe_damage: 50,
        case_strike: 10,
        embolden_step: 1,
        reseal_on_surge: 0,
    };

    /// A synthetic Lurker: mild first phase, hard second.
    const LURKER: FoeBehaviour = FoeBehaviour {
        posture: Posture::Lurker,
        ward_max: 90,
        advance_per_beat: 1,
        advance_per_beat_phase2: 3,
        surge: 10,
        surge_phase2: 30,
        foe_damage: 14,
        case_strike: 12,
        embolden_step: 1,
        reseal_on_surge: 0,
    };

    fn report(
        tests_passed: bool,
        tests_run: u32,
        clippy_passed: bool,
        timed_out: bool,
    ) -> GateReport {
        GateReport {
            tests_passed,
            tests_run,
            tests_failed: 0,
            clippy_passed,
            fmt_checked: false,
            fmt_passed: false,
            timed_out,
            summary: String::new(),
            detail: String::new(),
        }
    }

    fn context(clean: bool, hints: u8, lanterns: u8) -> StrikeContext {
        StrikeContext {
            clean_strike_available: clean,
            foe_hints_used: hints,
            lanterns_lit: lanterns,
        }
    }

    /// Validation: a recorded transcript replays byte-identically.
    #[test]
    fn transcript_replay_is_byte_identical() {
        let behaviour = crate::content::FOE_BEHAVIOURS[0];
        let mut fight = FightState::fresh(&behaviour);
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        apply_event(&mut fight, &behaviour, FightEvent::GateFiled);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 20,
                surge: false,
            },
        );
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 0,
                surge: true,
            },
        );
        let replayed = replay(&behaviour, &fight.transcript).expect("transcript replays");
        assert_eq!(replayed, fight);
        let first = serde_json::to_string(&fight).expect("fight serializes");
        let second = serde_json::to_string(&replayed).expect("replay serializes");
        assert_eq!(first, second);
    }

    /// Adversarial: the gate freeze — beats filed while a run
    /// is in flight cost exactly zero ticks, however many
    /// arrive; the verdict itself spends none either. This is
    /// the simulated long gate run: its length is the beat
    /// count, and the tick never moves.
    #[test]
    fn gate_freeze_costs_zero_ticks() {
        let behaviour = EXAMINER;
        let mut fight = FightState::fresh(&behaviour);
        apply_event(&mut fight, &behaviour, FightEvent::GateFiled);
        assert_eq!(fight.tick, u64::from(FILING_COST_TICKS));
        for _ in 0..500 {
            let effect = apply_event(&mut fight, &behaviour, FightEvent::Beat);
            assert_eq!(effect, FightEffect::Quiet);
        }
        assert_eq!(fight.tick, u64::from(FILING_COST_TICKS), "frozen clock");
        assert_eq!(fight.advance, 5, "only the filing pressure stands");
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 40,
                surge: false,
            },
        );
        assert_eq!(fight.tick, u64::from(FILING_COST_TICKS));
        assert!(!fight.gate_in_flight);
        // Beats flow again once the verdict has landed.
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        assert_eq!(fight.tick, u64::from(FILING_COST_TICKS) + 1);
    }

    /// Validation: a first, unhinted pass strikes at the cap.
    #[test]
    fn strike_arithmetic_pass_clean_unhinted() {
        let strike = strike_for_gate(&report(true, 12, true, false), &context(true, 0, 0));
        assert_eq!(
            strike,
            GateStrike {
                damage: STRIKE_CAP,
                surge: false
            },
            "40 + 15 clean + 15 unhinted, capped at 60"
        );
        let plain = strike_for_gate(&report(true, 12, true, false), &context(false, 2, 0));
        assert_eq!(plain.damage, STRIKE_PASS);
    }

    /// Validation: tests pass, a lantern refuses — 20, no surge.
    #[test]
    fn strike_arithmetic_lantern_failure() {
        let strike = strike_for_gate(&report(true, 12, false, false), &context(true, 0, 0));
        assert_eq!(
            strike,
            GateStrike {
                damage: STRIKE_LANTERN_FAIL,
                surge: false
            }
        );
    }

    /// Validation: some tests standing is a glancing strike.
    #[test]
    fn strike_arithmetic_glancing() {
        let strike = strike_for_gate(&report(false, 3, false, false), &context(false, 0, 0));
        assert_eq!(
            strike,
            GateStrike {
                damage: STRIKE_GLANCING,
                surge: false
            }
        );
    }

    /// Validation: nothing standing, or a timeout, surges.
    #[test]
    fn strike_arithmetic_fail_and_timeout_surge() {
        let empty = strike_for_gate(&report(false, 0, false, false), &context(false, 0, 0));
        assert_eq!(
            empty,
            GateStrike {
                damage: 0,
                surge: true
            }
        );
        let timed_out = strike_for_gate(&report(false, 7, false, true), &context(false, 0, 0));
        assert_eq!(
            timed_out,
            GateStrike {
                damage: 0,
                surge: true
            }
        );
    }

    /// Validation: the lantern bonus caps at +20 and the whole
    /// strike at the cap, however many lanterns stand lit.
    #[test]
    fn lantern_bonus_is_capped() {
        let strike = strike_for_gate(&report(true, 12, true, false), &context(false, 1, 3));
        assert_eq!(strike.damage, STRIKE_PASS + BONUS_LANTERN_CAP);
        let everything = strike_for_gate(&report(true, 12, true, false), &context(true, 0, 3));
        assert_eq!(everything.damage, STRIKE_CAP);
    }

    /// Validation: beats build pressure, the telegraph shows
    /// one beat early, and at capacity the FOE strikes.
    #[test]
    fn beat_pressure_and_telegraph() {
        let behaviour = DUELIST;
        let mut fight = FightState::fresh(&behaviour);
        for _ in 0..8 {
            apply_event(&mut fight, &behaviour, FightEvent::Beat);
        }
        assert_eq!(fight.advance, 80);
        assert!(!snapshot(&fight, &behaviour).strike_imminent);
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        assert_eq!(fight.advance, 90);
        assert!(
            snapshot(&fight, &behaviour).strike_imminent,
            "one beat of warning, always"
        );
        let effect = apply_event(&mut fight, &behaviour, FightEvent::Beat);
        assert_eq!(effect, FightEffect::FoeStruck);
        assert_eq!(fight.advance, 0);
        assert_eq!(fight.poise, POISE_MAX - 50);
    }

    /// Validation: Driven Back re-arms, emboldens, and scars —
    /// and the embolden caps at two levels however often the
    /// player falls.
    #[test]
    fn driven_back_rearms_emboldens_and_scars() {
        let behaviour = DUELIST;
        let mut fight = FightState::fresh(&behaviour);
        // One strike at 50 damage; two strikes end the attempt.
        for round in 1..=3u8 {
            let mut effect = FightEffect::Quiet;
            for _ in 0..20 {
                effect = apply_event(&mut fight, &behaviour, FightEvent::Beat);
                if effect == FightEffect::DrivenBack {
                    break;
                }
            }
            assert_eq!(effect, FightEffect::DrivenBack, "round {round}");
            assert_eq!(fight.ward, behaviour.ward_max, "re-armed");
            assert_eq!(fight.poise, POISE_MAX);
            assert_eq!(fight.advance, 0);
            assert_eq!(fight.driven_back, u16::from(round));
            assert_eq!(fight.emboldened, round.min(EMBOLDEN_CAP), "cap holds");
            assert!(fight.clean_forfeited);
            assert!(!fight.broken);
        }
    }

    /// Validation: at half ward the Lurker's second-phase
    /// values take over — beats and surges both harden.
    #[test]
    fn phase_two_values_apply() {
        let behaviour = LURKER;
        let mut fight = FightState::fresh(&behaviour);
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        assert_eq!(fight.advance, 1, "phase 1 rate");
        fight.ward = 45;
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        assert_eq!(fight.advance, 1 + 3, "phase 2 rate");
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 0,
                surge: true,
            },
        );
        assert_eq!(fight.advance, 4 + 30, "phase 2 surge");
    }

    /// Validation: the Sitter pressures nothing while the
    /// player thinks — two hundred beats cost two hundred
    /// ticks and no poise, no advance.
    #[test]
    fn sitter_thinking_is_free() {
        let behaviour = crate::content::FOE_BEHAVIOURS[0];
        assert_eq!(behaviour.posture, Posture::Sitter);
        let mut fight = FightState::fresh(&behaviour);
        for _ in 0..200 {
            apply_event(&mut fight, &behaviour, FightEvent::Beat);
        }
        assert_eq!(fight.tick, 200);
        assert_eq!(fight.advance, 0);
        assert_eq!(fight.poise, POISE_MAX);
    }

    /// Validation: referee cases strike at their authored
    /// value and surge when wrong.
    #[test]
    fn referee_cases_strike_and_surge() {
        let behaviour = DUELIST;
        let mut fight = FightState::fresh(&behaviour);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::RefereeCase { correct: true },
        );
        assert_eq!(fight.ward, behaviour.ward_max - 10);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::RefereeCase { correct: false },
        );
        assert_eq!(fight.advance, 10, "the case surge");
    }

    /// Adversarial: a broken fight is inert — no pressure, no
    /// further damage, no ticks — until the seal decides it.
    #[test]
    fn broken_fight_is_inert() {
        let behaviour = DUELIST;
        let mut fight = FightState::fresh(&behaviour);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 60,
                surge: false,
            },
        );
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::GateVerdict {
                damage: 60,
                surge: false,
            },
        );
        assert!(fight.broken);
        let settled = fight.clone();
        apply_event(&mut fight, &behaviour, FightEvent::Beat);
        apply_event(&mut fight, &behaviour, FightEvent::GateFiled);
        apply_event(
            &mut fight,
            &behaviour,
            FightEvent::RefereeCase { correct: false },
        );
        assert_eq!(fight, settled);
    }

    /// Adversarial: the transcript never outgrows its cap.
    #[test]
    fn transcript_cap_holds() {
        let behaviour = EXAMINER;
        let mut fight = FightState::fresh(&behaviour);
        for _ in 0..(TRANSCRIPT_CAP + 50) {
            apply_event(&mut fight, &behaviour, FightEvent::Beat);
        }
        assert_eq!(fight.transcript.len(), TRANSCRIPT_CAP);
    }

    /// The case record: sixty fights, rowed cases fresh, the
    /// rest dormant, indexed (floor − 1) * 5 + chamber.
    #[test]
    fn case_record_shape() {
        let record = CaseRecord::new();
        assert_eq!(record.fights.len(), 60);
        let pilot = record.case(1, 0).expect("the pilot case exists");
        assert_eq!(pilot.ward, 90, "the pilot case starts at full ward");
        assert!(!pilot.engaged);
        let unrowed = record.case(1, 1).expect("every slot exists");
        assert_eq!(*unrowed, FightState::dormant());
        assert!(record.case(13, 0).is_none(), "there is no thirteenth floor");
        assert!(record.case(0, 0).is_none(), "floors are 1-based");
    }

    /// The ward derivation: ward tracks unsatisfied elements,
    /// a re-satisfied element cannot be farmed, and a positive
    /// derived ward un-breaks the case.
    #[test]
    fn sync_case_ward_derives() {
        let behaviour = crate::content::case_behaviour(1, 0).expect("pilot row");
        let mut fight = FightState::fresh(behaviour);
        sync_case_ward(&mut fight, behaviour, 9);
        assert_eq!(fight.ward, 90);
        sync_case_ward(&mut fight, behaviour, 4);
        assert_eq!(fight.ward, 40);
        // Farming check: the derivation is a function of the
        // proof's state, so re-deriving the same count is a
        // no-op, however many clicks happened in between.
        sync_case_ward(&mut fight, behaviour, 4);
        assert_eq!(fight.ward, 40);
        sync_case_ward(&mut fight, behaviour, 0);
        assert_eq!(fight.ward, 0);
        fight.broken = true;
        sync_case_ward(&mut fight, behaviour, 1);
        assert_eq!(fight.ward, 10);
        assert!(!fight.broken, "a case whose proof came undone stands again");
    }
}

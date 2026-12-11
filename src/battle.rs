//! The chamber battle layer (chamber battle programme v2,
//! Owner rulings 2026-11-18 15:57 + 16:00, PROGRAMME.md §1–§5):
//! turn-based fights against a chamber's monsters, fought with
//! per-character Rust snippet actions whose gate verdicts are
//! their effectiveness.
//!
//! This module is the pure rules half: the tier translation
//! from a `GateReport` to an effect, and the numbers. It owns
//! no state — the encounter's record lives in `state.rs`, its
//! content rows in `content.rs`, and the shells draw both.
//! The discipline is the combat layer's own (`combat.rs`): all
//! math is integers and booleans; no floats, no durations, no
//! randomness ever enter a fight, so a recorded fight replays
//! exactly on any machine. A turn-based fight needs no clock
//! at all — nothing here advances except on a filed action.

use crate::gate::GateReport;

/// What a snippet action does when it lands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionKind {
    /// Damage one monster.
    Strike,
    /// Healing to one party member.
    Mend,
    /// The player's own snippet: high risk, high reward (§4).
    WriteIn,
}

/// Where a filed turn leaves the fight.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BattleFlow {
    /// The fight goes on.
    Ongoing,
    /// The last monster fell: the room stands clear.
    Won,
    /// The party fell and was driven back to the hub; the
    /// encounter has already reset (drafts kept).
    DrivenBack,
}

/// One filed action's verdict, as the state seam consumes
/// it: who filed, what kind of action, at what target, and
/// the gate's report (plus the write-in's read value).
pub struct FiledVerdict<'a> {
    /// The acting character: 0 the delver, 1 the keeper.
    pub actor: usize,
    /// The action's kind (WriteIn for the write-in).
    pub kind: ActionKind,
    /// The target: a monster index for a strike, an ally's
    /// actor index for a mend — read under `write_kind` for
    /// a write-in.
    pub target: usize,
    /// A write-in's chosen kind: Strike or Mend.
    pub write_kind: ActionKind,
    /// The gate's verdict on the filed snippet.
    pub report: &'a GateReport,
    /// The write-in's value at the contract's power, when
    /// the value run read one.
    pub value: Option<u16>,
}

/// A filed snippet's quality tier, read off its gate report.
/// The branches mirror `combat::strike_for_gate`'s, one for
/// one — a snippet is a gate filing at chamber scale, and the
/// two layers must never drift apart in what a verdict means.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    /// Tests pass, clippy clean, fmt clean: the full effect.
    Full,
    /// Tests pass; a lantern (clippy or fmt) refuses: half.
    Lantern,
    /// Some tests pass, not all: a glancing effect.
    Glancing,
    /// No compile, a timeout, or no test stands: nothing.
    Failed,
}

/// Read the tier off a report. Snippet reports always check
/// fmt (`gate::run_snippet`), so `GateReport::passed` is the
/// three-lantern verdict the design's rubric names.
pub fn tier_of(report: &GateReport) -> Tier {
    if report.passed() {
        Tier::Full
    } else if report.tests_passed {
        Tier::Lantern
    } else if report.timed_out || report.tests_run == 0 {
        Tier::Failed
    } else {
        Tier::Glancing
    }
}

/// A glancing filing's flat effect: visible progress, never
/// nothing — the FOE layer's `STRIKE_GLANCING`, same value.
pub const EFFECT_GLANCING: u16 = 5;

/// The clean bonus: the encounter's first Full-tier effect
/// carries this much extra, once (the FOE layer's
/// `BONUS_CLEAN`, at chamber scale).
pub const BONUS_CLEAN: u16 = 15;

/// An action's effect magnitude at a tier, before the clean
/// bonus. Failed filings land nothing; the turn is their cost.
pub fn effect(tier: Tier, base: u16) -> u16 {
    match tier {
        Tier::Full => base,
        Tier::Lantern => base / 2,
        Tier::Glancing => EFFECT_GLANCING,
        Tier::Failed => 0,
    }
}

/// The write-in's base: its payout is this times the filed
/// value's percentage (PROGRAMME.md §4).
pub const WRITE_IN_BASE: u16 = 50;

/// The write-in contract's ceiling, as a percentage: the
/// vault honours at most fourfold. A filed value past this —
/// on the suite's probes or at the contract's power — is a
/// breach, and the filing fails whole.
pub const WRITE_IN_VALUE_CAP: u16 = 400;

/// The power the write-in's payout is read at (the suite's
/// own validation power; stated on the contract's face).
pub const WRITE_IN_POWER: u16 = 25;

/// A failed write-in's backlash: the author takes this much
/// poise damage, and every living monster takes a free act
/// (applied by the state seam; inert in Judged, §2).
pub const BACKLASH_POISE: u16 = 20;

/// Hold: the one non-code act. Pass the turn, recover this
/// much poise — a breather, priced well under any mend tier.
pub const HOLD_RECOVER: u16 = 4;

/// Party poise at full: the combat layer's `POISE_MAX`,
/// restated here so the battle record's rest state needs no
/// cross-module reach. The two must agree; a test pins it.
pub const POISE_MAX: u16 = crate::combat::POISE_MAX;

/// A write-in's payout at a tier, given the value read at
/// `WRITE_IN_POWER`. Full pays the value whole; Lantern
/// halves it; Glancing pays the flat glancing effect; Failed
/// pays nothing (and backlash applies — the state seam's
/// call, from the same tier).
pub fn write_in_effect(tier: Tier, value: u16) -> u16 {
    match tier {
        Tier::Full => WRITE_IN_BASE * value / 100,
        Tier::Lantern => WRITE_IN_BASE * value / 200,
        Tier::Glancing => EFFECT_GLANCING,
        Tier::Failed => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(tests_passed: bool, tests_run: u32, clippy: bool, fmt: bool) -> GateReport {
        GateReport {
            tests_passed,
            tests_run,
            tests_failed: 0,
            clippy_passed: clippy,
            timed_out: false,
            fmt_checked: true,
            fmt_passed: fmt,
            summary: String::new(),
            detail: String::new(),
        }
    }

    /// Validation: the tier table, branch for branch.
    #[test]
    fn tiers_read_off_the_report() {
        assert_eq!(tier_of(&report(true, 6, true, true)), Tier::Full);
        assert_eq!(tier_of(&report(true, 6, false, true)), Tier::Lantern);
        assert_eq!(tier_of(&report(true, 6, true, false)), Tier::Lantern);
        assert_eq!(tier_of(&report(false, 6, true, true)), Tier::Glancing);
        assert_eq!(tier_of(&report(false, 0, false, false)), Tier::Failed);
        let mut timed_out = report(false, 3, false, false);
        timed_out.timed_out = true;
        assert_eq!(tier_of(&timed_out), Tier::Failed);
    }

    /// Validation: effect magnitudes at the design's numbers.
    #[test]
    fn effects_follow_the_rubric() {
        assert_eq!(effect(Tier::Full, 40), 40);
        assert_eq!(effect(Tier::Lantern, 40), 20);
        assert_eq!(effect(Tier::Lantern, 31), 15);
        assert_eq!(effect(Tier::Glancing, 40), EFFECT_GLANCING);
        assert_eq!(effect(Tier::Failed, 40), 0);
    }

    /// Validation: the write-in pays value against its base,
    /// and the fourfold ceiling is four times the strongest
    /// authored base the pilot fields (40).
    #[test]
    fn write_in_payout_scales_with_the_filed_value() {
        assert_eq!(write_in_effect(Tier::Full, 100), 50);
        assert_eq!(write_in_effect(Tier::Full, 400), 200);
        assert_eq!(write_in_effect(Tier::Lantern, 400), 100);
        assert_eq!(write_in_effect(Tier::Glancing, 400), EFFECT_GLANCING);
        assert_eq!(write_in_effect(Tier::Failed, 400), 0);
        assert_eq!(write_in_effect(Tier::Full, WRITE_IN_VALUE_CAP), 200);
    }

    /// Adversarial: a zero base stays zero at every tier but
    /// glancing — a broken authored row cannot be rescued by
    /// a good filing, and a glancing filing always lands its
    /// flat five (the rubric's floor is the tier's, not the
    /// base's).
    #[test]
    fn zero_base_and_the_glancing_floor() {
        assert_eq!(effect(Tier::Full, 0), 0);
        assert_eq!(effect(Tier::Glancing, 0), EFFECT_GLANCING);
        assert_eq!(write_in_effect(Tier::Full, 0), 0);
    }

    /// The poise ceiling is the combat layer's, by pin.
    #[test]
    fn poise_max_agrees_with_the_combat_layer() {
        assert_eq!(POISE_MAX, crate::combat::POISE_MAX);
    }
}

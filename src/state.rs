//! The campaign state machine and the save format.
//!
//! One `Expedition` value holds the whole descent: Floor 1's five
//! chambers, the FOE, the codex, the pack, the log, the player's
//! editor draft, and their settings. Every transition validates
//! before it commits — a refused transition returns the vault's
//! wording and leaves the published state untouched. The save is a
//! single portable JSON file (magic + version header, fixed field
//! order): a save's records are indistinguishable by platform, and
//! a save that breaks an invariant of the design is refused as
//! corrupt rather than repaired by guessing.
//!
//! Resolution model (design §5.4): chambers move UNWORKED →
//! DIAGNOSED → REPAIRED on assembled proof; the FOE moves STANDING
//! → EXPOSED → FALLEN. The strike is a deliberate two-step act and
//! is impossible without complete proof.

use serde::{Deserialize, Serialize};

use crate::combat::{
    CombatRecord, FightEffect, FightEvent, FightSnapshot, StrikeContext, apply_event,
    strike_for_gate,
};
use crate::content::{
    ADMISSION_SERVICES, BEASTS, BRASS_EYE_STONE, FOE_ADMISSIONS, FOE_CHALLENGE, GATE_SCAFFOLD,
    GATE2_SCAFFOLD, GATEHOUSE_KEY, HERALD_LETTERS, ICE_STONE, INTERNERS_HOARD, LANTERN_STONE,
    LEASES_INITIAL, LENS_STONE, LOCKHEART_PAIR, LOCKHEART_STONE, PACK_ITEMS, PLACARDS, PLANK_STONE,
    PLUGIN_MENAGERIE, PLUMB_LINE, ROSTER_GROUPS, VEILWALKERS_BUFFER,
};
use crate::core::{CombatMode, SAVE_FORMAT_VERSION, SAVE_MAGIC, SaveError, Settings, TextScale};
use crate::puzzles::{
    RecordKind, bound_exact, bound_missing, bound_unjustified, collar_route_ok,
    collision_reading_ok, day_plan_overlap, errand_choice_ok, foe_card_repaired, foe_census,
    foe_uncopiable_rows, foe2_disagreement_row, foe2_row_disagrees, hunt_complete,
    identification_ok, judge_placards, kennel_choice_ok, lease_chain_problem, packing_problems,
    reconciled_toll, record_fits_slot, registry_bars_ok, run_delivery, trick_charter_ok,
};

/// Most bytes of editor draft a save will carry.
pub const MAX_EDITOR_BYTES: usize = 128 * 1024;

/// A chamber's resolution state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ChamberState {
    /// No proof assembled yet.
    Unworked,
    /// Proof assembled and filed; the repair may be struck.
    Diagnosed,
    /// Repaired. The chamber's square fills on the chart.
    Repaired,
}

/// The FOE's state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum FoeState {
    /// Standing: unaudited, or the audit incomplete.
    Standing,
    /// Exposed: the census proof is complete; the seam is shown.
    Exposed,
    /// Fallen: the strike landed; stone and loot are awarded.
    Fallen,
}

/// The two-step strike's phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum StrikePhase {
    /// The seal sleeps.
    Idle,
    /// The seal is pressed; one deliberate confirmation remains.
    Armed,
}

/// A refused transition, worded for the player. The state that was
/// refused against is never mutated.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Refusal(pub String);

impl Refusal {
    /// The refusal's wording.
    pub fn message(&self) -> String {
        self.0.clone()
    }
}

/// A chamber's work-in-progress: the player's current attempt plus
/// which proof slots stand filled. Plain data, saved verbatim.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ChamberWork {
    /// C1: holder bitmask per item (bit per porter).
    pub assignments: Vec<u8>,
    /// C1: the toll candidate chosen, as an index.
    pub toll_choice: Option<usize>,
    /// C1: the packing slot stands filled.
    pub packing_ok: bool,
    /// C1: the toll slot stands filled.
    pub toll_ok: bool,
    /// C2: candidate block index per person.
    pub picks: Vec<u8>,
    /// C3: the three leases as `[start, end]` pairs.
    pub leases: Vec<[i32; 2]>,
    /// C4: the delivery has been run.
    pub ran: bool,
    /// C4: the second room was committed too.
    pub commit_second: bool,
    /// C4: record kinds produced (0 kept, 1 kept-second, 2 restored).
    pub records: Vec<u8>,
    /// C4: which record fills the kept slot.
    pub slot_kept: Option<usize>,
    /// C4: which record fills the restored slot.
    pub slot_restored: Option<usize>,
    /// C5: judgement per placard (`true` = judged legal).
    pub judgements: Vec<Option<bool>>,
    /// C5: placards the yard's gate marked wrong at the last facing.
    pub wrong_marks: Vec<usize>,
}

impl ChamberWork {
    /// The starting work for a chamber, as the flawed plans stand.
    fn initial(chamber: usize) -> Self {
        let mut work = ChamberWork {
            assignments: Vec::new(),
            toll_choice: None,
            packing_ok: false,
            toll_ok: false,
            picks: Vec::new(),
            leases: Vec::new(),
            ran: false,
            commit_second: false,
            records: Vec::new(),
            slot_kept: None,
            slot_restored: None,
            judgements: Vec::new(),
            wrong_marks: Vec::new(),
        };
        match chamber {
            0 => {
                work.assignments = PACK_ITEMS
                    .iter()
                    .map(|item| {
                        item.initial_holders
                            .iter()
                            .fold(0u8, |mask, p| mask | (1 << p))
                    })
                    .collect();
            }
            1 => work.picks = vec![0; 5],
            2 => {
                work.leases = LEASES_INITIAL.iter().map(|(s, e)| [*s, *e]).collect();
            }
            4 => work.judgements = vec![None; PLACARDS.len()],
            _ => {}
        }
        work
    }
}

/// A Floor 2 chamber's work-in-progress: the player's current
/// attempt. Plain data, saved verbatim; fields arrive chamber by
/// chamber as their steps land, each serde-defaulted so saves
/// written before a field existed load whole.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor2Work {
    /// C1: the charter candidate chosen, as an index into
    /// `CHARTER_CANDIDATES`.
    pub charter_choice: Option<usize>,
    /// C1: the charter slot stands filled.
    pub charter_ok: bool,
    /// C1: both performances have been watched.
    pub watched: bool,
    /// C1: the beast identified as the blind run's body, as an
    /// index into `TRICK_PERFORMERS`.
    pub run_choice: Option<usize>,
    /// C1: the identification slot stands filled.
    pub run_ok: bool,
    /// C2: the player's revised bounds, per stable service, as
    /// bitmasks over `STABLE_SIGILS`; a missing entry stands at
    /// the stable's posted (over-strict) bound.
    #[serde(default)]
    pub bound_masks: Vec<u8>,
    /// C2: every service's bound stands exact.
    #[serde(default)]
    pub bounds_ok: bool,
    /// C3: both kennels' deliveries have been run and read.
    #[serde(default)]
    pub ran_deliveries: bool,
    /// C3: the errand named as the one that runs contorted at the
    /// kennel that chooses its own kind, as an index into
    /// `ERRANDS`.
    #[serde(default)]
    pub errand_choice: Option<usize>,
    /// C3: the errand slot stands filled.
    #[serde(default)]
    pub errand_ok: bool,
    /// C3: the kennel named as running that errand naturally, as
    /// an index into `KENNELS`.
    #[serde(default)]
    pub kennel_choice: Option<usize>,
    /// C3: the kennel slot stands filled.
    #[serde(default)]
    pub kennel_ok: bool,
    /// C4: the Dawn Round has been driven through the Wide Door.
    #[serde(default)]
    pub drove_round: bool,
    /// C4: the bar named for each barred beast, keyed by the
    /// barred beasts in book order, as indices into `BAR_REASONS`.
    #[serde(default)]
    pub bar_choices: Vec<Option<usize>>,
    /// C4: every barred beast's bar stands correctly named.
    #[serde(default)]
    pub bars_ok: bool,
    /// C5: the joining route chosen, as an index into
    /// `COLLAR_ROUTES`.
    #[serde(default)]
    pub route_choice: Option<usize>,
    /// C5: the route slot stands filled.
    #[serde(default)]
    pub route_ok: bool,
    /// C5: the reading of the staged collision the player holds
    /// to, as an index into `COLLISION_READINGS`.
    #[serde(default)]
    pub collision_choice: Option<usize>,
    /// C5: the reading slot stands filled.
    #[serde(default)]
    pub collision_ok: bool,
}

/// One Floor 2 chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor2ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// The deepest hint rung viewed for this chamber (0 = none).
    pub hints_used: u8,
    /// The facet: earned by a repair at full standard (rung ≤ 3).
    pub facet: bool,
    /// The work in progress.
    #[serde(default)]
    pub work: Floor2Work,
}

/// The Floor 2 FOE's progress: the audit arc.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor2FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// Per admission service: the audit has read this service's bound.
    pub audited: Vec<bool>,
    /// The Lens stands calibrated against the roster.
    pub calibrated: bool,
    /// The roster crate has passed the cargo gate.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// The audit has been taken: the desk's table stands open.
    /// Serde-defaulted: saves written before the FOE landed load
    /// with the table closed.
    #[serde(default)]
    pub audit_taken: bool,
    /// Per audit row, on the FOE's own admission table: the
    /// beast's sigils stand exhibited against its post's bound.
    /// Serde-defaulted; a short record reads as rows unexhibited.
    #[serde(default)]
    pub audit_exhibited: Vec<bool>,
    /// The admission the player names as the one whose slip and
    /// sigils disagree. Serde-defaulted.
    #[serde(default)]
    pub disagreement: Option<usize>,
    /// The player's Admission Desk draft. Serde-defaulted.
    #[serde(default)]
    pub editor_code: String,
    /// The Desk draft has been taken up: once true, an empty
    /// draft is an emptied draft, not an untouched one, and the
    /// scaffold never stands back up in its place. Serde-defaulted.
    #[serde(default)]
    pub editor_started: bool,
    /// The last gate verdict on the Desk, one line, kept for the
    /// gate record. Serde-defaulted.
    #[serde(default)]
    pub gate_record: Option<String>,
}

/// One chamber of Floor 3: state and work in progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor3ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// The deepest hint rung viewed for this chamber (0 = none).
    pub hints_used: u8,
    /// The facet: earned by a repair at full standard (rung ≤ 3).
    pub facet: bool,
    /// The work in progress.
    #[serde(default)]
    pub work: GatehouseWork,
}

/// Floor 3's chamber work record. Fields land with their
/// chambers (FLOOR3-BRIEF steps 2–4), each serde-defaulted so
/// saves written by earlier steps load whole.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GatehouseWork {
    /// Chambers 1–2: the desk/belt charter has been read.
    #[serde(default)]
    pub watched: bool,
    /// Chamber 1: the pair chosen for each report, by report.
    #[serde(default)]
    pub pair_choices: [Option<usize>; 4],
    /// Chamber 2: the portioner's setting.
    #[serde(default)]
    pub portion_choice: Option<usize>,
    /// Chamber 2: the joiner's setting.
    #[serde(default)]
    pub dedup_choice: Option<usize>,
    /// Chamber 2: the gate's setting.
    #[serde(default)]
    pub halt_choice: Option<usize>,
    /// Chamber 3: the verdict for each ledger entry
    /// (0 = named refusal, 1 = the shout stands).
    #[serde(default)]
    pub shout_choices: [Option<usize>; 4],
    /// Chamber 3: the invariant named for each entry.
    #[serde(default)]
    pub invariant_choices: [Option<usize>; 4],
    /// Chamber 4: each slip's stage on the rail (0 unaddressed,
    /// 1 addressed, 2 bodied, 3 sealed, 4 returns tray). The
    /// authored starts live in the manual `Default` below.
    #[serde(default)]
    pub slip_stages: [u8; 3],
    /// Chamber 5: the verdict chosen for each Guideline line.
    #[serde(default)]
    pub checklist_choices: [Option<usize>; 5],
    /// Chamber 5: the reason named for the not-applicable line.
    #[serde(default)]
    pub na_reason: Option<usize>,
    /// Chamber 5: the oldest-road stamp chosen.
    #[serde(default)]
    pub msrv_choice: Option<usize>,
    /// Chamber 5: the amendment rite's stage (0–3).
    #[serde(default)]
    pub rite_stage: u8,
}

impl Default for GatehouseWork {
    fn default() -> Self {
        Self {
            watched: false,
            pair_choices: [None; 4],
            portion_choice: None,
            dedup_choice: None,
            halt_choice: None,
            shout_choices: [None; 4],
            invariant_choices: [None; 4],
            // The rail's authored arrivals: the key request
            // unaddressed, the tally and the stranger's slip
            // addressed (content::REQUEST_SLIPS).
            slip_stages: [0, 1, 1],
            checklist_choices: [None; 5],
            na_reason: None,
            msrv_choice: None,
            rite_stage: 0,
        }
    }
}

/// The Floor 3 FOE's progress: the release arc. The slate, the
/// rite, the three lanterns, and the draft land with the FOE
/// step; the gate record stands from the scaffolding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor3FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The release crate has passed the third cargo gate.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// The log-slate has been taken up (and the FOE Exposed).
    #[serde(default)]
    pub slate_taken: bool,
    /// The verdict per slate entry (0 = it ran, 1 = never ran).
    #[serde(default)]
    pub slate_choices: [Option<usize>; 3],
    /// The slate stands reconciled.
    #[serde(default)]
    pub slate_done: bool,
    /// The oldest-road stamp chosen in the Release room.
    #[serde(default)]
    pub stamp_choice: Option<usize>,
    /// The amendment rite's stage in the Release room (0–3).
    #[serde(default)]
    pub rite_stage: u8,
    /// The three lanterns, lit by doing: format, lint, tests.
    #[serde(default)]
    pub lanterns: [bool; 3],
    /// The player's Release draft, once the editor touches it.
    #[serde(default)]
    pub draft: Option<String>,
    /// The editor has been opened (an emptied draft is a
    /// started draft, not an untouched one).
    #[serde(default)]
    pub editor_started: bool,
    /// The third gate's last summary, for the record view.
    #[serde(default)]
    pub gate_record: Option<String>,
}
/// Floor 3's whole progress record: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor3Progress {
    /// The five chambers, in design order.
    pub chambers: Vec<Floor3ChamberProgress>,
    /// The FOE.
    pub foe: Floor3FoeProgress,
    /// The deepest hint rung viewed for the FOE.
    pub foe_hints_used: u8,
}

impl Floor3Progress {
    /// A fresh Floor 3: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor3ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: GatehouseWork::default(),
                })
                .collect(),
            foe: Floor3FoeProgress {
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                slate_taken: false,
                slate_choices: [None; 3],
                slate_done: false,
                stamp_choice: None,
                rite_stage: 0,
                lanterns: [false; 3],
                draft: None,
                editor_started: false,
                gate_record: None,
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor3Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// One chamber of Floor 4: state and work in progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor4ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// The deepest hint rung viewed for this chamber (0 = none).
    pub hints_used: u8,
    /// The facet: earned by a repair at full standard (rung ≤ 3).
    pub facet: bool,
    /// The work in progress.
    #[serde(default)]
    pub work: FoundationWork,
}

/// Floor 4's chamber work record. Fields land with their
/// chambers (FLOOR4-BRIEF steps 2–4), each serde-defaulted so
/// saves written by earlier steps load whole.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FoundationWork {
    /// Chambers 1–5: the chamber's charter has been read.
    #[serde(default)]
    pub watched: bool,
    /// Chamber 1: the size committed to the slate, per stone.
    #[serde(default)]
    pub pred_size: [Option<u32>; 6],
    /// Chamber 1: the alignment committed, per stone.
    #[serde(default)]
    pub pred_align: [Option<u32>; 6],
    /// Chamber 1: the line has dropped on this stone.
    #[serde(default)]
    pub measured: [bool; 6],
    /// Chamber 1: the annotation chosen for a surprise.
    #[serde(default)]
    pub annotate: [Option<usize>; 6],
    /// Chamber 2: the wall's seating, in order.
    #[serde(default)]
    pub wall_order: Vec<u8>,

    /// Chamber 3: the encoding chosen per crest.
    #[serde(default)]
    pub crest_choices: [Option<usize>; 3],
    /// Chamber 3: the line has measured this crest's choice.
    #[serde(default)]
    pub crest_proven: [bool; 3],
    /// Chamber 4: the wall's seating, in order.
    #[serde(default)]
    pub treaty_order: Vec<u8>,
    /// Chamber 4: the line has dropped on the seated wall.
    #[serde(default)]
    pub treaty_proven: bool,
    /// Chamber 4: the final seat's promise as it currently
    /// stands — the book's naive figure until amended.
    #[serde(default = "default_final_promise")]
    pub final_promise: u32,
    /// Chamber 5: each hollow stone's filling (0 empty,
    /// 1 the whole number, 2 the ratio).
    #[serde(default)]
    pub fillings: [u8; 2],
    /// Chamber 5: the mason's tag per stone (0 untagged,
    /// 1 number, 2 ratio) — kept only in the mason's head.
    #[serde(default)]
    pub tags: [u8; 2],
    /// Chamber 5: the blank stone's cells, filled one by one.
    #[serde(default)]
    pub blank_cells: [bool; 4],
    /// Chamber 5: the blank has been used whole.
    #[serde(default)]
    pub blank_used: bool,
    /// Chamber 5: the referee's catches of a part-filled use.
    #[serde(default)]
    pub referee_catches: u32,
}

/// Chamber 4's final promise starts at the treaty book's
/// naive figure; the player amends it at the wall.
fn default_final_promise() -> u32 {
    crate::content::TREATY_PROMISES[3]
}

impl Default for FoundationWork {
    fn default() -> Self {
        FoundationWork {
            watched: false,
            pred_size: [None; 6],
            pred_align: [None; 6],
            measured: [false; 6],
            annotate: [None; 6],
            wall_order: Vec::new(),
            crest_choices: [None; 3],
            crest_proven: [false; 3],
            treaty_order: Vec::new(),
            treaty_proven: false,
            final_promise: default_final_promise(),
            fillings: [0; 2],
            tags: [0; 2],
            blank_cells: [false; 4],
            blank_used: false,
            referee_catches: 0,
        }
    }
}

/// The Floor 4 FOE's progress: the crooked foundation's arc.
/// The book, the re-survey, and the two re-cuts land with the
/// FOE step; the gate record stands from the scaffolding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor4FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The re-cut has been verified by the line — this FOE's
    /// standing-gate mark (its gate is the line itself).
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// The dimension book has been taken down (and the
    /// Foundation stands Exposed).
    #[serde(default)]
    pub book_taken: bool,
    /// The line has dropped on this book entry's stone.
    #[serde(default)]
    pub measured: [bool; 5],
    /// This entry stands exhibited beside its true value.
    #[serde(default)]
    pub exhibited: [bool; 5],
    /// The foreign re-cut's seating, in order.
    #[serde(default)]
    pub foreign_order: Vec<u8>,
    /// The line has verified the foreign set.
    #[serde(default)]
    pub foreign_proven: bool,
    /// The free re-cut's seating, in order.
    #[serde(default)]
    pub free_order: Vec<u8>,
    /// The line has verified the free set at its budget.
    #[serde(default)]
    pub free_proven: bool,
}

/// Floor 4's whole progress record: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor4Progress {
    /// The five chambers, in design order.
    pub chambers: Vec<Floor4ChamberProgress>,
    /// The FOE.
    pub foe: Floor4FoeProgress,
    /// The deepest hint rung viewed for the FOE.
    pub foe_hints_used: u8,
}

impl Floor4Progress {
    /// A fresh Floor 4: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor4ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: FoundationWork::default(),
                })
                .collect(),
            foe: Floor4FoeProgress {
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                book_taken: false,
                measured: [false; 5],
                exhibited: [false; 5],
                foreign_order: Vec::new(),
                foreign_proven: false,
                free_order: Vec::new(),
                free_proven: false,
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor4Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// The work inside one Lockheart chamber. Fields land with
/// their chambers; the demonstration flag is here from the
/// scaffolding, like its elders'.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockWork {
    /// The demonstration has been watched.
    #[serde(default)]
    pub watched: bool,
    /// Chamber 1: the scripted day's operations, walked.
    #[serde(default)]
    pub day_walked: [bool; 6],
    /// Chamber 1: the bell struck — the machine refused the
    /// exclusive opening on the record.
    #[serde(default)]
    pub bell_struck: bool,
    /// Chamber 2: the brazier's five calls, made.
    #[serde(default)]
    pub calls: [bool; 5],
    /// Chamber 3: the spin bound (0 = unset, else 1..=9).
    #[serde(default)]
    pub spin_bound: u8,
    /// Chamber 3: the heart gave up honestly at its bound.
    #[serde(default)]
    pub gave_up: bool,
    /// Chamber 3: the recorded ordering per claim (0 =
    /// unrecorded, else the candidate index + 1) —
    /// provisional, judged on Floor 7 (DS-7).
    #[serde(default)]
    pub spin_annotations: [u8; 4],
    /// Chamber 4: the submitted census, [free, shared,
    /// exclusive].
    #[serde(default)]
    pub census: [u8; 3],
    /// Chamber 4: the slate judged the census true.
    #[serde(default)]
    pub census_judged: bool,
    /// Chamber 5: the cell kind chosen per datum (0 =
    /// unhoused, else the kind index + 1).
    #[serde(default)]
    pub choices: [u8; 3],
    /// Chamber 5: the sentence written per datum's door
    /// (0 = unwritten, else the sentence index + 1).
    #[serde(default)]
    pub invariants: [u8; 3],
}

/// Floor 6, one chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor6ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// Hint rungs consumed (4 forfeits the facet).
    pub hints_used: u8,
    /// The facet rides with the repair.
    pub facet: bool,
    /// The chamber's work record.
    pub work: LockWork,
}

/// Floor 6, the FOE's progress: the Heart Locked Twice.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor6FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The safety case is assembled.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// The staff's exhibits, in its order: the census, the
    /// worked day, the torn reading.
    #[serde(default)]
    pub exhibits: [bool; 3],
    /// The model-loom's four interleavings, walked.
    #[serde(default)]
    pub loom_walked: [bool; 4],
    /// The staff's rewritten issue-rule card, line by line.
    #[serde(default)]
    pub card_lines: [u8; 3],
}

/// The whole of Floor 6: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor6Progress {
    /// The five chambers.
    pub chambers: Vec<Floor6ChamberProgress>,
    /// The FOE record.
    pub foe: Floor6FoeProgress,
    /// Hint rungs spent on the FOE.
    pub foe_hints_used: u8,
}

impl Floor6Progress {
    /// A fresh Floor 6: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor6ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: LockWork::default(),
                })
                .collect(),
            foe: Floor6FoeProgress {
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                exhibits: [false; 3],
                loom_walked: [false; 4],
                card_lines: [0; 3],
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor6Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// The work inside one Loom chamber. Fields land with
/// their chambers; the demonstration flag is here from the
/// scaffolding, like its elders'.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoomWork {
    /// The demonstration has been watched.
    #[serde(default)]
    pub watched: bool,
    /// Chamber 1: each thread's posted join slot
    /// (0 = unassigned, 1..=6).
    #[serde(default)]
    pub join_order: [u8; 6],
    /// Chamber 1: the judge has stamped the order.
    #[serde(default)]
    pub scoped: bool,
    /// Chamber 2: each tool's posted seal
    /// (0 = unsealed, 1 = Send, 2 = Sync, 3 = Neither).
    #[serde(default)]
    pub seals: [u8; 6],
    /// Chambers 2 and 4: the judge has stamped the work.
    #[serde(default)]
    pub judged: bool,
    /// Chamber 3: the five candidate edges, chalked or not.
    #[serde(default)]
    pub edges: [bool; 5],
    /// Chamber 3: the marked weakened claim
    /// (0 = unmarked, 1..=4 = the claim).
    #[serde(default)]
    pub weak_marked: u8,
    /// Chamber 3: the stale tide has been found by its
    /// witness.
    #[serde(default)]
    pub stale_found: bool,
    /// Chamber 3: the keeper has graded the wall.
    #[serde(default)]
    pub graded: bool,
    /// Chamber 4: the eight foretellings of the book's
    /// script (0 = unforetold).
    #[serde(default)]
    pub predictions: [u8; 8],
    /// Chamber 5: the six verdicts (0 = unentered,
    /// 1 = linearizable, 2 = not).
    #[serde(default)]
    pub verdicts: [u8; 6],
    /// Chamber 5: the named witness pair
    /// (0 = unnamed, 1..=3 = the pair).
    #[serde(default)]
    pub witness: u8,
}

/// Floor 7, one chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor7ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// Hint rungs consumed (4 forfeits the facet).
    pub hints_used: u8,
    /// The facet rides with the repair.
    pub facet: bool,
    /// The chamber's work record.
    pub work: LoomWork,
}

/// Floor 7, the FOE's progress: the Loom of Many Hands.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor7FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The safety case is assembled.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// Exhibits demonstrated, in her order.
    #[serde(default)]
    pub exhibits: [bool; 3],
    /// The waits-for chart's edges, drawn or not.
    #[serde(default)]
    pub edges: [bool; 4],
    /// The deadlocking interleaving has been run on the
    /// model loom.
    #[serde(default)]
    pub loom_run: bool,
    /// The queue's stated loads, walked or not.
    #[serde(default)]
    pub loads: [bool; 3],
    /// The at-capacity exhibit has been shown.
    #[serde(default)]
    pub pressure: bool,
    /// The posted order: per-claimable rank
    /// (0 = unranked, 1..=4).
    #[serde(default)]
    pub order: [u8; 4],
}

/// The whole of Floor 7: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor7Progress {
    /// The five chambers.
    pub chambers: Vec<Floor7ChamberProgress>,
    /// The FOE record.
    pub foe: Floor7FoeProgress,
    /// Hint rungs spent on the FOE.
    pub foe_hints_used: u8,
}

impl Floor7Progress {
    /// A fresh Floor 7: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor7ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: LoomWork::default(),
                })
                .collect(),
            foe: Floor7FoeProgress {
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                exhibits: [false; 3],
                edges: [false; 4],
                loom_run: false,
                loads: [false; 3],
                pressure: false,
                order: [0; 4],
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor7Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// The work inside one Hour chamber. Fields land with
/// their chambers; the demonstration flag is here from the
/// scaffolding, like its elders'.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct HourWork {
    #[serde(default)]
    pub ledger: [u8; 6],
    #[serde(default)]
    pub parts: [u8; 4],
    #[serde(default)]
    pub trial_walked: bool,
    #[serde(default)]
    pub roster: [u8; 12],
    #[serde(default)]
    pub judged: bool,
    #[serde(default)]
    pub polls: [u8; 5],
    #[serde(default)]
    pub rung: bool,
    #[serde(default)]
    pub torn: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub moved: bool,
    /// The demonstration has been watched.
    #[serde(default)]
    pub watched: bool,
}

/// Floor 8, one chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor8ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// Hint rungs consumed (4 forfeits the facet).
    pub hints_used: u8,
    /// The facet rides with the repair.
    pub facet: bool,
    /// The chamber's work record.
    pub work: HourWork,
}

/// Floor 8, the FOE's progress: the Suspended Hour.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor8FoeProgress {
    #[serde(default)]
    pub exhibits: [bool; 3],
    #[serde(default)]
    pub predictions: [Vec<u8>; 4],
    #[serde(default)]
    pub unsequenced: Option<usize>,
    #[serde(default)]
    pub policy_seen: bool,
    #[serde(default)]
    pub pressure: u8,
    #[serde(default)]
    pub card_lines: [u8; 3],
    #[serde(default)]
    pub signal_seal: u8,
    #[serde(default)]
    pub signal_generation: u8,
    #[serde(default)]
    pub page: u8,
    #[serde(default)]
    pub selected: u8,
    /// Resolution state.
    pub state: FoeState,
    /// The safety case is assembled.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
}

/// The whole of Floor 8: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor8Progress {
    /// The five chambers.
    pub chambers: Vec<Floor8ChamberProgress>,
    /// The FOE record.
    pub foe: Floor8FoeProgress,
    /// Hint rungs spent on the FOE.
    pub foe_hints_used: u8,
}

impl Floor8Progress {
    /// A fresh Floor 8: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor8ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: HourWork::default(),
                })
                .collect(),
            foe: Floor8FoeProgress {
                exhibits: [false; 3],
                predictions: std::array::from_fn(|_| Vec::new()),
                unsequenced: None,
                policy_seen: false,
                pressure: 0,
                card_lines: [0; 3],
                signal_seal: 0,
                signal_generation: 0,
                page: 0,
                selected: 0,
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor8Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Floor 9 — The Hoard Beneath. Work fields arrive with their chambers.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct HoardWork {
    #[serde(default)]
    pub watched: bool,
    #[serde(default)]
    pub predictions: [[u8; 2]; 8],
    #[serde(default)]
    pub judged: bool,
    #[serde(default)]
    pub slots: [u8; 6],
    #[serde(default)]
    pub nexts: [u8; 6],
    #[serde(default)]
    pub probes: [u8; 5],
    #[serde(default)]
    pub flood_cost: u8,
    #[serde(default)]
    pub predicted: u8,
    #[serde(default)]
    pub misses_explained: [bool; 10],
    #[serde(default)]
    pub ran: bool,
    #[serde(default)]
    pub steward_missed: bool,
    #[serde(default)]
    pub blocks: [u8; 8],
    #[serde(default)]
    pub suite_walked: bool,
    #[serde(default)]
    pub last_mile: u8,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor9ChamberProgress {
    #[serde(default = "floor9_unworked")]
    pub state: ChamberState,
    #[serde(default)]
    pub hints_used: u8,
    #[serde(default)]
    pub facet: bool,
    #[serde(default)]
    pub work: HoardWork,
}
fn floor9_unworked() -> ChamberState {
    ChamberState::Unworked
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor9FoeProgress {
    #[serde(default)]
    pub exhibits: [bool; 3],
    #[serde(default)]
    pub classes: [u8; 6],
    #[serde(default)]
    pub census: Option<crate::puzzles::Stamped<u32>>,
    #[serde(default)]
    pub trials: [bool; 3],
    #[serde(default)]
    pub adversaries: [bool; 3],
    #[serde(default)]
    pub reissued: [Option<crate::puzzles::Stamped<u32>>; 3],
    #[serde(default)]
    pub stamps: [u8; 3],
    #[serde(default)]
    pub pressure: u8,
    #[serde(default)]
    pub page: u8,
    #[serde(default = "floor9_standing")]
    pub state: FoeState,
    #[serde(default)]
    pub gate_passed: bool,
    #[serde(default = "floor9_idle")]
    pub strike: StrikePhase,
    #[serde(default)]
    pub fallen_date: Option<String>,
}
fn floor9_standing() -> FoeState {
    FoeState::Standing
}
fn floor9_idle() -> StrikePhase {
    StrikePhase::Idle
}
impl Default for Floor9FoeProgress {
    fn default() -> Self {
        Self {
            exhibits: [false; 3],
            classes: [0; 6],
            census: None,
            trials: [false; 3],
            adversaries: [false; 3],
            reissued: std::array::from_fn(|_| None),
            stamps: [0; 3],
            pressure: 0,
            page: 0,
            state: FoeState::Standing,
            gate_passed: false,
            strike: StrikePhase::Idle,
            fallen_date: None,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor9Progress {
    #[serde(default = "floor9_chambers")]
    pub chambers: Vec<Floor9ChamberProgress>,
    #[serde(default)]
    pub foe: Floor9FoeProgress,
    #[serde(default)]
    pub foe_hints_used: u8,
}
fn floor9_chambers() -> Vec<Floor9ChamberProgress> {
    (0..5)
        .map(|_| Floor9ChamberProgress {
            state: ChamberState::Unworked,
            hints_used: 0,
            facet: false,
            work: HoardWork::default(),
        })
        .collect()
}
impl Floor9Progress {
    pub fn new() -> Self {
        Self {
            chambers: floor9_chambers(),
            foe: Floor9FoeProgress::default(),
            foe_hints_used: 0,
        }
    }
}
impl Default for Floor9Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Floor 10 — The Treaty of Two Tongues. Work fields
/// arrive with their chambers.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TreatyWork {
    /// C1: the exhibit has been read.
    #[serde(default)]
    pub watched: bool,
    /// C1: the round trip — value walked across [0] and back [1].
    #[serde(default)]
    pub crossed: [bool; 2],
    /// C1: the layout statement asserted on each side (index into
    /// content::TREATY_LAYOUT_STATEMENTS).
    #[serde(default)]
    pub layouts: [u8; 2],
    /// C2: the offsets claimed for the stone's four fields.
    #[serde(default)]
    pub offsets: [u8; 4],
    /// C2: the mis-cut twin's failure has been walked.
    #[serde(default)]
    pub twin_failed: bool,
    /// C2: the stone has been judged.
    #[serde(default)]
    pub judged: bool,
    /// C3: the outcome assigned to each of the five callbacks
    /// (0 returned, 1 treaty error, 2 contained panic).
    #[serde(default)]
    pub outcomes: [u8; 5],
    /// C3: the unpriced callback has been priced.
    #[serde(default)]
    pub priced: bool,
    /// C4: the clause chosen for each of the three goods.
    #[serde(default)]
    pub terms: [u8; 3],
    /// C5: the manifest has been regenerated from the treaty.
    #[serde(default)]
    pub regenerated: bool,
    /// C5: the wrapper part placed in each of the three slots.
    #[serde(default)]
    pub wrapper: [u8; 3],
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor10ChamberProgress {
    #[serde(default = "floor10_unworked")]
    pub state: ChamberState,
    #[serde(default)]
    pub work: TreatyWork,
    #[serde(default)]
    pub hints_used: u8,
    #[serde(default)]
    pub facet: bool,
}
fn floor10_unworked() -> ChamberState {
    ChamberState::Unworked
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor10FoeProgress {
    #[serde(default)]
    pub exhibits: [bool; 3],
    #[serde(default)]
    pub trials: [bool; 3],
    /// The declared kind assigned to each of the six crossings.
    #[serde(default)]
    pub sort: [u8; 6],
    #[serde(default = "floor10_standing")]
    pub state: FoeState,
    #[serde(default)]
    pub gate_passed: bool,
    #[serde(default = "floor10_idle")]
    pub strike: StrikePhase,
    #[serde(default)]
    pub fallen_date: Option<String>,
}

fn floor10_standing() -> FoeState {
    FoeState::Standing
}

fn floor10_idle() -> StrikePhase {
    StrikePhase::Idle
}

impl Default for Floor10FoeProgress {
    fn default() -> Self {
        Self {
            exhibits: [false; 3],
            trials: [false; 3],
            sort: [0; 6],
            state: FoeState::Standing,
            gate_passed: false,
            strike: StrikePhase::Idle,
            fallen_date: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor10Progress {
    #[serde(default = "floor10_chambers")]
    pub chambers: Vec<Floor10ChamberProgress>,
    #[serde(default)]
    pub foe: Floor10FoeProgress,
    #[serde(default)]
    pub foe_hints_used: u8,
}

fn floor10_chambers() -> Vec<Floor10ChamberProgress> {
    (0..5)
        .map(|_| Floor10ChamberProgress {
            state: ChamberState::Unworked,
            work: TreatyWork::default(),
            hints_used: 0,
            facet: false,
        })
        .collect()
}

impl Floor10Progress {
    pub fn new() -> Self {
        Self {
            chambers: floor10_chambers(),
            foe: Floor10FoeProgress::default(),
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor10Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// The work inside one Veilworks chamber. Fields land with
/// their chambers; the demonstration flag is here from the
/// scaffolding, like its elders'.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct VeilWork {
    /// The demonstration has been watched.
    #[serde(default)]
    pub watched: bool,
    /// Chamber 1: the six cards have been read.
    #[serde(default)]
    pub cards_read: [bool; 6],
    /// Chamber 1: steps resolved (walked or refused), 0..=6.
    #[serde(default)]
    pub walked: usize,
    /// Chamber 1: the cracked stone has been refused by name.
    #[serde(default)]
    pub refused: bool,
    /// Chamber 2: the eight calls (0 uncalled, 1 sound,
    /// 2 unsound).
    #[serde(default)]
    pub predictions: [u8; 8],
    /// Chamber 2: the referee has stamped the calls.
    #[serde(default)]
    pub judged: bool,
    /// Chamber 2: per-miss annotation (the deciding rule).
    #[serde(default)]
    pub annotations: [Option<usize>; 8],
    /// Chamber 5: this station has been under the lens.
    #[serde(default)]
    pub lensed: [bool; 6],
    /// Chamber 5: the verdict entered per station (0
    /// unentered, 1 sound, 2 faulted).
    #[serde(default)]
    pub verdicts: [u8; 6],
    /// Chamber 5: the contract showing on each station's
    /// card (only a faulted station's card is judged).
    #[serde(default)]
    pub cards: [u8; 6],
    /// Chamber 3: the chosen phrasing per line, per tool.
    #[serde(default)]
    pub card_lines: [[u8; 3]; 4],
    /// Chamber 4: the chosen seam (words from the left end).
    #[serde(default)]
    pub split: u8,
    /// Chamber 4: the beam stands seamed at the split.
    #[serde(default)]
    pub seamed: bool,
    /// Chamber 4: the referee's over-reach was refused.
    #[serde(default)]
    pub access_refused: bool,
    /// Chamber 4: each half has been worked.
    #[serde(default)]
    pub worked: [bool; 2],
    /// Chamber 4: each half has been dropped, in order.
    #[serde(default)]
    pub dropped: [bool; 2],
}

/// Floor 5, one chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor5ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// Hint rungs consumed (4 forfeits the facet).
    pub hints_used: u8,
    /// The facet rides with the repair.
    pub facet: bool,
    /// The chamber's work record.
    pub work: VeilWork,
}

/// Floor 5, the FOE's progress: the Thing Behind the Veil.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor5FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The safety case is assembled.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
    /// The trace's exhibits, in the referee's order: the
    /// live loan, the growth, the lens's verdict.
    #[serde(default)]
    pub exhibits: [bool; 3],
    /// The referee's five standing-gate cases, walked.
    #[serde(default)]
    pub walked: [bool; 5],
    /// The beam's rewritten contract card, line by line.
    #[serde(default)]
    pub card: [u8; 3],
}

/// The whole of Floor 5: five chambers and the FOE.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor5Progress {
    /// The five chambers.
    pub chambers: Vec<Floor5ChamberProgress>,
    /// The FOE record.
    pub foe: Floor5FoeProgress,
    /// Hint rungs spent on the FOE.
    pub foe_hints_used: u8,
}

impl Floor5Progress {
    /// A fresh Floor 5: chambers unworked, the FOE standing.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor5ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: VeilWork::default(),
                })
                .collect(),
            foe: Floor5FoeProgress {
                state: FoeState::Standing,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                exhibits: [false; 3],
                walked: [false; 5],
                card: [0; 3],
            },
            foe_hints_used: 0,
        }
    }
}

impl Default for Floor5Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Floor 2's whole progress record: five chambers, the FOE, the
/// admissions ledger, and the roster board's view state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor2Progress {
    /// The five chambers, in design order.
    pub chambers: Vec<Floor2ChamberProgress>,
    /// The FOE.
    pub foe: Floor2FoeProgress,
    /// The deepest hint rung viewed for the FOE.
    pub foe_hints_used: u8,
    /// Per beast on the roster: admitted past its service's bound.
    pub admissions: Vec<bool>,
    /// Per roster group: the board shows it collapsed.
    pub roster_collapsed: Vec<bool>,
    /// Per Herald letter: acted on and filed. Serde-defaulted so
    /// saves written before the beat landed load whole; a short
    /// record reads as letters unfiled.
    #[serde(default)]
    pub herald_filed: Vec<bool>,
}

impl Floor2Progress {
    /// A fresh Floor 2: nothing repaired, nothing admitted, the
    /// roster standing open.
    pub fn new() -> Self {
        Self {
            chambers: (0..5)
                .map(|_| Floor2ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: Floor2Work::default(),
                })
                .collect(),
            foe: Floor2FoeProgress {
                state: FoeState::Standing,
                audited: vec![false; ADMISSION_SERVICES.len()],
                calibrated: false,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
                audit_taken: false,
                audit_exhibited: vec![false; FOE_ADMISSIONS.len()],
                disagreement: None,
                editor_code: String::new(),
                editor_started: false,
                gate_record: None,
            },
            foe_hints_used: 0,
            admissions: vec![false; BEASTS.len()],
            roster_collapsed: vec![false; ROSTER_GROUPS.len()],
            herald_filed: vec![false; HERALD_LETTERS.len()],
        }
    }
}

impl Default for Floor2Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// One chamber's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ChamberProgress {
    /// Resolution state.
    pub state: ChamberState,
    /// The deepest hint rung viewed for this chamber (0 = none).
    pub hints_used: u8,
    /// The facet: earned by a repair at full standard (rung ≤ 3).
    pub facet: bool,
    /// The work in progress.
    pub work: ChamberWork,
}

/// The FOE's progress.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FoeProgress {
    /// Resolution state.
    pub state: FoeState,
    /// The master plan has been enumerated into a census.
    pub enumerated: bool,
    /// Per census row: the player has verified this row's holders.
    pub verified: Vec<bool>,
    /// The double-promised item stands exhibited in the proof slot.
    pub exhibited: bool,
    /// The cargo gate has passed on the player's Hoard.
    pub gate_passed: bool,
    /// The strike's phase.
    pub strike: StrikePhase,
    /// The date inscribed when the FOE fell (`YYYY-MM-DD`).
    pub fallen_date: Option<String>,
}

/// Settings, in save form (the text scale travels by name).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct SaveSettings {
    text_scale: String,
    high_contrast: bool,
    reduced_motion: bool,
    /// The combat mode travels by name, like the text scale.
    /// Pre-combat saves carry no such field: they load Dynamic,
    /// the new-save default (DP-1), under the serde-default
    /// discipline — no save-format version is spent on it.
    #[serde(default = "default_combat_mode")]
    combat_mode: String,
}

/// The save form's combat-mode default: Dynamic (DP-1).
fn default_combat_mode() -> String {
    CombatMode::Dynamic.as_save_str().to_string()
}

/// Whether the combat record is pristine: every fight at its
/// authored start (see the `combat` field of `SaveFile`).
fn combat_record_is_pristine(record: &CombatRecord) -> bool {
    *record == CombatRecord::new()
}

/// How many monsters one encounter can field (chamber
/// battle programme v2, PROGRAMME.md §1).
pub const MAX_MONSTERS: usize = 3;

/// The fight party's size: the delver and the chamber's
/// keeper (PROGRAMME.md §1). Actor indices everywhere in the
/// battle layer are 0 = the delver, 1 = the keeper.
pub const PARTY_SIZE: usize = 2;

/// The fight log's bound: the oldest lines fall away past
/// this many (the transcript discipline, in words).
pub const BATTLE_LOG_MAX: usize = 24;

/// One chamber's encounter state (chamber battle programme
/// v2): the turn-based fight against the monsters holding
/// the room. All integers and booleans — a recorded fight
/// replays exactly. Chambers without an authored row
/// ([`crate::content::chamber_encounter`]) hold the dormant
/// state (no monsters, not standing) forever.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EncounterState {
    /// Each monster slot's hit points; 0 is fallen — or, past
    /// the row's own count, never fielded.
    pub monsters: [u16; MAX_MONSTERS],
    /// The party's poise, by actor.
    pub poise: [u16; PARTY_SIZE],
    /// The round in progress (0 before the first filing).
    pub round: u16,
    /// The encounter has been won: the room stands clear.
    pub won: bool,
    /// Times the party has been driven back from this room.
    pub defeats: u16,
    /// Each actor's write-in is spent (once per encounter).
    pub write_ins: [bool; PARTY_SIZE],
    /// The clean bonus still stands (PROGRAMME.md §3.2).
    pub clean: bool,
    /// Each actor has acted this round.
    pub acted: [bool; PARTY_SIZE],
    /// The actor who most recently damaged each monster —
    /// the intent rule's memory (−1 = none yet).
    pub last_hit: [i8; MAX_MONSTERS],
    /// The party's snippet drafts: per actor, [strike, mend,
    /// write-in]. A player's improved snippet is theirs —
    /// kept across defeats and sessions.
    pub drafts: [[String; 3]; PARTY_SIZE],
    /// The fight's story so far, oldest first, bounded.
    pub log: Vec<String>,
}

impl EncounterState {
    /// The dormant state: a chamber with no encounter row.
    pub fn dormant() -> Self {
        Self {
            monsters: [0; MAX_MONSTERS],
            poise: [crate::battle::POISE_MAX; PARTY_SIZE],
            round: 0,
            won: false,
            defeats: 0,
            write_ins: [false; PARTY_SIZE],
            clean: true,
            acted: [false; PARTY_SIZE],
            last_hit: [-1; MAX_MONSTERS],
            drafts: Default::default(),
            log: Vec::new(),
        }
    }

    /// Whether any fielded monster still stands.
    pub fn any_monster_standing(&self, def: &crate::content::EncounterDef) -> bool {
        def.monsters
            .iter()
            .enumerate()
            .any(|(index, _)| self.monsters[index] > 0)
    }
}

/// Every chamber encounter in the campaign, indexed by
/// `(floor − 1) * 5 + chamber` (chamber 0-based) — the
/// battle record's shape mirrors the case record it
/// replaces, under the same serde discipline.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BattleRecord {
    /// The sixty chambers' encounters, in floor-then-chamber
    /// order. Serde's own array impls stop at 32 elements, so
    /// the field rides a slice/vec helper that checks the
    /// length on the way back in.
    #[serde(with = "battle_encounters")]
    pub encounters: [EncounterState; 60],
}

/// Serde plumbing for the sixty-encounter array (see
/// [`BattleRecord::encounters`]).
mod battle_encounters {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::EncounterState;

    pub fn serialize<S: Serializer>(
        encounters: &[EncounterState; 60],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        encounters.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[EncounterState; 60], D::Error> {
        let encounters = Vec::<EncounterState>::deserialize(deserializer)?;
        encounters
            .try_into()
            .map_err(|encounters: Vec<EncounterState>| {
                serde::de::Error::invalid_length(encounters.len(), &"the sixty chamber encounters")
            })
    }
}

impl BattleRecord {
    /// A fresh record: every encounter at rest (see
    /// [`encounter_at_rest`]).
    pub fn new() -> Self {
        Self {
            encounters: std::array::from_fn(|index| encounter_at_rest(index / 5 + 1, index % 5)),
        }
    }

    /// The encounter for `floor` (1-based) and `chamber`
    /// (0-based).
    pub fn battle(&self, floor: usize, chamber: usize) -> Option<&EncounterState> {
        let index = floor.checked_sub(1)?.checked_mul(5)?.checked_add(chamber)?;
        self.encounters.get(index)
    }

    /// The encounter for `floor` (1-based) and `chamber`
    /// (0-based), writable.
    pub fn battle_mut(&mut self, floor: usize, chamber: usize) -> Option<&mut EncounterState> {
        let index = floor.checked_sub(1)?.checked_mul(5)?.checked_add(chamber)?;
        self.encounters.get_mut(index)
    }
}

impl Default for BattleRecord {
    fn default() -> Self {
        Self::new()
    }
}

/// One chamber's encounter at rest: the authored fresh
/// fight — monsters and party at full, round 0, nothing
/// spent, drafts at their scaffolds, the log at its authored
/// opening. The dormant state for a chamber without a row.
fn encounter_at_rest(floor: usize, chamber: usize) -> EncounterState {
    let Some(def) = crate::content::chamber_encounter(floor, chamber) else {
        return EncounterState::dormant();
    };
    let mut state = EncounterState::dormant();
    for (index, monster) in def.monsters.iter().enumerate() {
        state.monsters[index] = monster.hp;
    }
    if let Some(actions) = crate::content::chamber_actions(floor, chamber) {
        state.drafts[0][0] = actions[0].scaffold.to_string();
        state.drafts[0][1] = actions[1].scaffold.to_string();
        state.drafts[1][0] = actions[2].scaffold.to_string();
        state.drafts[1][1] = actions[3].scaffold.to_string();
    }
    state.drafts[0][2] = crate::content::WRITE_IN_SCAFFOLD.to_string();
    state.drafts[1][2] = crate::content::WRITE_IN_SCAFFOLD.to_string();
    state.log = def.intro.iter().map(|line| line.to_string()).collect();
    state
}

/// The battle record at rest: every encounter as authored.
/// A save whose record equals this has seen no battle
/// progress (see the `battles` field of `SaveFile`).
fn battle_record_at_rest() -> BattleRecord {
    BattleRecord::new()
}

/// Whether the battle record is pristine: every encounter
/// at rest (see the `battles` field of `SaveFile`).
fn battle_record_is_pristine(record: &BattleRecord) -> bool {
    *record == battle_record_at_rest()
}

/// A battle party member's name, as the fight log and the
/// cards speak it: actor 0 is always the delver; actor 1 is
/// the chamber's keeper, named by floor where the estate
/// has named them.
pub fn battle_actor_name(floor: usize, actor: usize) -> &'static str {
    match actor {
        0 => "The delver",
        _ => match floor {
            1 => "The Oathwarden",
            _ => "The keeper",
        },
    }
}

/// Append a line to an encounter's fight log, bounded: the
/// oldest lines fall away past [`BATTLE_LOG_MAX`].
fn battle_log_push(encounter: &mut EncounterState, line: String) {
    encounter.log.push(line);
    if encounter.log.len() > BATTLE_LOG_MAX {
        let excess = encounter.log.len() - BATTLE_LOG_MAX;
        encounter.log.drain(..excess);
    }
}

/// A monster's target, by the stated intent rule
/// (PROGRAMME.md §1): it answers the character who most
/// recently damaged it; if none has, it strikes the delver;
/// a fallen target turns it on the other character.
fn intent_target(encounter: &EncounterState, monster: usize) -> usize {
    let first = if encounter.last_hit[monster] == 1 {
        1
    } else {
        0
    };
    if encounter.poise[first] > 0 {
        first
    } else {
        1 - first
    }
}

/// Apply one filed effect to the fight: a strike's damage
/// to its monster (retargeted to the first standing monster
/// if its named target has already fallen), or a mend's
/// healing to its ally — a mend can raise a fallen ally,
/// which is the party's one road back from the edge.
/// One filed effect, bundled for [`battle_apply_effect`].
struct EffectHit<'a> {
    actor: usize,
    kind: crate::battle::ActionKind,
    target: usize,
    amount: u16,
    label: &'a str,
}

fn battle_apply_effect(
    encounter: &mut EncounterState,
    def: &crate::content::EncounterDef,
    floor: usize,
    hit: EffectHit<'_>,
) {
    let actor = hit.actor;
    let kind = hit.kind;
    let target = hit.target;
    let amount = hit.amount;
    let label = hit.label;
    use crate::battle::ActionKind;
    let actor_name = battle_actor_name(floor, actor);
    match kind {
        ActionKind::Strike => {
            let target = if target < def.monsters.len() && encounter.monsters[target] > 0 {
                target
            } else {
                match (0..def.monsters.len()).find(|&index| encounter.monsters[index] > 0) {
                    Some(index) => index,
                    None => return,
                }
            };
            let monster = &def.monsters[target];
            encounter.monsters[target] = encounter.monsters[target].saturating_sub(amount);
            encounter.last_hit[target] = i8::try_from(actor).unwrap_or(0);
            if encounter.monsters[target] == 0 {
                battle_log_push(
                    encounter,
                    format!(
                        "{actor_name} files {label}: {} takes {amount} — and falls.",
                        monster.name
                    ),
                );
            } else {
                battle_log_push(
                    encounter,
                    format!(
                        "{actor_name} files {label}: {} takes {amount}.",
                        monster.name
                    ),
                );
            }
        }
        ActionKind::Mend => {
            let target = target.min(PARTY_SIZE - 1);
            let before = encounter.poise[target];
            encounter.poise[target] = (before + amount).min(crate::battle::POISE_MAX);
            let healed = encounter.poise[target] - before;
            battle_log_push(
                encounter,
                format!(
                    "{actor_name} files {label}: {} recovers {healed} poise.",
                    battle_actor_name(floor, target)
                ),
            );
        }
        ActionKind::WriteIn => {}
    }
}

/// The monsters' answer: each standing monster acts once,
/// in authored order, against its intent's target. In
/// Dynamic the blows land; in Judged they are verdicts and
/// deal nothing (PROGRAMME.md §2). Also serves as a failed
/// write-in's free acts — the same blows, taken at once.
fn monster_phase(
    encounter: &mut EncounterState,
    def: &crate::content::EncounterDef,
    floor: usize,
    dynamic: bool,
) {
    for (index, monster) in def.monsters.iter().enumerate() {
        if encounter.monsters[index] == 0 {
            continue;
        }
        if encounter.poise.iter().all(|&poise| poise == 0) {
            break;
        }
        let target = intent_target(encounter, index);
        let target_name = battle_actor_name(floor, target);
        if dynamic {
            encounter.poise[target] = encounter.poise[target].saturating_sub(monster.attack);
            battle_log_push(
                encounter,
                format!(
                    "{} uses {} on {target_name}: {} poise.",
                    monster.name, monster.attack_name, monster.attack
                ),
            );
            if encounter.poise[target] == 0 {
                encounter.clean = false;
                battle_log_push(encounter, format!("{target_name} falls."));
            }
        } else {
            battle_log_push(
                encounter,
                format!(
                    "{} uses {} on {target_name} — in Judged, the blow is only a verdict.",
                    monster.name, monster.attack_name
                ),
            );
        }
    }
}

/// The save file itself: fixed field order, unknown fields refused.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveFile {
    magic: String,
    version: u32,
    ambient_seed: u64,
    settings: SaveSettings,
    log: Vec<String>,
    chambers: Vec<ChamberProgress>,
    foe: FoeProgress,
    foe_hints_used: u8,
    codex: Vec<String>,
    pack: Vec<String>,
    editor_code: String,
    gate_record: Option<String>,
    /// The Delver's player-supplied name (D-1677). Serde-defaulted:
    /// saves written before the name existed load unnamed.
    #[serde(default)]
    delver_name: String,
    #[serde(default)]
    floor2: Floor2Progress,
    #[serde(default)]
    floor3: Floor3Progress,
    #[serde(default)]
    floor4: Floor4Progress,
    #[serde(default)]
    floor5: Floor5Progress,
    #[serde(default)]
    floor6: Floor6Progress,
    #[serde(default)]
    floor7: Floor7Progress,
    #[serde(default)]
    floor8: Floor8Progress,
    #[serde(default)]
    floor9: Floor9Progress,
    #[serde(default)]
    floor10: Floor10Progress,
    #[serde(default)]
    floor11: Floor11Progress,
    #[serde(default)]
    floor12: Floor12Progress,
    /// The combat layer's record (D-1535): one cross-cutting
    /// field, defaulted, so pre-combat saves load whole with
    /// fresh fights and no version is spent. A pristine record
    /// is not written at all, so a save with no combat progress
    /// stays byte-for-byte a pre-combat save and loads in
    /// pre-combat builds (whose SaveFile refuses unknown
    /// fields); a record with any fight progress is written
    /// whole.
    #[serde(default, skip_serializing_if = "combat_record_is_pristine")]
    combat: CombatRecord,
    /// The chamber battles' record (chamber battle programme
    /// v2, Owner rulings 2026-11-18): one cross-cutting field
    /// under the same discipline as `combat` — defaulted to
    /// the at-rest record, so pre-programme saves load whole,
    /// and a record at rest is not written at all, so a save
    /// with no battle progress stays byte-for-byte a
    /// pre-programme save. The field replaces v1's `cases` at
    /// the same position; the pilot never shipped, so no
    /// pilot-format save is owed a migration (PROGRAMME.md
    /// §8).
    #[serde(
        default = "battle_record_at_rest",
        skip_serializing_if = "battle_record_is_pristine"
    )]
    battles: BattleRecord,
}

/// The longest Delver name the guild book holds, in characters.
pub const MAX_DELVER_NAME_CHARS: usize = 24;

/// The whole expedition: the campaign's one source of truth.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expedition {
    /// Player settings (travel inside the save).
    pub settings: Settings,
    /// The ambient seed, carried for later floors' dressing.
    pub ambient_seed: u64,
    /// The expedition log, oldest first, bounded.
    pub log: Vec<String>,
    /// The five chambers, in design order.
    pub chambers: Vec<ChamberProgress>,
    /// The FOE.
    pub foe: FoeProgress,
    /// The deepest hint rung viewed for the FOE.
    pub foe_hints_used: u8,
    /// Principle stones earned, by name.
    pub codex: Vec<String>,
    /// Loot artifacts carried, by name.
    pub pack: Vec<String>,
    /// The player's Interner's Hoard draft, verbatim.
    pub editor_code: String,
    /// The last gate verdict's summary, for the gate record.
    pub gate_record: Option<String>,
    /// The Delver's name, supplied by the player at game start
    /// (D-1677). Empty until named; UI text and dialogue treat the
    /// name as player-supplied, never as authored text.
    pub delver_name: String,
    /// Floor 2's progress record.
    pub floor2: Floor2Progress,
    /// Floor 3's progress record.
    pub floor3: Floor3Progress,
    /// Floor 4's progress record.
    pub floor4: Floor4Progress,
    pub floor5: Floor5Progress,
    pub floor6: Floor6Progress,
    pub floor7: Floor7Progress,
    pub floor8: Floor8Progress,
    pub floor9: Floor9Progress,
    pub floor10: Floor10Progress,
    pub floor11: Floor11Progress,
    pub floor12: Floor12Progress,
    /// The combat layer's record: every built FOE's fight.
    pub combat: CombatRecord,
    /// The chamber battle programme's record (v2): every
    /// chamber's encounter, at rest until its room is fought.
    pub battles: BattleRecord,
}

impl Default for Expedition {
    fn default() -> Self {
        Self::new()
    }
}

impl Expedition {
    pub fn new() -> Self {
        let census_rows = foe_census().rows.len();
        Self {
            settings: Settings::default(),
            ambient_seed: crate::core::AMBIENT_SEED_DEFAULT,
            log: Vec::new(),
            chambers: (0..5)
                .map(|index| ChamberProgress {
                    state: ChamberState::Unworked,
                    hints_used: 0,
                    facet: false,
                    work: ChamberWork::initial(index),
                })
                .collect(),
            foe: FoeProgress {
                state: FoeState::Standing,
                enumerated: false,
                verified: vec![false; census_rows],
                exhibited: false,
                gate_passed: false,
                strike: StrikePhase::Idle,
                fallen_date: None,
            },
            foe_hints_used: 0,
            codex: Vec::new(),
            pack: Vec::new(),
            editor_code: GATE_SCAFFOLD.to_string(),
            gate_record: None,
            delver_name: String::new(),
            floor2: Floor2Progress::new(),
            floor3: Floor3Progress::new(),
            floor4: Floor4Progress::new(),
            floor5: Floor5Progress::new(),
            floor6: Floor6Progress::new(),
            floor7: Floor7Progress::new(),
            floor8: Floor8Progress::new(),
            floor9: Floor9Progress::new(),
            floor10: Floor10Progress::new(),
            floor11: Floor11Progress::new(),
            floor12: Floor12Progress::new(),
            combat: CombatRecord::new(),
            battles: battle_record_at_rest(),
        }
    }

    /// Append a line to the log, bounded: the oldest lines fall
    /// away past [`crate::core::MAX_LOG_LINES`].
    pub fn log_push(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
        if self.log.len() > crate::core::MAX_LOG_LINES {
            let excess = self.log.len() - crate::core::MAX_LOG_LINES;
            self.log.drain(0..excess);
        }
    }

    /// Whether Floor 2 stands open to the expedition: Floor 1's
    /// FOE has fallen.
    pub fn floor2_reachable(&self) -> bool {
        self.foe.state == FoeState::Fallen
    }

    /// How many Floor 2 chambers stand repaired.
    pub fn floor2_chambers_repaired(&self) -> usize {
        self.floor2
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 2 is fully charted (all chambers + the FOE).
    pub fn floor2_complete(&self) -> bool {
        self.floor2_chambers_repaired() == 5 && self.floor2.foe.state == FoeState::Fallen
    }

    /// How many chambers stand repaired.
    pub fn chambers_repaired(&self) -> usize {
        self.chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 1 is fully charted (all chambers + the FOE).
    pub fn floor_complete(&self) -> bool {
        self.chambers_repaired() == 5 && self.foe.state == FoeState::Fallen
    }

    /// View a hint rung for a challenge (0–4 chambers, 5 = FOE):
    /// records the deepest rung viewed and returns the rung now
    /// shown (1-based, capped at 4). Viewing is free; rung 4
    /// forfeits the challenge's facet, by the design.
    pub fn view_hint(&mut self, challenge: usize) -> u8 {
        let slot = if challenge == FOE_CHALLENGE {
            &mut self.foe_hints_used
        } else if let Some(chamber) = self.chambers.get_mut(challenge) {
            &mut chamber.hints_used
        } else {
            return 0;
        };
        *slot = (*slot + 1).min(4);
        *slot
    }

    /// The deepest hint rung recorded for a challenge.
    pub fn hints_used(&self, challenge: usize) -> u8 {
        if challenge == FOE_CHALLENGE {
            self.foe_hints_used
        } else {
            self.chambers.get(challenge).map_or(0, |c| c.hints_used)
        }
    }

    /// Reset one chamber's work to its authored starting state.
    /// The resolution returns to UNWORKED and any facet is given
    /// back; hint usage stays on the record. This control always
    /// exists, so no chamber can be painted into a corner.
    pub fn reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = ChamberWork::initial(chamber);
        }
        // The chamber's encounter returns to rest with its
        // work (chamber battle programme v2): monsters and
        // party at full, drafts back at their scaffolds, the
        // fight forgotten whole.
        if let Some(encounter) = self.battles.battle_mut(1, chamber) {
            *encounter = encounter_at_rest(1, chamber);
        }
    }

    /// File a chamber's proof (the prove action). On success the
    /// chamber is DIAGNOSED and the narration says what was filed;
    /// on refusal nothing is committed except knowledge — C1's two
    /// slots fill independently, and C5's wrong placards are marked.
    pub fn file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        match chamber {
            0 => {
                // Both slots are re-judged on every filing: the
                // flags record the last judgement of the work as it
                // stands now, never a stale one.
                let problems = packing_problems(&progress.work.assignments);
                progress.work.packing_ok = problems.is_empty();
                let candidates = crate::content::TOLL_CANDIDATES;
                progress.work.toll_ok = matches!(
                    progress.work.toll_choice,
                    Some(choice) if candidates.get(choice).copied() == Some(reconciled_toll())
                );
                if progress.work.packing_ok && progress.work.toll_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok(
                        "The plan is filed: one holder per uncopiable item, and the toll \
                        reconciled by name. The vault door swings open."
                            .to_string(),
                    )
                } else if !problems.is_empty() {
                    Err(Refusal(format!(
                        "The vault door refuses the plan: {}",
                        problems[0]
                    )))
                } else if !progress.work.packing_ok {
                    Err(Refusal(
                        "The packing is not filed yet — the plan does not balance".to_string(),
                    ))
                } else {
                    Err(Refusal(
                        "The toll does not reconcile. Count the names, not the tallies: \
                         the keepers share names, and shared names are counted once"
                            .to_string(),
                    ))
                }
            }
            1 => match day_plan_overlap(&progress.work.picks) {
                Some(overlap) => Err(Refusal(format!("The room refuses the day-plan: {overlap}"))),
                None => {
                    progress.state = ChamberState::Diagnosed;
                    Ok(
                        "The day-plan is filed: the pen writes alone, and every reader \
                        reads in peace."
                            .to_string(),
                    )
                }
            },
            2 => {
                let leases: [(i32, i32); 3] = [
                    lease_at(&progress.work.leases, 0),
                    lease_at(&progress.work.leases, 1),
                    lease_at(&progress.work.leases, 2),
                ];
                match lease_chain_problem(&leases) {
                    Some(problem) => Err(Refusal(format!(
                        "The vault refuses the chain, and draws the brackets: {problem}"
                    ))),
                    None => {
                        progress.state = ChamberState::Diagnosed;
                        Ok(
                            "The chain is filed: three brackets, each wholly held by the \
                            one before."
                                .to_string(),
                        )
                    }
                }
            }
            3 => {
                if progress.work.slot_kept.is_some() && progress.work.slot_restored.is_some() {
                    progress.state = ChamberState::Diagnosed;
                    Ok(
                        "Both records stand exhibited: what the book kept, and what the \
                        room restored."
                            .to_string(),
                    )
                } else if !progress.work.ran {
                    Err(Refusal(
                        "There are no records yet — run the delivery through both rooms"
                            .to_string(),
                    ))
                } else {
                    Err(Refusal(
                        "Both slots must be filled: one wants what the book kept, the \
                         other what the room restored"
                            .to_string(),
                    ))
                }
            }
            4 => {
                let (unjudged, wrong) = judge_placards(&progress.work.judgements);
                progress.work.wrong_marks = wrong.iter().map(|(index, _)| *index).collect();
                if unjudged > 0 {
                    Err(Refusal(format!(
                        "{unjudged} placard{} still hang{} unjudged",
                        if unjudged == 1 { "" } else { "s" },
                        if unjudged == 1 { "s" } else { "" }
                    )))
                } else if let Some((_, rule)) = wrong.first() {
                    Err(Refusal(format!(
                        "The yard's gate bars {} judgement{} — the first breaks on {rule}",
                        wrong.len(),
                        if wrong.len() == 1 { "" } else { "s" }
                    )))
                } else {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The yard's gate swings wide: ten judgements, ten agreements.".to_string())
                }
            }
            _ => Err(Refusal("no such chamber".to_string())),
        }
    }

    /// Repair a diagnosed chamber (the deliberate act after proof).
    /// A repair at full standard — hint rung 4 never viewed — earns
    /// the chamber's facet for the codex.
    pub fn repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok(
                        "Repaired at full standard. A facet of the Plank Stone settles \
                        into the codex."
                            .to_string(),
                    )
                } else {
                    Ok(
                        "Repaired — though the seam was named, and the record keeps it. \
                        No facet, but the floor still completes."
                            .to_string(),
                    )
                }
            }
        }
    }

    /// View a hint rung for a Floor 2 chamber: Floor 1's ladder
    /// law, kept on Floor 2's own record.
    pub fn floor2_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor2.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// The deepest hint rung recorded for a Floor 2 chamber.
    pub fn floor2_hints_used(&self, chamber: usize) -> u8 {
        self.floor2
            .chambers
            .get(chamber)
            .map_or(0, |c| c.hints_used)
    }

    /// Reset one Floor 2 chamber's work to its starting state, as
    /// `reset_chamber` does for Floor 1: hint usage stays on the
    /// record.
    pub fn floor2_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor2.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = Floor2Work::default();
        }
    }

    /// File a Floor 2 chamber's proof (the prove action). Each
    /// landed chamber judges all of its slots on every filing, as
    /// Floor 1's first chamber does: the flags record the last
    /// judgement of the work as it stands now, never a stale one.
    pub fn floor2_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor2
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        match chamber {
            0 => {
                let (charter_ok, run_ok, watched, charter_choice, run_choice) = {
                    let work = &mut progress.work;
                    work.charter_ok = matches!(
                        work.charter_choice,
                        Some(choice) if crate::content::CHARTER_CANDIDATES
                            .get(choice)
                            .is_some_and(|sigil| trick_charter_ok(sigil))
                    );
                    work.run_ok = work.watched
                        && matches!(work.run_choice, Some(choice) if identification_ok(choice));
                    (
                        work.charter_ok,
                        work.run_ok,
                        work.watched,
                        work.charter_choice,
                        work.run_choice,
                    )
                };
                if charter_ok && run_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The sigil is struck and rings true: the Anvil Call stands \
                         chartered by Forgehand, and the body behind the screen is \
                         named by its behaviour — Soot, and its own ending. The \
                         forge door swings open."
                        .to_string())
                } else if !watched {
                    Err(Refusal(
                        "The forge asks nothing blind: watch both beasts perform \
                         the call first — the desk replays it as often as you ask"
                            .to_string(),
                    ))
                } else if charter_choice.is_none() {
                    Err(Refusal(
                        "The slot stands empty: strike the sigil that charters \
                         the Anvil Call"
                            .to_string(),
                    ))
                } else if !charter_ok {
                    let chosen = charter_choice
                        .and_then(|choice| crate::content::CHARTER_CANDIDATES.get(choice))
                        .copied()
                        .unwrap_or("That sigil");
                    Err(Refusal(format!(
                        "{chosen} does not charter the call. A charter is the sigil \
                         that declares the trick in the sigil-book — not a sigil \
                         the performing bodies happen to wear"
                    )))
                } else if run_choice.is_none() {
                    Err(Refusal(
                        "Name the body that ran behind the screen — by its \
                         behaviour, not by any label"
                            .to_string(),
                    ))
                } else {
                    let named = run_choice
                        .and_then(|choice| crate::content::TRICK_PERFORMERS.get(choice))
                        .map(|performer| crate::content::BEASTS[performer.beast].name)
                        .unwrap_or("that beast");
                    Err(Refusal(format!(
                        "That was not {named}'s running. Watch the ending: the \
                         house body strikes once; a second, softer note is a \
                         variant's signature"
                    )))
                }
            }
            1 => {
                let (bounds_ok, unjustified, missing) = {
                    let work = &mut progress.work;
                    let mut all_exact = true;
                    let mut unjustified: Option<(usize, &str)> = None;
                    let mut missing: Option<(usize, &str)> = None;
                    for service in 0..crate::content::STABLE_SERVICES.len() {
                        let mask = work
                            .bound_masks
                            .get(service)
                            .copied()
                            .unwrap_or(crate::content::POSTED_BOUND);
                        if !bound_exact(service, mask) {
                            all_exact = false;
                        }
                        if unjustified.is_none() {
                            unjustified = bound_unjustified(service, mask)
                                .first()
                                .copied()
                                .map(|sigil| (service, sigil));
                        }
                        if missing.is_none() {
                            missing = bound_missing(service, mask)
                                .first()
                                .copied()
                                .map(|sigil| (service, sigil));
                        }
                    }
                    work.bounds_ok = all_exact;
                    (all_exact, unjustified, missing)
                };
                if bounds_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The bounds stand exact: each post now demands the \
                         sigils its work names, and no others. The \
                         Sigilwright walks the stalls, reads every posting, \
                         and nods — the stable door swings open."
                        .to_string())
                } else if let Some((service, sigil)) = unjustified {
                    let name = crate::content::STABLE_SERVICES[service].name;
                    Err(Refusal(format!(
                        "{sigil} is demanded of every beast at {name}, but \
                         nothing in its work asks for it. A bound may demand \
                         only what the service needs — no more"
                    )))
                } else if let Some((service, sigil)) = missing {
                    let name = crate::content::STABLE_SERVICES[service].name;
                    Err(Refusal(format!(
                        "The bound at {name} no longer asks {sigil}; a beast \
                         admitted without it cannot do the work the post \
                         describes"
                    )))
                } else {
                    Err(Refusal(
                        "the stable's bounds do not yet stand exact".to_string(),
                    ))
                }
            }
            2 => {
                let (errand_ok, kennel_ok, ran, errand_choice, kennel_choice) = {
                    let work = &mut progress.work;
                    work.errand_ok = work.ran_deliveries
                        && matches!(
                            work.errand_choice,
                            Some(choice) if errand_choice_ok(choice)
                        );
                    work.kennel_ok = work.ran_deliveries
                        && matches!(
                            work.kennel_choice,
                            Some(kennel) if kennel_choice_ok(kennel)
                        );
                    (
                        work.errand_ok,
                        work.kennel_ok,
                        work.ran_deliveries,
                        work.errand_choice,
                        work.kennel_choice,
                    )
                };
                if errand_ok && kennel_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The finding stands: one errand runs contorted where \
                         the kennel chooses, and true where the customer \
                         does. The Sigilwright chalks both records on the \
                         kennel wall — the door swings open."
                        .to_string())
                } else if !ran {
                    Err(Refusal(
                        "The kennels ask nothing unrun: run the deliveries \
                         from both houses first — the record is the evidence"
                            .to_string(),
                    ))
                } else if errand_choice.is_none() {
                    Err(Refusal(
                        "Name the errand that ran contorted at the Hearth \
                         Kennel — the house that chooses its own kind"
                            .to_string(),
                    ))
                } else if !errand_ok {
                    let named = errand_choice
                        .and_then(|choice| crate::content::ERRANDS.get(choice))
                        .map(|errand| errand.name)
                        .unwrap_or("That errand");
                    Err(Refusal(format!(
                        "{named} did not run contorted from the Hearth \
                         Kennel — the ash-hound's kind carried it. Read the \
                         kennel's records again"
                    )))
                } else if kennel_choice.is_none() {
                    Err(Refusal(
                        "Name the kennel from which that errand runs \
                         naturally"
                            .to_string(),
                    ))
                } else {
                    Err(Refusal(
                        "From the Hearth Kennel that errand still runs on \
                         the ash-hound, and the ford still stops it. Name \
                         the kennel where the kind is the customer's to \
                         choose"
                            .to_string(),
                    ))
                }
            }
            3 => {
                let (bars_ok, drove, unnamed, misnamed) = {
                    let work = &mut progress.work;
                    work.bars_ok = work.drove_round && registry_bars_ok(&work.bar_choices);
                    let barred: Vec<&crate::content::RegistryBeast> =
                        crate::content::REGISTRY_BEASTS
                            .iter()
                            .filter(|entry| !entry.passes)
                            .collect();
                    let unnamed = barred
                        .iter()
                        .enumerate()
                        .find(|(slot, _)| work.bar_choices.get(*slot).copied().flatten().is_none())
                        .map(|(_, entry)| entry.name);
                    let misnamed = barred.iter().enumerate().find_map(|(slot, entry)| {
                        match work.bar_choices.get(slot).copied().flatten() {
                            Some(label) if Some(label) != entry.bar => Some((entry.name, label)),
                            _ => None,
                        }
                    });
                    (work.bars_ok, work.drove_round, unnamed, misnamed)
                };
                if bars_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The registry stands read: three beasts answer the Dawn \
                         Round in their own bodies and pass, and the three the \
                         door refuses are named with their bars — a body \
                         returned whole, a kind named fresh at every call, a \
                         rite with no self to drive. The registry door swings \
                         open."
                        .to_string())
                } else if !drove {
                    Err(Refusal(
                        "The registry asks nothing undriven: drive the Dawn \
                         Round through the Wide Door first, and watch which \
                         beasts the door admits and which it refuses"
                            .to_string(),
                    ))
                } else if let Some(name) = unnamed {
                    Err(Refusal(format!(
                        "{name} stands barred and unnamed: name the bar on \
                         every refused beast's placard"
                    )))
                } else if let Some((name, label)) = misnamed {
                    let said = crate::content::BAR_REASON_LABELS
                        .get(label)
                        .copied()
                        .unwrap_or("that bar");
                    Err(Refusal(format!(
                        "{name}'s placard does not say {said}. Read the shape \
                         of its charter again"
                    )))
                } else {
                    Err(Refusal(
                        "the registry's bars do not yet stand named".to_string(),
                    ))
                }
            }
            4 => {
                let (route_ok, collision_ok, route_choice, collision_choice) = {
                    let work = &mut progress.work;
                    work.route_ok = matches!(
                        work.route_choice,
                        Some(choice) if collar_route_ok(choice)
                    );
                    work.collision_ok = matches!(
                        work.collision_choice,
                        Some(choice) if collision_reading_ok(choice)
                    );
                    (
                        work.route_ok,
                        work.collision_ok,
                        work.route_choice,
                        work.collision_choice,
                    )
                };
                if route_ok && collision_ok {
                    progress.state = ChamberState::Diagnosed;
                    Ok("The joining stands lawful: the foreign sigil rides on \
                         a collar of your own forging, and the collision reads \
                         as the rule itself — a sigil claimed once for a beast, \
                         or it is not claimed lawfully at all. The chamber \
                         door swings open."
                        .to_string())
                } else if route_choice.is_none() {
                    Err(Refusal(
                        "Choose the joining first: stamp the beast, forge \
                         the collar, or ask the door for a blanket joining"
                            .to_string(),
                    ))
                } else if !route_ok {
                    let refusal = route_choice
                        .and_then(|choice| crate::content::COLLAR_ROUTES.get(choice))
                        .map(|route| route.refusal)
                        .unwrap_or("That route is refused at the desk.");
                    Err(Refusal(refusal.to_string()))
                } else if collision_choice.is_none() {
                    Err(Refusal(
                        "Read the staged collision: two collars, one sigil, \
                         one beast — say what their collision specifies"
                            .to_string(),
                    ))
                } else {
                    Err(Refusal(
                        "That reading does not hold. Neither keeper erred, \
                         and the door keeps no first-forged rule: read the \
                         collision as the rule stating its own shape"
                            .to_string(),
                    ))
                }
            }
            _ => Err(Refusal(
                "this chamber's proof is carved in a later step".to_string(),
            )),
        }
    }

    /// Repair a diagnosed Floor 2 chamber, under Floor 1's law: a
    /// repair at full standard — hint rung 4 never viewed — earns
    /// the chamber's facet for the codex.
    pub fn floor2_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor2
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok(
                        "Repaired at full standard. A facet of the Lens Stone settles \
                        into the codex."
                            .to_string(),
                    )
                } else {
                    Ok(
                        "Repaired — though the seam was named, and the record keeps it. \
                        No facet, but the floor still completes."
                            .to_string(),
                    )
                }
            }
        }
    }

    /// Act on one of the Herald's sealed letters (Floor 2's
    /// secondary beat): the letter is filed, and the narration
    /// says what the acting found. A letter announcing a service
    /// no beast offers wastes the free miniature expedition —
    /// the floor's first wrong room. Filing is free and final.
    pub fn floor2_herald_act(&mut self, letter: usize) -> Result<String, Refusal> {
        let Some(sealed) = crate::content::HERALD_LETTERS.get(letter) else {
            return Err(Refusal("no such letter".to_string()));
        };
        if self.floor2.herald_filed.len() < crate::content::HERALD_LETTERS.len() {
            self.floor2
                .herald_filed
                .resize(crate::content::HERALD_LETTERS.len(), false);
        }
        if self.floor2.herald_filed[letter] {
            return Err(Refusal("that letter already stands filed".to_string()));
        }
        self.floor2.herald_filed[letter] = true;
        Ok(if sealed.offered {
            crate::content::HERALD_FILED
        } else {
            crate::content::HERALD_WRONG_ROOM
        }
        .to_string())
    }
    /// C4's exhibit act: place record `record` into `slot`
    /// (0 = kept, 1 = restored). Fills the slot on success.
    pub fn exhibit_record(
        &mut self,
        chamber: usize,
        record: usize,
        slot: usize,
    ) -> Result<String, Refusal> {
        let progress = self
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        let kind_raw = progress
            .work
            .records
            .get(record)
            .copied()
            .ok_or_else(|| Refusal("no such record".to_string()))?;
        let kind = match kind_raw {
            0 => RecordKind::Kept,
            1 => RecordKind::KeptSecond,
            _ => RecordKind::Restored,
        };
        record_fits_slot(kind, slot).map_err(Refusal)?;
        match slot {
            0 => progress.work.slot_kept = Some(record),
            _ => progress.work.slot_restored = Some(record),
        }
        Ok("The record stands exhibited.".to_string())
    }

    /// C4's run: perform the delivery, producing the two records.
    pub fn run_delivery(&mut self, chamber: usize) -> Result<(), Refusal> {
        let progress = self
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        let records = run_delivery(progress.work.commit_second);
        progress.work.records = records
            .iter()
            .map(|record| match record.kind {
                RecordKind::Kept => 0,
                RecordKind::KeptSecond => 1,
                RecordKind::Restored => 2,
            })
            .collect();
        progress.work.ran = true;
        progress.work.slot_kept = None;
        progress.work.slot_restored = None;
        Ok(())
    }

    // ------------------------------------------------------------------
    // The FOE.
    // ------------------------------------------------------------------

    /// Enumerate the master plan into its census.
    pub fn foe_enumerate(&mut self) {
        self.foe.enumerated = true;
    }

    /// Verify one census row's holders (one-way: a verified row
    /// stays verified until the proof is reset).
    pub fn foe_verify_row(&mut self, row: usize) -> Result<(), Refusal> {
        if !self.foe.enumerated {
            return Err(Refusal(
                "there is no census yet — enumerate the master plan first".to_string(),
            ));
        }
        let census = foe_census();
        let entry = census
            .rows
            .get(row)
            .ok_or_else(|| Refusal("no such census row".to_string()))?;
        if entry.copiable {
            return Err(Refusal(format!(
                "the {} may be copied freely — copies need no verification",
                entry.item
            )));
        }
        if let Some(slot) = self.foe.verified.get_mut(row) {
            *slot = true;
        }
        self.foe_maybe_expose();
        Ok(())
    }

    /// Exhibit a census row into the proof slot. Only the
    /// double-promised row belongs there; anything else is refused
    /// with the reason.
    pub fn foe_exhibit_row(&mut self, row: usize) -> Result<String, Refusal> {
        if !self.foe.enumerated {
            return Err(Refusal(
                "there is no census yet — enumerate the master plan first".to_string(),
            ));
        }
        let census = foe_census();
        let entry = census
            .rows
            .get(row)
            .ok_or_else(|| Refusal("no such census row".to_string()))?;
        if entry.copiable {
            return Err(Refusal(format!(
                "the {} may be copied freely — the slot wants an uncopiable thing \
                 promised twice",
                entry.item
            )));
        }
        if !entry.double_promised() {
            return Err(Refusal(format!(
                "the {} stands in one column only — the slot wants the plan's one \
                 double promise",
                entry.item
            )));
        }
        self.foe.exhibited = true;
        self.foe_maybe_expose();
        Ok(format!(
            "Exhibited: the {}, promised to {} — both columns shown.",
            entry.item,
            entry.holders.join(" and ")
        ))
    }

    /// Whether the census proof is complete: every uncopiable row
    /// verified, and the double promise exhibited.
    pub fn foe_census_complete(&self) -> bool {
        if !self.foe.exhibited {
            return false;
        }
        foe_uncopiable_rows()
            .iter()
            .all(|row| self.foe.verified.get(*row).copied().unwrap_or(false))
    }

    /// The moment the census completes, the FOE stands exposed.
    fn foe_maybe_expose(&mut self) {
        if self.foe.state == FoeState::Standing && self.foe_census_complete() {
            self.foe.state = FoeState::Exposed;
        }
    }

    /// Record a passed cargo gate. The gate itself is run by the
    /// shell; this only commits its verdict.
    pub fn foe_mark_gate_passed(&mut self) {
        self.foe.gate_passed = true;
    }

    /// Reset the FOE's proof surface: census verifications and the
    /// exhibit are given back; the player's gate verdict and editor
    /// draft are untouched. Always available.
    pub fn foe_reset_proof(&mut self) {
        self.foe.verified.fill(false);
        self.foe.exhibited = false;
        self.foe.strike = StrikePhase::Idle;
        if self.foe.state == FoeState::Exposed {
            self.foe.state = FoeState::Standing;
        }
    }

    /// Arm the repair strike. Impossible without complete proof:
    /// the FOE exposed by its census, and the gate passed.
    pub fn foe_arm_strike(&mut self) -> Result<(), Refusal> {
        match self.foe.state {
            FoeState::Fallen => Err(Refusal("the Hoard has already fallen".to_string())),
            FoeState::Standing => Err(Refusal(
                "the seal sleeps — the census proof is incomplete".to_string(),
            )),
            FoeState::Exposed => {
                if !self.foe.gate_passed {
                    return Err(Refusal(
                        "the Hoard first — write the Interner's Hoard and pass the \
                         vault's gate; then the strike may be armed"
                            .to_string(),
                    ));
                }
                // Dynamic mode (D-1535): the seal also waits on
                // the ward — an engaged fight must stand broken
                // before the strike may be armed. A fight never
                // engaged is not a fight, and Judged mode never
                // refuses here: the shipped arc, untouched.
                if self.settings.combat_mode == CombatMode::Dynamic {
                    let fight = &self.combat.fights[0];
                    if fight.engaged && !fight.broken {
                        return Err(Refusal(
                            "the FOE still stands at full ward; break it first".to_string(),
                        ));
                    }
                }
                self.foe.strike = StrikePhase::Armed;
                Ok(())
            }
        }
    }

    /// Stand the strike down.
    pub fn foe_disarm_strike(&mut self) {
        self.foe.strike = StrikePhase::Idle;
    }

    /// Confirm the strike: the second expedition's claim is struck
    /// and re-routed through a lent copy of a lesser chart. Awards
    /// the Plank Stone and the Interner's Hoard, once.
    pub fn foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.foe.state == FoeState::Fallen {
            return Err(Refusal("the Hoard has already fallen".to_string()));
        }
        if self.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.foe.strike = StrikePhase::Idle;
        self.foe.state = FoeState::Fallen;
        self.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == PLANK_STONE) {
            self.codex.push(PLANK_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == INTERNERS_HOARD) {
            self.pack.push(INTERNERS_HOARD.to_string());
        }
        Ok(
            "The strike lands — not confiscation, but re-planning: the second \
            expedition's claim is struck, and it is re-routed through a lent copy \
            of a lesser chart the vault legitimately holds."
                .to_string(),
        )
    }

    // ------------------------------------------------------------------
    // The combat layer (D-1535) — the seams. Every method here
    // is a no-op in Judged mode: no beats, no filings, no
    // verdicts, no transcript. In Dynamic mode the methods
    // translate the game's standing acts into fight events and
    // hand them to the pure transition in `combat.rs`; nothing
    // here grades, and nothing here touches progress state —
    // a fight's outcomes live entirely inside the combat
    // record, plus one log line when the player is Driven Back.
    // ------------------------------------------------------------------

    /// Whether the combat layer is live in this expedition.
    fn combat_live(&self) -> bool {
        self.settings.combat_mode == CombatMode::Dynamic
    }

    /// The Driven Back log line: the scar's public record.
    /// Only Floor 1 is wired in Rung 1; later rungs name their
    /// own FOEs here.
    fn combat_log_driven_back(&mut self, floor: usize) {
        let name = if floor == 1 {
            crate::content::FOE_NAME
        } else {
            "the FOE"
        };
        self.log_push(format!(
            "Driven back by {name}: the FOE re-arms, bolder than before."
        ));
    }

    /// One idle beat for `floor`'s fight (1-based). Returns
    /// true when the beat was applied (the caller autosaves).
    /// Beats are refused by the transition itself while a gate
    /// run is in flight — the frozen clock.
    pub fn combat_beat(&mut self, floor: usize) -> bool {
        if !self.combat_live() {
            return false;
        }
        let Some(behaviour) = crate::content::FOE_BEHAVIOURS.get(floor.wrapping_sub(1)) else {
            return false;
        };
        let Some(fight) = self.combat.fight_mut(floor) else {
            return false;
        };
        let before = fight.tick;
        let effect = apply_event(fight, behaviour, FightEvent::Beat);
        let changed = fight.tick != before || effect != FightEffect::Quiet;
        if effect == FightEffect::DrivenBack {
            self.combat_log_driven_back(floor);
        }
        changed
    }

    /// A gate run for `floor` was filed: the filing cost is
    /// paid and the fight's clock freezes until the verdict.
    pub fn combat_gate_filed(&mut self, floor: usize) {
        if !self.combat_live() {
            return;
        }
        let Some(behaviour) = crate::content::FOE_BEHAVIOURS.get(floor.wrapping_sub(1)) else {
            return;
        };
        let Some(fight) = self.combat.fight_mut(floor) else {
            return;
        };
        let effect = apply_event(fight, behaviour, FightEvent::GateFiled);
        if effect == FightEffect::DrivenBack {
            self.combat_log_driven_back(floor);
        }
    }

    /// A gate verdict for `floor` arrived: translate it through
    /// the strike table and apply it. The context is assembled
    /// from the expedition's own records — Floor 1's hint ladder
    /// and no lanterns; later rungs assemble their own floors'.
    pub fn combat_gate_verdict(&mut self, floor: usize, report: &crate::gate::GateReport) {
        if !self.combat_live() {
            return;
        }
        let Some(behaviour) = crate::content::FOE_BEHAVIOURS.get(floor.wrapping_sub(1)) else {
            return;
        };
        let (clean_strike_available, foe_hints_used) = match floor {
            1 => {
                let fight = &self.combat.fights[0];
                (
                    fight.verdicts_this_attempt == 0 && !fight.clean_forfeited,
                    self.foe_hints_used,
                )
            }
            _ => return,
        };
        let strike = strike_for_gate(
            report,
            &StrikeContext {
                clean_strike_available,
                foe_hints_used,
                lanterns_lit: 0,
            },
        );
        let Some(fight) = self.combat.fight_mut(floor) else {
            return;
        };
        let effect = apply_event(
            fight,
            behaviour,
            FightEvent::GateVerdict {
                damage: strike.damage,
                surge: strike.surge,
            },
        );
        if effect == FightEffect::DrivenBack {
            self.combat_log_driven_back(floor);
        }
    }

    /// The fight snapshot for `floor` (1-based): everything a
    /// shell may draw, computed in the combat module.
    pub fn fight_snapshot(&self, floor: usize) -> Option<FightSnapshot> {
        let behaviour = crate::content::FOE_BEHAVIOURS.get(floor.wrapping_sub(1))?;
        let fight = self.combat.fight(floor)?;
        Some(crate::combat::snapshot(fight, behaviour))
    }

    // ------------------------------------------------------------------
    // The chamber battles (chamber battle programme v2, Owner
    // rulings 2026-11-18 15:57 + 16:00) — the seams. A chamber's
    // monsters hold its room: the party — the delver and the
    // chamber's keeper — fights them in turns with snippet
    // actions, each filed through a real gate whose verdict is
    // the action's effectiveness (crate::battle). Nothing here
    // advances on a clock: a turn is a filed action, a Hold, or
    // a write-in, and the monsters answer once per round.
    // Judged mode removes the economy, not the fight
    // (PROGRAMME.md §2): the monsters still act, but their
    // blows are verdicts and deal no poise damage, backlash is
    // inert, and the party cannot be driven back.
    // ------------------------------------------------------------------

    /// Whether the chamber's encounter stands: a row exists
    /// and it has not been won. While it stands, the room's
    /// stations are barred (PROGRAMME.md §6).
    pub fn battle_standing(&self, floor: usize, chamber: usize) -> bool {
        if crate::content::chamber_encounter(floor, chamber).is_none() {
            return false;
        }
        match self.battles.battle(floor, chamber) {
            Some(encounter) => !encounter.won,
            None => false,
        }
    }

    /// The encounter's state, for the shells to draw.
    pub fn battle_state(&self, floor: usize, chamber: usize) -> Option<&EncounterState> {
        self.battles.battle(floor, chamber)
    }

    /// Whether an actor may still act this round: the
    /// encounter stands, the actor stands, and they have not
    /// acted.
    pub fn battle_may_act(&self, floor: usize, chamber: usize, actor: usize) -> bool {
        if !self.battle_standing(floor, chamber) || actor >= PARTY_SIZE {
            return false;
        }
        match self.battles.battle(floor, chamber) {
            Some(encounter) => encounter.poise[actor] > 0 && !encounter.acted[actor],
            None => false,
        }
    }

    /// Each fielded monster's intent as (target actor, poise
    /// damage), in authored order — the telegraph the cards
    /// show before the party acts (PROGRAMME.md §1). Fallen
    /// monsters report (0, 0) and are skipped by the shells.
    pub fn battle_intents(&self, floor: usize, chamber: usize) -> Vec<(usize, u16)> {
        let Some(def) = crate::content::chamber_encounter(floor, chamber) else {
            return Vec::new();
        };
        let Some(encounter) = self.battles.battle(floor, chamber) else {
            return Vec::new();
        };
        def.monsters
            .iter()
            .enumerate()
            .map(|(index, monster)| {
                if encounter.monsters[index] == 0 {
                    return (0, 0);
                }
                (intent_target(encounter, index), monster.attack)
            })
            .collect()
    }

    /// One actor's snippet draft (slot 0 strike, 1 mend, 2
    /// write-in), for the editor.
    pub fn battle_draft(
        &self,
        floor: usize,
        chamber: usize,
        actor: usize,
        slot: usize,
    ) -> Option<&str> {
        let encounter = self.battles.battle(floor, chamber)?;
        encounter
            .drafts
            .get(actor)
            .and_then(|slots| slots.get(slot))
            .map(String::as_str)
    }

    /// The battle draft for (actor, slot), or the plain
    /// editor draft when the encounter row is absent — one
    /// borrow over disjoint fields, so the game's editor
    /// routing can take it in a single call.
    pub fn battle_draft_mut_or_editor(
        &mut self,
        floor: usize,
        chamber: usize,
        actor: usize,
        slot: usize,
    ) -> &mut String {
        if floor == 0 || actor >= PARTY_SIZE || slot >= 3 {
            return &mut self.editor_code;
        }
        let index = (floor - 1) * 5 + chamber;
        let Expedition {
            battles,
            editor_code,
            ..
        } = self;
        match battles.encounters.get_mut(index) {
            Some(encounter) => &mut encounter.drafts[actor][slot],
            None => editor_code,
        }
    }

    /// One actor's snippet draft, writable (the editor's
    /// edits are the player's own, kept on the record).
    pub fn battle_draft_mut(
        &mut self,
        floor: usize,
        chamber: usize,
        actor: usize,
        slot: usize,
    ) -> Option<&mut String> {
        let encounter = self.battles.battle_mut(floor, chamber)?;
        encounter
            .drafts
            .get_mut(actor)
            .and_then(|slots| slots.get_mut(slot))
    }

    /// Restore one draft to its authored scaffold (the
    /// editor's reset, while a filing is pending).
    pub fn battle_reset_draft(&mut self, floor: usize, chamber: usize, actor: usize, slot: usize) {
        let scaffold = match slot {
            0 | 1 => crate::content::chamber_actions(floor, chamber)
                .map(|actions| actions[actor * 2 + slot].scaffold.to_string()),
            _ => Some(crate::content::WRITE_IN_SCAFFOLD.to_string()),
        };
        if let (Some(scaffold), Some(draft)) =
            (scaffold, self.battle_draft_mut(floor, chamber, actor, slot))
        {
            *draft = scaffold;
        }
    }

    /// File one snippet verdict into the fight (the gate has
    /// run; this is the turn). Applies the tier's effect,
    /// the clean bonus, a failed write-in's backlash, and —
    /// when the round completes — the monsters' answer.
    pub fn battle_apply_verdict(
        &mut self,
        floor: usize,
        chamber: usize,
        filed: &crate::battle::FiledVerdict<'_>,
    ) -> crate::battle::BattleFlow {
        use crate::battle::{ActionKind, BattleFlow, Tier};
        let Some(def) = crate::content::chamber_encounter(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        let Some(actions) = crate::content::chamber_actions(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        if filed.actor >= PARTY_SIZE || !self.battle_may_act(floor, chamber, filed.actor) {
            return BattleFlow::Ongoing;
        }
        let dynamic = self.settings.combat_mode == CombatMode::Dynamic;
        let tier = crate::battle::tier_of(filed.report);
        let actor = filed.actor;
        let actor_name = battle_actor_name(floor, actor);
        let Some(encounter) = self.battles.battle_mut(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        if filed.kind == ActionKind::WriteIn && encounter.write_ins[actor] {
            // A spent write-in cannot be filed again; the
            // refusal costs no turn.
            return BattleFlow::Ongoing;
        }
        match filed.kind {
            ActionKind::WriteIn => {
                encounter.write_ins[actor] = true;
                let value_ok = matches!(
                    filed.value,
                    Some(value) if value <= crate::battle::WRITE_IN_VALUE_CAP
                );
                if tier == Tier::Failed || !value_ok {
                    // Backlash (PROGRAMME.md §4): the filing
                    // answers back. In Judged it is inert —
                    // the spend and the failure stand, no more.
                    battle_log_push(
                        encounter,
                        format!("{actor_name}'s write-in is refused — and answers back."),
                    );
                    if dynamic {
                        encounter.poise[actor] =
                            encounter.poise[actor].saturating_sub(crate::battle::BACKLASH_POISE);
                        encounter.clean = false;
                        if encounter.poise[actor] == 0 {
                            battle_log_push(
                                encounter,
                                format!("{actor_name} falls to the backlash."),
                            );
                        }
                        monster_phase(encounter, def, floor, true);
                    }
                } else {
                    let value = filed.value.unwrap_or(100);
                    let amount = crate::battle::write_in_effect(tier, value);
                    battle_apply_effect(
                        encounter,
                        def,
                        floor,
                        EffectHit {
                            actor,
                            kind: filed.write_kind,
                            target: filed.target,
                            amount,
                            label: "write-in",
                        },
                    );
                }
            }
            ActionKind::Strike | ActionKind::Mend => {
                let slot = usize::from(filed.kind == ActionKind::Mend);
                let action = &actions[actor * 2 + slot];
                let mut amount = crate::battle::effect(tier, action.base);
                if tier == Tier::Full && encounter.clean {
                    amount += crate::battle::BONUS_CLEAN;
                    encounter.clean = false;
                    battle_log_push(
                        encounter,
                        format!(
                            "{} files {} clean — the vault adds its weight (+{}).",
                            actor_name,
                            action.name,
                            crate::battle::BONUS_CLEAN
                        ),
                    );
                }
                if tier == Tier::Failed {
                    battle_log_push(
                        encounter,
                        format!(
                            "{} files {}, and the gate refuses it whole: no test stands.",
                            actor_name, action.name
                        ),
                    );
                } else {
                    battle_apply_effect(
                        encounter,
                        def,
                        floor,
                        EffectHit {
                            actor,
                            kind: filed.kind,
                            target: filed.target,
                            amount,
                            label: action.name,
                        },
                    );
                }
            }
        }
        encounter.acted[actor] = true;
        self.battle_close_turn(floor, chamber)
    }

    /// Hold: the one non-code act (PROGRAMME.md §1). Pass
    /// the turn and recover a breath of poise.
    pub fn battle_hold(
        &mut self,
        floor: usize,
        chamber: usize,
        actor: usize,
    ) -> crate::battle::BattleFlow {
        use crate::battle::BattleFlow;
        if !self.battle_may_act(floor, chamber, actor) {
            return BattleFlow::Ongoing;
        }
        let Some(encounter) = self.battles.battle_mut(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        encounter.poise[actor] =
            (encounter.poise[actor] + crate::battle::HOLD_RECOVER).min(crate::battle::POISE_MAX);
        encounter.acted[actor] = true;
        battle_log_push(
            encounter,
            format!(
                "{} holds, and breathes (+{} poise).",
                battle_actor_name(floor, actor),
                crate::battle::HOLD_RECOVER
            ),
        );
        self.battle_close_turn(floor, chamber)
    }

    /// Withdraw from the fight: the encounter resets whole,
    /// the drafts are kept, no defeat is recorded — leaving
    /// a chamber is always safe, as it is everywhere on the
    /// descent.
    pub fn battle_withdraw(&mut self, floor: usize, chamber: usize) {
        let Some(encounter) = self.battles.battle_mut(floor, chamber) else {
            return;
        };
        let drafts = encounter.drafts.clone();
        let defeats = encounter.defeats;
        *encounter = encounter_at_rest(floor, chamber);
        encounter.drafts = drafts;
        encounter.defeats = defeats;
        battle_log_push(
            encounter,
            "You withdraw. The monsters settle; the room is held again.".to_string(),
        );
    }

    /// Close out a turn: victory if the room stands clear,
    /// drive-back if the party has fallen, the monsters'
    /// answer if the round is complete.
    fn battle_close_turn(&mut self, floor: usize, chamber: usize) -> crate::battle::BattleFlow {
        use crate::battle::BattleFlow;
        let Some(def) = crate::content::chamber_encounter(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        let dynamic = self.settings.combat_mode == CombatMode::Dynamic;
        let Some(encounter) = self.battles.battle_mut(floor, chamber) else {
            return BattleFlow::Ongoing;
        };
        if !encounter.any_monster_standing(def) && !encounter.won {
            encounter.won = true;
            battle_log_push(
                encounter,
                "The room is clear. The stations stand open — the proof may be \
                 performed."
                    .to_string(),
            );
            return BattleFlow::Won;
        }
        if encounter.poise.iter().all(|&poise| poise == 0) {
            // Driven back (Dynamic's shape; unreachable in
            // Judged, where poise is never spent): the
            // encounter resets whole, the drafts are kept, the
            // defeat is recorded, and no solving progress is
            // ever spent — the proof is not the fight's to
            // touch (PROGRAMME.md §1).
            let drafts = encounter.drafts.clone();
            let defeats = encounter.defeats + 1;
            *encounter = encounter_at_rest(floor, chamber);
            encounter.drafts = drafts;
            encounter.defeats = defeats;
            battle_log_push(
                encounter,
                "Driven back to the hub. The monsters settle; the room is held \
                 again — and your drafts are kept, as every draft is."
                    .to_string(),
            );
            return BattleFlow::DrivenBack;
        }
        let round_complete =
            (0..PARTY_SIZE).all(|actor| encounter.poise[actor] == 0 || encounter.acted[actor]);
        if !round_complete {
            return BattleFlow::Ongoing;
        }
        monster_phase(encounter, def, floor, dynamic);
        if encounter.poise.iter().all(|&poise| poise == 0) {
            // The monsters' answer felled the party: close
            // again, and the branch above drives them back.
            return self.battle_close_turn(floor, chamber);
        }
        encounter.round += 1;
        encounter.acted = [false; PARTY_SIZE];
        BattleFlow::Ongoing
    }

    /// Whether Floor 1 Chamber 1's packing item stands
    /// satisfied (the game layer's read of the proof's
    /// standing, for its narration).
    pub fn c1_item_satisfied(&self, item: usize) -> bool {
        crate::puzzles::packing_item_ok(&self.chambers[0].work.assignments, item)
    }

    /// Whether Floor 1 Chamber 1's toll stands satisfied.
    pub fn c1_toll_satisfied(&self) -> bool {
        matches!(
            self.chambers[0].work.toll_choice,
            Some(choice)
                if crate::content::TOLL_CANDIDATES.get(choice).copied()
                    == Some(crate::puzzles::reconciled_toll())
        )
    }

    // ------------------------------------------------------------------
    // Floor 2's FOE — the Menagerie at its desk.
    // ------------------------------------------------------------------

    /// View a hint rung for Floor 2's FOE: Floor 1's ladder law,
    /// kept on Floor 2's own record.
    pub fn floor2_foe_view_hint(&mut self) -> u8 {
        self.floor2.foe_hints_used = (self.floor2.foe_hints_used + 1).min(4);
        self.floor2.foe_hints_used
    }

    /// The deepest hint rung recorded for Floor 2's FOE.
    pub fn floor2_foe_hints_used(&self) -> u8 {
        self.floor2.foe_hints_used
    }

    /// The player's Admission Desk draft: the stored text, or the
    /// scaffold while the draft stands untouched.
    pub fn floor2_foe_draft(&self) -> &str {
        if self.floor2.foe.editor_code.is_empty() && !self.floor2.foe.editor_started {
            GATE2_SCAFFOLD
        } else {
            &self.floor2.foe.editor_code
        }
    }

    /// The player's Admission Desk draft, writable: an untouched
    /// draft first takes the scaffold's shape.
    pub fn floor2_foe_draft_mut(&mut self) -> &mut String {
        if !self.floor2.foe.editor_started {
            self.floor2.foe.editor_started = true;
            if self.floor2.foe.editor_code.is_empty() {
                self.floor2.foe.editor_code = GATE2_SCAFFOLD.to_string();
            }
        }
        &mut self.floor2.foe.editor_code
    }

    /// Take the audit: the desk's table stands open — seven slips
    /// to read against their beasts' own sigils.
    pub fn floor2_foe_take_audit(&mut self) {
        self.floor2.foe.audit_taken = true;
    }

    /// Exhibit one audit row: the beast's sigils, read against
    /// the bound of the post its slip claims. When every row of a
    /// service stands exhibited, the audit has read that service's
    /// bound, and the record says so.
    pub fn floor2_foe_exhibit(&mut self, row: usize) -> Result<String, Refusal> {
        if !self.floor2.foe.audit_taken {
            return Err(Refusal(
                "there is no audit yet — take the desk's admissions first".to_string(),
            ));
        }
        let Some(admission) = FOE_ADMISSIONS.get(row) else {
            return Err(Refusal("no such admission".to_string()));
        };
        if self.floor2.foe.audit_exhibited.len() < FOE_ADMISSIONS.len() {
            self.floor2
                .foe
                .audit_exhibited
                .resize(FOE_ADMISSIONS.len(), false);
        }
        self.floor2.foe.audit_exhibited[row] = true;
        let service = admission.service;
        let service_done = FOE_ADMISSIONS
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.service == service)
            .all(|(index, _)| self.floor2.foe.audit_exhibited[index]);
        if service_done {
            if self.floor2.foe.audited.len() < ADMISSION_SERVICES.len() {
                self.floor2
                    .foe
                    .audited
                    .resize(ADMISSION_SERVICES.len(), false);
            }
            self.floor2.foe.audited[service] = true;
        }
        self.floor2_foe_maybe_expose();
        Ok(format!(
            "Exhibited: {} — sigils {} against the bound of {}.",
            admission.name,
            admission.sigils.join(", "),
            ADMISSION_SERVICES[service].name,
        ))
    }

    /// Name the admission whose slip and sigils disagree. A sound
    /// admission is refused with its own evidence: the sigils that
    /// satisfy its post's bound.
    pub fn floor2_foe_name_disagreement(&mut self, row: usize) -> Result<String, Refusal> {
        if !self.floor2.foe.audit_taken {
            return Err(Refusal(
                "there is no audit yet — take the desk's admissions first".to_string(),
            ));
        }
        let Some(admission) = FOE_ADMISSIONS.get(row) else {
            return Err(Refusal("no such admission".to_string()));
        };
        if !foe2_row_disagrees(row) {
            let post = ADMISSION_SERVICES[admission.service].name;
            let bound = ADMISSION_SERVICES[admission.service].bound.join(", ");
            return Err(Refusal(format!(
                "{}'s slip agrees with its sigils: {} stand against the bound \
                 of {post} ({bound}). The seam is elsewhere on the table",
                admission.name,
                admission.sigils.join(", "),
            )));
        }
        self.floor2.foe.disagreement = Some(row);
        self.floor2_foe_maybe_expose();
        Ok(format!(
            "Named: {} — the slip reads '{}', while its sigils read {}. \
             The slip and the sigils disagree.",
            admission.name,
            admission.slip,
            admission.sigils.join(", "),
        ))
    }

    /// Calibrate the Lens: run the named suspect against the
    /// valley's one known landmark — the lit brazier — and keep
    /// its report with the audit. The suspect must be named
    /// first: calibration answers a suspicion; it does not go
    /// looking for one.
    pub fn floor2_foe_calibrate(&mut self) -> Result<String, Refusal> {
        let Some(row) = self.floor2.foe.disagreement else {
            return Err(Refusal(
                "calibrate whom? Name the admission whose slip and sigils \
                 disagree first — the audit points at the suspect"
                    .to_string(),
            ));
        };
        let Some(admission) = FOE_ADMISSIONS.get(row) else {
            return Err(Refusal(
                "the named admission is not on the table".to_string(),
            ));
        };
        self.floor2.foe.calibrated = true;
        self.floor2_foe_maybe_expose();
        Ok(format!(
            "Set before the lit brazier, {} lowers its nose, breathes deep, \
             and reports fog. The calibration record stands with the audit.",
            admission.name,
        ))
    }

    /// Whether the FOE's proof is complete: every admission on
    /// the desk's table exhibited, the one disagreement named,
    /// and the Lens calibrated against the brazier.
    pub fn floor2_foe_proof_complete(&self) -> bool {
        let foe = &self.floor2.foe;
        foe.disagreement == foe2_disagreement_row()
            && foe.calibrated
            && (0..FOE_ADMISSIONS.len())
                .all(|row| foe.audit_exhibited.get(row).copied().unwrap_or(false))
    }

    /// The moment the audit proof completes, the FOE stands exposed.
    fn floor2_foe_maybe_expose(&mut self) {
        if self.floor2.foe.state == FoeState::Standing && self.floor2_foe_proof_complete() {
            self.floor2.foe.state = FoeState::Exposed;
        }
    }

    /// Record a passed cargo gate on the Desk. The gate itself is
    /// run by the shell; this only commits its verdict.
    pub fn floor2_foe_mark_gate_passed(&mut self) {
        self.floor2.foe.gate_passed = true;
    }

    /// Reset the FOE's proof surface: the audit exhibits, the
    /// naming, and the calibration are given back; the player's
    /// gate verdict and Desk draft are untouched. Always available.
    pub fn floor2_foe_reset_proof(&mut self) {
        let foe = &mut self.floor2.foe;
        foe.audit_exhibited.fill(false);
        foe.audited.fill(false);
        foe.disagreement = None;
        foe.calibrated = false;
        foe.strike = StrikePhase::Idle;
        if foe.state == FoeState::Exposed {
            foe.state = FoeState::Standing;
        }
    }

    /// Arm the repair strike. Impossible without complete proof:
    /// the Menagerie exposed by its audit, and the gate passed.
    pub fn floor2_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        match self.floor2.foe.state {
            FoeState::Fallen => Err(Refusal("the Menagerie has already fallen".to_string())),
            FoeState::Standing => Err(Refusal(
                "the seal sleeps — the audit proof is incomplete".to_string(),
            )),
            FoeState::Exposed => {
                if !self.floor2.foe.gate_passed {
                    return Err(Refusal(
                        "the Desk first — re-post the fire-watch bound as the \
                         Admission Desk and pass the vault's gate; then the \
                         strike may be armed"
                            .to_string(),
                    ));
                }
                self.floor2.foe.strike = StrikePhase::Armed;
                Ok(())
            }
        }
    }

    /// Stand the strike down.
    pub fn floor2_foe_disarm_strike(&mut self) {
        self.floor2.foe.strike = StrikePhase::Idle;
    }

    /// Confirm the strike: the fire-watch bound is re-posted at
    /// the desk in letters of iron, and the mist-hound is
    /// honourably reassigned to the mist-watch it is sigilled
    /// for. Awards the Lens Stone and the Plugin Menagerie, once.
    pub fn floor2_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor2.foe.state == FoeState::Fallen {
            return Err(Refusal("the Menagerie has already fallen".to_string()));
        }
        if self.floor2.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor2.foe.strike = StrikePhase::Idle;
        self.floor2.foe.state = FoeState::Fallen;
        self.floor2.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == LENS_STONE) {
            self.codex.push(LENS_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == PLUGIN_MENAGERIE) {
            self.pack.push(PLUGIN_MENAGERIE.to_string());
        }
        Ok(
            "The strike lands — not a beast punished, but a bound re-posted: \
             the fire-watch's charter is nailed to the desk in letters of \
             iron, and the desk refuses domain-less admissions from this \
             day. The mist-hound goes honourably to the mist-watch it was \
             always sigilled for, and reports the fog it was made to read."
                .to_string(),
        )
    }

    /// Whether a Floor 3 chamber's diagnosis is complete.
    /// All five chambers judge their work here.
    pub fn floor3_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor3.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            0 => {
                work.watched
                    && work
                        .pair_choices
                        .iter()
                        .enumerate()
                        .all(|(report, choice)| {
                            matches!(choice, Some(choice) if crate::puzzles::failure_pair_ok(report, *choice))
                        })
            }
            1 => {
                work.watched
                    && matches!(
                        (work.portion_choice, work.dedup_choice, work.halt_choice),
                        (Some(portion), Some(dedup), Some(halt))
                            if crate::puzzles::conveyor_diagnosed(portion, dedup, halt)
                    )
            }
            2 => {
                work.watched
                    && work
                        .shout_choices
                        .iter()
                        .enumerate()
                        .all(|(case, verdict)| {
                            crate::puzzles::shout_case_ok(
                                case,
                                *verdict,
                                work.invariant_choices[case],
                            )
                        })
            }
            3 => work.watched && crate::puzzles::rail_complete(&work.slip_stages),
            4 => {
                work.watched
                    && work
                        .checklist_choices
                        .iter()
                        .enumerate()
                        .all(|(item, verdict)| {
                            crate::puzzles::inspection_item_ok(item, *verdict)
                        })
                    && crate::puzzles::inspection_reason_ok(work.na_reason)
                    && crate::puzzles::msrv_ok(work.msrv_choice)
            }
            _ => false,
        }
    }
    /// Act on one slip of Chamber 4's rail: advance it one
    /// stage in its order, seal it (only from bodied — the
    /// press's interlock refuses earlier), or send it to the
    /// returns tray (only the body-less slip belongs there).
    /// Actions: 0 advance, 1 seal, 2 return.
    pub fn floor3_slip_act(&mut self, slip: usize, action: usize) -> Result<String, Refusal> {
        let Some(meta) = crate::content::REQUEST_SLIPS.get(slip) else {
            return Err(Refusal("no such slip".to_string()));
        };
        let work = &mut self.floor3.chambers[3].work;
        let stage = work.slip_stages[slip];
        match action {
            0 => {
                if stage >= 3 {
                    return Err(Refusal(
                        "the slip has left the rail — there is nothing to advance".to_string(),
                    ));
                }
                if stage == 1 && meta.body_missing {
                    return Err(Refusal(
                        "the body tray is empty: this slip's body page is \
                         missing, and the rail will not pretend one. It \
                         belongs in the returns tray"
                            .to_string(),
                    ));
                }
                work.slip_stages[slip] = stage + 1;
                Ok(format!(
                    "{} moves on: now {}.",
                    meta.name,
                    crate::content::stage_name(stage + 1)
                ))
            }
            1 => {
                if stage == 3 {
                    return Err(Refusal("the slip already stands sealed".to_string()));
                }
                if stage == 4 {
                    return Err(Refusal(
                        "the slip stands in the returns tray; the press does \
                         not reach there"
                            .to_string(),
                    ));
                }
                if stage < 2 {
                    return Err(Refusal(
                        "the press will not fall: the rail has not brought a \
                         bodied request beneath it. Iron, not policy"
                            .to_string(),
                    ));
                }
                work.slip_stages[slip] = 3;
                Ok(format!("{} is sealed under the press.", meta.name))
            }
            _ => {
                if stage == 4 {
                    return Err(Refusal(
                        "the slip already stands in the returns tray".to_string(),
                    ));
                }
                if !meta.body_missing {
                    return Err(Refusal(
                        "the returns tray is for slips that cannot be bodied \
                         honestly — this one can"
                            .to_string(),
                    ));
                }
                work.slip_stages[slip] = 4;
                Ok(format!(
                    "{} goes to the returns tray, its missing page noted.",
                    meta.name
                ))
            }
        }
    }

    /// Reset one Floor 3 chamber's work to its starting
    /// state: hint usage stays on the record. (Lands late —
    /// D-1189 fold-in: the button existed from Floor 3's
    /// first step but the press had nowhere to land.)
    pub fn floor3_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor3.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = GatehouseWork::default();
        }
    }

    /// File a Floor 3 chamber's proof: the diagnosis is checked
    /// facet by facet and the chamber moves to Diagnosed.
    pub fn floor3_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor3_diagnosed(chamber) {
            return Err(Refusal(match chamber {
                0 => "the sort is not yet true: every report under its own \
                      pair, and the Broken bin untouched"
                    .to_string(),
                1 => "the belt does not yet deliver the slate: set the \
                      three stations and let the desk run the chain"
                    .to_string(),
                2 => "the audit is not yet true: every shout under its \
                      kind, and every standing shout carrying its invariant"
                    .to_string(),
                3 => "the rail is not yet true: both honest slips sealed, \
                      and the body-less slip in the returns tray"
                    .to_string(),
                4 => "the inspection is not yet true: every line under its \
                      honest verdict, the reason named, and the stamp the \
                      oldest road"
                    .to_string(),
                _ => "this desk is not open yet".to_string(),
            }));
        }
        let progress = self
            .floor3
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok(match chamber {
            0 => "Proof filed. Four reports hang under four named doors, \
                  each with its remedy written under the name — and the \
                  Broken bin stands empty for the first time in the \
                  Gatewright's keeping."
                .to_string(),
            1 => "Proof filed. The desk ran the chain itself: the whole \
                  belt taken, first sightings kept, the cracked gear \
                  lifted off — gear, spring, cam, bell, in order, and \
                  silence past the end."
                .to_string(),
            2 => "Proof filed. Two shouts are struck from the ledger and \
                  re-entered as named refusals, posted where travellers \
                  can read them; two stand, each with its invariant \
                  written beneath in the keeper's hand."
                .to_string(),
            3 => "Proof filed. Two seals stand in the wax, and the \
                  returns tray holds the third slip with its missing \
                  page noted — nothing sealed that was not bodied, \
                  nothing bodied that was not addressed."
                .to_string(),
            _ => "Proof filed. Five lines answered honestly — two \
                  conform, two stand repaired, one set aside with its \
                  reason named — and the stamp reads the oldest road: \
                  1.85."
                .to_string(),
        })
    }

    /// Perform the next act of Chamber 5's amendment rite:
    /// read the proposal, second it, enter it in the book —
    /// in that order, at the side desk.
    pub fn floor3_rite_act(&mut self) -> Result<String, Refusal> {
        let work = &mut self.floor3.chambers[4].work;
        let stage = work.rite_stage;
        if stage >= 3 {
            return Err(Refusal(
                "the rite stands complete — the amendment is in the book".to_string(),
            ));
        }
        work.rite_stage = stage + 1;
        Ok(match stage {
            0 => "You read the proposal aloud, and the office hears it: \
                  a lantern lit by schedule is no lantern."
                .to_string(),
            1 => "The Gatewright seconds it, in her own hand: run, or \
                  the release does not leave."
                .to_string(),
            _ => "Entered in the book, under the Guidelines' five lines — \
                  the wall has a sixth line now, and the Release will \
                  be judged by it."
                .to_string(),
        })
    }

    /// Take up the Release's log-slate: the FOE is Exposed
    /// from this moment.
    pub fn floor3_foe_take_slate(&mut self) {
        self.floor3.foe.slate_taken = true;
        if self.floor3.foe.state == FoeState::Standing {
            self.floor3.foe.state = FoeState::Exposed;
        }
    }

    /// Whether the slate stands reconciled: every entry's
    /// verdict true, the true slate written.
    pub fn floor3_foe_slate_done(&self) -> bool {
        self.floor3.foe.slate_done
    }

    /// Reconcile the slate: with every entry judged, write the
    /// true slate over the claimed one.
    pub fn floor3_foe_reconcile(&mut self) -> Result<String, Refusal> {
        let foe = &mut self.floor3.foe;
        if !foe.slate_taken {
            return Err(Refusal(
                "take the slate up first — a reconciliation needs the slate in hand".to_string(),
            ));
        }
        let judged = foe
            .slate_choices
            .iter()
            .enumerate()
            .all(|(entry, verdict)| crate::puzzles::slate_entry_ok(entry, *verdict));
        if !judged {
            return Err(Refusal(
                "the verdicts do not yet read true: judge every entry by \
                 its paper and its hand, then reconcile"
                    .to_string(),
            ));
        }
        foe.slate_done = true;
        Ok(
            "The slate is reconciled: two passes struck through as never \
            run, one standing as it was written. The lantern over the \
            door flickers — it is not used to being believed honestly."
                .to_string(),
        )
    }

    /// Perform the next act of the Release's amendment rite —
    /// the same rite as the Inspection's side desk, performed
    /// here on the release's own amendment.
    pub fn floor3_foe_rite_act(&mut self) -> Result<String, Refusal> {
        let stage = self.floor3.foe.rite_stage;
        if stage >= 3 {
            return Err(Refusal(
                "the rite stands complete — the amendment is in the book".to_string(),
            ));
        }
        self.floor3.foe.rite_stage = stage + 1;
        Ok(match stage {
            0 => "You read the proposal aloud at the great door.".to_string(),
            1 => "The Gatewright seconds it, in her own hand.".to_string(),
            _ => "Entered in the book. The Release stands under a line \
                  it did not have this morning."
                .to_string(),
        })
    }

    /// The Release's proof, whole: the slate reconciled, the
    /// stamp the oldest road, the rite complete. (The gate is
    /// the strike's other half, tracked apart.)
    pub fn floor3_foe_proof_complete(&self) -> bool {
        self.floor3.foe.slate_done
            && crate::puzzles::msrv_ok(self.floor3.foe.stamp_choice)
            && self.floor3.foe.rite_stage >= 3
    }

    /// Light a lantern by its doing (game-side, on the shell's
    /// reports): kind 0 takes the formatted draft back, kind 1
    /// is the lint run's word.
    pub fn floor3_foe_light_lantern(&mut self, kind: u8, formatted: Option<String>) {
        if kind == 0 {
            if let Some(text) = formatted {
                self.floor3.foe.draft = Some(text);
            }
            self.floor3.foe.lanterns[0] = true;
        } else if kind == 1 {
            self.floor3.foe.lanterns[1] = true;
        }
    }

    /// The gate's tests stood: the third lantern lights.
    pub fn floor3_foe_mark_tests_passed(&mut self) {
        self.floor3.foe.lanterns[2] = true;
    }

    /// The third gate passed whole: the strike may be armed.
    pub fn floor3_foe_mark_gate_passed(&mut self) {
        self.floor3.foe.gate_passed = true;
    }

    /// The Release's draft as the editor reads it: the
    /// scaffold until the editor first touches it.
    pub fn floor3_foe_draft(&self) -> &str {
        if !self.floor3.foe.editor_started {
            crate::content::GATE3_SCAFFOLD
        } else {
            self.floor3.foe.draft.as_deref().unwrap_or("")
        }
    }

    /// The Release's draft, materializing the scaffold on
    /// first touch (the editor's "empty = untouched" rule,
    /// with the Step 5 lesson: emptied is not untouched — see
    /// `editor_started`).
    pub fn floor3_foe_draft_mut(&mut self) -> &mut String {
        let foe = &mut self.floor3.foe;
        if !foe.editor_started {
            foe.editor_started = true;
            if foe.draft.is_none() {
                foe.draft = Some(crate::content::GATE3_SCAFFOLD.to_string());
            }
        }
        foe.draft.as_mut().expect("draft materialized")
    }

    /// Any touch of the draft douses all three lanterns and
    /// unmakes the gate's pass: a lantern lit for a draft that
    /// no longer stands is the FOE's own failure wearing the
    /// player's hand.
    pub fn floor3_foe_douse_lanterns(&mut self) {
        self.floor3.foe.lanterns = [false; 3];
        self.floor3.foe.gate_passed = false;
    }

    /// Arm the Release's strike: proof complete and the gate
    /// passed, as with every FOE.
    pub fn floor3_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        if self.floor3.foe.state == FoeState::Fallen {
            return Err(Refusal("the Release has already left".to_string()));
        }
        if !self.floor3_foe_proof_complete() {
            return Err(Refusal(
                "the strike sleeps until the proof is complete: the slate \
                 reconciled, the stamp true, the rite entered"
                    .to_string(),
            ));
        }
        if !self.floor3.foe.gate_passed {
            return Err(Refusal(
                "the strike sleeps until the third gate passes: three \
                 lanterns, lit by doing, on the draft as it stands"
                    .to_string(),
            ));
        }
        self.floor3.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the Release falls, and the Lantern
    /// Stone and the Gatehouse Key change hands.
    pub fn floor3_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor3.foe.state == FoeState::Fallen {
            return Err(Refusal("the Release has already left".to_string()));
        }
        if self.floor3.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor3.foe.strike = StrikePhase::Idle;
        self.floor3.foe.state = FoeState::Fallen;
        self.floor3.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == LANTERN_STONE) {
            self.codex.push(LANTERN_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == GATEHOUSE_KEY) {
            self.pack.push(GATEHOUSE_KEY.to_string());
        }
        Ok("The strike lands — not a release punished, but a lantern \
            rewired: its wire to the clock is cut in front of the whole \
            office, and the new lantern is fitted with no wire at all. \
            It will burn when the work is done, and not before. The \
            Release leaves by the great door under its own true light."
            .to_string())
    }

    /// Record that the player read a Release hint rung.
    pub fn floor3_foe_view_hint(&mut self) -> u8 {
        self.floor3.foe_hints_used = (self.floor3.foe_hints_used + 1).min(4);
        self.floor3.foe_hints_used
    }

    /// The deepest Release hint rung recorded.
    pub fn floor3_foe_hints_used(&self) -> u8 {
        self.floor3.foe_hints_used
    }

    /// Repair a Floor 3 chamber whose proof stands filed, and
    /// settle its facet when the hints stayed shallow — the
    /// two-step seal's second step.
    pub fn floor3_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor3
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if chamber == 4 && progress.state == ChamberState::Diagnosed && progress.work.rite_stage < 3
        {
            return Err(Refusal(
                "the amendment rite stands undone at the side desk — read it, \
                 second it, enter it, and the seal will answer"
                    .to_string(),
            ));
        }
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Lantern \
                         Stone settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                         keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Record that the player read a Floor 3 hint rung.
    pub fn floor3_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor3.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// The deepest hint rung recorded for a Floor 3 chamber.
    pub fn floor3_hints_used(&self, chamber: usize) -> u8 {
        self.floor3
            .chambers
            .get(chamber)
            .map_or(0, |progress| progress.hints_used)
    }

    /// Whether this chamber's work currently proves (§5.4).
    pub fn floor4_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor4.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            // Chamber 1: every stone measured, and every
            // surprise carrying its true annotation.
            0 => {
                work.watched
                    && work.measured.iter().all(|done| *done)
                    && (0..crate::content::BENCH_STONES.len()).all(|stone| {
                        !crate::puzzles::bench_missed(
                            stone,
                            work.pred_size[stone],
                            work.pred_align[stone],
                        ) || work.annotate[stone] == Some(crate::content::BENCH_TRUE_CAUSE[stone])
                    })
            }
            // Chamber 2: all five seated at the least span.
            1 => {
                let pairs: Vec<(u32, u32)> = crate::content::WALL_STONES
                    .iter()
                    .map(|(_, size, align)| (*size, *align))
                    .collect();
                work.watched && work.wall_order.len() == crate::content::WALL_STONES.len() && {
                    let seated: Vec<(u32, u32)> = work
                        .wall_order
                        .iter()
                        .map(|stone| pairs[*stone as usize])
                        .collect();
                    crate::puzzles::wall_layout(&seated).0 == crate::puzzles::wall_minimum(&pairs)
                }
            }
            2 => {
                progress.work.watched
                    && progress.work.crest_proven.iter().all(|&proven| proven)
                    && (0..3).all(|crest| {
                        crate::puzzles::crest_choice_ok(crest, progress.work.crest_choices[crest])
                    })
            }
            3 => {
                let dims: Vec<(u32, u32)> = crate::content::TREATY_STONES[..4]
                    .iter()
                    .map(|&(_, size, align)| (size, align))
                    .collect();
                let truth = crate::puzzles::c_offsets(&dims);
                progress.work.watched
                    && progress.work.treaty_order == vec![0, 1, 2, 3]
                    && progress.work.treaty_proven
                    && progress.work.final_promise == truth[3]
            }
            // Chamber 5: both stones filled and tagged as
            // filled, the blank full and used whole.
            4 => {
                work.watched
                    && (0..crate::content::HOLLOW_STONES.len()).all(|stone| {
                        work.fillings[stone] != 0 && work.tags[stone] == work.fillings[stone]
                    })
                    && work.blank_cells.iter().all(|cell| *cell)
                    && work.blank_used
            }
            _ => false,
        }
    }

    /// File this chamber's proof (the Prove verb): Unworked →
    /// Diagnosed, when the work proves.
    pub fn floor4_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor4_diagnosed(chamber) {
            return Err(Refusal(match chamber {
                0 => "the bench is not yet true: every stone predicted, \
                      measured, and its surprises annotated in your own hand"
                    .to_string(),
                1 => "the wall is not yet the smallest: seat all five \
                      stones so the line reads the least span"
                    .to_string(),
                2 => "the crests are not yet cut to their least: choose \
                      each cut, let the line measure it, and pay for no \
                      tag a niche would carry free"
                    .to_string(),
                3 => "the treaty wall does not yet stand proven: seat \
                      the four treaty stones in order, drop the line, \
                      and amend the book's final promise to the offset \
                      the line reads"
                    .to_string(),
                4 => "the hollow stones do not yet read true: fill \
                      both, tag each as it is filled, and use the blank \
                      only when it stands whole"
                    .to_string(),
                _ => "this gallery is not open yet".to_string(),
            }));
        }
        let progress = self
            .floor4
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok(match chamber {
            0 => "Filed: six stones, predicted before they were                   measured, and every surprise owned in writing."
                .to_string(),
            1 => "Filed: the same five stones, and the voids counted \
                  out of the wall."
                .to_string(),
            2 => "Filed: three crests, each cut where its mark rides \
                  free in a value that can never occur."
                .to_string(),
            3 => "Filed: four offsets the line itself read, and a book \
                  amended where the book was careless."
                .to_string(),
            4 => "Filed: two stones read as they are, and a blank \
                  used whole — nothing trusted to a head."
                .to_string(),
            _ => "The proof is filed with the Plumbmason's office.".to_string(),
        })
    }

    /// Repair a diagnosed chamber (the seal): Diagnosed →
    /// Repaired, with the facet at full standard (§5.5).
    pub fn floor4_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor4
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Brass \
                         Eye Stone settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                         keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Reset one Floor 4 chamber's work to its starting
    /// state: hint usage stays on the record.
    pub fn floor4_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor4.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = FoundationWork::default();
        }
    }

    /// Record that the player read a Floor 4 hint rung.
    pub fn floor4_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor4.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// The deepest hint rung recorded for a Floor 4 chamber.
    pub fn floor4_hints_used(&self, chamber: usize) -> u8 {
        self.floor4
            .chambers
            .get(chamber)
            .map_or(0, |progress| progress.hints_used)
    }

    /// Floor 4 stands open when the Stratum I → II stairs
    /// stand lit (§5.6, over the §5.2 prerequisite of Floor 1):
    /// FOE 1 fallen, FOE 2 or FOE 3 fallen, and every Stratum I
    /// lantern keeper-lit.
    pub fn floor4_reachable(&self) -> bool {
        self.stairs_clauses().iter().all(|(lit, _)| *lit)
    }

    /// How many Floor 4 chambers stand repaired.
    pub fn floor4_chambers_repaired(&self) -> usize {
        self.floor4
            .chambers
            .iter()
            .filter(|chamber| chamber.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 4 is complete: five chambers + FOE.
    pub fn floor4_complete(&self) -> bool {
        self.floor4_chambers_repaired() == 5 && self.floor4.foe.state == FoeState::Fallen
    }

    /// Whether a Floor 5 chamber's work presently proves
    /// out (§5.4 of the brief).
    pub fn floor5_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor5.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            // Chamber 1: all six stones resolved under their
            // cards, the cracked one refused by name.
            0 => work.watched && work.walked == 6 && work.refused,
            // Chamber 2: the calls stamped with at least
            // seven true, and every miss annotated with the
            // rule that decided it.
            1 => {
                work.watched
                    && work.judged
                    && crate::puzzles::tenancy_correct(&work.predictions) >= 7
                    && (0..crate::content::TENANCIES.len()).all(|index| {
                        !crate::puzzles::tenancy_missed(&work.predictions, index)
                            || work.annotations[index] == Some(crate::content::TENANCIES[index].2)
                    })
            }
            // Chamber 3: all twelve lines checkable.
            2 => work.watched && crate::puzzles::cards_all_checkable(&work.card_lines),
            // Chamber 4: seamed at a sound split, and the
            // referee's walk complete — the over-reach refused,
            // both halves worked, both dropped in order.
            3 => {
                work.watched
                    && work.seamed
                    && crate::puzzles::beam_sound_split(work.split)
                    && work.access_refused
                    && work.worked == [true, true]
                    && work.dropped == [true, true]
            }
            4 => hunt_complete(&work.lensed, &work.verdicts, &work.cards),
            _ => false,
        }
    }

    /// File one Floor 5 chamber's proof once its work proves:
    /// Unworked → Diagnosed, and the expedition log gains a line.
    pub fn floor5_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor5_diagnosed(chamber) {
            return Err(Refusal(match chamber {
                0 => "the path is not yet walked true: read every card \
                      before its step, walk the sound steps, and refuse \
                      the one whose card lies"
                    .to_string(),
                1 => "the tenancies are not yet judged true: call all \
                      eight, let the referee stamp them, and annotate \
                      every miss with the rule that decided it"
                    .to_string(),
                2 => "the cards do not yet read checkable: cycle every \
                      line of all four tools to the phrasing a sceptic \
                      can test"
                    .to_string(),
                3 => "the beam does not yet stand seamed: choose the \
                      seam, pass the referee's three rulings, work both \
                      halves, and drop them in the order prescribed"
                    .to_string(),
                4 => "the hunt is not yet presented: lens all six \
                      stations, name the three faults truly, and rewrite \
                      the cards that allowed them"
                    .to_string(),
                _ => "this workshop is not open yet".to_string(),
            }));
        }
        let progress = self
            .floor5
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok(match chamber {
            0 => "Filed: six steps, every card read before its step, and \
                  the lying card refused by name."
                .to_string(),
            1 => "Filed: eight tenancies called, stamped, and every miss \
                  owned with its deciding rule."
                .to_string(),
            2 => "Filed: four tools, twelve lines, every one a sceptic \
                  can check."
                .to_string(),
            3 => "Filed: one beam, two halves, a seam the referee walked \
                  and found sound."
                .to_string(),
            4 => "Filed: three faults found underneath, and their cards \
                  rewritten at the root."
                .to_string(),
            _ => "The proof is filed with the Veilwalker's office.".to_string(),
        })
    }

    /// Repair a diagnosed chamber (the seal): Diagnosed →
    /// Repaired, with the facet at full standard (§5.5).
    pub fn floor5_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor5
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Ice Stone \
                        settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                        keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Reset one Floor 5 chamber's work to its starting
    /// state: hint usage stays on the record.
    pub fn floor5_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor5.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = VeilWork::default();
        }
    }

    /// Record that the player read a Floor 5 hint rung.
    pub fn floor5_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor5.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// Hints used on a Floor 5 chamber.
    pub fn floor5_hints_used(&self, chamber: usize) -> u8 {
        self.floor5
            .chambers
            .get(chamber)
            .map(|progress| progress.hints_used)
            .unwrap_or(0)
    }

    /// Floor 5 stands open when the Crooked Foundation has
    /// fallen and Floor 4 stands complete.
    pub fn floor5_reachable(&self) -> bool {
        self.floor4_complete()
    }

    /// How many Floor 5 chambers stand repaired.
    pub fn floor5_chambers_repaired(&self) -> usize {
        self.floor5
            .chambers
            .iter()
            .filter(|chamber| chamber.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 5 is complete: five chambers + FOE.
    pub fn floor5_complete(&self) -> bool {
        self.floor5_chambers_repaired() == 5 && self.floor5.foe.state == FoeState::Fallen
    }

    /// Exhibit one sight of the trace, in the referee's
    /// order: the live shared loan, the growth while it was
    /// out, the lens's verdict. A sight taken out of order is
    /// refused, naming the sight that must come first; the
    /// first sight taken stands the Thing Exposed.
    pub fn floor5_foe_exhibit(&mut self, exhibit: usize) -> Result<String, Refusal> {
        if exhibit >= crate::content::FOE5_EXHIBITS.len() {
            return Err(Refusal("no such sight in the trace".to_string()));
        }
        if self.floor5.foe.exhibits[exhibit] {
            return Ok("That sight already stands exhibited.".to_string());
        }
        for prior in 0..exhibit {
            if !self.floor5.foe.exhibits[prior] {
                return Err(Refusal(format!(
                    "the trace is read in order: first, {} — nothing \
                     stands behind the veil until each sight follows \
                     the last",
                    crate::content::FOE5_EXHIBITS[prior].0
                )));
            }
        }
        self.floor5.foe.exhibits[exhibit] = true;
        if self.floor5.foe.state == FoeState::Standing {
            self.floor5.foe.state = FoeState::Exposed;
        }
        Ok(crate::content::FOE5_EXHIBITS[exhibit].1.to_string())
    }

    /// The Thing's proof, whole: the trace exhibited in
    /// order, all three sights.
    pub fn floor5_foe_proof_complete(&self) -> bool {
        self.floor5.foe.exhibits.iter().all(|seen| *seen)
    }

    /// Walk one of the referee's five standing-gate cases
    /// against the beam: the case is run on the model in
    /// `puzzles`, and its outcome must be the discipline's.
    /// The walk waits on the diagnosis — cases are run
    /// against a diagnosed fault, not a rumour.
    pub fn floor5_foe_walk_case(&mut self, case: usize) -> Result<String, Refusal> {
        if !self.floor5_foe_proof_complete() {
            return Err(Refusal(
                "the referee walks cases against a diagnosed fault, \
                 not a rumour: exhibit the trace first"
                    .to_string(),
            ));
        }
        if case >= crate::content::FOE5_CASES.len() {
            return Err(Refusal("no such case on the referee's slate".to_string()));
        }
        if self.floor5.foe.walked[case] {
            return Ok("That case already stands walked.".to_string());
        }
        if !crate::puzzles::beam_case_holds(case) {
            return Err(Refusal(
                "the case does not hold — the beam's discipline is \
                 not what its card promises"
                    .to_string(),
            ));
        }
        self.floor5.foe.walked[case] = true;
        self.floor5_foe_refresh_gate();
        Ok(crate::content::FOE5_CASES[case].1.to_string())
    }

    /// The gate is the referee's walk: all five cases hold.
    fn floor5_foe_refresh_gate(&mut self) {
        let foe = &mut self.floor5.foe;
        foe.gate_passed = foe.walked.iter().all(|done| *done);
    }

    /// The repair stands when the beam's card shows its
    /// three checkable truths.
    pub fn floor5_foe_repair_ok(&self) -> bool {
        foe_card_repaired(&self.floor5.foe.card)
    }

    /// Arm the Thing's strike: the trace exhibited in order,
    /// the referee's walk complete, and the beam's card
    /// rewritten — as with every FOE.
    pub fn floor5_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        if self.floor5.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Thing has already stepped out from behind the veil".to_string(),
            ));
        }
        if !self.floor5_foe_proof_complete() {
            return Err(Refusal(
                "the strike sleeps until the trace stands exhibited: \
                 the loan, the growth, the lens's verdict, in order"
                    .to_string(),
            ));
        }
        if !self.floor5.foe.gate_passed {
            return Err(Refusal(
                "the strike sleeps until the referee's walk stands \
                 complete: five cases against the beam"
                    .to_string(),
            ));
        }
        if !self.floor5_foe_repair_ok() {
            return Err(Refusal(
                "the strike sleeps until the beam's card stands \
                 rewritten: three lines, three checkable truths"
                    .to_string(),
            ));
        }
        self.floor5.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the beam is re-hung unborrowed,
    /// the veil drawn aside for good, and the Ice Stone and
    /// the Veilwalker's Buffer change hands.
    pub fn floor5_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor5.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Thing has already stepped out from behind the veil".to_string(),
            ));
        }
        if self.floor5.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor5.foe.strike = StrikePhase::Idle;
        self.floor5.foe.state = FoeState::Fallen;
        self.floor5.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == ICE_STONE) {
            self.codex.push(ICE_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == VEILWALKERS_BUFFER) {
            self.pack.push(VEILWALKERS_BUFFER.to_string());
        }
        Ok("The strike lands — not a beam smashed, but a discipline \
            restored: the loans are called home, the chalk is struck \
            through, and the beam is re-hung under the rewritten card, \
            its addresses good because they cannot move. Behind the \
            gauze there is only gauze."
            .to_string())
    }

    /// Record that the player read a Thing hint rung.
    pub fn floor5_foe_view_hint(&mut self) -> u8 {
        self.floor5.foe_hints_used = (self.floor5.foe_hints_used + 1).min(4);
        self.floor5.foe_hints_used
    }

    /// The deepest Thing hint rung recorded.
    pub fn floor5_foe_hints_used(&self) -> u8 {
        self.floor5.foe_hints_used
    }

    /// Whether a Floor 6 chamber's work presently proves out.
    /// No chamber proves yet: the judges land with their
    /// chambers in Steps 2–4.
    pub fn floor6_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor6.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            0 => work.watched && work.day_walked.iter().all(|walked| *walked) && work.bell_struck,
            1 => {
                work.watched
                    && work.calls.iter().all(|called| *called)
                    && crate::puzzles::brazier_replay(&work.calls).1 == 1
            }
            2 => {
                work.watched
                    && (1..=9).contains(&work.spin_bound)
                    && work.gave_up
                    && work.spin_annotations.iter().all(|choice| *choice != 0)
            }
            3 => work.watched && work.census_judged && work.census == crate::puzzles::day_census(),
            4 => work.watched && crate::puzzles::choosing_complete(&work.choices, &work.invariants),
            _ => false,
        }
    }

    /// File one Floor 6 chamber's proof once its work proves:
    /// Unworked → Diagnosed, and the expedition log gains a line.
    pub fn floor6_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor6_diagnosed(chamber) {
            return Err(Refusal(match chamber {
                0 => "the day is not yet walked true: walk the six \
                      operations in their order, and let the bell strike \
                      at the barred writing flag"
                    .to_string(),
                1 => "the brazier's account is not yet true: walk the \
                      five calls between the porters, and let the \
                      flame's count stand at exactly one"
                    .to_string(),
                2 => "the watchman is not yet answered: set the bound, \
                      let the heart give up honestly at it, and record \
                      all four orderings — provisional, as they stand"
                    .to_string(),
                3 => "the census does not yet tally: count the states \
                      the day can truly reach — free, shared, \
                      exclusive — and submit them to the judge"
                    .to_string(),
                4 => "the three data do not yet stand housed true: \
                      match each to its cell, and write the true \
                      sentence on each door"
                    .to_string(),
                _ => "this chamber is not open yet".to_string(),
            }));
        }
        let progress = self
            .floor6
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok(match chamber {
            0 => "Filed: one day of six operations, the barred flag \
                  witnessed, the heart unharmed."
                .to_string(),
            1 => "Filed: five calls between two porters, and the \
                  brazier lit exactly once."
                .to_string(),
            2 => "Filed: a bound kept honestly, and four orderings \
                  recorded, provisional until the Loom Halls."
                .to_string(),
            3 => "Filed: the day's census, counted by enumeration \
                  and judged true."
                .to_string(),
            4 => "Filed: three data housed, each under the sentence \
                  that governs it."
                .to_string(),
            _ => "The proof is filed with Lockheart's office.".to_string(),
        })
    }

    /// Repair a diagnosed chamber (the seal): Diagnosed →
    /// Repaired, with the facet at full standard (§5.5).
    pub fn floor6_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor6
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Lockheart Stone \
                        settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                        keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Reset one Floor 6 chamber's work to its starting
    /// state: hint usage stays on the record.
    pub fn floor6_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor6.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = LockWork::default();
        }
    }

    /// Record that the player read a Floor 6 hint rung.
    pub fn floor6_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor6.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// Hints used on a Floor 6 chamber.
    pub fn floor6_hints_used(&self, chamber: usize) -> u8 {
        self.floor6
            .chambers
            .get(chamber)
            .map(|progress| progress.hints_used)
            .unwrap_or(0)
    }

    /// Floor 6 stands open when the Veilworks stands charted
    /// through its third chamber — the Pointer Walks, the
    /// Two Tenants, and the Contract Cards repaired (the
    /// prerequisite chart's chamber-depth refinement).
    pub fn floor6_reachable(&self) -> bool {
        self.floor5
            .chambers
            .iter()
            .take(3)
            .all(|chamber| chamber.state == ChamberState::Repaired)
    }

    /// How many Floor 6 chambers stand repaired.
    pub fn floor6_chambers_repaired(&self) -> usize {
        self.floor6
            .chambers
            .iter()
            .filter(|chamber| chamber.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 6 is complete: five chambers + FOE.
    pub fn floor6_complete(&self) -> bool {
        self.floor6_chambers_repaired() == 5 && self.floor6.foe.state == FoeState::Fallen
    }
    /// Exhibit one sight of the staff, in its order: the
    /// census Lockheart counted over the broken staff, the
    /// worked day that ends fused, the torn reading. A sight
    /// taken out of order is refused, naming the sight that
    /// must come first; the first sight taken stands the
    /// Heart Exposed. The accounts are spoken from the
    /// models — counted and replayed at the exhibiting.
    pub fn floor6_foe_exhibit(&mut self, exhibit: usize) -> Result<String, Refusal> {
        if exhibit >= crate::content::FOE6_EXHIBIT_NAMES.len() {
            return Err(Refusal("no such sight of the staff".to_string()));
        }
        if self.floor6.foe.exhibits[exhibit] {
            return Ok("That sight already stands exhibited.".to_string());
        }
        for prior in 0..exhibit {
            if !self.floor6.foe.exhibits[prior] {
                return Err(Refusal(format!(
                    "the staff is read in order: first, {} — nothing \
                     stands behind the curtain until each sight \
                     follows the last",
                    crate::content::FOE6_EXHIBIT_NAMES[prior]
                )));
            }
        }
        self.floor6.foe.exhibits[exhibit] = true;
        if self.floor6.foe.state == FoeState::Standing {
            self.floor6.foe.state = FoeState::Exposed;
        }
        Ok(match exhibit {
            0 => {
                let census = crate::puzzles::staff_census();
                format!(
                    "Exhibit, first sight: the staff's own census, \
                     counted over the broken staff — {} free, {} \
                     shared, {} exclusive, and {} FUSED: a state no \
                     lawful staff can stand in, counted three times \
                     over in the staff's own reach.",
                    census[0], census[1], census[2], census[3]
                )
            }
            1 => {
                let end = crate::puzzles::staff_worked_day();
                format!(
                    "Exhibit, second sight: a worked day on the \
                     staff — two porters open the heart shared, and \
                     then the writer comes, and the staff lets her \
                     in over them both. The day ends {}.",
                    crate::puzzles::staff_state_name(end)
                )
            }
            _ => {
                let (first, second) = crate::puzzles::staff_torn_read();
                format!(
                    "Exhibit, third sight: the heart read mid-write — \
                     its first word of day {first}, its second of \
                     day {second}, in one reading. Verdict: the \
                     heart was torn between two days, and the \
                     reader holds the tear."
                )
            }
        })
    }

    /// The Heart's proof, whole: the staff exhibited in
    /// order, all three sights.
    pub fn floor6_foe_proof_complete(&self) -> bool {
        self.floor6.foe.exhibits.iter().all(|seen| *seen)
    }

    /// Walk one of the model-loom's four cases: the case is
    /// run on the loom in `puzzles`, and its computed verdict
    /// must be the recorded one — a disagreement is refused,
    /// fail-closed. The walk waits on the diagnosis.
    pub fn floor6_foe_walk_case(&mut self, case: usize) -> Result<String, Refusal> {
        if !self.floor6_foe_proof_complete() {
            return Err(Refusal(
                "the loom is walked against a diagnosed fault, not \
                 a rumour: exhibit the staff first"
                    .to_string(),
            ));
        }
        let Some((name, expected, outcome)) = crate::content::FOE6_CASES.get(case) else {
            return Err(Refusal("no such case on the loom's table".to_string()));
        };
        if self.floor6.foe.loom_walked[case] {
            return Ok("That case already stands walked.".to_string());
        }
        if crate::puzzles::loom_case_torn(case) != Some(*expected) {
            return Err(Refusal(
                "the case does not hold — the loom's computation is \
                 not what its record promises"
                    .to_string(),
            ));
        }
        let _ = name;
        self.floor6.foe.loom_walked[case] = true;
        self.floor6_foe_refresh_gate();
        Ok(outcome.to_string())
    }

    /// The gate is the loom's walk: all four cases hold.
    fn floor6_foe_refresh_gate(&mut self) {
        let foe = &mut self.floor6.foe;
        foe.gate_passed = foe.loom_walked.iter().all(|done| *done);
    }

    /// The repair stands when the staff's card shows its
    /// three checkable truths.
    pub fn floor6_foe_repair_ok(&self) -> bool {
        crate::puzzles::staff_card_repaired(&self.floor6.foe.card_lines)
    }

    /// Arm the Heart's strike: the staff exhibited in order,
    /// the loom's walk complete, and the staff's card
    /// rewritten — as with every FOE.
    pub fn floor6_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        if self.floor6.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Heart has already been locked once, and truly".to_string(),
            ));
        }
        if !self.floor6_foe_proof_complete() {
            return Err(Refusal(
                "the strike sleeps until the staff stands exhibited: \
                 the census, the worked day, the torn reading, in \
                 order"
                    .to_string(),
            ));
        }
        if !self.floor6.foe.gate_passed {
            return Err(Refusal(
                "the strike sleeps until the loom's walk stands \
                 complete: four interleavings against the torn heart"
                    .to_string(),
            ));
        }
        if !self.floor6_foe_repair_ok() {
            return Err(Refusal(
                "the strike sleeps until the staff's card stands \
                 rewritten: three lines, three checkable truths"
                    .to_string(),
            ));
        }
        self.floor6.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the staff is re-forged as an enum
    /// with its count inside, and the Lockheart Stone and
    /// the Lockheart Pair change hands.
    pub fn floor6_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor6.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Heart has already been locked once, and truly".to_string(),
            ));
        }
        if self.floor6.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor6.foe.strike = StrikePhase::Idle;
        self.floor6.foe.state = FoeState::Fallen;
        self.floor6.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == LOCKHEART_STONE) {
            self.codex.push(LOCKHEART_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == LOCKHEART_PAIR) {
            self.pack.push(LOCKHEART_PAIR.to_string());
        }
        Ok("The strike lands — not a staff smashed, but a state \
            made honest: the staff is re-forged as an enum of \
            three, its count inside the shared state where it \
            lives, and exclusive issues from free alone. Behind \
            the curtain there is only a heart, locked once, and \
            truly."
            .to_string())
    }

    /// Record that the player read a Heart hint rung.
    pub fn floor6_foe_view_hint(&mut self) -> u8 {
        self.floor6.foe_hints_used = (self.floor6.foe_hints_used + 1).min(4);
        self.floor6.foe_hints_used
    }

    /// The deepest Heart hint rung recorded.
    pub fn floor6_foe_hints_used(&self) -> u8 {
        self.floor6.foe_hints_used
    }

    /// Whether a Floor 7 chamber's work presently proves out.
    /// No chamber proves yet: the judges land with their
    /// chambers in Steps 2–4.
    /// Floor 7's demon: has she demonstrated exhibit `n`
    /// (0-based)?
    pub fn floor7_foe_exhibit_seen(&self, exhibit: usize) -> bool {
        self.floor7
            .foe
            .exhibits
            .get(exhibit)
            .copied()
            .unwrap_or(false)
    }

    /// Record one of the Seamstress's demonstrations, in
    /// her order: the claim orders (0), the waits-for chart
    /// (1) — which may not be shown before the orders are
    /// spoken — and the deadlocking interleaving (2), run
    /// on the model loom itself, which requires the drawn
    /// chart complete and the loom's own deadlock found.
    pub fn floor7_foe_show_exhibit(&mut self, exhibit: usize) -> Result<(), Refusal> {
        if !(0..3).contains(&exhibit) {
            return Err(Refusal("she has three exhibits, no more".to_string()));
        }
        if exhibit > 0 && !self.floor7_foe_exhibit_seen(exhibit - 1) {
            return Err(Refusal(
                "her demonstrations come in her order: the one                  before this stands unshown"
                    .to_string(),
            ));
        }
        if exhibit == 2 {
            if !(0..4).all(|edge| self.floor7_foe_edge_connected(edge)) {
                return Err(Refusal(
                    "the run waits on the chart: draw all four edges                      first — the deadlock is run against the drawn                      cycle, not a spoken one"
                        .to_string(),
                ));
            }
            let report =
                crate::puzzles::loom::explore(&crate::puzzles::foe_servant_programs(), 4096);
            if report.deadlock.is_none() {
                return Err(Refusal(
                    "the loom found no deadlock — the chart is not                      the servants' tangle"
                        .to_string(),
                ));
            }
            self.floor7.foe.loom_run = true;
        }
        self.floor7.foe.exhibits[exhibit] = true;
        Ok(())
    }

    /// Is one waits-for edge drawn between the servants?
    pub fn floor7_foe_edge_connected(&self, edge: usize) -> bool {
        self.floor7.foe.edges.get(edge).copied().unwrap_or(false)
    }

    /// Draw one waits-for edge. The chart exhibit must
    /// have been shown: edges are drawn on the chart, not
    /// before it.
    pub fn floor7_foe_connect_edge(&mut self, edge: usize) -> Result<(), Refusal> {
        if !(0..4).contains(&edge) {
            return Err(Refusal("the chart has four edges".to_string()));
        }
        if !self.floor7_foe_exhibit_seen(1) {
            return Err(Refusal(
                "the chart is not yet unrolled — her demonstrations                  come in her order"
                    .to_string(),
            ));
        }
        self.floor7.foe.edges[edge] = true;
        Ok(())
    }

    /// Has one stated load been walked on the queue?
    pub fn floor7_foe_load_walked(&self, load: usize) -> bool {
        self.floor7.foe.loads.get(load).copied().unwrap_or(false)
    }

    /// Walk one stated load on the bounded queue and
    /// return its report: the producers, per-producer
    /// counts, and stated capacity come from the floor's
    /// tables. The load counts as walked only when the
    /// queue model reconciles the received set exactly.
    pub fn floor7_foe_walk_load(
        &mut self,
        load: usize,
    ) -> Result<crate::puzzles::QueueReport, Refusal> {
        let Some((_, producers, per_producer)) = crate::content::FOE7_LOADS.get(load) else {
            return Err(Refusal("the queue has three stated loads".to_string()));
        };
        let report = crate::puzzles::queue_run(
            *producers,
            *per_producer,
            crate::content::FOE7_QUEUE_CAPACITY,
        );
        if !report.reconciled {
            return Err(Refusal(
                "the load does not reconcile — the queue is not                  walked on a hope"
                    .to_string(),
            ));
        }
        self.floor7.foe.loads[load] = true;
        self.floor7_foe_refresh_gate();
        Ok(report)
    }

    /// Has the at-capacity exhibit been shown — the queue
    /// full, the next send waiting?
    pub fn floor7_foe_pressure_shown(&self) -> bool {
        self.floor7.foe.pressure
    }

    /// Show the at-capacity exhibit: fill the queue to its
    /// stated capacity and find the next send standing
    /// pending — waited, not dropped, not spun. Returns
    /// the standing count and whether the send pends.
    pub fn floor7_foe_show_pressure(&mut self) -> Result<(usize, bool), Refusal> {
        let (standing, waits) =
            crate::puzzles::queue_at_capacity(crate::content::FOE7_QUEUE_CAPACITY);
        if !waits {
            return Err(Refusal("the queue does not stand full".to_string()));
        }
        self.floor7.foe.pressure = true;
        self.floor7_foe_refresh_gate();
        Ok((standing, waits))
    }

    /// Her gate is the queue walked: all three stated
    /// loads reconciled and the pressure exhibit shown.
    /// Recomputed from the work each time it changes —
    /// never merely claimed.
    fn floor7_foe_refresh_gate(&mut self) {
        let loads_ok = (0..3).all(|load| self.floor7_foe_load_walked(load));
        self.floor7.foe.gate_passed = loads_ok && self.floor7.foe.pressure;
    }

    /// The rank posted for one claimable (1-based index
    /// into the door's list; 0 = unranked).
    pub fn floor7_foe_order_rank(&self, claimable: usize) -> u8 {
        self.floor7.foe.order.get(claimable).copied().unwrap_or(0)
    }

    /// Cycle one claimable's posted rank: unranked, then
    /// 1..=4, then unranked again.
    pub fn floor7_foe_cycle_order(&mut self, claimable: usize) -> Result<(), Refusal> {
        if !(0..4).contains(&claimable) {
            return Err(Refusal("the door lists four claimables".to_string()));
        }
        self.floor7.foe.order[claimable] = (self.floor7.foe.order[claimable] + 1) % 5;
        Ok(())
    }

    /// Does the posted order stand as the repair? A valid
    /// total order under which the loom — run on both
    /// servants re-cut to it — finds no deadlock.
    pub fn floor7_foe_order_holds(&self) -> bool {
        crate::puzzles::posted_order_holds(&self.floor7.foe.order)
    }

    /// The strike's proof: the orders spoken, the chart
    /// drawn, the deadlock run on the loom, and the posted
    /// order holding — every piece of her demonstration
    /// complete.
    pub fn floor7_foe_proof_complete(&self) -> bool {
        (0..3).all(|exhibit| self.floor7_foe_exhibit_seen(exhibit))
            && self.floor7.foe.loom_run
            && self.floor7_foe_order_holds()
    }

    /// How many of her ladder's rungs have been read.
    pub fn floor7_foe_hints_used(&self) -> u8 {
        self.floor7.foe_hints_used
    }

    /// Read the next rung of her ladder (the count is the
    /// ladder's memory, as on every floor).
    pub fn floor7_foe_view_hint(&mut self) {
        self.floor7.foe_hints_used = (self.floor7.foe_hints_used + 1).min(4);
    }

    /// Arm the Seamstress's sitting: the seal will strike
    /// only when her whole demonstration stands — exhibits
    /// run, the queue walked, the order posted and
    /// holding.
    pub fn floor7_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        if self.floor7.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Seamstress has already sat, and stays seated".to_string(),
            ));
        }
        if !self.floor7_foe_proof_complete() {
            return Err(Refusal(
                "the strike sleeps until the demonstration stands \
                 complete: the orders spoken, the chart drawn, the \
                 deadlock run on the loom, and a total order posted \
                 under which it cannot recur"
                    .to_string(),
            ));
        }
        if !self.floor7.foe.gate_passed {
            return Err(Refusal(
                "the strike sleeps until the queue stands walked: \
                 three stated loads reconciled, and the next send \
                 seen waiting at capacity"
                    .to_string(),
            ));
        }
        self.floor7.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// The Seamstress sits. Requires the armed strike. The
    /// loomstone joins the codex; the Threadweaver's Arc &
    /// Queue goes in the pack.
    pub fn floor7_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor7.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Seamstress has already sat, and stays seated".to_string(),
            ));
        }
        if self.floor7.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor7.foe.strike = StrikePhase::Idle;
        self.floor7.foe.state = FoeState::Fallen;
        self.floor7.foe.fallen_date = Some(date.to_string());
        if !self
            .codex
            .iter()
            .any(|stone| stone == crate::content::LOOMSTONE_TEXT)
        {
            self.codex.push(crate::content::LOOMSTONE_TEXT.to_string());
        }
        if !self
            .pack
            .iter()
            .any(|loot| loot == "The Threadweaver's Arc & Queue")
        {
            self.pack.push("The Threadweaver's Arc & Queue".to_string());
        }
        Ok(crate::content::FOE7_DEMONSTRATION.to_string())
    }

    /// The strike's receipt: she has sat, and the hall
    /// keeps her seated.
    pub fn floor7_receipt_standing(&self) -> bool {
        self.floor7.foe.state == FoeState::Fallen
    }

    pub fn floor7_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor7.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            0 => {
                work.watched && work.scoped && crate::puzzles::scoped_order_valid(&work.join_order)
            }
            1 => work.watched && work.judged && crate::puzzles::seals_complete(&work.seals),
            2 => {
                work.watched
                    && work.graded
                    && crate::puzzles::wall_graded(&work.edges, work.weak_marked, work.stale_found)
            }
            3 => work.watched && work.judged && crate::puzzles::arc_foretold(&work.predictions),
            4 => {
                work.watched
                    && crate::puzzles::stack_verdicts_true(&work.verdicts)
                    && work.witness == crate::content::WITNESS_KEY + 1
            }
            _ => false,
        }
    }

    /// File one Floor 7 chamber's proof once its work proves:
    /// Unworked → Diagnosed, and the expedition log gains a line.
    pub fn floor7_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor7_diagnosed(chamber) {
            return Err(Refusal(match chamber {
                0 => "the join order is not yet true: assign every \
                      thread its slot, with the two early threads \
                      joined before their lives run out"
                    .to_string(),
                1 => "the seals are not yet true: seal each of the \
                      six tools as it truly is — and read the fine \
                      print before you seal"
                    .to_string(),
                2 => "the wall is not yet graded: place the true \
                      happens-before edges, mark the weakened \
                      claim, and find the stale tide by its witness"
                    .to_string(),
                3 => "the foretelling is not yet true: foretell all \
                      eight steps of the book — the upgrades and \
                      the counts after — as the referee's book runs"
                    .to_string(),
                4 => "the histories are not yet judged: mark each \
                      of the six linearizable or not, and name the \
                      witness pair of the one that will not order"
                    .to_string(),
                _ => "this chamber is not open yet".to_string(),
            }));
        }
        let progress = self
            .floor7
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("this chamber already stands repaired".to_string()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok(match chamber {
            0 => "Filed: six threads joined inside the scope, the \
                  early threads home while they still lived."
                .to_string(),
            1 => "Filed: six tools sealed as they truly are, the \
                  phantom seal refused at the desk."
                .to_string(),
            2 => "Filed: the wall's true edges, its weakened claim \
                  marked, its stale tide found by the witness."
                .to_string(),
            3 => "Filed: eight steps foretold true — the echoes and \
                  the counts as the book itself ran them."
                .to_string(),
            4 => "Filed: six histories judged, and the one that \
                  will not order witnessed by its pair."
                .to_string(),
            _ => "The proof is filed with Threadweaver's office.".to_string(),
        })
    }

    /// Repair a diagnosed chamber (the seal): Diagnosed →
    /// Repaired, with the facet at full standard (§5.5).
    pub fn floor7_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor7
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Loomstone \
                        settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                        keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Reset one Floor 7 chamber's work to its starting
    /// state: hint usage stays on the record.
    pub fn floor7_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor7.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = LoomWork::default();
        }
    }

    /// Record that the player read a Floor 7 hint rung.
    pub fn floor7_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor7.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// Hints used on a Floor 7 chamber.
    pub fn floor7_hints_used(&self, chamber: usize) -> u8 {
        self.floor7
            .chambers
            .get(chamber)
            .map(|progress| progress.hints_used)
            .unwrap_or(0)
    }

    /// Floor 7 stands open when the Veilworks stands
    /// complete — five chambers repaired and the Thing
    /// Behind the Veil fallen (the prerequisite of record).
    /// The Lockheart is recommended — its hearts are this
    /// floor's furniture — but the door does not wait on it:
    /// the recommendation is advisory text, never a gate.
    pub fn floor7_reachable(&self) -> bool {
        self.floor5_complete()
    }

    /// How many Floor 7 chambers stand repaired.
    pub fn floor7_chambers_repaired(&self) -> usize {
        self.floor7
            .chambers
            .iter()
            .filter(|chamber| chamber.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 7 is complete: five chambers + FOE.
    pub fn floor7_complete(&self) -> bool {
        self.floor7_chambers_repaired() == 5 && self.floor7.foe.state == FoeState::Fallen
    }

    /// Judges land with each chamber's step.
    pub fn floor8_diagnosed(&self, chamber: usize) -> bool {
        let Some(progress) = self.floor8.chambers.get(chamber) else {
            return false;
        };
        let work = &progress.work;
        match chamber {
            0 => crate::puzzles::hour_bell_diagnosed(&work.polls, work.rung),
            1 => crate::puzzles::hour_tapestry_diagnosed(work.torn, work.pinned, work.moved),
            2 => crate::puzzles::hour_waker_diagnosed(&work.parts, work.trial_walked),
            3 => crate::puzzles::hour_attendant_diagnosed(&work.roster, work.judged),
            4 => crate::puzzles::hour::ledger_holds(&work.ledger),
            _ => false,
        }
    }

    pub fn floor8_ledger_cycle(&mut self, line: usize) -> Result<String, Refusal> {
        let progress = &mut self.floor8.chambers[4];
        let Some(slot) = progress.work.ledger.get_mut(line) else {
            return Err(Refusal("No such ledger line.".into()));
        };
        *slot = *slot % 3 + 1;
        progress.state = ChamberState::Unworked;
        progress.facet = false;
        Ok("Accounting changed; file the reconciled ledger again.".into())
    }

    pub fn floor8_foe_exhibit(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3 {
            return Err(Refusal("No such exhibit.".into()));
        }
        if index > 0 && !self.floor8.foe.exhibits[index - 1] {
            return Err(Refusal(format!(
                "First exhibit the {}.",
                crate::content::HOUR_EXHIBITS[index - 1]
            )));
        }
        self.floor8.foe.exhibits[index] = true;
        self.floor8.foe.pressure = (self.floor8.foe.pressure + 1).min(3);
        let trace = crate::puzzles::hour::stale_trace();
        let evidence: Vec<_> = trace
            .into_iter()
            .filter(|e| match index {
                0 => matches!(e, crate::puzzles::executor::Event::Poll { .. }),
                _ => matches!(e, crate::puzzles::executor::Event::StaleRefused { .. }),
            })
            .take(if index == 0 { 2 } else { 1 })
            .collect();
        Ok(format!(
            "{}: {evidence:?}. Bounded misleading bell: {:?}; no completion published, proof preserved.",
            crate::content::HOUR_EXHIBITS[index],
            crate::puzzles::hour::stale_signals()[index]
        ))
    }

    pub fn floor8_foe_predict(&mut self, kind: u8) -> Result<String, Refusal> {
        let foe = &mut self.floor8.foe;
        let selected = usize::from(foe.selected);
        let Some(predictions) = foe.predictions.get_mut(selected) else {
            return Err(Refusal("No such roster.".into()));
        };
        let events = crate::puzzles::hour::presentation(selected);
        let Some(event) = events.get(predictions.len()) else {
            return Err(Refusal("This roster is already fully walked.".into()));
        };
        if crate::puzzles::hour_event_kind(event) != kind {
            return Err(Refusal(format!(
                "Event {} mismatch; read its provenance and retry. The walk does not advance.",
                predictions.len() + 1
            )));
        }
        predictions.push(kind);
        self.floor8_refresh_gate();
        Ok("Prediction matches the computed event; walk advanced.".into())
    }

    pub fn floor8_refresh_gate(&mut self) {
        let foe = &self.floor8.foe;
        let gate = foe.predictions.iter().enumerate().all(|(i, p)| {
            p.as_slice()
                == crate::puzzles::hour::presentation(i)
                    .iter()
                    .map(crate::puzzles::hour_event_kind)
                    .collect::<Vec<_>>()
        }) && foe.unsequenced == Some(crate::content::HOUR_UNSEQUENCED)
            && foe.policy_seen
            && crate::puzzles::hour::policy_holds();
        self.floor8.foe.gate_passed = gate;
    }

    pub fn floor8_foe_rewrite(&self) -> bool {
        let f = &self.floor8.foe;
        f.card_lines == [1; 3]
            && f.signal_seal == 1
            && crate::puzzles::hour::accepts_signal("living errand", u32::from(f.signal_generation))
    }

    pub fn floor8_foe_prove(&mut self) -> Result<String, Refusal> {
        if !self.floor8.foe.exhibits.iter().all(|v| *v) {
            return Err(Refusal("File all three exhibits in sequence first.".into()));
        }
        if self.floor8.foe.state != FoeState::Fallen {
            self.floor8.foe.state = FoeState::Exposed;
        }
        Ok("The wrong-room herald is exposed: a wake does not publish completion.".into())
    }

    pub fn floor8_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        self.floor8_refresh_gate();
        if self.floor8.foe.state != FoeState::Exposed
            || !self.floor8.foe.exhibits.iter().all(|v| *v)
            || !self.floor8.foe.gate_passed
            || !self.floor8_foe_rewrite()
        {
            return Err(Refusal("The seal requires exposed proof, all four rosters and policy demonstrations, Unsequenced Bell identified, and the typed signal rewrite matching the living seal/generation.".into()));
        }
        self.floor8.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    pub fn floor8_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor8.foe.strike != StrikePhase::Armed {
            return Err(Refusal("Press the proven seal first.".into()));
        }
        self.floor8_foe_arm_strike()?;
        self.floor8.foe.strike = StrikePhase::Idle;
        self.floor8.foe.state = FoeState::Fallen;
        self.floor8.foe.fallen_date = Some(date.into());
        if !self
            .codex
            .iter()
            .any(|s| s == crate::content::PINSTONE_TEXT)
        {
            self.codex.push(crate::content::PINSTONE_TEXT.into());
        }
        if !self.pack.iter().any(|s| s == "The Pinwright's Executor") {
            self.pack.push("The Pinwright's Executor".into());
        }
        Ok("The Suspended Hour falls. The Pinstone enters the codex; The Pinwright's Executor enters the pack. Distinct message kinds prevent wrong-meaning handling; generation tokens refuse stale completions at the face.".into())
    }

    pub fn floor8_add_part(&mut self, part: u8) -> Result<String, Refusal> {
        let work = &mut self.floor8.chambers[2].work;
        let Some(index) = work.parts.iter().position(|&p| p == 0) else {
            return Err(Refusal("All four waker parts are already fitted.".into()));
        };
        if usize::from(part) != index + 1 {
            return Err(Refusal(format!(
                "Fit {} first; order unchanged.",
                crate::content::F8_WAKER_PARTS[index]
            )));
        }
        work.parts[index] = part;
        Ok(format!("Fitted {}.", crate::content::F8_WAKER_PARTS[index]))
    }

    pub fn floor8_sleep_trial(&mut self) -> Result<String, Refusal> {
        if !crate::puzzles::hour_waker_diagnosed(&self.floor8.chambers[2].work.parts, true) {
            return Err(Refusal("Fit counter, errand name, generation stamp, then wake face before the sleep trial.".into()));
        }
        self.floor8.chambers[2].work.trial_walked = true;
        let (sleeps, wakes, polls, spin) = crate::puzzles::hour_sleep_evidence();
        Ok(format!(
            "Hall dimmed for {sleeps} sleeps; {wakes} generation-stamped wakes, {polls} polls. Spinning twin: {spin} polls. Both are real authored executor drives; no host timing."
        ))
    }

    pub fn floor8_predict(&mut self, index: usize) -> Result<String, Refusal> {
        let work = &mut self.floor8.chambers[3].work;
        let Some(slot) = work.roster.get_mut(index) else {
            return Err(Refusal("No such event slot.".into()));
        };
        *slot = *slot % 9 + 1;
        work.judged = false;
        self.floor8.chambers[3].state = ChamberState::Unworked;
        self.floor8.chambers[3].facet = false;
        Ok("Prediction changed; rejudge before filing.".into())
    }

    pub fn floor8_judge_roster(&mut self) -> Result<String, Refusal> {
        let expected = crate::puzzles::hour_attendant_trace();
        let work = &mut self.floor8.chambers[3].work;
        if let Some((i, event)) = expected
            .iter()
            .enumerate()
            .find(|(i, event)| work.roster[*i] != crate::puzzles::hour_event_kind(event))
        {
            work.judged = false;
            return Err(Refusal(format!(
                "Event {} mismatch: computed {event:?}; prediction retained for correction.",
                i + 1
            )));
        }
        work.judged = true;
        Ok(format!(
            "All {} computed events match, using the Lockheart borrowing rules.",
            expected.len()
        ))
    }

    pub fn floor8_poll(&mut self, report: u8) -> Result<String, Refusal> {
        let work = &mut self.floor8.chambers[0].work;
        let Some(index) = work.polls.iter().position(|&p| p == 0) else {
            return Err(Refusal(
                "The future completed: do not poll after Ready; ring the bell.".into(),
            ));
        };
        if crate::puzzles::hour_bell_reports()[index] != report {
            return Err(Refusal(format!(
                "State {} ({}) refuses that report; no transition.",
                index + 1,
                crate::content::F8_BELL_STATES[index]
            )));
        }
        work.polls[index] = report;
        Ok(format!(
            "State {}: {}.",
            index + 1,
            if report == 1 {
                "Pending"
            } else {
                "Ready — ring now"
            }
        ))
    }

    pub fn floor8_ring(&mut self) -> Result<String, Refusal> {
        let work = &mut self.floor8.chambers[0].work;
        if work.polls.as_slice() != crate::puzzles::hour_bell_reports() || work.rung {
            return Err(Refusal(
                "Ring exactly once at the whole future's completion.".into(),
            ));
        }
        work.rung = true;
        Ok("The completed future rings once.".into())
    }

    pub fn floor8_tapestry(&mut self, pin: bool) -> Result<String, Refusal> {
        let work = &mut self.floor8.chambers[1].work;
        if pin {
            if !work.torn {
                return Err(Refusal("First move unpinned and exhibit the tear.".into()));
            }
            if work.pinned {
                return Err(Refusal("The referent is already pinned.".into()));
            }
            work.pinned = true;
            return Ok("Referent pinned at address A; self-reference points to A.".into());
        }
        if !work.torn {
            work.torn = true;
            return Ok("Unpinned referent moves A to B; its self-reference still points to A: TORN. Rehang at A before pinning.".into());
        }
        if !work.pinned {
            return Err(Refusal(
                "The tear is witnessed. Pin before the sound handle move.".into(),
            ));
        }
        if work.moved {
            return Err(Refusal("The sound handle move is already complete.".into()));
        }
        work.moved = true;
        Ok("Handle/frame token moved; pinned referent stays at A, self-reference A: SOUND.".into())
    }

    pub fn floor8_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor8_diagnosed(chamber) {
            let mismatch = match chamber {
                0 => {
                    "POLL TRACE + COMPLETION mismatch: five correct reports and one completion ring are required."
                }
                1 => {
                    "MOVEMENT RECORD mismatch: exhibit the tear, pin the referent, then move the handle soundly."
                }
                2 => {
                    "WAKER mismatch: four ordered parts and the two-sleep/two-wake trial are required."
                }
                3 => "ROSTER mismatch: predict and explicitly judge every computed event.",
                4 => {
                    "TERMINAL ACCOUNTING mismatch: every one of the six started errands must match its computed completed, cancelled-with-cleanup or running-by-name accounting."
                }
                _ => "The chamber's work does not yet prove its claim.",
            };
            return Err(Refusal(mismatch.into()));
        }
        let progress = self
            .floor8
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("No such chamber.".into()))?;
        if progress.state == ChamberState::Repaired {
            return Err(Refusal("Already repaired.".into()));
        }
        progress.state = ChamberState::Diagnosed;
        Ok("Filed with Pinwright: the work proves its claim.".into())
    }

    /// Repair a diagnosed chamber (the seal): Diagnosed →
    /// Repaired, with the facet at full standard (§5.5).
    pub fn floor8_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        let progress = self
            .floor8
            .chambers
            .get_mut(chamber)
            .ok_or_else(|| Refusal("no such chamber".to_string()))?;
        match progress.state {
            ChamberState::Repaired => {
                Err(Refusal("this chamber already stands repaired".to_string()))
            }
            ChamberState::Unworked => Err(Refusal(
                "there is nothing to repair yet — assemble the proof first".to_string(),
            )),
            ChamberState::Diagnosed => {
                progress.state = ChamberState::Repaired;
                if progress.hints_used <= 3 {
                    progress.facet = true;
                    Ok("Repaired at full standard. A facet of the Pinstone \
                        settles into the codex."
                        .to_string())
                } else {
                    Ok("Repaired — though the seam was named, and the record \
                        keeps it. No facet, but the floor still completes."
                        .to_string())
                }
            }
        }
    }

    /// Reset one Floor 8 chamber's work to its starting
    /// state: hint usage stays on the record.
    pub fn floor8_reset_chamber(&mut self, chamber: usize) {
        if let Some(progress) = self.floor8.chambers.get_mut(chamber) {
            progress.state = ChamberState::Unworked;
            progress.facet = false;
            progress.work = HourWork::default();
        }
    }

    /// Record that the player read a Floor 8 hint rung.
    pub fn floor8_view_hint(&mut self, chamber: usize) -> u8 {
        let Some(progress) = self.floor8.chambers.get_mut(chamber) else {
            return 0;
        };
        progress.hints_used = (progress.hints_used + 1).min(4);
        progress.hints_used
    }

    /// Hints used on a Floor 8 chamber.
    pub fn floor8_hints_used(&self, chamber: usize) -> u8 {
        self.floor8
            .chambers
            .get(chamber)
            .map(|progress| progress.hints_used)
            .unwrap_or(0)
    }

    pub fn floor9_diagnosed(&self, chamber: usize) -> bool {
        let Some(p) = self.floor9.chambers.get(chamber) else {
            return false;
        };
        match chamber {
            0 => p.work.judged && p.work.predictions == crate::puzzles::hoard_shelf_trace().0,
            1 => {
                let (slots, nexts) = crate::puzzles::hoard_chain_indices();
                p.work.slots == slots && p.work.nexts == nexts
            }
            2 => {
                let (probes, flood) = crate::puzzles::hoard_cellar_trace();
                p.work.judged && p.work.probes == probes && p.work.flood_cost == flood
            }
            3 => {
                let missed = p.work.steward_missed || p.work.misses_explained.iter().any(|&v| v);
                p.work.predicted == crate::puzzles::hoard_steward_run().1
                    && p.work.ran
                    && !p.work.steward_missed
                    && (!missed || p.work.misses_explained[crate::content::STEWARD_TRAP_OP])
            }
            4 => {
                p.work.suite_walked
                    && usize::from(p.work.last_mile) == crate::puzzles::hoard_last_mile()
                    && p.work.blocks == crate::puzzles::hoard_intern_transcript(true).0
            }
            _ => false,
        }
    }
    pub fn floor9_file_proof(&mut self, chamber: usize) -> Result<String, Refusal> {
        if chamber > 4
            || (chamber > 0 && self.floor9.chambers[chamber - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "Repair the prior chamber first; this proof is unavailable.".into(),
            ));
        }
        if !self.floor9_diagnosed(chamber) {
            let mismatch = match chamber {
                0 => {
                    "LENGTH + CAPACITY TRACE mismatch: judge all eight exact pairs against the real shelf, including its capacity boundary."
                }
                1 => {
                    "SLOTS + NEXT INDICES mismatch: use first-visit arena slots, preserve the one shared tail and end chains with 255; cycles are not chains."
                }
                2 => {
                    "PROBE TRACE + FLOOD COST mismatch: place the five keys, flood a fresh cellar with the four flood keys, and judge exact counts including landing slots."
                }
                4 => {
                    "SUITE + BLOCK COUNT + LAST MILE mismatch: walk the unchanged suite; identify the absent string and intern it. A diagnosis with blocks[last] = 255 is not the full transcript."
                }
                _ => {
                    "ALLOCATION COUNT + EXPLANATION mismatch: run the filed prediction; explain a pending miss by naming the growth operation before re-predicting, then run the exact count."
                }
            };
            return Err(Refusal(mismatch.into()));
        }
        let p = &mut self.floor9.chambers[chamber];
        if p.state == ChamberState::Repaired {
            return Err(Refusal("Already repaired.".into()));
        }
        p.state = ChamberState::Diagnosed;
        Ok("Filed with Heapwarden: the record proves its claim.".into())
    }
    pub fn floor9_repair_chamber(&mut self, chamber: usize) -> Result<String, Refusal> {
        if !self.floor9_diagnosed(chamber)
            || (chamber > 0 && self.floor9.chambers[chamber - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "The seal sleeps: complete the ordered proof first.".into(),
            ));
        }
        let p = &mut self.floor9.chambers[chamber];
        if p.state != ChamberState::Diagnosed {
            return Err(Refusal(
                "File the proof before repairing; a repaired seal cannot strike twice.".into(),
            ));
        }
        p.state = ChamberState::Repaired;
        p.facet = p.hints_used <= 3;
        Ok(if p.facet {
            "Repaired at full standard. A facet of The Hoardstone settles into the codex."
        } else {
            "Repaired; the fourth hint named the seam, so no facet is earned."
        }
        .into())
    }
    pub fn floor9_foe_proof(&self) -> bool {
        let f = &self.floor9.foe;
        let (classes, _, census) = crate::puzzles::hoard_census();
        self.floor9_chambers_repaired() == 5
            && (0..5).all(|c| self.floor9_diagnosed(c))
            && f.exhibits.iter().all(|v| *v)
            && f.classes == classes
            && f.census.as_ref() == Some(&census)
    }
    pub fn floor9_foe_gate(&self) -> bool {
        self.floor9.foe.trials.iter().all(|v| *v) && self.floor9.foe.adversaries.iter().all(|v| *v)
    }
    pub fn floor9_foe_rewrite(&self) -> bool {
        self.floor9
            .foe
            .reissued
            .iter()
            .enumerate()
            .all(|(i, v)| crate::puzzles::hoard_accept_tally(i, v.clone()))
    }
    pub fn floor9_foe_exhibit(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3 || self.floor9.foe.state == FoeState::Fallen {
            return Err(Refusal("No live exhibit at that index.".into()));
        }
        if self.floor9_chambers_repaired() != 5 {
            return Err(Refusal("Repair all five chambers first.".into()));
        }
        if index > 0 && !self.floor9.foe.exhibits[index - 1] {
            return Err(Refusal(format!(
                "First exhibit the {}.",
                crate::content::F9_EXHIBITS[index - 1]
            )));
        }
        let (classes, counts, census) = crate::puzzles::hoard_census();
        if index > 0 && self.floor9.foe.classes != classes {
            return Err(Refusal("OVERLAP CLASSES mismatch: sort six physical identities by their actual A/B/C membership.".into()));
        }
        if index == 2 {
            self.floor9.foe.census = Some(census.clone());
        }
        self.floor9.foe.exhibits[index] = true;
        self.floor9.foe.pressure = (self.floor9.foe.pressure + 1).min(3);
        Ok(format!(
            "{}: honest tallies {counts:?}; identity census {:?}. Frontier desk {}/3 still quotes bare sum {} — misleading; proof preserved.",
            crate::content::F9_EXHIBITS[index],
            if index == 2 { Some(census) } else { None },
            self.floor9.foe.pressure,
            counts.iter().sum::<u32>()
        ))
    }
    pub fn floor9_foe_prove(&mut self) -> Result<String, Refusal> {
        if !self.floor9_foe_proof() {
            return Err(Refusal("File all three ordered exhibits, six exact classes and the stamped identity census after five repairs.".into()));
        }
        if self.floor9.foe.state == FoeState::Standing {
            self.floor9.foe.state = FoeState::Exposed;
        }
        Ok("The Hoard Beneath is EXPOSED: the honest tallies overlap; the sum lies.".into())
    }
    pub fn floor9_foe_reissue(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3
            || !self.floor9_foe_proof()
            || !self.floor9_foe_gate()
            || self.floor9.foe.state == FoeState::Fallen
        {
            return Err(Refusal(
                "Complete proof and the trial/refusal ledger first.".into(),
            ));
        }
        let (_, counts, _) = crate::puzzles::hoard_census();
        let scroll = crate::puzzles::hoard_tally_scroll(index);
        let candidate = match self.floor9.foe.stamps[index] {
            1 => Some(crate::puzzles::Stamped::seal(counts[index], scroll)),
            2 => Some(crate::puzzles::Stamped::seal(
                counts[index],
                scroll ^ u32::MAX,
            )),
            _ => None,
        };
        if !crate::puzzles::hoard_accept_tally(index, candidate.clone()) {
            return Err(Refusal("BARE / FOREIGN CENSUS refused: the desk requires the count fused to its own census-scroll.".into()));
        }
        self.floor9.foe.reissued[index] = candidate;
        Ok("Stamped re-issue accepted; provenance is part of the value.".into())
    }
    pub fn floor9_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        self.floor9.foe.gate_passed = self.floor9_foe_gate();
        if self.floor9.foe.state != FoeState::Exposed
            || !self.floor9_foe_proof()
            || !self.floor9_foe_gate()
            || !self.floor9_foe_rewrite()
        {
            return Err(Refusal("The seal requires exposed identity proof, all trial/refusal records and three accepted stamped re-issues.".into()));
        }
        self.floor9.foe.strike = StrikePhase::Armed;
        Ok(())
    }
    pub fn floor9_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor9.foe.strike != StrikePhase::Armed {
            return Err(Refusal("Press the proven seal first.".into()));
        }
        self.floor9_foe_arm_strike()?;
        self.floor9.foe.strike = StrikePhase::Idle;
        self.floor9.foe.state = FoeState::Fallen;
        self.floor9.foe.fallen_date = Some(date.into());
        if !self
            .codex
            .iter()
            .any(|s| s == crate::content::HOARDSTONE_TEXT)
        {
            self.codex.push(crate::content::HOARDSTONE_TEXT.into());
        }
        if !self.pack.iter().any(|s| s == "The Heapwarden's Trio") {
            self.pack.push("The Heapwarden's Trio".into());
        }
        Ok("The Hoard Beneath falls. The Hoardstone enters the codex; The Heapwarden's Trio enters the pack. The desk itself refuses anything else.".into())
    }
    pub fn floor9_reachable(&self) -> bool {
        self.floor5_complete()
    }
    pub fn floor9_chambers_repaired(&self) -> usize {
        self.floor9
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }
    pub fn floor9_complete(&self) -> bool {
        self.floor9_chambers_repaired() == 5 && self.floor9.foe.state == FoeState::Fallen
    }

    /// Stratum III stands open when the Stratum II wardens have fallen:
    /// FOE 4 and FOE 5, and at least two of FOEs 6, 7, 8 (FULL-DESIGN §5.6).
    pub fn stairs_23(&self) -> bool {
        let foe4_fallen = self.floor4.foe.state == FoeState::Fallen;
        let foe5_fallen = self.floor5.foe.state == FoeState::Fallen;
        let foe6_fallen = self.floor6.foe.state == FoeState::Fallen;
        let foe7_fallen = self.floor7.foe.state == FoeState::Fallen;
        let foe8_fallen = self.floor8.foe.state == FoeState::Fallen;

        foe4_fallen
            && foe5_fallen
            && [foe6_fallen, foe7_fallen, foe8_fallen]
                .iter()
                .filter(|&&f| f)
                .count()
                >= 2
    }

    /// Floor 10 stands open when Stratum III stands open.
    pub fn floor10_reachable(&self) -> bool {
        self.stairs_23()
    }

    /// How many Floor 10 chambers stand repaired.
    pub fn floor10_chambers_repaired(&self) -> usize {
        self.floor10
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }

    /// Floor 10 is complete when its five chambers stand repaired
    /// and its FOE has fallen.
    pub fn floor10_complete(&self) -> bool {
        self.floor10_chambers_repaired() == 5 && self.floor10.foe.state == FoeState::Fallen
    }

    /// Whether Marchenvoy's proof stands complete: five repairs, all
    /// diagnosed, three exhibits in sequence, and the six crossings
    /// sorted by declared kind.
    pub fn floor10_foe_proof(&self) -> bool {
        let f = &self.floor10.foe;
        self.floor10_chambers_repaired() == 5
            && (0..5).all(|c| self.floor10_diagnosed(c))
            && f.exhibits.iter().all(|v| *v)
            && f.sort == crate::puzzles::treaty_crossing_kinds()
    }

    /// Whether the treaty trials stand walked.
    pub fn floor10_foe_gate(&self) -> bool {
        self.floor10.foe.trials.iter().all(|v| *v)
    }

    /// Exhibit one of the sieve's three sortings, in sequence.
    pub fn floor10_foe_exhibit(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3 || self.floor10.foe.state == FoeState::Fallen {
            return Err(Refusal("No live exhibit at that index.".into()));
        }
        if self.floor10_chambers_repaired() != 5 {
            return Err(Refusal("Repair all five chambers first.".into()));
        }
        if index > 0 && !self.floor10.foe.exhibits[index - 1] {
            return Err(Refusal(format!(
                "First exhibit the {}.",
                crate::content::F10_EXHIBITS[index - 1]
            )));
        }
        if index > 0 && self.floor10.foe.sort != crate::puzzles::treaty_crossing_kinds() {
            return Err(Refusal(
                "DECLARED KIND mismatch: re-sort the six crossings by the \
                 manifest's declared kind, not by appearance."
                    .into(),
            ));
        }
        self.floor10.foe.exhibits[index] = true;
        Ok(crate::puzzles::treaty_foe_exhibit(index))
    }

    /// File the FOE proof: Marchenvoy stands exposed.
    pub fn floor10_foe_prove(&mut self) -> Result<String, Refusal> {
        if !self.floor10_foe_proof() {
            return Err(Refusal(
                "File all three ordered exhibits and the exact declared-kind \
                 sort after five repairs."
                    .into(),
            ));
        }
        if self.floor10.foe.state == FoeState::Standing {
            self.floor10.foe.state = FoeState::Exposed;
        }
        Ok(
            "Marchenvoy is EXPOSED: the sieve sorts by appearance; the manifest sorts by kind."
                .into(),
        )
    }

    /// Arm the strike once proof and trials stand complete.
    pub fn floor10_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        self.floor10.foe.gate_passed = self.floor10_foe_gate();
        if self.floor10.foe.state != FoeState::Exposed
            || !self.floor10_foe_proof()
            || !self.floor10_foe_gate()
        {
            return Err(Refusal(
                "The seal requires exposed proof and all three treaty trials walked.".into(),
            ));
        }
        self.floor10.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: Marchenvoy falls.
    pub fn floor10_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor10.foe.strike != StrikePhase::Armed {
            return Err(Refusal("Press the proven seal first.".into()));
        }
        self.floor10_foe_arm_strike()?;
        self.floor10.foe.strike = StrikePhase::Idle;
        self.floor10.foe.state = FoeState::Fallen;
        self.floor10.foe.fallen_date = Some(date.into());
        if !self
            .codex
            .iter()
            .any(|s| s == crate::content::TREATYSTONE_TEXT)
        {
            self.codex.push(crate::content::TREATYSTONE_TEXT.into());
        }
        if !self.pack.iter().any(|s| s == "The Marchenvoy's Treaty") {
            self.pack.push("The Marchenvoy's Treaty".into());
        }
        Ok("Marchenvoy falls. The Treatystone enters the codex; The Marchenvoy's Treaty enters the pack. The sieve is rehung by declared kind.".into())
    }

    /// Whether Floor 10 chamber `index`'s current work satisfies its judge.
    pub fn floor10_diagnosed(&self, index: usize) -> bool {
        let Some(progress) = self.floor10.chambers.get(index) else {
            return false;
        };
        let work = &progress.work;
        match index {
            0 => {
                work.crossed == [true, true]
                    && work.layouts == crate::puzzles::treaty_true_layouts()
            }
            1 => {
                work.judged
                    && work.twin_failed
                    && work.offsets == crate::puzzles::treaty_offsets().map(|o| o as u8)
            }
            2 => work.priced && work.outcomes == crate::puzzles::treaty_callback_outcomes(),
            3 => work.terms == crate::puzzles::treaty_true_terms(),
            4 => work.regenerated && work.wrapper == crate::puzzles::treaty_wrapper_order(),
            _ => false,
        }
    }

    /// File Floor 10 chamber `index`'s proof with Marchenvoy.
    pub fn floor10_file_proof(&mut self, index: usize) -> Result<String, Refusal> {
        if index > 4
            || (index > 0 && self.floor10.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "Repair the prior chamber first; this proof is unavailable.".into(),
            ));
        }
        if !self.floor10_diagnosed(index) {
            let mismatch = match index {
                0 => {
                    "ROUND TRIP + LAYOUT STATEMENTS mismatch: walk the value across the line and back, and let each side state the layout the Plumb Line proves of the real #[repr(C)] record."
                }
                1 => {
                    "FIELD OFFSETS + TWIN FAILURE mismatch: assert the stone's four offsets exactly as offset_of! gives them, and walk the mis-cut twin's failure first."
                }
                2 => {
                    "CALLBACK OUTCOMES + THE UNPRICED COST mismatch: walk all five outcomes across the line, and name the cost no signature carries."
                }
                3 => {
                    "TERMS FOR THREE GOODS mismatch: walk the terms for the lent text, the borrowed count, and the buffer that outlives its lender."
                }
                _ => {
                    "REGENERATED MANIFEST + WRAPPER ORDER mismatch: regenerate the manifest through the treaty build, and set the wrapper's three crossings in treaty order."
                }
            };
            return Err(Refusal(mismatch.into()));
        }
        let p = &mut self.floor10.chambers[index];
        if p.state == ChamberState::Repaired {
            return Err(Refusal("Already repaired.".into()));
        }
        p.state = ChamberState::Diagnosed;
        Ok("Filed with Marchenvoy: the record proves its claim.".into())
    }

    /// Repair Floor 10 chamber `index` after its proof stands diagnosed.
    pub fn floor10_repair_chamber(&mut self, index: usize) -> Result<String, Refusal> {
        if index > 4
            || !self.floor10_diagnosed(index)
            || (index > 0 && self.floor10.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "The seal sleeps: complete the ordered proof first.".into(),
            ));
        }
        let p = &mut self.floor10.chambers[index];
        if p.state != ChamberState::Diagnosed {
            return Err(Refusal(
                "File the proof before repairing; a repaired seal cannot strike twice.".into(),
            ));
        }
        p.state = ChamberState::Repaired;
        p.facet = p.hints_used <= 3;
        Ok(if p.facet {
            "Repaired at full standard. A facet of the Treatystone settles into the codex."
        } else {
            "Repaired; the fourth hint named the seam, so no facet is earned."
        }
        .into())
    }

    /// Floor 2 fallen and Floor 6 complete; Floor 7 is not a gate.
    pub fn floor8_reachable(&self) -> bool {
        self.floor2.foe.state == FoeState::Fallen && self.floor6_complete()
    }

    /// How many Floor 8 chambers stand repaired.
    pub fn floor8_chambers_repaired(&self) -> usize {
        self.floor8
            .chambers
            .iter()
            .filter(|chamber| chamber.state == ChamberState::Repaired)
            .count()
    }

    /// Whether Floor 8 is complete: five chambers + FOE.
    pub fn floor8_complete(&self) -> bool {
        self.floor8_chambers_repaired() == 5 && self.floor8.foe.state == FoeState::Fallen
    }

    /// Take the dimension book down: the re-survey may begin,
    /// and the Foundation stands Exposed.
    pub fn floor4_foe_take_book(&mut self) {
        self.floor4.foe.book_taken = true;
        if self.floor4.foe.state == FoeState::Standing {
            self.floor4.foe.state = FoeState::Exposed;
        }
    }

    /// Drop the line on one book entry's stone: the measured
    /// size against the book's figure, spoken plainly either
    /// way.
    pub fn floor4_foe_measure(&mut self, entry: usize) -> Result<String, Refusal> {
        if !self.floor4.foe.book_taken {
            return Err(Refusal(
                "take the dimension book down first — the re-survey \
                 begins with the book in hand"
                    .to_string(),
            ));
        }
        let Some(slot) = self.floor4.foe.measured.get_mut(entry) else {
            return Err(Refusal("no such entry in the book".to_string()));
        };
        *slot = true;
        let (name, figure) = crate::content::DIMENSION_BOOK[entry];
        let truth = crate::content::dimension_book_true(entry);
        if figure == truth {
            Ok(format!(
                "The line drops on {name}: the stone measures {truth}, \
                 and the book says {figure}. This entry is honest."
            ))
        } else {
            Ok(format!(
                "The line drops on {name}: the stone measures {truth}, \
                 and the book says {figure}. The entry is false to the \
                 ground — exhibit it beside its true value."
            ))
        }
    }

    /// Exhibit one measured entry beside its true value:
    /// only a false entry can be exhibited, and only once
    /// the line has actually dropped on its stone.
    pub fn floor4_foe_exhibit(&mut self, entry: usize) -> Result<String, Refusal> {
        if !self
            .floor4
            .foe
            .measured
            .get(entry)
            .copied()
            .unwrap_or(false)
        {
            return Err(Refusal(
                "drop the line on the stone first — an unmeasured \
                 entry cannot be exhibited, only believed"
                    .to_string(),
            ));
        }
        if !crate::puzzles::book_disagrees(entry) {
            return Err(Refusal(
                "this entry agrees with its stone: there is nothing \
                 to exhibit but an honest figure"
                    .to_string(),
            ));
        }
        self.floor4.foe.exhibited[entry] = true;
        let (name, figure) = crate::content::DIMENSION_BOOK[entry];
        let truth = crate::content::dimension_book_true(entry);
        Ok(format!(
            "Exhibited: {name} — the book's {figure} beside the \
             stone's {truth}, off by exactly the shadow's offset."
        ))
    }

    /// The Foundation's proof, whole: the book taken, every
    /// entry measured at its stone, and every false entry
    /// exhibited beside its true value. (The re-cut — the
    /// strike's other half — is the gate, tracked apart.)
    pub fn floor4_foe_proof_complete(&self) -> bool {
        let foe = &self.floor4.foe;
        foe.book_taken
            && foe.measured.iter().all(|done| *done)
            && (0..crate::content::DIMENSION_BOOK.len())
                .all(|entry| !crate::puzzles::book_disagrees(entry) || foe.exhibited[entry])
    }

    /// Prove the foreign re-cut: four stones seated in the
    /// spec's order, no shadow-cut stone among them — its
    /// stencil betrays it before its seat is even read — and
    /// the line reading the promised offsets from `c_offsets`.
    pub fn floor4_foe_prove_foreign(&mut self) -> Result<String, Refusal> {
        let order = self.floor4.foe.foreign_order.clone();
        if order.len() < 4 {
            return Err(Refusal(
                "the line drops on a finished set: four stones, no fewer".to_string(),
            ));
        }
        for &stone in &order {
            let claimed = crate::content::RECUT_FOREIGN_STENCIL[stone as usize];
            let measured = crate::content::RECUT_FOREIGN[stone as usize].1;
            if claimed != measured {
                return Err(Refusal(format!(
                    "the line stops at {}: its stencil claims {claimed}, \
                     and the stone measures {measured} — it was cut from \
                     the crooked book, and no spec can seat it",
                    crate::content::RECUT_FOREIGN[stone as usize].0
                )));
            }
        }
        if order != vec![0, 1, 2, 3] {
            return Err(Refusal(
                "the stones stand, but not in the spec's seats: the \
                 foreign order is sill, post, beam, cap"
                    .to_string(),
            ));
        }
        let dims: Vec<(u32, u32)> = order
            .iter()
            .map(|&stone| {
                let (_, size, align) = crate::content::RECUT_FOREIGN[stone as usize];
                (size, align)
            })
            .collect();
        let offsets = crate::puzzles::c_offsets(&dims);
        self.floor4.foe.foreign_proven = true;
        self.floor4_foe_refresh_gate();
        Ok(format!(
            "The line verifies the foreign set: seats at {}.",
            offsets
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }

    /// Prove the free re-cut: four stones ordered so the
    /// wall's total meets the budget — the budget being the
    /// least span the four allow.
    pub fn floor4_foe_prove_free(&mut self) -> Result<String, Refusal> {
        let order = self.floor4.foe.free_order.clone();
        if order.len() < 4 {
            return Err(Refusal(
                "the line drops on a finished set: four stones, no fewer".to_string(),
            ));
        }
        let pairs: Vec<(u32, u32)> = crate::content::RECUT_FREE
            .iter()
            .map(|(_, size, align)| (*size, *align))
            .collect();
        let seated: Vec<(u32, u32)> = order.iter().map(|&stone| pairs[stone as usize]).collect();
        let (total, _) = crate::puzzles::wall_layout(&seated);
        let budget = crate::puzzles::wall_minimum(&pairs);
        if total != budget {
            return Err(Refusal(format!(
                "the line reads the free set at {total}; the budget \
                 is {budget} — the least span these four allow"
            )));
        }
        self.floor4.foe.free_proven = true;
        self.floor4_foe_refresh_gate();
        Ok(format!(
            "The line verifies the free set: {total} against a \
             budget of {budget} — not a unit wasted."
        ))
    }

    /// The gate is the line itself: both re-cut sets laid
    /// true and verified, the mark stands.
    fn floor4_foe_refresh_gate(&mut self) {
        let foe = &mut self.floor4.foe;
        foe.gate_passed = foe.foreign_proven && foe.free_proven;
    }

    /// Arm the Foundation's strike: proof complete and the
    /// re-cut verified by the line, as with every FOE.
    pub fn floor4_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        if self.floor4.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Foundation has already been re-laid".to_string(),
            ));
        }
        if !self.floor4_foe_proof_complete() {
            return Err(Refusal(
                "the strike sleeps until the re-survey stands complete: \
                 every entry measured at its stone, every false one \
                 exhibited beside its true value"
                    .to_string(),
            ));
        }
        if !self.floor4.foe.gate_passed {
            return Err(Refusal(
                "the strike sleeps until the re-cut stands verified: \
                 the foreign set to its spec, the free set at its budget"
                    .to_string(),
            ));
        }
        self.floor4.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the Foundation is re-laid from
    /// the measured stones, and the Brass Eye Stone and the
    /// Plumb Line change hands.
    pub fn floor4_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor4.foe.state == FoeState::Fallen {
            return Err(Refusal(
                "the Foundation has already been re-laid".to_string(),
            ));
        }
        if self.floor4.foe.strike != StrikePhase::Armed {
            return Err(Refusal(
                "the strike is not armed — press the seal first".to_string(),
            ));
        }
        self.floor4.foe.strike = StrikePhase::Idle;
        self.floor4.foe.state = FoeState::Fallen;
        self.floor4.foe.fallen_date = Some(date.to_string());
        if !self.codex.iter().any(|stone| stone == BRASS_EYE_STONE) {
            self.codex.push(BRASS_EYE_STONE.to_string());
        }
        if !self.pack.iter().any(|loot| loot == PLUMB_LINE) {
            self.pack.push(PLUMB_LINE.to_string());
        }
        Ok("The strike lands — not a foundation condemned, but a \
            survey replaced: the crooked stones are lifted, the book \
            is burned in the Plumbmason's own brazier, and the master \
            foundation is re-laid from figures the line read off the \
            ground itself. It will settle no more."
            .to_string())
    }

    /// Record that the player read a Foundation hint rung.
    pub fn floor4_foe_view_hint(&mut self) -> u8 {
        self.floor4.foe_hints_used = (self.floor4.foe_hints_used + 1).min(4);
        self.floor4.foe_hints_used
    }

    /// The deepest Foundation hint rung recorded.
    pub fn floor4_foe_hints_used(&self) -> u8 {
        self.floor4.foe_hints_used
    }

    /// Floor 3 stands open when both valley FOEs have fallen
    /// (FULL-DESIGN §5.2: Floor 3 requires Floors 1 and 2).
    pub fn floor3_reachable(&self) -> bool {
        self.foe.state == FoeState::Fallen && self.floor2.foe.state == FoeState::Fallen
    }

    /// How many Floor 3 chambers stand repaired.
    pub fn floor3_chambers_repaired(&self) -> usize {
        self.floor3
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }

    /// Floor 3 is complete when its five chambers stand repaired
    /// and its FOE has fallen.
    pub fn floor3_complete(&self) -> bool {
        self.floor3_chambers_repaired() == 5 && self.floor3.foe.state == FoeState::Fallen
    }

    /// The Stratum I stairs clauses, each with its standing. The
    /// stairs out of Stratum I need more than this floor can give;
    /// the unmet clauses say so plainly.
    pub fn stairs_clauses(&self) -> [(bool, String); 3] {
        let foe2_fallen = self.floor2.foe.state == FoeState::Fallen;
        let foe3_fallen = self.floor3.foe.state == FoeState::Fallen;
        // §5.6: a valley FOE's lantern is keeper-lit when its
        // crate has passed the standing gate — or, for the FOE
        // that has not fallen, when its five chambers stand
        // repaired; the stairs do not demand the fall itself.
        let lantern1 = self.foe.gate_passed || self.chambers_repaired() == 5;
        let lantern2 = self.floor2.foe.gate_passed || self.floor2_chambers_repaired() == 5;
        let lantern3 = self.floor3.foe.gate_passed || self.floor3_chambers_repaired() == 5;
        let lantern_text = |floor: u8, lit: bool| {
            if lit {
                format!("Floor {floor}'s lantern is lit")
            } else {
                format!("Floor {floor}'s lantern waits on its gate or its chambers")
            }
        };
        [
            (
                self.foe.state == FoeState::Fallen,
                "FOE 1, the Borrowed Hoard, has fallen".to_string(),
            ),
            (
                foe2_fallen || foe3_fallen,
                match (foe2_fallen, foe3_fallen) {
                    (true, true) => "FOE 2, the Menagerie, and FOE 3, the Gatehouse \
                         Release, have fallen"
                        .to_string(),
                    (true, false) => "FOE 2, the Menagerie, has fallen".to_string(),
                    (false, true) => "FOE 3, the Gatehouse Release, has fallen".to_string(),
                    (false, false) => "FOE 2 or FOE 3 has fallen".to_string(),
                },
            ),
            (
                lantern1 && lantern2 && lantern3,
                format!(
                    "every Stratum I boss crate clippy-clean — {}; {}; {}",
                    lantern_text(1, lantern1),
                    lantern_text(2, lantern2),
                    lantern_text(3, lantern3)
                ),
            ),
        ]
    }
    // ------------------------------------------------------------------
    // The save.
    // ------------------------------------------------------------------

    /// Serialize the expedition into its portable save text.
    /// Deterministic: fixed field order, ordered collections, no
    /// hash-map iteration anywhere on the path.
    pub fn save_json(&self) -> Result<String, SaveError> {
        let file = SaveFile {
            magic: SAVE_MAGIC.to_string(),
            version: SAVE_FORMAT_VERSION,
            ambient_seed: self.ambient_seed,
            settings: SaveSettings {
                text_scale: self.settings.text_scale.as_save_str().to_string(),
                high_contrast: self.settings.high_contrast,
                reduced_motion: self.settings.reduced_motion,
                combat_mode: self.settings.combat_mode.as_save_str().to_string(),
            },
            log: self.log.clone(),
            chambers: self.chambers.clone(),
            foe: self.foe.clone(),
            foe_hints_used: self.foe_hints_used,
            codex: self.codex.clone(),
            pack: self.pack.clone(),
            editor_code: self.editor_code.clone(),
            gate_record: self.gate_record.clone(),
            delver_name: self.delver_name.clone(),
            floor2: self.floor2.clone(),
            floor3: self.floor3.clone(),
            floor4: self.floor4.clone(),
            floor5: self.floor5.clone(),
            floor6: self.floor6.clone(),
            floor7: self.floor7.clone(),
            floor8: self.floor8.clone(),
            floor9: self.floor9.clone(),
            floor10: self.floor10.clone(),
            floor11: self.floor11.clone(),
            floor12: self.floor12.clone(),
            combat: self.combat.clone(),
            battles: self.battles.clone(),
        };
        serde_json::to_string(&file).map_err(|error| SaveError::Corrupt {
            reason: error.to_string(),
        })
    }

    /// Load an expedition from save text. Validate-then-commit: a
    /// refused load changes nothing, and a loaded save is checked
    /// against the design's invariants before it is believed.
    pub fn load_json(text: &str) -> Result<Self, SaveError> {
        // The magic and version are judged before the typed parse,
        // so a foreign file is "not a save" (never "corrupt"), and
        // a newer save is refused by its version, not by its shape.
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| SaveError::NotASave)?;
        if value.get("magic").and_then(serde_json::Value::as_str) != Some(SAVE_MAGIC) {
            return Err(SaveError::NotASave);
        }
        if let Some(found) = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
        {
            if found > SAVE_FORMAT_VERSION {
                return Err(SaveError::FutureVersion { found });
            }
            if found < 1 {
                return Err(SaveError::UnsupportedVersion { found });
            }
        }
        let file: SaveFile = serde_json::from_value(value).map_err(|error| SaveError::Corrupt {
            reason: error.to_string(),
        })?;
        if file.version > SAVE_FORMAT_VERSION {
            return Err(SaveError::FutureVersion {
                found: file.version,
            });
        }
        if file.version < 1 {
            return Err(SaveError::UnsupportedVersion {
                found: file.version,
            });
        }
        let text_scale = TextScale::from_save_str(&file.settings.text_scale).ok_or_else(|| {
            SaveError::Corrupt {
                reason: format!("unknown text scale {}", file.settings.text_scale),
            }
        })?;
        let combat_mode =
            CombatMode::from_save_str(&file.settings.combat_mode).ok_or_else(|| {
                SaveError::Corrupt {
                    reason: format!("unknown combat mode {}", file.settings.combat_mode),
                }
            })?;
        let mut expedition = Self {
            settings: Settings {
                text_scale,
                high_contrast: file.settings.high_contrast,
                reduced_motion: file.settings.reduced_motion,
                combat_mode,
            },
            ambient_seed: file.ambient_seed,
            log: file.log,
            chambers: file.chambers,
            foe: file.foe,
            foe_hints_used: file.foe_hints_used,
            codex: file.codex,
            pack: file.pack,
            editor_code: file.editor_code,
            gate_record: file.gate_record,
            delver_name: file.delver_name,
            floor2: file.floor2,
            floor3: file.floor3,
            floor4: file.floor4,
            floor5: file.floor5,
            floor6: file.floor6,
            floor7: file.floor7,
            floor8: file.floor8,
            floor9: file.floor9,
            floor10: file.floor10,
            floor11: file.floor11,
            floor12: file.floor12,
            combat: file.combat,
            battles: file.battles,
        };
        // A save may be written mid-gate-run (filing triggers
        // the autosave path), but a fight never loads as
        // in-flight: the verdict that never arrived simply
        // never happened, and the filing cost stays paid.
        for fight in &mut expedition.combat.fights {
            fight.gate_in_flight = false;
        }
        // A pre-programme save carries no battles: its record
        // defaulted to rest, and rest it stays — a load never
        // invents fight state (the round trip stays
        // byte-identical for every save, Judged included).
        expedition.validate_invariants()?;
        Ok(expedition)
    }

    /// Set the Delver's name from player-supplied text. The name is
    /// trimmed; an empty name, a name past
    /// `MAX_DELVER_NAME_CHARS`, or a name carrying a control
    /// character is refused and the stored name is left unchanged.
    pub fn set_delver_name(&mut self, name: &str) -> Result<(), Refusal> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(Refusal(
                "The guild book refuses a blank name: the Delver must be named.".to_string(),
            ));
        }
        if trimmed.chars().count() > MAX_DELVER_NAME_CHARS {
            return Err(Refusal(format!(
                "The guild book refuses the name: {MAX_DELVER_NAME_CHARS} characters                  is the longest name its line holds."
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(Refusal(
                "The guild book refuses the name: it carries a mark that is not                  a letter of any name."
                    .to_string(),
            ));
        }
        self.delver_name = trimmed.to_string();
        Ok(())
    }

    /// The name the game addresses the Delver by: the player-supplied
    /// name once set, and the bare title before that.
    pub fn display_name(&self) -> &str {
        if self.delver_name.is_empty() {
            "Delver"
        } else {
            &self.delver_name
        }
    }

    /// Whether a stored name obeys the naming rules. The empty name
    /// (a save from before naming existed) is legal; a non-empty
    /// stored name must be exactly what `set_delver_name` would have
    /// stored — trimmed, bounded, and free of control characters.
    fn delver_name_is_legal(name: &str) -> bool {
        name.is_empty()
            || (name == name.trim()
                && name.chars().count() <= MAX_DELVER_NAME_CHARS
                && !name.chars().any(char::is_control))
    }

    /// The design's invariants, checked on every load: a repaired
    /// chamber's proof must actually hold, a fallen FOE's awards
    /// must be on the record, facets must have been earned at full
    /// standard, and every work vector must be its authored length.
    fn validate_invariants(&self) -> Result<(), SaveError> {
        if !Self::delver_name_is_legal(&self.delver_name) {
            return Err(SaveError::Corrupt {
                reason: format!("delver name {:?} breaks the naming rules", self.delver_name),
            });
        }
        let corrupt = |reason: &str| SaveError::Corrupt {
            reason: reason.to_string(),
        };
        if self.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five chambers"));
        }
        if self.editor_code.len() > MAX_EDITOR_BYTES {
            return Err(corrupt("the editor draft exceeds its bound"));
        }
        let census_rows = foe_census().rows.len();
        if self.foe.verified.len() != census_rows {
            return Err(corrupt("the census record is the wrong size"));
        }
        if self.floor2.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 2 chambers"));
        }
        if self.floor3.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 3 chambers"));
        }
        if self.floor4.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 4 chambers"));
        }
        if self.floor5.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 5 chambers"));
        }
        if self.floor6.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 6 chambers"));
        }
        if self.floor7.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 7 chambers"));
        }
        // Floor 9 — only this floor's proofs and facets are extended here.
        if self.floor9.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 9 chambers"));
        }
        for (chamber, progress) in self.floor9.chambers.iter().enumerate() {
            if progress.facet
                && (progress.state != ChamberState::Repaired || progress.hints_used > 3)
            {
                return Err(corrupt(
                    "a Floor 9 facet stands without a full-standard repair",
                ));
            }
            if progress.state != ChamberState::Unworked
                && chamber > 0
                && self.floor9.chambers[chamber - 1].state != ChamberState::Repaired
            {
                return Err(corrupt("a Floor 9 proof bypasses the prior repair"));
            }
            if progress.state != ChamberState::Unworked && !self.floor9_diagnosed(chamber) {
                return Err(corrupt(
                    "the save claims a Floor 9 proof its work does not hold",
                ));
            }
        }
        let f = &self.floor9.foe;
        if f.page > 2
            || f.pressure > 3
            || f.stamps.iter().any(|v| *v > 2)
            || f.classes.iter().any(|v| *v > 7)
            || (f.exhibits[1] && !f.exhibits[0])
            || (f.exhibits[2] && !f.exhibits[1])
            || (f.exhibits.iter().any(|v| *v) && self.floor9_chambers_repaired() != 5)
            || (f.exhibits[1] && f.classes != crate::puzzles::hoard_census().0)
            || (f.census.is_some()
                && (!f.exhibits[2] || f.census.as_ref() != Some(&crate::puzzles::hoard_census().2)))
            || (f.exhibits[2] && f.census.is_none())
            || (f.gate_passed != self.floor9_foe_gate())
            || ((f.trials.iter().any(|v| *v) || f.adversaries.iter().any(|v| *v))
                && !self.floor9_foe_proof())
            || (f.strike == StrikePhase::Armed && f.state != FoeState::Exposed)
            || (f.fallen_date.is_some() != (f.state == FoeState::Fallen))
            || (f.reissued.iter().any(Option::is_some)
                && (!self.floor9_foe_proof() || !self.floor9_foe_gate()))
            || f.reissued
                .iter()
                .enumerate()
                .any(|(i, v)| v.is_some() && !crate::puzzles::hoard_accept_tally(i, v.clone()))
            || (f.state != FoeState::Standing && !self.floor9_foe_proof())
            || ((f.state == FoeState::Fallen || f.strike == StrikePhase::Armed)
                && (!self.floor9_foe_gate() || !self.floor9_foe_rewrite()))
            || (f.state == FoeState::Fallen
                && (f.fallen_date.is_none()
                    || f.strike != StrikePhase::Idle
                    || !self
                        .codex
                        .iter()
                        .any(|s| s == crate::content::HOARDSTONE_TEXT)
                    || !self.pack.iter().any(|s| s == "The Heapwarden's Trio")))
        {
            return Err(corrupt(
                "the Floor 9 Hoard proof, gate, stamped re-issue or strike is forged",
            ));
        }
        // Floor 11 — recompute its proofs, ordering, domains, and facets.
        if self.floor11.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 11 chambers"));
        }
        for (index, p) in self.floor11.chambers.iter().enumerate() {
            let w = &p.work;
            if p.hints_used > 4
                || w.predictions
                    .iter()
                    .any(|&v| v > crate::content::RUNE_COUNT_MAX)
                || w.marks.iter().any(|&v| v > 15)
                || w.verdicts.iter().any(|&v| v > 1)
                || w.matches
                    .iter()
                    .any(|&m| m >= crate::content::GALLERY_LINES.len() as u8)
                || w.error_reason >= crate::content::DERIVE_REASONS.len() as u8
                || w.error_line
                    >= crate::content::DERIVE_SHAPES[crate::content::DERIVE_REFUSED as usize]
                        .1
                        .len() as u8
                || (w.capture_found != crate::content::RUNE_CAPTURE_NOT_YET && w.capture_found >= 4)
                || (p.facet && (p.state != ChamberState::Repaired || p.hints_used > 3))
                || (p.state != ChamberState::Unworked
                    && (!self.floor11_diagnosed(index)
                        || (index > 0
                            && self.floor11.chambers[index - 1].state != ChamberState::Repaired)))
            {
                return Err(corrupt(
                    "the Floor 11 work, ordered proof, or facet is forged",
                ));
            }
        }
        let f11 = &self.floor11.foe;
        if self.floor11.foe_hints_used > 4
            || f11.census_count >= 5
            || f11.class_size >= 7
            || f11.arrival >= 5
            || f11
                .trials
                .iter()
                .any(|&v| v > crate::content::RUNE_COUNT_MAX)
            || f11
                .table
                .iter()
                .any(|&v| v > crate::content::FOE_TABLE_UNSET)
            || (f11.exhibits[1] && !f11.exhibits[0])
            || (f11.exhibits[2] && !f11.exhibits[1])
            || (f11.exhibits.iter().any(|v| *v) && self.floor11_chambers_repaired() != 5)
            || (f11.gate_passed && !self.floor11_foe_gate())
            || (f11.strike == StrikePhase::Armed && f11.state != FoeState::Exposed)
            || (f11.fallen_date.is_some() != (f11.state == FoeState::Fallen))
            || (f11.state != FoeState::Standing && !self.floor11_foe_proof())
            || (f11.state == FoeState::Fallen
                && (f11.strike != StrikePhase::Idle
                    || !f11.gate_passed
                    || !self
                        .codex
                        .iter()
                        .any(|s| s == crate::content::RUNESTONE_TEXT)
                    || !self.pack.iter().any(|s| s == "The Runesmith's Die")))
        {
            return Err(corrupt(
                "the Floor 11 Second Tongue proof, gate, or strike is forged",
            ));
        }
        // Floor 12 — recompute its proofs, ordering, domains, and facets.
        if self.floor12.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 12 chambers"));
        }
        for (index, p) in self.floor12.chambers.iter().enumerate() {
            let w = &p.work;
            if p.hints_used > 4
                || w.audit.iter().any(|&v| v > 1)
                || (p.facet && (p.state != ChamberState::Repaired || p.hints_used > 3))
                || (p.state != ChamberState::Unworked
                    && (!self.floor12_diagnosed(index)
                        || (index > 0
                            && self.floor12.chambers[index - 1].state != ChamberState::Repaired)))
            {
                return Err(corrupt(
                    "the Floor 12 work, ordered proof, or facet is forged",
                ));
            }
        }
        let f12 = &self.floor12.foe;
        if self.floor12.foe_hints_used > 4
            || (f12.exhibits[1] && !f12.exhibits[0])
            || (f12.exhibits[2] && !f12.exhibits[1])
            || (f12.exhibits.iter().any(|v| *v) && self.floor12_chambers_repaired() != 5)
            || (f12.gate_passed && !self.floor12_foe_gate())
            || (f12.strike == StrikePhase::Armed && f12.state != FoeState::Exposed)
            || (f12.fallen_date.is_some() != (f12.state == FoeState::Fallen))
            || (f12.state != FoeState::Standing && !self.floor12_foe_proof())
            || (f12.state == FoeState::Fallen
                && (f12.strike != StrikePhase::Idle
                    || !f12.gate_passed
                    || !self
                        .codex
                        .iter()
                        .any(|s| s == crate::content::CELLSTONE_TEXT)
                    || !self.pack.iter().any(|s| s == "The Anchorite's Cell")))
        {
            return Err(corrupt(
                "the Floor 12 Cell proof, gate, or strike is forged",
            ));
        }
        if self.floor10.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 10 chambers"));
        }
        let f10 = &self.floor10.foe;
        if (f10.fallen_date.is_some() != (f10.state == FoeState::Fallen))
            || (f10.state != FoeState::Standing && self.floor10_chambers_repaired() != 5)
        {
            return Err(corrupt("the Floor 10 Treaty proof or strike is forged"));
        }
        if self.floor8.chambers.len() != 5 {
            return Err(corrupt("the save does not hold five Floor 8 chambers"));
        }
        for chamber in 0..5 {
            if self.floor3.chambers[chamber].state != ChamberState::Unworked
                && !self.floor3_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 3 proof its work does not hold",
                ));
            }
        }
        for chamber in 0..5 {
            if self.floor4.chambers[chamber].state != ChamberState::Unworked
                && !self.floor4_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 4 proof its work does not hold",
                ));
            }
        }
        for chamber in 0..5 {
            if self.floor5.chambers[chamber].state != ChamberState::Unworked
                && !self.floor5_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 5 proof its work does not hold",
                ));
            }
        }
        for chamber in 0..5 {
            if self.floor6.chambers[chamber].state != ChamberState::Unworked
                && !self.floor6_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 6 proof its work does not hold",
                ));
            }
        }
        for chamber in 0..5 {
            if self.floor7.chambers[chamber].state != ChamberState::Unworked
                && !self.floor7_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 7 proof its work does not hold",
                ));
            }
        }
        for chamber in 0..5 {
            let progress = &self.floor8.chambers[chamber];
            if progress.facet
                && (progress.state != ChamberState::Repaired || progress.hints_used > 3)
            {
                return Err(corrupt(
                    "a Floor 8 facet stands without a full-standard repair",
                ));
            }
            if self.floor8.chambers[chamber].state != ChamberState::Unworked
                && !self.floor8_diagnosed(chamber)
            {
                return Err(corrupt(
                    "the save claims a Floor 8 proof its work does not hold",
                ));
            }
        }
        let f = &self.floor8.foe;
        if f.page > 2
            || f.selected > 3
            || f.pressure > 3
            || f.signal_seal > 1
            || f.signal_generation > 3
            || f.card_lines.iter().any(|&v| v > 2)
            || f.unsequenced.is_some_and(|i| i >= 4)
            || f.exhibits
                .iter()
                .enumerate()
                .any(|(i, &seen)| seen && f.exhibits[..i].iter().any(|v| !*v))
            || f.predictions.iter().enumerate().any(|(i, p)| {
                let events = crate::puzzles::hour::presentation(i);
                p.len() > events.len()
                    || p.iter()
                        .zip(events.iter())
                        .any(|(&kind, event)| kind != crate::puzzles::hour_event_kind(event))
            })
        {
            return Err(corrupt("invalid Floor 8 evidence or roster prefix"));
        }
        let real_gate = f
            .predictions
            .iter()
            .enumerate()
            .all(|(i, p)| p.len() == crate::puzzles::hour::presentation(i).len())
            && f.unsequenced == Some(crate::content::HOUR_UNSEQUENCED)
            && f.policy_seen
            && crate::puzzles::hour::policy_holds();
        if f.gate_passed && !real_gate {
            return Err(corrupt("Floor 8 gate lacks computed roster evidence"));
        }
        if f.state != FoeState::Standing && !f.exhibits.iter().all(|v| *v) {
            return Err(corrupt("Floor 8 exposure lacks sequenced exhibits"));
        }
        if (f.state == FoeState::Fallen || f.strike == StrikePhase::Armed)
            && (!real_gate || !self.floor8_foe_rewrite() || f.state == FoeState::Standing)
        {
            return Err(corrupt("Floor 8 strike lacks proven typed repair"));
        }
        if self.floor2.foe.audited.len() != ADMISSION_SERVICES.len() {
            return Err(corrupt("the audit record is the wrong size"));
        }
        if self.floor2.admissions.len() != BEASTS.len() {
            return Err(corrupt("the roster record is the wrong size"));
        }
        if self.floor2.roster_collapsed.len() != ROSTER_GROUPS.len() {
            return Err(corrupt("the roster view record is the wrong size"));
        }
        if !self.floor2.herald_filed.is_empty()
            && self.floor2.herald_filed.len() != HERALD_LETTERS.len()
        {
            return Err(corrupt("the herald record is the wrong size"));
        }

        if !self.floor2.foe.audit_exhibited.is_empty()
            && self.floor2.foe.audit_exhibited.len() != FOE_ADMISSIONS.len()
        {
            return Err(corrupt("the audit exhibit record is the wrong size"));
        }
        if self.floor2.foe.editor_code.len() > MAX_EDITOR_BYTES {
            return Err(corrupt("the Desk draft exceeds its bound"));
        }
        if let Some(row) = self.floor2.foe.disagreement
            && row >= FOE_ADMISSIONS.len()
        {
            return Err(corrupt(
                "the audit names an admission that is not on the table",
            ));
        }
        match self.floor2.foe.state {
            FoeState::Exposed | FoeState::Fallen => {
                if !self.floor2_foe_proof_complete() {
                    return Err(corrupt("Floor 2's FOE stands exposed without its audit"));
                }
            }
            FoeState::Standing => {}
        }
        if self.floor2.foe.state == FoeState::Fallen {
            if !self.floor2.foe.gate_passed {
                return Err(corrupt("Floor 2's FOE fell without the gate"));
            }
            if !self.codex.iter().any(|stone| stone == LENS_STONE)
                || !self.pack.iter().any(|loot| loot == PLUGIN_MENAGERIE)
            {
                return Err(corrupt("Floor 2's FOE fell without its awards"));
            }
            if self.floor2.foe.fallen_date.is_none() {
                return Err(corrupt("Floor 2's FOE fell without a date on the chart"));
            }
        }
        for chamber in &self.floor2.chambers {
            if chamber.facet && (chamber.state != ChamberState::Repaired || chamber.hints_used > 3)
            {
                return Err(corrupt(
                    "a Floor 2 facet stands without a full-standard repair",
                ));
            }
        }
        // Floor 2 chambers answer to the same law: no state beyond
        // Unworked without a proof that recomputes.
        for (index, chamber) in self.floor2.chambers.iter().enumerate() {
            if chamber.state != ChamberState::Unworked && !floor2_proof_complete(self, index) {
                return Err(corrupt(
                    "a Floor 2 chamber stands diagnosed without its proof",
                ));
            }
        }
        for (index, chamber) in self.chambers.iter().enumerate() {
            let work = &chamber.work;
            let lengths_ok = match index {
                0 => work.assignments.len() == PACK_ITEMS.len(),
                1 => work.picks.len() == 5,
                2 => work.leases.len() == 3,
                4 => work.judgements.len() == PLACARDS.len(),
                _ => true,
            };
            if !lengths_ok {
                return Err(corrupt("a chamber's work is the wrong size"));
            }
            if chamber.facet && (chamber.state != ChamberState::Repaired || chamber.hints_used > 3)
            {
                return Err(corrupt("a facet stands without a full-standard repair"));
            }
            if chamber.state != ChamberState::Unworked && !proof_complete(self, index) {
                return Err(corrupt("a chamber stands diagnosed without its proof"));
            }
        }
        match self.foe.state {
            FoeState::Exposed | FoeState::Fallen => {
                if !self.foe_census_complete() {
                    return Err(corrupt("the FOE stands exposed without its census"));
                }
            }
            FoeState::Standing => {}
        }
        if self.foe.state == FoeState::Fallen {
            if !self.foe.gate_passed {
                return Err(corrupt("the FOE fell without the gate"));
            }
            if !self.codex.iter().any(|stone| stone == PLANK_STONE)
                || !self.pack.iter().any(|loot| loot == INTERNERS_HOARD)
            {
                return Err(corrupt("the FOE fell without its awards"));
            }
            if self.foe.fallen_date.is_none() {
                return Err(corrupt("the FOE fell without a date on the chart"));
            }
        }
        // The combat record (D-1535): every fight within its
        // authored bounds. The bounds are the behaviour table's,
        // so a forged ward or an over-cap transcript is corrupt
        // on its face.
        for (index, fight) in self.combat.fights.iter().enumerate() {
            let Some(behaviour) = crate::content::FOE_BEHAVIOURS.get(index) else {
                return Err(corrupt("the combat record holds an unbuilt floor"));
            };
            if fight.ward > behaviour.ward_max
                || fight.poise > crate::combat::POISE_MAX
                || fight.advance > crate::combat::ADVANCE_MAX
                || fight.emboldened > crate::combat::EMBOLDEN_CAP
                || fight.transcript.len() > crate::combat::TRANSCRIPT_CAP
            {
                return Err(corrupt("a fight stands outside its authored bounds"));
            }
        }
        // The battle record (chamber battle programme v2):
        // rowed encounters within their authored bounds; an
        // unrowed chamber's encounter must stand dormant —
        // progress in a chamber whose encounter does not exist
        // is corrupt on its face.
        for floor in 1..=12 {
            for chamber in 0..5 {
                let Some(encounter) = self.battles.battle(floor, chamber) else {
                    return Err(corrupt("the battle record is short a chamber"));
                };
                match crate::content::chamber_encounter(floor, chamber) {
                    Some(def) => {
                        let hp_over = def
                            .monsters
                            .iter()
                            .enumerate()
                            .any(|(index, monster)| encounter.monsters[index] > monster.hp);
                        let draft_over = encounter
                            .drafts
                            .iter()
                            .flatten()
                            .any(|draft| draft.len() > crate::gate::MAX_PLAYER_CODE_BYTES);
                        if hp_over
                            || encounter
                                .poise
                                .iter()
                                .any(|&poise| poise > crate::battle::POISE_MAX)
                            || encounter.log.len() > BATTLE_LOG_MAX
                            || draft_over
                        {
                            return Err(corrupt("an encounter stands outside its authored bounds"));
                        }
                    }
                    None => {
                        if *encounter != EncounterState::dormant() {
                            return Err(corrupt("an unrowed chamber's encounter has moved"));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Read lease `index` from saved work, defaulting to an empty
/// lease (which the chain judge will name) if absent.
fn lease_at(leases: &[[i32; 2]], index: usize) -> (i32, i32) {
    leases
        .get(index)
        .map(|pair| (pair[0], pair[1]))
        .unwrap_or((0, 0))
}

/// Whether a chamber's proof currently holds, recomputed from its
/// work — used by the load invariants.
fn proof_complete(expedition: &Expedition, chamber: usize) -> bool {
    let work = &expedition.chambers[chamber].work;
    match chamber {
        0 => {
            let candidates = crate::content::TOLL_CANDIDATES;
            packing_problems(&work.assignments).is_empty()
                && matches!(
                    work.toll_choice,
                    Some(choice) if candidates.get(choice).copied() == Some(reconciled_toll())
                )
        }
        1 => day_plan_overlap(&work.picks).is_none(),
        2 => {
            let leases = [
                lease_at(&work.leases, 0),
                lease_at(&work.leases, 1),
                lease_at(&work.leases, 2),
            ];
            lease_chain_problem(&leases).is_none()
        }
        3 => work.slot_kept.is_some() && work.slot_restored.is_some(),
        4 => {
            let (unjudged, wrong) = judge_placards(&work.judgements);
            unjudged == 0 && wrong.is_empty()
        }
        _ => false,
    }
}

/// Whether a Floor 2 chamber's proof currently holds, recomputed
/// from its work — used by the load invariants, as `proof_complete`
/// is for Floor 1. Chambers whose builds have not landed never
/// hold a proof, so a forged save cannot stand them diagnosed.
fn floor2_proof_complete(expedition: &Expedition, chamber: usize) -> bool {
    let Some(progress) = expedition.floor2.chambers.get(chamber) else {
        return false;
    };
    let work = &progress.work;
    match chamber {
        0 => {
            matches!(work.charter_choice, Some(choice) if crate::content::CHARTER_CANDIDATES.get(choice).is_some_and(|sigil| trick_charter_ok(sigil)))
                && work.watched
                && matches!(work.run_choice, Some(choice) if identification_ok(choice))
        }
        1 => (0..crate::content::STABLE_SERVICES.len()).all(|service| {
            let mask = work
                .bound_masks
                .get(service)
                .copied()
                .unwrap_or(crate::content::POSTED_BOUND);
            bound_exact(service, mask)
        }),
        2 => {
            work.ran_deliveries
                && matches!(work.errand_choice, Some(choice) if errand_choice_ok(choice))
                && matches!(work.kennel_choice, Some(kennel) if kennel_choice_ok(kennel))
        }
        3 => work.drove_round && registry_bars_ok(&work.bar_choices),
        4 => {
            matches!(work.route_choice, Some(choice) if collar_route_ok(choice))
                && matches!(work.collision_choice, Some(choice) if collision_reading_ok(choice))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solve chamber 1 in an expedition's work.
    fn solve_c1(expedition: &mut Expedition) {
        expedition.chambers[0].work.assignments =
            vec![0b001, 0b001, 0b011, 0b010, 0b100, 0b010, 0b100, 0b010];
        expedition.chambers[0].work.toll_choice = Some(1);
    }

    /// Validation: chamber 1 files and repairs, and earns its facet.
    #[test]
    fn chamber_one_full_arc() {
        let mut expedition = Expedition::new();
        solve_c1(&mut expedition);
        expedition.file_proof(0).expect("proof files");
        assert_eq!(expedition.chambers[0].state, ChamberState::Diagnosed);
        expedition.repair_chamber(0).expect("repair lands");
        assert_eq!(expedition.chambers[0].state, ChamberState::Repaired);
        assert!(expedition.chambers[0].facet);
    }

    /// Validation: the FOE arc — census, exhibit, gate, strike,
    /// awards — in design order.
    #[test]
    fn foe_full_arc() {
        let mut expedition = Expedition::new();
        expedition.foe_enumerate();
        let double = crate::puzzles::foe_double_row().expect("double row");
        expedition.foe_exhibit_row(double).expect("exhibit");
        for row in foe_uncopiable_rows() {
            expedition.foe_verify_row(row).expect("verify");
        }
        assert_eq!(expedition.foe.state, FoeState::Exposed);
        assert!(expedition.foe_arm_strike().is_err(), "gate first");
        expedition.foe_mark_gate_passed();
        expedition.foe_arm_strike().expect("arm");
        expedition
            .foe_confirm_strike("2026-11-09")
            .expect("strike lands");
        assert_eq!(expedition.foe.state, FoeState::Fallen);
        assert!(expedition.codex.iter().any(|s| s == PLANK_STONE));
        assert!(expedition.pack.iter().any(|s| s == INTERNERS_HOARD));
        assert_eq!(expedition.foe.fallen_date.as_deref(), Some("2026-11-09"));
    }

    /// A gate report for combat tests, built from its discrete
    /// fields only.
    fn foe_gate_report(
        tests_passed: bool,
        tests_run: u32,
        clippy_passed: bool,
    ) -> crate::gate::GateReport {
        crate::gate::GateReport {
            tests_passed,
            tests_run,
            tests_failed: 0,
            clippy_passed,
            fmt_checked: false,
            fmt_passed: false,
            timed_out: false,
            summary: String::new(),
            detail: String::new(),
        }
    }

    /// Validation (D-1535 Rung 1): in Dynamic mode the seal
    /// waits on the ward — an engaged, unbroken FOE refuses the
    /// arm; verdicts break the ward; then the shipped arc lands.
    #[test]
    fn dynamic_arm_strike_waits_for_the_ward() {
        let mut expedition = Expedition::new();
        assert_eq!(expedition.settings.combat_mode, CombatMode::Dynamic);
        expedition.foe_enumerate();
        let double = crate::puzzles::foe_double_row().expect("double row");
        expedition.foe_exhibit_row(double).expect("exhibit");
        for row in foe_uncopiable_rows() {
            expedition.foe_verify_row(row).expect("verify");
        }
        assert_eq!(expedition.foe.state, FoeState::Exposed);
        expedition.foe_mark_gate_passed();
        // Engage the fight with a failed verdict: surge, no damage.
        expedition.combat_gate_filed(1);
        expedition.combat_gate_verdict(1, &foe_gate_report(false, 0, false));
        let fight = &expedition.combat.fights[0];
        assert!(fight.engaged);
        assert_eq!(fight.advance, 25, "the failed verdict surges");
        assert_eq!(fight.ward, 60);
        let refusal = expedition.foe_arm_strike().expect_err("the ward stands");
        assert!(
            refusal.message().contains("break it first"),
            "{}",
            refusal.message()
        );
        // Two passing verdicts at 55 (unhinted; the clean bonus
        // went with the first verdict) break the ward.
        expedition.combat_gate_filed(1);
        expedition.combat_gate_verdict(1, &foe_gate_report(true, 12, true));
        assert_eq!(expedition.combat.fights[0].ward, 5);
        assert!(expedition.foe_arm_strike().is_err(), "still standing at 5");
        expedition.combat_gate_filed(1);
        expedition.combat_gate_verdict(1, &foe_gate_report(true, 12, true));
        assert!(expedition.combat.fights[0].broken);
        expedition.foe_arm_strike().expect("arm once broken");
        expedition
            .foe_confirm_strike("2026-11-15")
            .expect("strike lands");
        assert_eq!(expedition.foe.state, FoeState::Fallen);
    }

    /// Validation (D-1535 Rung 1): in Judged mode every combat
    /// seam is a no-op — the record stays fresh, untouched.
    #[test]
    fn judged_mode_combat_seams_are_noops() {
        let mut expedition = Expedition::new();
        expedition.settings.combat_mode = CombatMode::Judged;
        assert!(!expedition.combat_beat(1));
        expedition.combat_gate_filed(1);
        expedition.combat_gate_verdict(1, &foe_gate_report(true, 12, true));
        assert_eq!(expedition.combat, CombatRecord::new());
        assert!(expedition.fight_snapshot(1).is_some());
    }

    /// Adversarial (D-1535 Rung 1): Driven Back spends nothing
    /// earned — the design's never-touched list, carried here:
    /// chambers, facets, exhibits, hints, the editor draft
    /// verbatim, and every reachability predicate.
    #[test]
    fn driven_back_preserves_progress_and_the_draft() {
        let mut expedition = Expedition::new();
        solve_c1(&mut expedition);
        expedition.file_proof(0).expect("proof");
        expedition.repair_chamber(0).expect("repair");
        expedition.foe_enumerate();
        let double = crate::puzzles::foe_double_row().expect("double row");
        expedition.foe_exhibit_row(double).expect("exhibit");
        expedition.view_hint(5);
        expedition.editor_code = "pub fn mine() { /* verbatim */ }".to_string();
        let log_before = expedition.log.len();
        let reachable_before = expedition.floor2_reachable();
        // Stand the fight on the edge and fail a verdict into it:
        // the surge fills the meter, the strike lands, poise ends.
        {
            let fight = &mut expedition.combat.fights[0];
            fight.engaged = true;
            fight.poise = 10;
            fight.advance = 90;
            fight.ward = 30;
        }
        expedition.combat_gate_verdict(1, &foe_gate_report(false, 0, false));
        let fight = &expedition.combat.fights[0];
        assert_eq!(fight.driven_back, 1);
        assert_eq!(fight.ward, 60, "re-armed at full ward");
        assert_eq!(fight.poise, crate::combat::POISE_MAX);
        assert_eq!(fight.emboldened, 1);
        assert_eq!(fight.advance, 0);
        // Everything earned stands exactly as it stood.
        assert_eq!(expedition.chambers[0].state, ChamberState::Repaired);
        assert!(expedition.chambers[0].facet);
        assert_eq!(expedition.editor_code, "pub fn mine() { /* verbatim */ }");
        assert!(expedition.foe.enumerated);
        assert!(expedition.foe.exhibited);
        assert_eq!(expedition.foe_hints_used, 1);
        assert_eq!(expedition.floor2_reachable(), reachable_before);
        assert!(!expedition.floor_complete());
        assert_eq!(expedition.log.len(), log_before + 1, "one scar line");
        assert!(expedition.log.last().expect("line").contains("Driven back"));
    }

    /// Validation (D-1535 Rung 1): a pre-combat save — no combat
    /// record, no combat mode in its settings — loads whole:
    /// fresh fights, Dynamic by the serde default, and no
    /// save-format version spent on the layer.
    #[test]
    fn pre_combat_save_loads_with_fresh_fights() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("combat");
        value["settings"]
            .as_object_mut()
            .expect("settings")
            .remove("combat_mode");
        let stripped = serde_json::to_string(&value).expect("json");
        let loaded = Expedition::load_json(&stripped).expect("loads");
        assert_eq!(loaded.settings.combat_mode, CombatMode::Dynamic);
        assert_eq!(loaded.combat, CombatRecord::new());
        assert_eq!(loaded.save_json().expect("re-save"), text);
    }

    /// Validation (D-1535 Rung 1): a fight in progress survives
    /// the save round trip byte-identically — and a fight never
    /// loads in flight, though its filing cost stays paid.
    #[test]
    fn fight_state_round_trips_in_the_save() {
        let mut expedition = Expedition::new();
        expedition.combat_beat(1);
        expedition.combat_beat(1);
        expedition.combat_gate_filed(1);
        expedition.combat_gate_verdict(1, &foe_gate_report(true, 9, false));
        assert_eq!(expedition.combat.fights[0].ward, 40, "the lantern strike");
        let first = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&first).expect("load");
        assert_eq!(loaded.combat, expedition.combat);
        assert_eq!(loaded.save_json().expect("re-save"), first);
        // Filed but never judged.
        let mut mid_flight = Expedition::new();
        mid_flight.combat_gate_filed(1);
        let text = mid_flight.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert!(!loaded.combat.fights[0].gate_in_flight);
        assert_eq!(
            loaded.combat.fights[0].tick,
            u64::from(crate::combat::FILING_COST_TICKS)
        );
    }
    /// A synthetic snippet verdict for the battle seams: the
    /// report's discrete fields are all the seams read.
    fn snippet_report(
        tests_passed: bool,
        tests_run: u32,
        clippy: bool,
        fmt: bool,
    ) -> crate::gate::GateReport {
        crate::gate::GateReport {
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

    /// Validation (chamber battle programme v2): the pilot
    /// encounter rests authored — both monsters at full, the
    /// party at full poise, drafts at their scaffolds — and a
    /// fresh expedition's save omits the field entirely.
    #[test]
    fn battle_rests_authored_and_unwritten() {
        let expedition = Expedition::new();
        assert!(expedition.battle_standing(1, 0));
        assert!(!expedition.battle_standing(1, 1), "no row, no fight");
        let encounter = expedition.battles.battle(1, 0).expect("pilot encounter");
        assert_eq!(encounter.monsters, [60, 40, 0]);
        assert_eq!(encounter.poise, [100, 100]);
        assert_eq!(encounter.round, 0);
        assert!(!encounter.won);
        assert_eq!(
            encounter.drafts[0][0],
            crate::content::F1C1_DELVER_STRIKE_SCAFFOLD
        );
        assert_eq!(encounter.log.len(), 2, "the authored opening");
        let text = expedition.save_json().expect("save");
        assert!(
            !text.contains("\"battles\""),
            "a save with no battle progress omits the field"
        );
        assert!(text.contains("\"version\":12"), "no version is spent");
    }

    /// Validation (chamber battle programme v2): turns
    /// alternate by round — each actor acts once, then the
    /// monsters answer by the intent rule, and the clean
    /// bonus rides only the first Full filing.
    #[test]
    fn battle_turns_alternate_and_monsters_answer() {
        use crate::battle::{ActionKind, BattleFlow};
        let mut expedition = Expedition::new();
        let full = snippet_report(true, 7, true, true);
        // The delver's Full strike at the Echo (40 HP): base
        // 40 + the clean bonus 15 = 55 — the Echo falls.
        let flow = expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::Strike,
                target: 1,
                write_kind: ActionKind::Strike,
                report: &full,
                value: None,
            },
        );
        assert_eq!(flow, BattleFlow::Ongoing);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(encounter.monsters, [60, 0, 0], "the Echo fell to 55");
        assert!(!encounter.clean, "the clean bonus is spent");
        // The keeper holds; the round completes and the
        // Holder — never struck — answers the delver for 12.
        let flow = expedition.battle_hold(1, 0, 1);
        assert_eq!(flow, BattleFlow::Ongoing);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(encounter.round, 1);
        assert_eq!(encounter.poise, [88, 100]);
        assert_eq!(encounter.acted, [false, false], "a new round opens");
        // Round 2: a Lantern strike (tests pass, clippy
        // refuses) lands half of 40 = 20 on the Holder; the
        // keeper's Full mend (base 40, no bonus left) restores
        // the delver whole; the Holder answers its striker.
        let lantern = snippet_report(true, 7, false, true);
        expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::Strike,
                target: 0,
                write_kind: ActionKind::Strike,
                report: &lantern,
                value: None,
            },
        );
        expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 1,
                kind: ActionKind::Mend,
                target: 0,
                write_kind: ActionKind::Mend,
                report: &full,
                value: None,
            },
        );
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(encounter.monsters, [40, 0, 0]);
        assert_eq!(encounter.poise, [88, 100], "mended to 100, answered for 12");
        assert_eq!(encounter.round, 2);
    }

    /// Validation (chamber battle programme v2): the
    /// write-in pays its filed value against the base — a
    /// fourfold filing kills the Holder outright — and a
    /// refused write-in bites back: backlash plus free acts.
    #[test]
    fn battle_write_in_pays_and_backlash_bites() {
        use crate::battle::{ActionKind, BattleFlow};
        let mut expedition = Expedition::new();
        let full = snippet_report(true, 3, true, true);
        let flow = expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::WriteIn,
                target: 0,
                write_kind: ActionKind::Strike,
                report: &full,
                value: Some(400),
            },
        );
        assert_eq!(flow, BattleFlow::Ongoing);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(
            encounter.monsters,
            [0, 40, 0],
            "200 damage: the Holder falls"
        );
        assert_eq!(encounter.write_ins, [true, false]);
        // The keeper's write-in fails whole: 20 backlash, and
        // the Echo takes its free act against the delver.
        let failed = snippet_report(false, 0, false, false);
        expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 1,
                kind: ActionKind::WriteIn,
                target: 1,
                write_kind: ActionKind::Strike,
                report: &failed,
                value: None,
            },
        );
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(
            encounter.poise,
            [84, 80],
            "free act 8 and the round's own answer 8 to the delver, backlash 20 to the keeper"
        );
        assert_eq!(encounter.write_ins, [true, true]);
        // A spent write-in cannot be filed again: the seam
        // refuses it without consuming the turn.
        let flow = expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::WriteIn,
                target: 1,
                write_kind: ActionKind::Strike,
                report: &full,
                value: Some(400),
            },
        );
        assert_eq!(flow, BattleFlow::Ongoing);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(
            encounter.monsters,
            [0, 40, 0],
            "the refused re-filing changed nothing"
        );
        assert!(
            !encounter.acted[0],
            "and the delver's new-round turn stands"
        );
    }

    /// Validation (chamber battle programme v2): victory
    /// opens the room — the encounter stands won, the record
    /// is written, and the round trip is byte-identical.
    #[test]
    fn battle_win_opens_the_room_and_round_trips() {
        use crate::battle::{ActionKind, BattleFlow};
        let mut expedition = Expedition::new();
        let full = snippet_report(true, 7, true, true);
        let file = |expedition: &mut Expedition, actor: usize, target: usize| {
            expedition.battle_apply_verdict(
                1,
                0,
                &crate::battle::FiledVerdict {
                    actor,
                    kind: ActionKind::Strike,
                    target,
                    write_kind: ActionKind::Strike,
                    report: &full,
                    value: None,
                },
            )
        };
        // Round 1: the delver fells the Echo (40 + 15); the
        // keeper's Audit takes the Holder to 30.
        assert_eq!(file(&mut expedition, 0, 1), BattleFlow::Ongoing);
        assert_eq!(file(&mut expedition, 1, 0), BattleFlow::Ongoing);
        // Round 2: the delver's strike (40) finishes the
        // Holder — victory lands mid-round.
        assert_eq!(file(&mut expedition, 0, 0), BattleFlow::Won);
        assert!(!expedition.battle_standing(1, 0), "the room stands clear");
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert!(encounter.won);
        let text = expedition.save_json().expect("save");
        assert!(text.contains("\"battles\""), "battle progress is written");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.battles, expedition.battles);
        assert_eq!(loaded.save_json().expect("re-save"), text);
    }

    /// Adversarial (chamber battle programme v2): a party
    /// that only holds is driven back in ten rounds — and
    /// the drive-back spends no solving progress and keeps
    /// the party's edited drafts.
    #[test]
    fn battle_driven_back_keeps_drafts_and_progress() {
        use crate::battle::BattleFlow;
        let mut expedition = Expedition::new();
        expedition.chambers[0].work.assignments[0] = 0b001;
        if let Some(draft) = expedition.battle_draft_mut(1, 0, 0, 0) {
            *draft = "// my improved strike\n".to_string();
        }
        let mut flow = BattleFlow::Ongoing;
        for _ in 0..40 {
            expedition.battle_hold(1, 0, 0);
            flow = expedition.battle_hold(1, 0, 1);
            if flow == BattleFlow::DrivenBack {
                break;
            }
        }
        assert_eq!(flow, BattleFlow::DrivenBack);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(encounter.defeats, 1);
        assert_eq!(encounter.monsters, [60, 40, 0], "the room re-arms whole");
        assert_eq!(encounter.poise, [100, 100]);
        assert_eq!(
            expedition.battle_draft(1, 0, 0, 0),
            Some("// my improved strike\n"),
            "the draft is kept, as every draft is"
        );
        assert_eq!(
            expedition.chambers[0].work.assignments[0], 0b001,
            "solving progress is never the fight's to spend"
        );
    }

    /// Adversarial (chamber battle programme v2): in Judged
    /// mode the fight runs but its economy does not — blows
    /// are verdicts, backlash is inert, and no drive-back is
    /// possible; the fight's progress (monster HP) is real
    /// and is written.
    #[test]
    fn judged_battle_runs_without_an_economy() {
        use crate::battle::{ActionKind, BattleFlow};
        let mut expedition = Expedition::new();
        expedition.settings.combat_mode = CombatMode::Judged;
        let full = snippet_report(true, 7, true, true);
        expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::Strike,
                target: 1,
                write_kind: ActionKind::Strike,
                report: &full,
                value: None,
            },
        );
        let failed = snippet_report(false, 0, false, false);
        let flow = expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 1,
                kind: ActionKind::WriteIn,
                target: 0,
                write_kind: ActionKind::Strike,
                report: &failed,
                value: None,
            },
        );
        assert_eq!(flow, BattleFlow::Ongoing);
        let encounter = expedition.battles.battle(1, 0).expect("encounter");
        assert_eq!(
            encounter.monsters,
            [60, 0, 0],
            "the strike's progress stands"
        );
        assert_eq!(
            encounter.poise,
            [100, 100],
            "no blow and no backlash landed"
        );
        assert_eq!(encounter.defeats, 0);
        let text = expedition.save_json().expect("save");
        assert!(
            text.contains("\"battles\""),
            "the fight's progress is written"
        );
    }

    /// Validation (chamber battle programme v2): a
    /// pre-programme save — no `battles` key, chamber
    /// part-solved — loads with its encounters at rest and
    /// round-trips byte-identically: a load invents no
    /// fight state.
    #[test]
    fn pre_programme_save_loads_with_battles_at_rest() {
        let mut expedition = Expedition::new();
        expedition.chambers[0].work.assignments[0] = 0b001;
        let text = expedition.save_json().expect("save");
        assert!(!text.contains("\"battles\""));
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.battles, battle_record_at_rest());
        assert_eq!(loaded.chambers[0].work.assignments[0], 0b001);
        assert_eq!(loaded.save_json().expect("re-save"), text);
    }

    /// Validation (chamber battle programme v2): resetting
    /// the chamber restores its encounter to rest with its
    /// work.
    #[test]
    fn reset_chamber_restores_the_encounter() {
        let mut expedition = Expedition::new();
        expedition.battle_hold(1, 0, 0);
        expedition.reset_chamber(0);
        assert_eq!(expedition.battles, battle_record_at_rest());
    }

    /// Adversarial (chamber battle programme v2): a forged
    /// encounter outside its authored bounds is refused on
    /// load, and so is progress in an unrowed chamber's
    /// encounter.
    #[test]
    fn corrupt_battle_is_refused_on_load() {
        use crate::battle::ActionKind;
        let mut expedition = Expedition::new();
        let full = snippet_report(true, 7, true, true);
        expedition.battle_apply_verdict(
            1,
            0,
            &crate::battle::FiledVerdict {
                actor: 0,
                kind: ActionKind::Strike,
                target: 1,
                write_kind: ActionKind::Strike,
                report: &full,
                value: None,
            },
        );
        let text = expedition.save_json().expect("save");
        assert!(text.contains("\"battles\""));
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["battles"]["encounters"][0]["monsters"][0] = serde_json::json!(9999);
        let forged = serde_json::to_string(&value).expect("json");
        assert!(matches!(
            Expedition::load_json(&forged),
            Err(SaveError::Corrupt { .. })
        ));
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["battles"]["encounters"][1]["round"] = serde_json::json!(3);
        let forged = serde_json::to_string(&value).expect("json");
        assert!(matches!(
            Expedition::load_json(&forged),
            Err(SaveError::Corrupt { .. })
        ));
    }

    /// Adversarial (D-1535 Rung 1): a fight outside its authored
    /// bounds is corrupt on its face and refused on load.
    #[test]
    fn corrupt_fight_is_refused_on_load() {
        let mut expedition = Expedition::new();
        // Engage the fight so the record is written (a pristine
        // record is not serialized — see `SaveFile::combat`).
        expedition.combat_beat(1);
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["combat"]["fights"][0]["ward"] = serde_json::json!(9999);
        let forged = serde_json::to_string(&value).expect("json");
        assert!(matches!(
            Expedition::load_json(&forged),
            Err(SaveError::Corrupt { .. })
        ));
    }

    /// Validation: a save round-trips byte-identically.
    #[test]
    fn save_round_trips_byte_identically() {
        let mut expedition = Expedition::new();
        solve_c1(&mut expedition);
        expedition.file_proof(0).expect("proof");
        expedition.repair_chamber(0).expect("repair");
        expedition.log_push("Floor 1 entered.");
        let first = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&first).expect("load");
        let second = loaded.save_json().expect("re-save");
        assert_eq!(first, second);
        assert_eq!(loaded, expedition);
    }

    /// Validation: the editor draft survives the round trip.
    #[test]
    fn save_keeps_the_editor_draft() {
        let mut expedition = Expedition::new();
        expedition.editor_code = "pub fn proof() {}".to_string();
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.editor_code, "pub fn proof() {}");
    }

    /// Validation: a player-supplied name is trimmed, stored, and
    /// survives the save round trip; before naming, the Delver is
    /// addressed by the bare title.
    #[test]
    fn delver_name_round_trips() {
        let mut expedition = Expedition::new();
        assert_eq!(expedition.display_name(), "Delver");
        expedition
            .set_delver_name("  Sigrun  ")
            .expect("name accepted");
        assert_eq!(expedition.delver_name, "Sigrun");
        assert_eq!(expedition.display_name(), "Sigrun");
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.delver_name, "Sigrun");
        assert_eq!(loaded, expedition);
    }

    /// Validation: a save written before the name existed (the
    /// field absent) loads with the Delver unnamed.
    #[test]
    fn delver_name_absent_in_old_save_loads_unnamed() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        assert!(
            text.contains("\"delver_name\""),
            "the field must be present to remove"
        );
        // Remove the field through Value so the JSON stays
        // well-formed.
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("save parses");
        value
            .as_object_mut()
            .expect("save is an object")
            .remove("delver_name");
        let old_text = serde_json::to_string(&value).expect("re-serialize");
        let loaded = Expedition::load_json(&old_text).expect("old save loads");
        assert_eq!(loaded.delver_name, "");
        assert_eq!(loaded.display_name(), "Delver");
    }

    /// Adversarial: blank, over-long, and control-carrying names
    /// are refused at the naming desk, and a refused name never
    /// replaces the stored one.
    #[test]
    fn delver_name_refusals_leave_state_intact() {
        let mut expedition = Expedition::new();
        expedition.set_delver_name("Sigrun").expect("name set");
        for bad in [
            "",
            "   ",
            "a name far longer than the guild line holds",
            "Sig\u{7}run",
        ] {
            assert!(expedition.set_delver_name(bad).is_err(), "refused: {bad:?}");
            assert_eq!(expedition.delver_name, "Sigrun");
        }
        // The bound itself is legal: exactly the limit is a name.
        let at_limit = "x".repeat(MAX_DELVER_NAME_CHARS);
        expedition
            .set_delver_name(&at_limit)
            .expect("a name at the bound is legal");
    }

    /// Adversarial (positive control): a forged save whose stored
    /// name breaks the naming rules is refused on load — the load
    /// check must bite, not merely exist.
    #[test]
    fn forged_save_with_illegal_delver_name_is_refused() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let forged = text.replace(
            "\"delver_name\":\"\"",
            "\"delver_name\":\"a name far longer than the guild line holds\"",
        );
        assert_ne!(forged, text, "the forgery must change the save");
        assert!(
            Expedition::load_json(&forged).is_err(),
            "an over-long stored name must refuse the load"
        );
        let forged_control =
            text.replace("\"delver_name\":\"\"", "\"delver_name\":\"Sig\\u0007run\"");
        assert_ne!(forged_control, text);
        assert!(
            Expedition::load_json(&forged_control).is_err(),
            "a control-carrying stored name must refuse the load"
        );
    }

    /// Determinism: naming does not disturb the save's byte shape —
    /// the same named expedition saves byte-identically twice.
    #[test]
    fn named_save_is_byte_deterministic() {
        let mut expedition = Expedition::new();
        expedition.set_delver_name("Sigrun").expect("name set");
        let first = expedition.save_json().expect("save");
        let second = expedition.save_json().expect("save again");
        assert_eq!(first, second);
    }

    /// Adversarial: repairing before proof is refused, state intact.
    #[test]
    fn repair_before_proof_is_refused() {
        let mut expedition = Expedition::new();
        assert!(expedition.repair_chamber(0).is_err());
        assert_eq!(expedition.chambers[0].state, ChamberState::Unworked);
    }

    /// Adversarial: the flawed C1 plan is refused, and only the
    /// toll slot can fill independently when the packing is fixed.
    #[test]
    fn flawed_plan_refused_and_slots_are_independent() {
        let mut expedition = Expedition::new();
        expedition.chambers[0].work.toll_choice = Some(1);
        assert!(expedition.file_proof(0).is_err());
        assert_eq!(expedition.chambers[0].state, ChamberState::Unworked);
        expedition.chambers[0].work.assignments =
            vec![0b001, 0b001, 0b011, 0b010, 0b100, 0b010, 0b100, 0b010];
        expedition.chambers[0].work.toll_choice = Some(0);
        assert!(
            expedition.file_proof(0).is_err(),
            "wrong toll still refuses"
        );
        assert!(expedition.chambers[0].work.packing_ok);
        assert!(!expedition.chambers[0].work.toll_ok);
    }

    /// Adversarial: rung 4 forfeits the facet but not the floor.
    #[test]
    fn seam_named_forfeits_facet_only() {
        let mut expedition = Expedition::new();
        for _ in 0..4 {
            expedition.view_hint(0);
        }
        solve_c1(&mut expedition);
        expedition.file_proof(0).expect("proof");
        expedition.repair_chamber(0).expect("repair");
        assert!(!expedition.chambers[0].facet);
        assert_eq!(expedition.chambers[0].state, ChamberState::Repaired);
    }

    /// Adversarial: exhibiting a single-holder row is refused.
    #[test]
    fn foe_exhibit_refuses_single_holder_rows() {
        let mut expedition = Expedition::new();
        expedition.foe_enumerate();
        let census = foe_census();
        let saw = census
            .rows
            .iter()
            .position(|row| row.item == "Saw")
            .expect("saw row");
        let refusal = expedition.foe_exhibit_row(saw).expect_err("refused");
        assert!(refusal.message().contains("one column only"));
        assert!(!expedition.foe.exhibited);
    }

    /// Adversarial: a future save version is refused by name.
    #[test]
    fn load_refuses_future_versions() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let future = text.replace("\"version\":12", "\"version\":99");
        assert_eq!(
            Expedition::load_json(&future),
            Err(SaveError::FutureVersion { found: 99 })
        );
    }

    /// Adversarial: wrong magic and truncation are refused.
    #[test]
    fn load_refuses_non_saves_and_truncation() {
        assert_eq!(
            Expedition::load_json("{\"hello\": true}"),
            Err(SaveError::NotASave)
        );
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let truncated = &text[..text.len() / 2];
        assert!(Expedition::load_json(truncated).is_err());
    }

    /// Adversarial: a save claiming a repair without its proof is
    /// corrupt, not believed.
    #[test]
    fn load_refuses_repair_without_proof() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let forged = text.replace("\"state\":\"Unworked\"", "\"state\":\"Repaired\"");
        match Expedition::load_json(&forged) {
            Err(SaveError::Corrupt { .. }) => {}
            other => panic!("expected corrupt refusal, got {other:?}"),
        }
    }

    /// Adversarial: reset returns a chamber to its authored start.
    #[test]
    fn reset_restores_the_authored_start() {
        let mut expedition = Expedition::new();
        solve_c1(&mut expedition);
        expedition.file_proof(0).expect("proof");
        expedition.reset_chamber(0);
        assert_eq!(expedition.chambers[0].state, ChamberState::Unworked);
        let fresh = Expedition::new();
        assert_eq!(expedition.chambers[0].work, fresh.chambers[0].work);
    }

    /// Validation: Floor 2 state round-trips through the save.
    #[test]
    fn floor2_state_round_trips() {
        let mut expedition = Expedition::new();
        expedition.floor2.admissions[0] = true;
        expedition.floor2.roster_collapsed[1] = true;
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded, expedition);
        assert!(loaded.floor2.admissions[0]);
        assert!(loaded.floor2.roster_collapsed[1]);
    }

    /// Validation: a version-1 save (no floor2 field at all) loads
    /// with a fresh Floor 2, and re-saves as version 4.
    #[test]
    fn version_one_saves_load_with_default_floor2() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor2");
        value["version"] = serde_json::json!(1);
        let loaded = Expedition::load_json(&value.to_string()).expect("v1 loads");
        assert_eq!(loaded.floor2, Floor2Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: Floor 2 opens only when the Hoard has fallen.
    #[test]
    fn floor2_reachable_follows_the_hoard() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor2_reachable());
        expedition.foe_enumerate();
        let double = crate::puzzles::foe_double_row().expect("double row");
        expedition.foe_exhibit_row(double).expect("exhibit");
        for row in foe_uncopiable_rows() {
            expedition.foe_verify_row(row).expect("verify");
        }
        expedition.foe_mark_gate_passed();
        expedition.foe_arm_strike().expect("arm");
        expedition.foe_confirm_strike("2026-11-09").expect("strike");
        assert!(expedition.floor2_reachable());
        assert!(!expedition.floor2_complete());
    }

    /// Validation: a version-2 save (no floor3 field at all)
    /// loads with a fresh Floor 3, and re-saves as version 4.
    #[test]
    fn version_two_saves_load_with_default_floor3() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor3");
        value["version"] = serde_json::json!(2);
        let loaded = Expedition::load_json(&value.to_string()).expect("v2 loads");
        assert_eq!(loaded.floor3, Floor3Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: a version-3 save (no floor4 field at all)
    /// loads with a fresh Floor 4, and re-saves as version 4.
    #[test]
    fn version_three_saves_load_with_default_floor4() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor4");
        value["version"] = serde_json::json!(3);
        let loaded = Expedition::load_json(&value.to_string()).expect("v3 loads");
        assert_eq!(loaded.floor4, Floor4Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: a version-4 save (no floor5 field at all)
    /// loads with a fresh Floor 5, and re-saves as version 5.
    #[test]
    fn version_four_saves_load_with_default_floor5() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor5");
        value["version"] = serde_json::json!(4);
        let loaded = Expedition::load_json(&value.to_string()).expect("v4 loads");
        assert_eq!(loaded.floor5, Floor5Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: Floor 5 opens only when Floor 4 stands
    /// complete — five chambers repaired and the Crooked
    /// Foundation fallen.
    #[test]
    fn floor5_reachable_follows_floor4_completion() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor5_reachable());
        for chamber in expedition.floor4.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        assert!(!expedition.floor5_reachable(), "the FOE still stands");
        expedition.floor4.foe.state = FoeState::Fallen;
        assert!(expedition.floor5_reachable());
        assert!(!expedition.floor5_complete());
    }

    /// Floor 6 Step 4 state: Choosing the Cell judges on
    /// the housed kinds and the true sentences; the Heart
    /// Locked Twice falls to exhibits in order, the loom's
    /// walk, the rewritten card, and the strike — and its
    /// stone and pair change hands.
    #[test]
    fn floor6_choosing_and_heart_fall() {
        let mut expedition = Expedition::new();
        // Choosing the Cell.
        {
            let work = &mut expedition.floor6.chambers[4].work;
            work.watched = true;
            work.choices = [2, 3, 1];
            work.invariants = [3, 2, 2];
        }
        assert!(expedition.floor6_diagnosed(4));
        assert!(expedition.floor6_file_proof(4).is_ok());
        assert!(expedition.floor6_repair_chamber(4).is_ok());
        // The FOE: sights out of order are refused.
        assert!(expedition.floor6_foe_exhibit(1).is_err());
        expedition.floor6_foe_exhibit(0).expect("the census");
        expedition.floor6_foe_exhibit(1).expect("the worked day");
        expedition.floor6_foe_exhibit(2).expect("the torn reading");
        assert!(expedition.floor6_foe_proof_complete());
        // The strike sleeps until the loom and the card.
        assert!(expedition.floor6_foe_arm_strike().is_err());
        for case in 0..4 {
            expedition.floor6_foe_walk_case(case).expect("loom case");
        }
        assert!(expedition.floor6.foe.gate_passed);
        assert!(expedition.floor6_foe_arm_strike().is_err());
        expedition.floor6.foe.card_lines = crate::content::FOE6_CARD_KEY;
        assert!(expedition.floor6_foe_repair_ok());
        expedition.floor6_foe_arm_strike().expect("strike arms");
        expedition
            .floor6_foe_confirm_strike("2026-11-10")
            .expect("the Heart falls");
        assert_eq!(expedition.floor6.foe.state, FoeState::Fallen);
        assert_eq!(
            expedition.floor6.foe.fallen_date.as_deref(),
            Some("2026-11-10")
        );
        assert!(
            expedition
                .codex
                .iter()
                .any(|stone| stone == crate::content::LOCKHEART_STONE)
        );
        assert!(
            expedition
                .pack
                .iter()
                .any(|loot| loot == crate::content::LOCKHEART_PAIR)
        );
    }

    /// Adversarial: the loom refuses to walk before the
    /// diagnosis, a fourth sight does not exist, and a
    /// fallen Heart cannot fall again.
    #[test]
    fn floor6_heart_adversarial() {
        let mut expedition = Expedition::new();
        assert!(expedition.floor6_foe_walk_case(0).is_err());
        assert!(expedition.floor6_foe_exhibit(3).is_err());
        assert!(expedition.floor6_foe_confirm_strike("2026-11-10").is_err());
        for exhibit in 0..3 {
            expedition.floor6_foe_exhibit(exhibit).expect("exhibit");
        }
        for case in 0..4 {
            expedition.floor6_foe_walk_case(case).expect("case");
        }
        assert!(expedition.floor6_foe_walk_case(4).is_err());
        expedition.floor6.foe.card_lines = crate::content::FOE6_CARD_KEY;
        expedition.floor6_foe_arm_strike().expect("arm");
        expedition
            .floor6_foe_confirm_strike("2026-11-10")
            .expect("fall");
        assert!(expedition.floor6_foe_confirm_strike("2026-11-10").is_err());
        assert!(expedition.floor6_foe_arm_strike().is_err());
    }
    /// Floor 6 Step 3 state: the Spin Heart judges on the
    /// bound, the honest give-up, and four recorded claims;
    /// the Census on a judged-true tally against the
    /// enumeration.
    #[test]
    fn floor6_second_chambers_judged() {
        let mut expedition = Expedition::new();
        // The spin: bound without a run proves nothing.
        {
            let work = &mut expedition.floor6.chambers[2].work;
            work.watched = true;
            work.spin_bound = 5;
            work.spin_annotations = [1, 1, 1, 1];
        }
        assert!(!expedition.floor6_diagnosed(2));
        expedition.floor6.chambers[2].work.gave_up = true;
        assert!(expedition.floor6_diagnosed(2));
        assert!(expedition.floor6_file_proof(2).is_ok());
        assert!(expedition.floor6_repair_chamber(2).is_ok());
        // The census: judged flags alone do not prove — the
        // tally itself must equal the enumeration.
        {
            let work = &mut expedition.floor6.chambers[3].work;
            work.watched = true;
            work.census = [1, 3, 1];
            work.census_judged = true;
        }
        assert!(expedition.floor6_diagnosed(3));
        expedition.floor6.chambers[3].work.census = [2, 3, 1];
        assert!(
            !expedition.floor6_diagnosed(3),
            "a flattering tally is not the day"
        );
        assert!(expedition.floor6_file_proof(3).is_err());
    }

    /// Adversarial: an unset bound (0) and a bound past the
    /// stepper's reach (10) both fail the spin judge, and
    /// one unrecorded claim fails it too.
    #[test]
    fn floor6_second_chambers_adversarial() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor6.chambers[2].work;
            work.watched = true;
            work.gave_up = true;
            work.spin_annotations = [2, 2, 2, 2];
        }
        assert!(!expedition.floor6_diagnosed(2), "bound 0 is unset");
        expedition.floor6.chambers[2].work.spin_bound = 10;
        assert!(!expedition.floor6_diagnosed(2), "the bound is 1..=9");
        expedition.floor6.chambers[2].work.spin_bound = 9;
        expedition.floor6.chambers[2].work.spin_annotations[3] = 0;
        assert!(!expedition.floor6_diagnosed(2), "one claim unrecorded");
        expedition.floor6.chambers[2].work.spin_annotations[3] = 3;
        assert!(expedition.floor6_diagnosed(2));
        // A reset clears the spin and the census alike.
        expedition.floor6_reset_chamber(2);
        let work = &expedition.floor6.chambers[2].work;
        assert_eq!(work.spin_bound, 0);
        assert!(!work.gave_up);
        assert_eq!(work.spin_annotations, [0; 4]);
    }

    /// Floor 7 Step 4 state: the Lock-Free Stack judges on
    /// the referee's searched verdicts plus the named
    /// witness.
    #[test]
    fn floor7_stack_chamber_judged() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor7.chambers[4].work;
            work.watched = true;
            work.verdicts = [1, 1, 2, 1, 1, 1];
        }
        // Verdicts true, witness unnamed: not yet.
        assert!(!expedition.floor7_diagnosed(4));
        // Either wrong pair named: still not yet, though
        // the verdicts stand.
        expedition.floor7.chambers[4].work.witness = 1;
        assert!(!expedition.floor7_diagnosed(4));
        expedition.floor7.chambers[4].work.witness = 3;
        assert!(!expedition.floor7_diagnosed(4));
        expedition.floor7.chambers[4].work.witness = 2;
        assert!(expedition.floor7_diagnosed(4));
        assert!(expedition.floor7_file_proof(4).is_ok());
        assert!(expedition.floor7_repair_chamber(4).is_ok());
        expedition.floor7_reset_chamber(4);
        assert_eq!(expedition.floor7.chambers[4].work.verdicts, [0; 6]);
    }

    /// Floor 7's demon at the state level: exhibits in her
    /// order (the chart before its edges, the run after the
    /// chart), the queue walked load by load, the posted
    /// order holding — then the strike's receipt.
    #[test]
    fn floor7_seamstress_demonstration_judged() {
        let mut expedition = Expedition::new();
        // The chart cannot precede the spoken orders, and
        // its edges cannot precede the chart.
        assert!(expedition.floor7_foe_show_exhibit(1).is_err());
        assert!(expedition.floor7_foe_connect_edge(0).is_err());
        expedition
            .floor7_foe_show_exhibit(0)
            .expect("orders spoken");
        expedition.floor7_foe_show_exhibit(1).expect("chart shown");
        // The run refuses an unfinished chart.
        assert!(expedition.floor7_foe_show_exhibit(2).is_err());
        for edge in 0..4 {
            expedition
                .floor7_foe_connect_edge(edge)
                .expect("edge drawn");
        }
        expedition.floor7_foe_show_exhibit(2).expect("deadlock run");
        assert!(expedition.floor7.foe.loom_run);
        // The gate: three loads and the pressure exhibit.
        assert!(!expedition.floor7.foe.gate_passed);
        for load in 0..3 {
            let report = expedition.floor7_foe_walk_load(load).expect("load walked");
            assert!(report.reconciled);
        }
        assert!(!expedition.floor7.foe.gate_passed);
        let (standing, waits) = expedition.floor7_foe_show_pressure().expect("pressure");
        assert_eq!(standing, crate::content::FOE7_QUEUE_CAPACITY);
        assert!(waits);
        assert!(expedition.floor7.foe.gate_passed);
        // The repair: no order posted, no proof, no arm.
        assert!(!expedition.floor7_foe_proof_complete());
        assert!(expedition.floor7_foe_arm_strike().is_err());
        assert!(expedition.floor7_foe_confirm_strike("2026-11-10").is_err());
        for (claimable, rank) in [(0usize, 1u8), (1, 2), (2, 3), (3, 4)] {
            for _ in 0..rank {
                expedition
                    .floor7_foe_cycle_order(claimable)
                    .expect("rank posted");
            }
            assert_eq!(expedition.floor7_foe_order_rank(claimable), rank);
        }
        assert!(expedition.floor7_foe_order_holds());
        assert!(expedition.floor7_foe_proof_complete());
        assert!(!expedition.floor7_complete());
        expedition.floor7_foe_arm_strike().expect("the strike arms");
        expedition
            .floor7_foe_confirm_strike("2026-11-10")
            .expect("she sits");
        assert_eq!(expedition.floor7.foe.state, FoeState::Fallen);
        assert!(expedition.floor7_receipt_standing());
        assert!(
            expedition
                .codex
                .iter()
                .any(|stone| stone == crate::content::LOOMSTONE_TEXT)
        );
        assert!(
            expedition
                .pack
                .iter()
                .any(|loot| loot == "The Threadweaver's Arc & Queue")
        );
        assert!(!expedition.floor7_complete(), "chambers still stand");
    }

    /// Adversarial: a posted order that ranks the stairs
    /// but doubles a rank elsewhere is no total order —
    /// the loom never gets to save it.
    #[test]
    fn floor7_posted_order_must_be_total_in_state() {
        let mut expedition = Expedition::new();
        expedition.floor7.foe.order = [1, 2, 2, 4];
        assert!(!expedition.floor7_foe_order_holds());
        expedition.floor7.foe.order = [3, 4, 1, 2];
        assert!(expedition.floor7_foe_order_holds());
    }
    /// Floor 7 Step 3 state: the Charter Wall judges on the
    /// graded wall, recomputed; Arc and Weak Echoes on the
    /// foretold script, traced by the model.
    #[test]
    fn floor7_second_chambers_judged() {
        let mut expedition = Expedition::new();
        // The wall graded, but not by its own pieces: the
        // stamp alone proves nothing (the judge recomputes).
        {
            let work = &mut expedition.floor7.chambers[2].work;
            work.watched = true;
            work.graded = true;
        }
        assert!(!expedition.floor7_diagnosed(2));
        {
            let work = &mut expedition.floor7.chambers[2].work;
            work.edges = crate::content::WALL_EDGE_KEY;
            work.weak_marked = 3;
            work.stale_found = true;
        }
        assert!(expedition.floor7_diagnosed(2));
        assert!(expedition.floor7_file_proof(2).is_ok());
        assert!(expedition.floor7_repair_chamber(2).is_ok());
        // The book: the model's own trace, judged.
        {
            let work = &mut expedition.floor7.chambers[3].work;
            work.watched = true;
            work.predictions = crate::puzzles::arc_trace();
            work.judged = true;
        }
        assert!(expedition.floor7_diagnosed(3));
        assert!(expedition.floor7_file_proof(3).is_ok());
        assert!(expedition.floor7_repair_chamber(3).is_ok());
    }

    /// Adversarial: Floor 6's provisional annotations are
    /// not this floor's to judge — a player who annotated
    /// "wrong" at the Spin Heart (by Floor 7's key) still
    /// completes the Charter Wall on the wall's own pieces,
    /// and the annotations ride the save untouched (DS-7).
    #[test]
    fn floor7_wall_never_rejudges_the_spin_annotations() {
        let mut expedition = Expedition::new();
        expedition.floor6.chambers[2].work.spin_annotations = [1, 1, 1, 1];
        {
            let work = &mut expedition.floor7.chambers[2].work;
            work.watched = true;
            work.edges = crate::content::WALL_EDGE_KEY;
            work.weak_marked = 3;
            work.stale_found = true;
            work.graded = true;
        }
        assert!(expedition.floor7_diagnosed(2));
        assert_eq!(
            expedition.floor6.chambers[2].work.spin_annotations,
            [1, 1, 1, 1],
            "the wall displays the annotations; it does not touch them"
        );
        expedition.floor7_reset_chamber(2);
        let work = &expedition.floor7.chambers[2].work;
        assert_eq!(work.edges, [false; 5]);
        assert!(!work.graded);
        assert!(!expedition.floor7_diagnosed(2));
    }
    /// Floor 7 Step 2 state: the Scoped Loom judges on the
    /// posted order and the judge's stamp; the Border Seals
    /// on the true seals, judged whole.
    #[test]
    fn floor7_first_chambers_judged() {
        let mut expedition = Expedition::new();
        // A true order, unstamped: not proven.
        {
            let work = &mut expedition.floor7.chambers[0].work;
            work.watched = true;
            work.join_order = [4, 2, 5, 6, 3, 1];
        }
        assert!(!expedition.floor7_diagnosed(0));
        assert!(expedition.floor7_file_proof(0).is_err());
        expedition.floor7.chambers[0].work.scoped = true;
        assert!(expedition.floor7_diagnosed(0));
        assert!(expedition.floor7_file_proof(0).is_ok());
        assert!(expedition.floor7_repair_chamber(0).is_ok());
        // The seals: five true of six is not a set.
        {
            let work = &mut expedition.floor7.chambers[1].work;
            work.watched = true;
            work.seals = [1, 2, 1, 2, 1, 1];
            work.judged = true;
        }
        assert!(
            !expedition.floor7_diagnosed(1),
            "the phantom under SEND fails"
        );
        expedition.floor7.chambers[1].work.seals = [1, 2, 1, 2, 3, 1];
        assert!(expedition.floor7_diagnosed(1));
        assert!(expedition.floor7_file_proof(1).is_ok());
        assert!(expedition.floor7_repair_chamber(1).is_ok());
    }

    /// Adversarial: a stranded early thread under a judge's
    /// stamp still proves nothing — the judge in state
    /// recomputes the order — and a reset clears both
    /// chambers' work.
    #[test]
    fn floor7_first_chambers_adversarial() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor7.chambers[0].work;
            work.watched = true;
            work.join_order = [1, 6, 2, 3, 4, 5];
            work.scoped = true;
        }
        assert!(
            !expedition.floor7_diagnosed(0),
            "Bryn stranded is not scoped"
        );
        assert!(expedition.floor7_repair_chamber(0).is_err());
        expedition.floor7_reset_chamber(0);
        let work = &expedition.floor7.chambers[0].work;
        assert_eq!(work.join_order, [0; 6]);
        assert!(!work.scoped);
        {
            let work = &mut expedition.floor7.chambers[1].work;
            work.watched = true;
            work.seals = [1, 2, 1, 2, 3, 1];
            work.judged = true;
        }
        assert!(expedition.floor7_diagnosed(1));
        expedition.floor7_reset_chamber(1);
        assert_eq!(expedition.floor7.chambers[1].work.seals, [0; 6]);
        assert!(!expedition.floor7_diagnosed(1));
    }
    #[test]
    fn version_seven_loads_fresh_hour_and_preserves_prior_records() {
        let mut e = Expedition::new();
        e.floor6.chambers[2].work.spin_annotations = [1, 2, 3, 1];
        let mut value: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        value["version"] = serde_json::json!(7);
        value.as_object_mut().unwrap().remove("floor8");
        let loaded = Expedition::load_json(&value.to_string()).unwrap();
        assert_eq!(loaded.floor8, Floor8Progress::new());
        assert_eq!(loaded.floor6, e.floor6);
        assert!(loaded.save_json().unwrap().contains("\"version\":12"));
    }

    fn hour_test_walk_gate(e: &mut Expedition) {
        for i in 0..4 {
            e.floor8.foe.selected = i;
            for event in crate::puzzles::hour::presentation(usize::from(i)) {
                e.floor8_foe_predict(crate::puzzles::hour_event_kind(&event))
                    .unwrap();
            }
        }
        e.floor8.foe.unsequenced = Some(crate::content::HOUR_UNSEQUENCED);
        e.floor8.foe.policy_seen = crate::puzzles::hour::policy_holds();
        e.floor8_refresh_gate();
    }

    #[test]
    fn hour_ledger_repairs_and_loads_with_real_timer_cleanup() {
        let mut e = Expedition::new();
        for (i, (_, state)) in crate::puzzles::hour::ledger().iter().enumerate() {
            for _ in 0..*state {
                e.floor8_ledger_cycle(i).unwrap();
            }
        }
        assert!(e.floor8_diagnosed(4));
        e.floor8_file_proof(4).unwrap();
        e.floor8_repair_chamber(4).unwrap();
        assert!(
            Expedition::load_json(&e.save_json().unwrap())
                .unwrap()
                .floor8_diagnosed(4)
        );
    }
    #[test]
    fn hour_ledger_invalid_index_wrong_lines_and_forgery_fail() {
        let mut e = Expedition::new();
        assert!(e.floor8_ledger_cycle(6).is_err());
        for i in 0..6 {
            e.floor8_ledger_cycle(i).unwrap();
        }
        assert!(e.floor8_file_proof(4).is_err());
        e.floor8.chambers[4].state = ChamberState::Repaired;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
    #[test]
    fn hour_foe_sequenced_pressure_gate_and_proven_strike_load() {
        let mut e = Expedition::new();
        for i in 0..3 {
            e.floor8_foe_exhibit(i).unwrap();
        }
        for _ in 0..5 {
            e.floor8_foe_exhibit(2).unwrap();
        }
        assert_eq!(e.floor8.foe.pressure, 3);
        assert!(e.floor8.foe.exhibits.iter().all(|v| *v));
        e.floor8_foe_prove().unwrap();
        hour_test_walk_gate(&mut e);
        assert!(e.floor8.foe.gate_passed);
        e.floor8.foe.card_lines = [1; 3];
        e.floor8.foe.signal_seal = 1;
        e.floor8.foe.signal_generation = crate::puzzles::hour::living_signal().1 as u8;
        e.floor8_foe_arm_strike().unwrap();
        e.floor8_foe_confirm_strike("2026-11-10").unwrap();
        assert_eq!(e.floor8.foe.state, FoeState::Fallen);
        assert!(e.codex.iter().any(|s| s == crate::content::PINSTONE_TEXT));
        assert!(e.pack.iter().any(|s| s == "The Pinwright's Executor"));
        assert_eq!(e, Expedition::load_json(&e.save_json().unwrap()).unwrap());
        assert!(e.floor8_foe_confirm_strike("2026-11-10").is_err());
    }
    #[test]
    fn hour_foe_refuses_skipped_exhibits_wrong_predictions_and_premature_strikes() {
        let mut e = Expedition::new();
        let before = e.floor8.foe.clone();
        assert!(e.floor8_foe_exhibit(2).unwrap_err().0.contains("wake log"));
        assert_eq!(e.floor8.foe, before);
        assert!(e.floor8_foe_exhibit(3).is_err());
        assert!(e.floor8_foe_prove().is_err());
        assert!(e.floor8_foe_arm_strike().is_err());
        assert!(e.floor8_foe_confirm_strike("today").is_err());
        assert!(e.floor8_foe_predict(9).is_err());
        assert!(e.floor8.foe.predictions[0].is_empty());
        e.floor8.foe.gate_passed = true;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        e.floor8.foe.gate_passed = false;
        e.floor8.foe.predictions[0].push(9);
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
    #[test]
    fn hour_foe_typed_rewrite_requires_both_identity_and_generation() {
        let mut e = Expedition::new();
        e.floor8.foe.card_lines = [1; 3];
        e.floor8.foe.signal_generation = crate::puzzles::hour::living_signal().1 as u8;
        assert!(!e.floor8_foe_rewrite());
        e.floor8.foe.signal_seal = 1;
        assert!(e.floor8_foe_rewrite());
        e.floor8.foe.signal_generation -= 1;
        assert!(!e.floor8_foe_rewrite());
    }
    #[test]
    fn hour_foe_forged_exposure_strike_and_secondary_are_rejected() {
        let mut e = Expedition::new();
        e.floor8.foe.state = FoeState::Exposed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        e.floor8.foe.state = FoeState::Standing;
        e.floor8.foe.strike = StrikePhase::Armed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        e.floor8.foe.strike = StrikePhase::Idle;
        hour_test_walk_gate(&mut e);
        e.floor8.foe.unsequenced = Some(0);
        e.floor8_refresh_gate();
        assert!(!e.floor8.foe.gate_passed);
    }

    #[test]
    fn hour_waker_trial_computes_sleep_not_spin_and_loads() {
        let mut e = Expedition::new();
        for part in 1..=4 {
            e.floor8_add_part(part).unwrap();
        }
        e.floor8_sleep_trial().unwrap();
        assert!(e.floor8_diagnosed(2));
        let (sleeps, wakes, polls, spin) = crate::puzzles::hour_sleep_evidence();
        assert_eq!((sleeps, wakes, polls), (2, 2, 3));
        assert!(spin > 100);
        e.floor8_file_proof(2).unwrap();
        e.floor8_repair_chamber(2).unwrap();
        assert!(
            Expedition::load_json(&e.save_json().unwrap())
                .unwrap()
                .floor8_diagnosed(2)
        );
    }

    #[test]
    fn hour_waker_refuses_wrong_part_early_trial_and_forged_trial() {
        let mut e = Expedition::new();
        assert!(e.floor8_add_part(4).is_err());
        assert!(e.floor8_sleep_trial().is_err());
        assert_eq!(e.floor8.chambers[2].work.parts, [0; 4]);
        e.floor8.chambers[2].work.trial_walked = true;
        e.floor8.chambers[2].state = ChamberState::Diagnosed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }

    #[test]
    fn hour_four_errands_produce_twelve_real_heart_events() {
        let mut e = Expedition::new();
        let trace = crate::puzzles::hour_attendant_trace();
        assert_eq!(trace.len(), 12);
        for (i, event) in trace.iter().enumerate() {
            for _ in 0..crate::puzzles::hour_event_kind(event) {
                e.floor8_predict(i).unwrap();
            }
        }
        e.floor8_judge_roster().unwrap();
        assert!(e.floor8_diagnosed(3));
        e.floor8_file_proof(3).unwrap();
        e.floor8_repair_chamber(3).unwrap();
        assert!(
            Expedition::load_json(&e.save_json().unwrap())
                .unwrap()
                .floor8_diagnosed(3)
        );
    }

    #[test]
    fn hour_roster_refuses_wrong_predictions_and_invalidates_edited_proof() {
        let mut e = Expedition::new();
        assert!(e.floor8_judge_roster().is_err());
        assert!(e.floor8_predict(12).is_err());
        for (i, event) in crate::puzzles::hour_attendant_trace().iter().enumerate() {
            for _ in 0..crate::puzzles::hour_event_kind(event) {
                e.floor8_predict(i).unwrap();
            }
        }
        assert!(!e.floor8_diagnosed(3));
        e.floor8_judge_roster().unwrap();
        e.floor8_file_proof(3).unwrap();
        e.floor8_repair_chamber(3).unwrap();
        e.floor8_predict(0).unwrap();
        assert!(!e.floor8_diagnosed(3));
        assert_eq!(e.floor8.chambers[3].state, ChamberState::Unworked);
        assert!(!e.floor8.chambers[3].facet);
    }

    #[test]
    fn hour_countdown_completes_and_roundtrips() {
        let mut e = Expedition::new();
        for report in crate::puzzles::hour_bell_reports() {
            e.floor8_poll(report).unwrap();
        }
        e.floor8_ring().unwrap();
        assert!(e.floor8_diagnosed(0));
        e.floor8_file_proof(0).unwrap();
        e.floor8_repair_chamber(0).unwrap();
        assert!(
            Expedition::load_json(&e.save_json().unwrap())
                .unwrap()
                .floor8_diagnosed(0)
        );
    }

    #[test]
    fn hour_wrong_poll_and_early_duplicate_ring_leave_work_unchanged() {
        let mut e = Expedition::new();
        let before = e.floor8.chambers[0].work.clone();
        assert!(e.floor8_poll(2).is_err());
        assert!(e.floor8_ring().is_err());
        assert_eq!(before, e.floor8.chambers[0].work);
        for report in crate::puzzles::hour_bell_reports() {
            e.floor8_poll(report).unwrap();
        }
        e.floor8_ring().unwrap();
        assert!(e.floor8_ring().is_err());
        assert!(e.floor8_poll(2).is_err());
    }

    #[test]
    fn hour_tapestry_requires_tear_pin_handle_sequence() {
        let mut e = Expedition::new();
        e.floor8_tapestry(false).unwrap();
        e.floor8_tapestry(true).unwrap();
        e.floor8_tapestry(false).unwrap();
        assert!(e.floor8_diagnosed(1));
        e.floor8_file_proof(1).unwrap();
        e.floor8_repair_chamber(1).unwrap();
        assert!(
            Expedition::load_json(&e.save_json().unwrap())
                .unwrap()
                .floor8_diagnosed(1)
        );
    }

    #[test]
    fn hour_tapestry_refuses_pin_first_and_unpinned_second_move() {
        let mut e = Expedition::new();
        assert!(e.floor8_tapestry(true).is_err());
        assert!(!e.floor8_diagnosed(1));
        e.floor8_tapestry(false).unwrap();
        assert!(e.floor8_tapestry(false).is_err());
        e.floor8.chambers[1].work.moved = true;
        assert!(!e.floor8_diagnosed(1));
    }

    #[test]
    fn hour_refuses_forged_proof_and_wrong_chamber_count() {
        let mut e = Expedition::new();
        e.floor8.chambers[0].state = ChamberState::Diagnosed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        e.floor8 = Floor8Progress::new();
        e.floor8.chambers.pop();
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }

    #[test]
    fn hour_entry_uses_both_prerequisites_and_never_floor_seven() {
        let mut e = Expedition::new();
        assert!(!e.floor8_reachable());
        e.floor2.foe.state = FoeState::Fallen;
        assert!(!e.floor8_reachable());
        for chamber in &mut e.floor6.chambers {
            chamber.state = ChamberState::Repaired;
        }
        e.floor6.foe.state = FoeState::Fallen;
        assert!(e.floor8_reachable());
        assert!(!e.floor7_complete());
        e.floor2.foe.state = FoeState::Standing;
        assert!(!e.floor8_reachable());
    }

    /// Validation: a version-6 save (no floor7 field at all)
    /// loads with a fresh Floor 7, and re-saves as version 7.
    /// Floor 6's records — the spin annotations included —
    /// carry forward unjudged (DS-7).
    #[test]
    fn version_six_saves_load_with_default_floor7() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor7");
        value["version"] = serde_json::json!(6);
        let loaded = Expedition::load_json(&value.to_string()).expect("v6 loads");
        assert_eq!(loaded.floor7, Floor7Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: Floor 7 opens when the Veilworks stands
    /// complete — and the Lockheart, recommended though it
    /// is, is never a gate: Floor 6 stands fresh here.
    #[test]
    fn floor7_reachable_follows_floor5_complete() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor7_reachable());
        for chamber in expedition.floor5.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        assert!(
            !expedition.floor7_reachable(),
            "the chambers alone do not complete the Veilworks"
        );
        expedition.floor5.foe.state = FoeState::Fallen;
        assert!(expedition.floor5_complete());
        assert!(expedition.floor7_reachable());
        assert_eq!(
            expedition.floor6,
            Floor6Progress::new(),
            "the door does not wait on the Lockheart"
        );
        assert!(!expedition.floor7_complete());
    }

    /// Floor 6 Step 2 state: the Cell Heart judges on the
    /// walked day and the struck bell; the Brazier on five
    /// calls and a single kindling.
    #[test]
    fn floor6_first_chambers_judged() {
        let mut expedition = Expedition::new();
        // The day walked without the bell: not proven.
        {
            let work = &mut expedition.floor6.chambers[0].work;
            work.watched = true;
            work.day_walked = [true; 6];
        }
        assert!(!expedition.floor6_diagnosed(0));
        assert!(expedition.floor6_file_proof(0).is_err());
        // The bell struck: proven, filed, repaired.
        expedition.floor6.chambers[0].work.bell_struck = true;
        assert!(expedition.floor6_diagnosed(0));
        assert!(expedition.floor6_file_proof(0).is_ok());
        assert!(expedition.floor6_repair_chamber(0).is_ok());
        assert_eq!(expedition.floor6.chambers[0].state, ChamberState::Repaired);
        // The brazier: four calls are not five.
        {
            let work = &mut expedition.floor6.chambers[1].work;
            work.watched = true;
            work.calls = [true, true, true, true, false];
        }
        assert!(!expedition.floor6_diagnosed(1));
        expedition.floor6.chambers[1].work.calls = [true; 5];
        assert!(expedition.floor6_diagnosed(1));
        assert!(expedition.floor6_file_proof(1).is_ok());
        assert!(expedition.floor6_repair_chamber(1).is_ok());
    }

    /// Adversarial: the unwatched day proves nothing, and a
    /// reset clears the walked day and the calls alike.
    #[test]
    fn floor6_first_chambers_adversarial() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor6.chambers[0].work;
            work.day_walked = [true; 6];
            work.bell_struck = true;
        }
        assert!(!expedition.floor6_diagnosed(0), "the watch is required");
        assert!(expedition.floor6_repair_chamber(0).is_err());
        expedition.floor6_reset_chamber(0);
        let work = &expedition.floor6.chambers[0].work;
        assert_eq!(work.day_walked, [false; 6]);
        assert!(!work.bell_struck);
        {
            let work = &mut expedition.floor6.chambers[1].work;
            work.watched = true;
            work.calls = [true; 5];
        }
        assert!(expedition.floor6_diagnosed(1));
        expedition.floor6_reset_chamber(1);
        assert_eq!(expedition.floor6.chambers[1].work.calls, [false; 5]);
        assert!(!expedition.floor6_diagnosed(1));
    }
    /// Validation: a version-5 save (no floor6 field at all)
    /// loads with a fresh Floor 6, and re-saves as version 6.
    #[test]
    fn version_five_saves_load_with_default_floor6() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value.as_object_mut().expect("object").remove("floor6");
        value["version"] = serde_json::json!(5);
        let loaded = Expedition::load_json(&value.to_string()).expect("v5 loads");
        assert_eq!(loaded.floor6, Floor6Progress::new());
        let resaved = loaded.save_json().expect("re-save");
        assert!(resaved.contains("\"version\":12"));
    }

    /// Validation: Floor 6 opens when the Veilworks stands
    /// charted through its third chamber only — the first
    /// three chambers repaired, whatever the rest of the
    /// floor's state.
    #[test]
    fn floor6_reachable_follows_floor5_third_chamber() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor6_reachable());
        expedition.floor5.chambers[0].state = ChamberState::Repaired;
        expedition.floor5.chambers[1].state = ChamberState::Repaired;
        assert!(
            !expedition.floor6_reachable(),
            "two of three is not through"
        );
        expedition.floor5.chambers[3].state = ChamberState::Repaired;
        assert!(
            !expedition.floor6_reachable(),
            "the fourth chamber is not the third"
        );
        expedition.floor5.chambers[2].state = ChamberState::Repaired;
        assert!(expedition.floor6_reachable());
        assert!(
            expedition.floor5.foe.state == FoeState::Standing,
            "the door does not wait on the Thing"
        );
        assert!(!expedition.floor6_complete());
    }
    /// Floor 5 Step 2 state: the walk judges on stones
    /// resolved under their cards, and the tenancies on
    /// stamped calls with every miss annotated by its rule.
    #[test]
    fn floor5_walk_and_tenancies_judged() {
        let mut expedition = Expedition::new();
        // Chamber 1: a completed walk, unwatched, does not prove.
        {
            let work = &mut expedition.floor5.chambers[0].work;
            work.walked = 6;
            work.refused = true;
        }
        assert!(!expedition.floor5_diagnosed(0));
        expedition.floor5.chambers[0].work.watched = true;
        assert!(expedition.floor5_diagnosed(0));
        expedition.floor5.chambers[0].work.refused = false;
        assert!(!expedition.floor5_diagnosed(0), "the refusal is the step");
        expedition.floor5.chambers[0].work.refused = true;
        expedition.floor5_file_proof(0).expect("walk proof");
        expedition.floor5_repair_chamber(0).expect("walk repair");
        // Chamber 2: seven true calls, the miss annotated.
        {
            let work = &mut expedition.floor5.chambers[1].work;
            work.watched = true;
            for (index, (_, sound, _)) in crate::content::TENANCIES.iter().enumerate() {
                work.predictions[index] = if *sound { 1 } else { 2 };
            }
            work.predictions[1] = 1; // the repainting writer, called sound
            work.judged = true;
        }
        assert!(!expedition.floor5_diagnosed(1), "the miss is unannotated");
        expedition.floor5.chambers[1].work.annotations[1] = Some(2);
        assert!(expedition.floor5_diagnosed(1));
        expedition.floor5.chambers[1].work.annotations[1] = Some(0);
        assert!(
            !expedition.floor5_diagnosed(1),
            "the wrong rule does not annotate a miss"
        );
    }

    /// Floor 5's UB Hunt, judged at the state level: the
    /// full assignment repairs Chamber 5; any omission
    /// leaves it diagnosed-false.
    #[test]
    fn floor5_hunt_judged() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor5_diagnosed(4));
        let work = &mut expedition.floor5.chambers[4].work;
        work.lensed = [true; 6];
        work.verdicts = [1, 2, 2, 1, 2, 1];
        work.cards = [0, 2, 0, 0, 1, 0];
        assert!(expedition.floor5_diagnosed(4));
        expedition.floor5.chambers[4].work.cards[2] = 1;
        assert!(!expedition.floor5_diagnosed(4));
    }

    /// The Thing's arc at the state level: exhibits refuse
    /// out of order naming the missing sight; the walk waits
    /// on the diagnosis; the strike waits on proof, gate,
    /// and card in turn; the fall records stone and loot.
    #[test]
    fn floor5_foe_arc() {
        let mut expedition = Expedition::new();
        assert!(expedition.floor5_foe_arm_strike().is_err());
        let refusal = expedition.floor5_foe_exhibit(1).unwrap_err();
        assert!(refusal.0.contains("a live shared loan"), "{}", refusal.0);
        assert!(expedition.floor5_foe_walk_case(0).is_err());
        expedition.floor5_foe_exhibit(0).expect("loan");
        assert_eq!(expedition.floor5.foe.state, FoeState::Exposed);
        expedition.floor5_foe_exhibit(1).expect("growth");
        expedition.floor5_foe_exhibit(2).expect("verdict");
        assert!(expedition.floor5_foe_proof_complete());
        assert!(expedition.floor5_foe_arm_strike().is_err());
        for case in 0..5 {
            expedition.floor5_foe_walk_case(case).expect("case");
        }
        assert!(expedition.floor5.foe.gate_passed);
        assert!(expedition.floor5_foe_arm_strike().is_err());
        expedition.floor5.foe.card = crate::content::FOE5_CARD_KEY;
        assert!(expedition.floor5_foe_repair_ok());
        expedition.floor5_foe_arm_strike().expect("arm");
        expedition
            .floor5_foe_confirm_strike("2026-11-10")
            .expect("confirm");
        assert_eq!(expedition.floor5.foe.state, FoeState::Fallen);
        assert!(
            expedition
                .codex
                .iter()
                .any(|stone| stone == crate::content::ICE_STONE)
        );
        assert!(
            expedition
                .pack
                .iter()
                .any(|loot| loot == crate::content::VEILWALKERS_BUFFER)
        );
        assert!(expedition.floor5_foe_confirm_strike("2026-11-10").is_err());
    }
    /// Floor 5 Step 3 state: the cards judge on all twelve
    /// lines checkable, and the beam on a sound seam with the
    /// referee's walk complete — reach refused, halves
    /// worked, halves dropped in the card's order.
    #[test]
    fn floor5_cards_and_beam_judged() {
        let mut expedition = Expedition::new();
        // Chamber 3: the key set, unwatched, does not prove.
        {
            let work = &mut expedition.floor5.chambers[2].work;
            for (tool, (_, _, key)) in crate::content::CARD_TOOLS.iter().enumerate() {
                work.card_lines[tool] = *key;
            }
        }
        assert!(!expedition.floor5_diagnosed(2));
        expedition.floor5.chambers[2].work.watched = true;
        assert!(expedition.floor5_diagnosed(2));
        expedition.floor5.chambers[2].work.card_lines[1][1] = 0;
        assert!(
            !expedition.floor5_diagnosed(2),
            "one vapour line left standing unmakes the rack"
        );
        expedition.floor5.chambers[2].work.card_lines[1][1] = 2;
        assert!(expedition.floor5_diagnosed(2));
        expedition.floor5_file_proof(2).expect("cards proof");
        expedition.floor5_repair_chamber(2).expect("cards repair");
        // Chamber 4: a sound seam alone is not the walk.
        {
            let work = &mut expedition.floor5.chambers[3].work;
            work.watched = true;
            work.split = 3;
            work.seamed = true;
        }
        assert!(!expedition.floor5_diagnosed(3));
        {
            let work = &mut expedition.floor5.chambers[3].work;
            work.access_refused = true;
            work.worked = [true, true];
            work.dropped = [true, false];
        }
        assert!(
            !expedition.floor5_diagnosed(3),
            "the right half still stands on its trestle"
        );
        expedition.floor5.chambers[3].work.dropped = [true, true];
        assert!(expedition.floor5_diagnosed(3));
        // An end seam unmakes it even with the walk walked:
        // the seam's soundness is part of the proof.
        expedition.floor5.chambers[3].work.split = 0;
        assert!(
            !expedition.floor5_diagnosed(3),
            "no seam stands at the beam's very end"
        );
    }
    /// Floor 4 Step 3 state: the crests judge on measured
    /// sizes, and the treaty wall judges the seating, the
    /// line, and the amended promise together.
    #[test]
    fn floor4_crests_and_treaty_judged() {
        let mut expedition = Expedition::new();
        // Chamber 3: proven losers do not diagnose.
        {
            let work = &mut expedition.floor4.chambers[2].work;
            work.watched = true;
            work.crest_choices = [Some(1), Some(1), Some(2)];
            work.crest_proven = [true; 3];
        }
        assert!(!expedition.floor4_diagnosed(2));
        expedition.floor4.chambers[2].work.crest_choices[0] = Some(2);
        assert!(expedition.floor4_diagnosed(2));
        // An unproven crest unmakes it.
        expedition.floor4.chambers[2].work.crest_proven[1] = false;
        assert!(!expedition.floor4_diagnosed(2));
        expedition.floor4.chambers[2].work.crest_proven[1] = true;
        expedition.floor4_file_proof(2).expect("crest proof");
        expedition.floor4_repair_chamber(2).expect("crest repair");
        // Chamber 4: the promise starts at the book's figure.
        assert_eq!(expedition.floor4.chambers[3].work.final_promise, 10);
        {
            let work = &mut expedition.floor4.chambers[3].work;
            work.watched = true;
            work.treaty_order = vec![0, 1, 2, 4];
            work.treaty_proven = true;
            work.final_promise = 16;
        }
        assert!(
            !expedition.floor4_diagnosed(3),
            "the free twin cannot hold the treaty's last seat"
        );
        expedition.floor4.chambers[3].work.treaty_order = vec![0, 1, 2, 3];
        expedition.floor4.chambers[3].work.final_promise = 10;
        assert!(
            !expedition.floor4_diagnosed(3),
            "the book's naive promise left standing refuses"
        );
        expedition.floor4.chambers[3].work.final_promise = 16;
        assert!(expedition.floor4_diagnosed(3));
        expedition.floor4.chambers[3].work.treaty_proven = false;
        assert!(!expedition.floor4_diagnosed(3));
        expedition.floor4.chambers[3].work.treaty_proven = true;
        expedition.floor4_file_proof(3).expect("treaty proof");
        expedition.floor4_repair_chamber(3).expect("treaty repair");
        assert_eq!(expedition.floor4_chambers_repaired(), 2);
    }

    /// Floor 4 Step 4 state: the hollow stones judge tags
    /// against fillings and the blank against wholeness; the
    /// Foundation's whole arc — re-survey, exhibition, the
    /// two re-cuts, the gate, the strike — holds together,
    /// and each refusal fires where the design puts it.
    #[test]
    fn floor4_hollow_stones_and_foundation_judged() {
        let mut expedition = Expedition::new();
        // Chamber 5: a filling without its tag is not a proof.
        {
            let work = &mut expedition.floor4.chambers[4].work;
            work.watched = true;
            work.fillings = [1, 2];
            work.tags = [1, 0];
            work.blank_cells = [true; 4];
            work.blank_used = true;
        }
        assert!(!expedition.floor4_diagnosed(4), "an untagged ratio refuses");
        expedition.floor4.chambers[4].work.tags = [2, 2];
        assert!(!expedition.floor4_diagnosed(4), "a wrong tag refuses");
        expedition.floor4.chambers[4].work.tags = [1, 2];
        assert!(expedition.floor4_diagnosed(4));
        expedition.floor4.chambers[4].work.blank_used = false;
        assert!(!expedition.floor4_diagnosed(4), "an unused blank refuses");
        expedition.floor4.chambers[4].work.blank_used = true;
        expedition.floor4_file_proof(4).expect("hollow proof");
        expedition.floor4_repair_chamber(4).expect("hollow repair");
        // The FOE refuses its strike before any work, and a
        // measurement before the book is taken.
        assert!(expedition.floor4_foe_arm_strike().is_err());
        assert!(
            expedition.floor4_foe_measure(0).is_err(),
            "the book still hangs in its frame"
        );
        expedition.floor4_foe_take_book();
        assert_eq!(expedition.floor4.foe.state, FoeState::Exposed);
        // An honest entry cannot be exhibited; an unmeasured
        // one cannot either.
        expedition.floor4_foe_measure(0).expect("measure keystone");
        assert!(expedition.floor4_foe_exhibit(0).is_err());
        assert!(expedition.floor4_foe_exhibit(1).is_err());
        for entry in 1..5 {
            expedition.floor4_foe_measure(entry).expect("measure entry");
        }
        assert!(!expedition.floor4_foe_proof_complete());
        for entry in [1, 3, 4] {
            expedition
                .floor4_foe_exhibit(entry)
                .expect("exhibit false entry");
        }
        assert!(expedition.floor4_foe_proof_complete());
        // The gate still sleeps: the re-cut is not laid.
        assert!(expedition.floor4_foe_arm_strike().is_err());
        // The foreign set refuses the shadow-cut stone by its
        // stencil, then stands to its spec.
        expedition.floor4.foe.foreign_order = vec![0, 1, 4, 3];
        assert!(expedition.floor4_foe_prove_foreign().is_err());
        expedition.floor4.foe.foreign_order = vec![0, 2, 1, 3];
        assert!(
            expedition.floor4_foe_prove_foreign().is_err(),
            "the spec's order is part of the spec"
        );
        expedition.floor4.foe.foreign_order = vec![0, 1, 2, 3];
        expedition
            .floor4_foe_prove_foreign()
            .expect("the foreign set stands to its spec");
        assert!(!expedition.floor4.foe.gate_passed);
        // The free set refuses the tray order, then meets its
        // budget in the falling-alignment seating.
        expedition.floor4.foe.free_order = vec![0, 1, 2, 3];
        assert!(expedition.floor4_foe_prove_free().is_err());
        expedition.floor4.foe.free_order = vec![1, 2, 3, 0];
        expedition
            .floor4_foe_prove_free()
            .expect("the free set at its budget");
        assert!(expedition.floor4.foe.gate_passed);
        // The strike lands, the awards change hands, and a
        // second strike is refused.
        expedition.floor4_foe_arm_strike().expect("arm");
        expedition
            .floor4_foe_confirm_strike("2026-11-10")
            .expect("strike lands");
        assert_eq!(expedition.floor4.foe.state, FoeState::Fallen);
        assert!(
            expedition
                .codex
                .iter()
                .any(|stone| stone == crate::content::BRASS_EYE_STONE)
        );
        assert!(
            expedition
                .pack
                .iter()
                .any(|loot| loot == crate::content::PLUMB_LINE)
        );
        assert!(expedition.floor4_foe_confirm_strike("2026-11-10").is_err());
        // Save-compat: a save written before the Foundation's
        // re-survey fields existed loads with them defaulted.
        // (Run on a fresh expedition, so no repaired chamber's
        // stripped work can trip the invariant check.)
        let fresh = Expedition::new();
        let mut value: serde_json::Value =
            serde_json::from_str(&fresh.save_json().expect("save")).expect("save parses");
        let foe = value
            .pointer_mut("/floor4/foe")
            .and_then(serde_json::Value::as_object_mut)
            .expect("the foe record");
        for key in [
            "book_taken",
            "measured",
            "exhibited",
            "foreign_order",
            "foreign_proven",
            "free_order",
            "free_proven",
        ] {
            foe.remove(key);
        }
        let work = value
            .pointer_mut("/floor4/chambers/4/work")
            .and_then(serde_json::Value::as_object_mut)
            .expect("the chamber work record");
        for key in [
            "fillings",
            "tags",
            "blank_cells",
            "blank_used",
            "referee_catches",
        ] {
            work.remove(key);
        }
        let text = serde_json::to_string(&value).expect("re-serialize");
        let loaded = Expedition::load_json(&text).expect("the stripped save loads");
        assert!(!loaded.floor4.foe.book_taken);
        assert!(loaded.floor4.foe.measured.iter().all(|done| !done));
        assert_eq!(loaded.floor4.chambers[4].work.referee_catches, 0);
    }

    /// Floor 4 Chambers 1–2: the bench judge (true slates,
    /// honest surprises annotated truly, a wrong annotation
    /// refused) and the wall judge (the bench order refused,
    /// the least span accepted), on the record.
    #[test]
    fn floor4_bench_and_wall_judged() {
        let mut expedition = Expedition::new();
        // Chamber 1: true slates everywhere, except two
        // honest surprises — the naive sum and the paid tag.
        {
            let work = &mut expedition.floor4.chambers[0].work;
            work.watched = true;
            for stone in 0..crate::content::BENCH_STONES.len() {
                let (size, align) = crate::content::bench_stone_facts(stone);
                work.pred_size[stone] = Some(size);
                work.pred_align[stone] = Some(align);
                work.measured[stone] = true;
            }
            work.pred_size[1] = Some(5);
            work.pred_size[4] = Some(16);
        }
        assert!(!expedition.floor4_diagnosed(0), "surprises unannotated");
        expedition.floor4.chambers[0].work.annotate[1] = Some(crate::content::BENCH_TRUE_CAUSE[1]);
        assert!(!expedition.floor4_diagnosed(0), "one surprise still bare");
        expedition.floor4.chambers[0].work.annotate[4] = Some(crate::content::BENCH_TRUE_CAUSE[4]);
        assert!(expedition.floor4_diagnosed(0));
        // A wrong annotation unmakes it.
        expedition.floor4.chambers[0].work.annotate[4] = Some(0);
        assert!(
            !expedition.floor4_diagnosed(0),
            "the wrong cause is no annotation"
        );
        expedition.floor4.chambers[0].work.annotate[4] = Some(crate::content::BENCH_TRUE_CAUSE[4]);
        expedition.floor4_file_proof(0).expect("proof c1");
        expedition.floor4_repair_chamber(0).expect("repair c1");
        // Chamber 2: the bench order is not the smallest wall.
        {
            let work = &mut expedition.floor4.chambers[1].work;
            work.watched = true;
            work.wall_order = vec![0, 1, 2, 3, 4];
        }
        assert!(
            !expedition.floor4_diagnosed(1),
            "bench order carries its voids"
        );
        expedition.floor4.chambers[1].work.wall_order = vec![1, 2, 4, 3, 0];
        assert!(expedition.floor4_diagnosed(1), "the least span, found");
        expedition.floor4_file_proof(1).expect("proof c2");
        expedition.floor4_repair_chamber(1).expect("repair c2");
        assert_eq!(expedition.floor4_chambers_repaired(), 2);
        // The reset stone restores the bench.
        expedition.floor4_reset_chamber(0);
        assert_eq!(expedition.floor4.chambers[0].state, ChamberState::Unworked);
        assert!(!expedition.floor4.chambers[0].work.measured[0]);
    }

    /// Floor 4 opens only when the Stratum I stairs stand
    /// fully lit (§5.6): FOE 1 fallen, FOE 2 or FOE 3 fallen,
    /// and every Stratum I lantern keeper-lit.
    #[test]
    fn floor4_reachable_needs_the_whole_stairs() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor4_reachable());
        expedition.foe.state = FoeState::Fallen;
        assert!(
            !expedition.floor4_reachable(),
            "FOE 1 alone is not the stairs"
        );
        expedition.floor2.foe.state = FoeState::Fallen;
        assert!(!expedition.floor4_reachable(), "the lanterns still wait");
        // Lanterns: Floor 1 by its gate, Floor 2 by its
        // chambers, Floor 3 by its gate.
        expedition.foe.gate_passed = true;
        expedition.floor3.foe.gate_passed = true;
        for chamber in expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        assert!(expedition.floor4_reachable());
        assert!(!expedition.floor4_complete());
        assert_eq!(Expedition::new().floor4, Floor4Progress::new());
    }

    /// Validation: Floor 3 opens only when both valley FOEs
    /// have fallen (§5.2).
    #[test]
    fn floor3_reachable_needs_both_valley_foes() {
        let mut expedition = Expedition::new();
        assert!(!expedition.floor3_reachable());
        expedition.foe.state = FoeState::Fallen;
        assert!(!expedition.floor3_reachable(), "Floor 2 still stands");
        expedition.floor2.foe.state = FoeState::Fallen;
        assert!(expedition.floor3_reachable());
    }

    /// Validation: the stairs read Floor 3 — clause 2 lights on
    /// FOE 3 alone, and clause 3's third lantern can be lit by
    /// chambers without the fall (§5.6).
    #[test]
    fn stairs_clauses_read_floor3() {
        let mut expedition = Expedition::new();
        expedition.floor3.foe.state = FoeState::Fallen;
        let clauses = expedition.stairs_clauses();
        assert!(clauses[1].0, "clause 2 lit by FOE 3 alone");
        assert!(clauses[1].1.contains("Gatehouse Release"));
        assert!(!clauses[2].0);
        // Light every lantern: gates for 1 and 3, chambers for 2.
        expedition.foe.gate_passed = true;
        expedition.floor3.foe.gate_passed = true;
        for chamber in &mut expedition.floor2.chambers {
            chamber.state = ChamberState::Repaired;
        }
        let clauses = expedition.stairs_clauses();
        assert!(clauses[2].0, "all three lanterns lit: {}", clauses[2].1);
        assert!(clauses[2].1.contains("Floor 3's lantern is lit"));
    }

    /// Adversarial: a forged Floor 3 record of the wrong size is
    /// refused as corrupt.
    #[test]
    fn load_refuses_forged_floor3_lengths() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["floor3"]["chambers"]
            .as_array_mut()
            .expect("chambers array")
            .pop();
        match Expedition::load_json(&value.to_string()) {
            Err(SaveError::Corrupt { .. }) => {}
            other => panic!("expected corrupt refusal, got {other:?}"),
        }
    }

    /// Validation: Chamber 1's sort is judged pair by pair —
    /// the Broken bin files nothing, the proof files only when
    /// all four reports stand under their own pairs, and the
    /// repair follows the seal's order.
    #[test]
    fn floor3_chamber1_sort_is_judged() {
        let mut expedition = Expedition::new();
        expedition.floor3.chambers[0].work.watched = true;
        for (report, entry) in crate::content::FAILURE_REPORTS.iter().enumerate() {
            expedition.floor3.chambers[0].work.pair_choices[report] = Some(entry.pair);
        }
        assert!(expedition.floor3_diagnosed(0));
        // One report under the Broken pair unmakes the sort.
        expedition.floor3.chambers[0].work.pair_choices[2] = Some(4);
        assert!(!expedition.floor3_diagnosed(0));
        assert!(expedition.floor3_file_proof(0).is_err());
        expedition.floor3.chambers[0].work.pair_choices[2] =
            Some(crate::content::FAILURE_REPORTS[2].pair);
        expedition.floor3_file_proof(0).expect("proof files");
        assert_eq!(expedition.floor3.chambers[0].state, ChamberState::Diagnosed);
        expedition.floor3_repair_chamber(0).expect("repair lands");
        assert_eq!(expedition.floor3.chambers[0].state, ChamberState::Repaired);
        assert!(expedition.floor3.chambers[0].facet);
    }

    /// Adversarial: the sort unwatched files nothing, however
    /// true the pairs — the charter is a facet, not a garnish.
    #[test]
    fn floor3_chamber1_sort_needs_the_charter() {
        let mut expedition = Expedition::new();
        for (report, entry) in crate::content::FAILURE_REPORTS.iter().enumerate() {
            expedition.floor3.chambers[0].work.pair_choices[report] = Some(entry.pair);
        }
        assert!(!expedition.floor3_diagnosed(0));
        assert!(expedition.floor3_file_proof(0).is_err());
    }

    /// Validation: Chamber 2's belt files only at the one true
    /// setting, and the repair completes the pair of chambers.
    #[test]
    fn floor3_chamber2_belt_is_judged() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor3.chambers[1].work;
            work.watched = true;
            work.portion_choice = Some(2);
            work.dedup_choice = Some(0);
            work.halt_choice = Some(1);
        }
        assert!(!expedition.floor3_diagnosed(1), "run-joining is not enough");
        expedition.floor3.chambers[1].work.dedup_choice = Some(1);
        assert!(expedition.floor3_diagnosed(1));
        expedition.floor3_file_proof(1).expect("proof files");
        expedition.floor3_repair_chamber(1).expect("repair lands");
        assert_eq!(expedition.floor3_chambers_repaired(), 1);
    }

    /// Adversarial: a save claiming a Floor 3 proof its work
    /// does not hold is refused — the record is recomputed,
    /// never trusted.
    #[test]
    fn forged_floor3_proof_is_refused() {
        let mut expedition = Expedition::new();
        expedition.floor3.chambers[0].state = ChamberState::Repaired;
        let text = expedition.save_json().expect("save");
        assert!(Expedition::load_json(&text).is_err());
    }

    /// Validation: Chamber 3's audit is judged verdict by
    /// verdict — a standing shout without its invariant files
    /// nothing, and the proof completes only at the true sort.
    #[test]
    fn floor3_chamber3_audit_is_judged() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor3.chambers[2].work;
            work.watched = true;
            work.shout_choices = [Some(0), Some(1), Some(0), Some(1)];
            work.invariant_choices = [None, Some(0), None, None];
        }
        assert!(
            !expedition.floor3_diagnosed(2),
            "one shout lacks its invariant"
        );
        expedition.floor3.chambers[2].work.invariant_choices[3] = Some(1);
        assert!(expedition.floor3_diagnosed(2));
        expedition.floor3_file_proof(2).expect("proof files");
        expedition.floor3_repair_chamber(2).expect("repair lands");
        assert_eq!(expedition.floor3.chambers[2].state, ChamberState::Repaired);
    }

    /// Validation and adversarial: Chamber 4's rail enforces
    /// its order in iron — the press refuses an unbodied slip,
    /// the body-less slip cannot advance, the honest slips
    /// cannot be returned, and the true end state files.
    #[test]
    fn floor3_chamber4_rail_enforces_its_order() {
        let mut expedition = Expedition::new();
        expedition.floor3.chambers[3].work.watched = true;
        // The press will not fall on an unaddressed slip.
        assert!(expedition.floor3_slip_act(0, 1).is_err());
        // Nor on an addressed one.
        expedition.floor3_slip_act(0, 0).expect("address it");
        assert!(expedition.floor3_slip_act(0, 1).is_err());
        // Body it, then the seal falls.
        expedition.floor3_slip_act(0, 0).expect("body it");
        expedition.floor3_slip_act(0, 1).expect("seal it");
        // The winter tally arrives addressed.
        expedition.floor3_slip_act(1, 0).expect("body the tally");
        expedition.floor3_slip_act(1, 1).expect("seal the tally");
        // The stranger's slip cannot be bodied, and cannot be
        // sealed from the rail; it goes to the returns tray.
        assert!(expedition.floor3_slip_act(2, 0).is_err());
        assert!(expedition.floor3_slip_act(2, 1).is_err());
        expedition.floor3_slip_act(2, 2).expect("return it");
        // An honest slip cannot be returned.
        assert!(expedition.floor3_slip_act(0, 2).is_err());
        assert!(expedition.floor3_diagnosed(3));
        expedition.floor3_file_proof(3).expect("proof files");
        expedition.floor3_repair_chamber(3).expect("repair lands");
        assert_eq!(expedition.floor3_chambers_repaired(), 1);
    }

    /// Adversarial: a save claiming a Chamber 4 proof with the
    /// rail unrun is refused — the recompute covers it now.
    #[test]
    fn forged_floor3_rail_proof_is_refused() {
        let mut expedition = Expedition::new();
        expedition.floor3.chambers[3].state = ChamberState::Diagnosed;
        let text = expedition.save_json().expect("save");
        assert!(Expedition::load_json(&text).is_err());
    }

    /// Validation: Chamber 5's inspection is judged line by
    /// line — and its repair waits on the amendment rite even
    /// after the proof stands filed.
    #[test]
    fn floor3_chamber5_inspection_and_rite() {
        let mut expedition = Expedition::new();
        {
            let work = &mut expedition.floor3.chambers[4].work;
            work.watched = true;
            for (item, entry) in crate::content::INSPECTION_ITEMS.iter().enumerate() {
                work.checklist_choices[item] = Some(entry.verdict);
            }
            work.na_reason = Some(0);
            work.msrv_choice = Some(1);
        }
        assert!(
            !expedition.floor3_diagnosed(4),
            "the pin is not the oldest road"
        );
        expedition.floor3.chambers[4].work.msrv_choice = Some(0);
        assert!(expedition.floor3_diagnosed(4));
        expedition.floor3_file_proof(4).expect("proof files");
        // The seal refuses while the rite stands undone.
        assert!(expedition.floor3_repair_chamber(4).is_err());
        expedition.floor3_rite_act().expect("read");
        expedition.floor3_rite_act().expect("second");
        expedition.floor3_rite_act().expect("enter");
        assert!(
            expedition.floor3_rite_act().is_err(),
            "the rite does not repeat"
        );
        expedition.floor3_repair_chamber(4).expect("repair lands");
        assert_eq!(expedition.floor3_chambers_repaired(), 1);
    }

    /// Validation: the Release's whole arc at state level —
    /// slate judged and reconciled, stamp, rite, lanterns,
    /// gate, strike — and the awards land.
    #[test]
    fn floor3_foe_arc_completes() {
        let mut expedition = Expedition::new();
        expedition.floor3_foe_take_slate();
        assert_eq!(expedition.floor3.foe.state, FoeState::Exposed);
        expedition.floor3.foe.slate_choices = [Some(1), Some(1), Some(0)];
        expedition.floor3_foe_reconcile().expect("reconcile");
        expedition.floor3.foe.stamp_choice = Some(0);
        expedition.floor3_foe_rite_act().expect("read");
        expedition.floor3_foe_rite_act().expect("second");
        expedition.floor3_foe_rite_act().expect("enter");
        assert!(expedition.floor3_foe_proof_complete());
        // The strike sleeps until the gate passes.
        assert!(expedition.floor3_foe_arm_strike().is_err());
        expedition.floor3_foe_light_lantern(0, Some("formatted".to_string()));
        expedition.floor3_foe_light_lantern(1, None);
        expedition.floor3_foe_mark_tests_passed();
        expedition.floor3_foe_mark_gate_passed();
        assert_eq!(expedition.floor3.foe.lanterns, [true, true, true]);
        // A touch of the draft douses all three.
        expedition.floor3_foe_douse_lanterns();
        assert_eq!(expedition.floor3.foe.lanterns, [false, false, false]);
        assert!(!expedition.floor3.foe.gate_passed);
        expedition.floor3_foe_light_lantern(0, None);
        expedition.floor3_foe_light_lantern(1, None);
        expedition.floor3_foe_mark_tests_passed();
        expedition.floor3_foe_mark_gate_passed();
        expedition.floor3_foe_arm_strike().expect("arm");
        expedition
            .floor3_foe_confirm_strike("2026-11-10")
            .expect("strike lands");
        assert_eq!(expedition.floor3.foe.state, FoeState::Fallen);
        assert!(
            expedition
                .codex
                .iter()
                .any(|s| s == crate::content::LANTERN_STONE)
        );
        assert!(
            expedition
                .pack
                .iter()
                .any(|l| l == crate::content::GATEHOUSE_KEY)
        );
        assert!(!expedition.floor3_complete(), "the chambers still stand");
    }

    /// Adversarial: the slate refuses reconciliation while an
    /// entry is misjudged — the old paper is the tell.
    #[test]
    fn floor3_foe_slate_refuses_a_faithful_reading() {
        let mut expedition = Expedition::new();
        expedition.floor3_foe_take_slate();
        expedition.floor3.foe.slate_choices = [Some(0), Some(0), Some(0)];
        assert!(expedition.floor3_foe_reconcile().is_err());
        assert!(!expedition.floor3_foe_slate_done());
    }

    /// Adversarial: a forged Floor 2 record of the wrong size is
    /// refused as corrupt.
    #[test]
    fn load_refuses_forged_floor2_lengths() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["floor2"]["chambers"]
            .as_array_mut()
            .expect("chambers array")
            .pop();
        match Expedition::load_json(&value.to_string()) {
            Err(SaveError::Corrupt { .. }) => {}
            other => panic!("expected corrupt refusal, got {other:?}"),
        }
    }

    /// Floor 2 Chamber 1 solved as designed: watched, Forgehand
    /// struck (candidate 1), the variant's body named (performer 1).
    fn solve_f2c1(expedition: &mut Expedition) {
        let work = &mut expedition.floor2.chambers[0].work;
        work.watched = true;
        work.charter_choice = Some(1);
        work.run_choice = Some(1);
    }

    /// Validation: Chamber 1's proof diagnoses, and the repair
    /// lands at full standard with its facet.
    #[test]
    fn floor2_chamber1_proof_diagnoses_and_repairs() {
        let mut expedition = Expedition::new();
        solve_f2c1(&mut expedition);
        expedition.floor2_file_proof(0).expect("proof");
        assert_eq!(expedition.floor2.chambers[0].state, ChamberState::Diagnosed);
        assert!(expedition.floor2.chambers[0].work.charter_ok);
        assert!(expedition.floor2.chambers[0].work.run_ok);
        expedition.floor2_repair_chamber(0).expect("repair");
        assert_eq!(expedition.floor2.chambers[0].state, ChamberState::Repaired);
        assert!(expedition.floor2.chambers[0].facet);
        assert_eq!(expedition.floor2_chambers_repaired(), 1);
    }

    /// Adversarial: filing unwatched is refused even with the right
    /// answers set, and nothing is committed.
    #[test]
    fn floor2_chamber1_unwatched_filing_is_refused() {
        let mut expedition = Expedition::new();
        solve_f2c1(&mut expedition);
        expedition.floor2.chambers[0].work.watched = false;
        let refusal = expedition.floor2_file_proof(0).expect_err("refused");
        assert!(refusal.message().contains("nothing blind"));
        assert_eq!(expedition.floor2.chambers[0].state, ChamberState::Unworked);
        assert!(!expedition.floor2.chambers[0].work.run_ok);
    }

    /// Adversarial: a worn sigil struck as the charter is refused
    /// with the reason, and the house body named for the blind run
    /// is refused too; the repair cannot precede the proof.
    #[test]
    fn floor2_chamber1_resemblance_and_wrong_body_are_refused() {
        let mut expedition = Expedition::new();
        solve_f2c1(&mut expedition);
        expedition.floor2.chambers[0].work.charter_choice = Some(0);
        let refusal = expedition.floor2_file_proof(0).expect_err("refused");
        assert!(refusal.message().contains("FireWard does not charter"));
        assert!(!expedition.floor2.chambers[0].work.charter_ok);
        expedition.floor2.chambers[0].work.charter_choice = Some(1);
        expedition.floor2.chambers[0].work.run_choice = Some(0);
        let refusal = expedition.floor2_file_proof(0).expect_err("refused");
        assert!(refusal.message().contains("not Ember's running"));
        assert_eq!(expedition.floor2.chambers[0].state, ChamberState::Unworked);
        assert!(expedition.floor2_repair_chamber(0).is_err());
    }

    /// Adversarial: a forged out-of-range identification is refused,
    /// never panics, and a rung-4 repair earns no facet.
    #[test]
    fn floor2_chamber1_forged_choice_and_rung4() {
        let mut expedition = Expedition::new();
        solve_f2c1(&mut expedition);
        expedition.floor2.chambers[0].work.run_choice = Some(usize::MAX);
        assert!(expedition.floor2_file_proof(0).is_err());
        expedition.floor2.chambers[0].work.run_choice = Some(1);
        for _ in 0..4 {
            expedition.floor2_view_hint(0);
        }
        assert_eq!(expedition.floor2_hints_used(0), 4);
        expedition.floor2_file_proof(0).expect("proof");
        expedition.floor2_repair_chamber(0).expect("repair");
        assert!(!expedition.floor2.chambers[0].facet);
    }

    /// Validation: Chamber 1's work round-trips through the save,
    /// and a save written before the work field existed loads with
    /// a fresh work record.
    #[test]
    fn floor2_work_round_trips_and_defaults() {
        let mut expedition = Expedition::new();
        solve_f2c1(&mut expedition);
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(
            loaded.floor2.chambers[0].work,
            expedition.floor2.chambers[0].work
        );
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["floor2"]["chambers"][0]
            .as_object_mut()
            .expect("chamber object")
            .remove("work");
        let loaded = Expedition::load_json(&value.to_string()).expect("load without work");
        assert_eq!(loaded.floor2.chambers[0].work, Floor2Work::default());
    }

    /// Floor 2 Chamber 2 solved as designed: every service's bound
    /// revised to exactly the sigils its work requires.
    fn solve_f2c2(expedition: &mut Expedition) {
        expedition.floor2.chambers[1].work.bound_masks = crate::content::STABLE_SERVICES
            .iter()
            .map(|service| service.required)
            .collect();
    }

    /// Validation: Chamber 2's proof diagnoses, and the repair
    /// lands at full standard with its facet.
    #[test]
    fn floor2_chamber2_proof_diagnoses_and_repairs() {
        let mut expedition = Expedition::new();
        solve_f2c2(&mut expedition);
        expedition.floor2_file_proof(1).expect("proof");
        assert_eq!(expedition.floor2.chambers[1].state, ChamberState::Diagnosed);
        assert!(expedition.floor2.chambers[1].work.bounds_ok);
        expedition.floor2_repair_chamber(1).expect("repair");
        assert_eq!(expedition.floor2.chambers[1].state, ChamberState::Repaired);
        assert!(expedition.floor2.chambers[1].facet);
    }

    /// Adversarial: the posted bound, untouched, is refused with
    /// the first unjustified sigil named; a bound that drops a
    /// required sigil is refused with the missing one named; a
    /// forged all-bits mask is refused without panic.
    #[test]
    fn floor2_chamber2_posted_and_loose_bounds_are_refused() {
        let mut expedition = Expedition::new();
        let refusal = expedition.floor2_file_proof(1).expect_err("refused");
        assert!(refusal.message().contains("MistSense is demanded"));
        assert_eq!(expedition.floor2.chambers[1].state, ChamberState::Unworked);
        assert!(!expedition.floor2.chambers[1].work.bounds_ok);
        solve_f2c2(&mut expedition);
        expedition.floor2.chambers[1].work.bound_masks[0] = 0;
        let refusal = expedition.floor2_file_proof(1).expect_err("refused");
        assert!(refusal.message().contains("no longer asks FireWard"));
        expedition.floor2.chambers[1].work.bound_masks = vec![u8::MAX; 3];
        assert!(expedition.floor2_file_proof(1).is_err());
        assert_eq!(expedition.floor2.chambers[1].state, ChamberState::Unworked);
    }

    /// Floor 2 Chamber 3 solved as designed: the deliveries run,
    /// the River Parcel named (errand 1), the Open Kennel named
    /// (kennel 1).
    fn solve_f2c3(expedition: &mut Expedition) {
        let work = &mut expedition.floor2.chambers[2].work;
        work.ran_deliveries = true;
        work.errand_choice = Some(1);
        work.kennel_choice = Some(1);
    }

    /// Validation: Chamber 3's proof diagnoses, and the repair
    /// lands at full standard with its facet.
    #[test]
    fn floor2_chamber3_proof_diagnoses_and_repairs() {
        let mut expedition = Expedition::new();
        solve_f2c3(&mut expedition);
        expedition.floor2_file_proof(2).expect("proof");
        assert_eq!(expedition.floor2.chambers[2].state, ChamberState::Diagnosed);
        assert!(expedition.floor2.chambers[2].work.errand_ok);
        assert!(expedition.floor2.chambers[2].work.kennel_ok);
        expedition.floor2_repair_chamber(2).expect("repair");
        assert_eq!(expedition.floor2.chambers[2].state, ChamberState::Repaired);
        assert!(expedition.floor2.chambers[2].facet);
    }

    /// Adversarial: filing before the deliveries run is refused
    /// even with the finding set; a smooth errand and the choosing
    /// kennel are each refused with their reasons; a forged
    /// out-of-range errand is refused without panic.
    #[test]
    fn floor2_chamber3_unrun_and_wrong_finding_are_refused() {
        let mut expedition = Expedition::new();
        solve_f2c3(&mut expedition);
        expedition.floor2.chambers[2].work.ran_deliveries = false;
        let refusal = expedition.floor2_file_proof(2).expect_err("refused");
        assert!(refusal.message().contains("nothing unrun"));
        assert!(!expedition.floor2.chambers[2].work.errand_ok);
        expedition.floor2.chambers[2].work.ran_deliveries = true;
        expedition.floor2.chambers[2].work.errand_choice = Some(0);
        let refusal = expedition.floor2_file_proof(2).expect_err("refused");
        assert!(refusal.message().contains("did not run contorted"));
        expedition.floor2.chambers[2].work.errand_choice = Some(1);
        expedition.floor2.chambers[2].work.kennel_choice = Some(0);
        let refusal = expedition.floor2_file_proof(2).expect_err("refused");
        assert!(refusal.message().contains("the ford still stops it"));
        expedition.floor2.chambers[2].work.errand_choice = Some(usize::MAX);
        assert!(expedition.floor2_file_proof(2).is_err());
        assert_eq!(expedition.floor2.chambers[2].state, ChamberState::Unworked);
    }

    /// Validation: the Step 2 work fields round-trip, and a save
    /// written before they existed (a Step 1B save) loads with
    /// them defaulted.
    #[test]
    fn floor2_step2_work_round_trips_and_defaults() {
        let mut expedition = Expedition::new();
        solve_f2c2(&mut expedition);
        solve_f2c3(&mut expedition);
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(
            loaded.floor2.chambers[1].work,
            expedition.floor2.chambers[1].work
        );
        assert_eq!(
            loaded.floor2.chambers[2].work,
            expedition.floor2.chambers[2].work
        );
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        for chamber in [1, 2] {
            let work = value["floor2"]["chambers"][chamber]
                .as_object_mut()
                .expect("chamber object")
                .get_mut("work")
                .and_then(|w| w.as_object_mut())
                .expect("work object");
            for key in [
                "bound_masks",
                "bounds_ok",
                "ran_deliveries",
                "errand_choice",
                "errand_ok",
                "kennel_choice",
                "kennel_ok",
            ] {
                work.remove(key);
            }
        }
        let loaded = Expedition::load_json(&value.to_string()).expect("load old save");
        assert_eq!(loaded.floor2.chambers[1].work, Floor2Work::default());
        assert_eq!(loaded.floor2.chambers[2].work, Floor2Work::default());
    }
    /// Validation: Floor 2 chambers repaired through their proofs survive a
    /// save/load round-trip with states and facets intact — the load invariants
    /// recompute the proofs and hold them.
    #[test]
    fn floor2_repaired_chambers_survive_a_load() {
        let mut expedition = Expedition::new();
        solve_f2c2(&mut expedition);
        expedition.floor2_file_proof(1).expect("proof c2");
        expedition.floor2_repair_chamber(1).expect("repair c2");
        solve_f2c3(&mut expedition);
        expedition.floor2_file_proof(2).expect("proof c3");
        expedition.floor2_repair_chamber(2).expect("repair c3");

        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.floor2.chambers[1].state, ChamberState::Repaired);
        assert!(loaded.floor2.chambers[1].facet);
        assert_eq!(loaded.floor2.chambers[2].state, ChamberState::Repaired);
        assert!(loaded.floor2.chambers[2].facet);
    }

    /// Floor 2 Chamber 4 solved as designed: the round driven,
    /// the three bars named in book order.
    fn solve_f2c4(expedition: &mut Expedition) {
        let work = &mut expedition.floor2.chambers[3].work;
        work.drove_round = true;
        work.bar_choices = vec![Some(0), Some(1), Some(2)];
    }

    /// Validation: Chamber 4's proof diagnoses, and the repair
    /// lands at full standard with its facet.
    #[test]
    fn floor2_chamber4_proof_diagnoses_and_repairs() {
        let mut expedition = Expedition::new();
        solve_f2c4(&mut expedition);
        expedition.floor2_file_proof(3).expect("proof");
        assert_eq!(expedition.floor2.chambers[3].state, ChamberState::Diagnosed);
        assert!(expedition.floor2.chambers[3].work.bars_ok);
        expedition.floor2_repair_chamber(3).expect("repair");
        assert_eq!(expedition.floor2.chambers[3].state, ChamberState::Repaired);
        assert!(expedition.floor2.chambers[3].facet);
    }

    /// Adversarial: filing before the round is driven is refused;
    /// an unnamed barred beast is named in the refusal; swapped
    /// bars are refused with the placard's own wording; a forged
    /// out-of-range label is refused without panic.
    #[test]
    fn floor2_chamber4_undriven_and_misnamed_are_refused() {
        let mut expedition = Expedition::new();
        solve_f2c4(&mut expedition);
        expedition.floor2.chambers[3].work.drove_round = false;
        let refusal = expedition.floor2_file_proof(3).expect_err("refused");
        assert!(refusal.message().contains("nothing undriven"));
        assert!(!expedition.floor2.chambers[3].work.bars_ok);
        expedition.floor2.chambers[3].work.drove_round = true;
        expedition.floor2.chambers[3].work.bar_choices = vec![Some(0), None, Some(2)];
        let refusal = expedition.floor2_file_proof(3).expect_err("refused");
        assert!(
            refusal
                .message()
                .contains("Tessell stands barred and unnamed")
        );
        expedition.floor2.chambers[3].work.bar_choices = vec![Some(1), Some(0), Some(2)];
        let refusal = expedition.floor2_file_proof(3).expect_err("refused");
        assert!(refusal.message().contains("does not say Generic method"));
        expedition.floor2.chambers[3].work.bar_choices = vec![Some(usize::MAX), Some(1), Some(2)];
        assert!(expedition.floor2_file_proof(3).is_err());
        assert_eq!(expedition.floor2.chambers[3].state, ChamberState::Unworked);
    }

    /// Floor 2 Chamber 5 solved as designed: the guild collar
    /// route taken, the one-claim reading held to.
    fn solve_f2c5(expedition: &mut Expedition) {
        let work = &mut expedition.floor2.chambers[4].work;
        work.route_choice = Some(1);
        work.collision_choice = Some(2);
    }

    /// Validation: Chamber 5's proof diagnoses, and the repair
    /// lands at full standard with its facet.
    #[test]
    fn floor2_chamber5_proof_diagnoses_and_repairs() {
        let mut expedition = Expedition::new();
        solve_f2c5(&mut expedition);
        expedition.floor2_file_proof(4).expect("proof");
        assert_eq!(expedition.floor2.chambers[4].state, ChamberState::Diagnosed);
        assert!(expedition.floor2.chambers[4].work.route_ok);
        assert!(expedition.floor2.chambers[4].work.collision_ok);
        expedition.floor2_repair_chamber(4).expect("repair");
        assert_eq!(expedition.floor2.chambers[4].state, ChamberState::Repaired);
        assert!(expedition.floor2.chambers[4].facet);
    }

    /// Adversarial: the direct stamp and the blanket joining are
    /// refused with the Sigilwright's authored reasons; a
    /// first-forged reading of the collision is refused; a forged
    /// out-of-range route is refused without panic.
    #[test]
    fn floor2_chamber5_unlawful_routes_and_readings_are_refused() {
        let mut expedition = Expedition::new();
        solve_f2c5(&mut expedition);
        expedition.floor2.chambers[4].work.route_choice = Some(0);
        let refusal = expedition.floor2_file_proof(4).expect_err("refused");
        assert!(refusal.message().contains("Foreign marks on foreign hides"));
        assert!(!expedition.floor2.chambers[4].work.route_ok);
        expedition.floor2.chambers[4].work.route_choice = Some(2);
        let refusal = expedition.floor2_file_proof(4).expect_err("refused");
        assert!(refusal.message().contains("Coherence is not waived"));
        expedition.floor2.chambers[4].work.route_choice = Some(1);
        expedition.floor2.chambers[4].work.collision_choice = Some(0);
        let refusal = expedition.floor2_file_proof(4).expect_err("refused");
        assert!(refusal.message().contains("That reading does not hold"));
        expedition.floor2.chambers[4].work.route_choice = Some(usize::MAX);
        assert!(expedition.floor2_file_proof(4).is_err());
        assert_eq!(expedition.floor2.chambers[4].state, ChamberState::Unworked);
    }

    /// Validation: the Herald's true letters file plainly, the
    /// false letter wastes the miniature expedition, and the
    /// filing stands on the record through a save.
    #[test]
    fn floor2_herald_letters_file_and_the_false_one_wastes_the_ride() {
        let mut expedition = Expedition::new();
        let filed = expedition.floor2_herald_act(0).expect("hearth letter");
        assert_eq!(filed, crate::content::HERALD_FILED);
        let wasted = expedition.floor2_herald_act(1).expect("frost letter");
        assert_eq!(wasted, crate::content::HERALD_WRONG_ROOM);
        assert!(expedition.floor2.herald_filed[1]);
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded.floor2.herald_filed, expedition.floor2.herald_filed);
    }

    /// Adversarial: a filed letter cannot be filed twice, a
    /// letter that does not exist is refused, and a save written
    /// before the beat landed (no herald record) loads with every
    /// letter standing unfiled.
    #[test]
    fn floor2_herald_refuses_repeats_and_loads_old_saves() {
        let mut expedition = Expedition::new();
        expedition.floor2_herald_act(2).expect("valley letter");
        let refusal = expedition.floor2_herald_act(2).expect_err("refused");
        assert!(refusal.message().contains("already stands filed"));
        assert!(expedition.floor2_herald_act(usize::MAX).is_err());
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        value["floor2"]
            .as_object_mut()
            .expect("floor2 object")
            .remove("herald_filed");
        let loaded = Expedition::load_json(&value.to_string()).expect("load old save");
        assert!(loaded.floor2.herald_filed.is_empty());
    }

    /// Validation: the Step 3 work fields round-trip, and a save
    /// written before they existed loads with them defaulted.
    #[test]
    fn floor2_step3_work_round_trips_and_defaults() {
        let mut expedition = Expedition::new();
        solve_f2c4(&mut expedition);
        solve_f2c5(&mut expedition);
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(
            loaded.floor2.chambers[3].work,
            expedition.floor2.chambers[3].work
        );
        assert_eq!(
            loaded.floor2.chambers[4].work,
            expedition.floor2.chambers[4].work
        );
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("json");
        for chamber in [3, 4] {
            let work = value["floor2"]["chambers"][chamber]
                .as_object_mut()
                .expect("chamber object")
                .get_mut("work")
                .and_then(|w| w.as_object_mut())
                .expect("work object");
            for key in [
                "drove_round",
                "bar_choices",
                "bars_ok",
                "route_choice",
                "route_ok",
                "collision_choice",
                "collision_ok",
            ] {
                work.remove(key);
            }
        }
        let loaded = Expedition::load_json(&value.to_string()).expect("load old save");
        assert_eq!(loaded.floor2.chambers[3].work, Floor2Work::default());
        assert_eq!(loaded.floor2.chambers[4].work, Floor2Work::default());
    }

    /// Validation: with all five chambers solved and repaired,
    /// the floor's chamber count stands complete and survives a
    /// save/load round-trip — and two identical playthroughs of
    /// the floor produce byte-identical saves.
    #[test]
    fn floor2_all_chambers_repair_and_playthrough_is_deterministic() {
        fn solve_floor2(expedition: &mut Expedition) {
            solve_f2c1(expedition);
            expedition.floor2_file_proof(0).expect("proof c1");
            expedition.floor2_repair_chamber(0).expect("repair c1");
            solve_f2c2(expedition);
            expedition.floor2_file_proof(1).expect("proof c2");
            expedition.floor2_repair_chamber(1).expect("repair c2");
            solve_f2c3(expedition);
            expedition.floor2_file_proof(2).expect("proof c3");
            expedition.floor2_repair_chamber(2).expect("repair c3");
            solve_f2c4(expedition);
            expedition.floor2_file_proof(3).expect("proof c4");
            expedition.floor2_repair_chamber(3).expect("repair c4");
            solve_f2c5(expedition);
            expedition.floor2_file_proof(4).expect("proof c5");
            expedition.floor2_repair_chamber(4).expect("repair c5");
            for letter in 0..crate::content::HERALD_LETTERS.len() {
                expedition.floor2_herald_act(letter).expect("herald");
            }
        }
        let mut first = Expedition::new();
        solve_floor2(&mut first);
        assert_eq!(first.floor2_chambers_repaired(), 5);
        let first_text = first.save_json().expect("save");
        let loaded = Expedition::load_json(&first_text).expect("load");
        assert_eq!(loaded.floor2_chambers_repaired(), 5);
        let mut second = Expedition::new();
        solve_floor2(&mut second);
        assert_eq!(second.save_json().expect("save"), first_text);
    }

    /// Adversarial: a forged save that stands Floor 2's Step 3
    /// chambers repaired or diagnosed on empty work is refused
    /// as corrupt — the load invariants recompute the new proofs.
    #[test]
    fn load_refuses_forged_floor2_step3_repairs() {
        let expedition = Expedition::new();
        let original_text = expedition.save_json().expect("save");
        for (chamber, state_str) in [(3, "Repaired"), (4, "Diagnosed")] {
            let mut value: serde_json::Value =
                serde_json::from_str(&original_text).expect("parse json");
            value["floor2"]["chambers"][chamber]["state"] = state_str.into();
            if state_str == "Repaired" {
                value["floor2"]["chambers"][chamber]["facet"] = true.into();
            }
            match Expedition::load_json(&value.to_string()) {
                Err(SaveError::Corrupt { .. }) => {}
                other => panic!("expected corrupt error, got: {:?}", other),
            }
        }
    }
    /// Solve Floor 2's FOE through the state API: the audit
    /// taken, every admission exhibited, the one disagreement
    /// named, and the Lens calibrated against the brazier.
    fn solve_floor2_foe(expedition: &mut Expedition) {
        expedition.floor2_foe_take_audit();
        for row in 0..crate::content::FOE_ADMISSIONS.len() {
            expedition.floor2_foe_exhibit(row).expect("exhibit");
        }
        let seam = crate::puzzles::foe2_disagreement_row().expect("seam row");
        expedition
            .floor2_foe_name_disagreement(seam)
            .expect("name the seam");
        expedition.floor2_foe_calibrate().expect("calibrate");
    }

    /// Validation: Floor 2's FOE arc — audit, naming, calibration,
    /// gate, strike, awards — in design order, and the fallen
    /// FOE's save loads whole under the recomputed invariants.
    #[test]
    fn floor2_foe_full_arc() {
        let mut expedition = Expedition::new();
        solve_floor2_foe(&mut expedition);
        assert_eq!(expedition.floor2.foe.state, FoeState::Exposed);
        assert!(expedition.floor2.foe.audited.iter().all(|read| *read));
        assert!(expedition.floor2_foe_arm_strike().is_err(), "gate first");
        expedition.floor2_foe_mark_gate_passed();
        expedition.floor2_foe_arm_strike().expect("arm");
        expedition
            .floor2_foe_confirm_strike("2026-11-10")
            .expect("strike lands");
        assert_eq!(expedition.floor2.foe.state, FoeState::Fallen);
        assert!(expedition.codex.iter().any(|s| s == LENS_STONE));
        assert!(expedition.pack.iter().any(|s| s == PLUGIN_MENAGERIE));
        assert_eq!(
            expedition.floor2.foe.fallen_date.as_deref(),
            Some("2026-11-10")
        );
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert_eq!(loaded, expedition);
    }

    /// Adversarial: the audit refuses out of order — exhibits and
    /// namings before the audit is taken, a sound row named as the
    /// seam, calibration before any naming — and the refused acts
    /// leave the record untouched.
    #[test]
    fn floor2_foe_refuses_out_of_order() {
        let mut expedition = Expedition::new();
        assert!(expedition.floor2_foe_exhibit(0).is_err());
        assert!(expedition.floor2_foe_name_disagreement(3).is_err());
        expedition.floor2_foe_take_audit();
        let refusal = expedition
            .floor2_foe_name_disagreement(0)
            .expect_err("a sound row refuses");
        assert!(refusal.message().contains("agrees with its sigils"));
        assert!(expedition.floor2.foe.disagreement.is_none());
        assert!(expedition.floor2_foe_calibrate().is_err());
        assert!(!expedition.floor2.foe.calibrated);
        assert_eq!(expedition.floor2.foe.state, FoeState::Standing);
    }

    /// Adversarial: a forged save that stands Floor 2's FOE fallen
    /// on an empty audit is refused as corrupt — the load
    /// invariants recompute the FOE's proof, as they do Floor 1's.
    #[test]
    fn load_refuses_forged_floor2_foe() {
        let expedition = Expedition::new();
        let text = expedition.save_json().expect("save");
        let mut value: serde_json::Value = serde_json::from_str(&text).expect("parse json");
        value["floor2"]["foe"]["state"] = "Fallen".into();
        match Expedition::load_json(&value.to_string()) {
            Err(SaveError::Corrupt { .. }) => {}
            other => panic!("expected corrupt error, got: {other:?}"),
        }
    }

    /// Validation: the Desk draft starts as the scaffold, the
    /// player's edits are their own, and the draft survives the
    /// save round trip.
    #[test]
    fn floor2_foe_draft_round_trips() {
        let mut expedition = Expedition::new();
        assert_eq!(
            expedition.floor2_foe_draft(),
            crate::content::GATE2_SCAFFOLD
        );
        expedition
            .floor2_foe_draft_mut()
            .push_str("\n// the bound, re-posted\n");
        let text = expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&text).expect("load");
        assert!(
            loaded
                .floor2_foe_draft()
                .ends_with("the bound, re-posted\n")
        );
    }
    /// Adversarial: a forged save that stands Floor 2 chambers repaired or
    /// diagnosed on empty work is refused as corrupt — the load invariants
    /// recompute every landed chamber's proof.
    #[test]
    fn load_refuses_forged_floor2_repairs() {
        let expedition = Expedition::new();
        let original_text = expedition.save_json().expect("save");

        for (chamber, state_str) in [(1, "Repaired"), (2, "Diagnosed"), (3, "Repaired")] {
            let mut value: serde_json::Value =
                serde_json::from_str(&original_text).expect("parse json");
            value["floor2"]["chambers"][chamber]["state"] = state_str.into();
            if state_str == "Repaired" {
                value["floor2"]["chambers"][chamber]["facet"] = true.into();
            }

            match Expedition::load_json(&value.to_string()) {
                Err(SaveError::Corrupt { .. }) => {}
                other => panic!("expected corrupt error, got: {:?}", other),
            }
        }
    }
}

#[cfg(test)]
mod floor9_scaffolding_tests {
    use super::*;

    #[test]
    fn version_eight_loads_fresh_hoard_and_preserves_earned_records() {
        let earned = include_str!("../tests/fixtures/floor7-earned.json");
        let expedition = Expedition::load_json(earned).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&expedition.save_json().unwrap()).unwrap();
        value["version"] = serde_json::json!(8);
        value.as_object_mut().unwrap().remove("floor9");
        let loaded = Expedition::load_json(&value.to_string()).unwrap();
        assert_eq!(loaded.floor9, Floor9Progress::new());
        assert_eq!(loaded.floor5, expedition.floor5);
        assert_eq!(loaded.floor7, expedition.floor7);
        let resaved: serde_json::Value =
            serde_json::from_str(&loaded.save_json().unwrap()).unwrap();
        assert_eq!(resaved["version"], 12);
        for (key, old) in value.as_object().unwrap() {
            if key != "version" {
                assert_eq!(&resaved[key], old, "old record {key}");
            }
        }
        // Every field newly introduced in v9 accepts omission.
        let mut partial = resaved;
        partial["floor9"] = serde_json::json!({"chambers": [{}, {}, {}, {}, {}], "foe": {}});
        assert_eq!(
            Expedition::load_json(&partial.to_string()).unwrap().floor9,
            Floor9Progress::new()
        );
        partial["floor9"] = serde_json::json!({});
        assert_eq!(
            Expedition::load_json(&partial.to_string()).unwrap().floor9,
            Floor9Progress::new()
        );
    }

    #[test]
    fn floor9_reachability_uses_floor5_without_floor8_gate() {
        let mut expedition =
            Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap();
        assert!(expedition.floor5_complete());
        assert!(!expedition.floor8_complete());
        assert!(expedition.floor9_reachable());
        expedition.floor9.chambers[0].work.watched = true;
        let loaded = Expedition::load_json(&expedition.save_json().unwrap()).unwrap();
        assert!(loaded.floor9.chambers[0].work.watched);
        assert!(!loaded.floor9_diagnosed(0));
        assert!(!loaded.floor9_complete());
    }

    #[test]
    fn floor9_missing_prerequisite_and_forged_proofs_refused() {
        let mut expedition = Expedition::new();
        expedition.floor8.foe.state = FoeState::Fallen;
        assert!(!expedition.floor9_reachable());
        expedition.floor8 = Floor8Progress::new();
        for state in [ChamberState::Diagnosed, ChamberState::Repaired] {
            expedition.floor9.chambers[0].state = state;
            assert!(expedition.validate_invariants().is_err());
            assert!(Expedition::load_json(&expedition.save_json().unwrap()).is_err());
        }
        expedition.floor9 = Floor9Progress::new();
        expedition.floor9.chambers.pop();
        assert!(expedition.validate_invariants().is_err());
    }

    #[test]
    fn floor9_facets_need_supported_repair() {
        let mut expedition = Expedition::new();
        expedition.floor9.chambers[0].facet = true;
        assert!(expedition.validate_invariants().is_err());
        expedition.floor9.chambers[0].state = ChamberState::Repaired;
        expedition.floor9.chambers[0].hints_used = 4;
        assert!(expedition.validate_invariants().is_err());
        expedition.floor9.chambers[0].hints_used = 3;
        assert!(
            expedition.validate_invariants().is_err(),
            "no Step 1 proof supports even a low-hint repair"
        );
    }
}

#[cfg(test)]
mod floor9_step2_tests {
    use super::*;
    fn shelf(e: &mut Expedition) {
        e.floor9.chambers[0].work.predictions = crate::puzzles::hoard_shelf_trace().0;
        e.floor9.chambers[0].work.judged = true;
    }
    fn chains(e: &mut Expedition) {
        let (slots, nexts) = crate::puzzles::hoard_chain_indices();
        e.floor9.chambers[1].work.slots = slots;
        e.floor9.chambers[1].work.nexts = nexts;
    }
    #[test]
    fn shelf_proof_repair_and_facet() {
        let mut e = Expedition::new();
        shelf(&mut e);
        assert!(e.floor9_diagnosed(0));
        e.floor9_file_proof(0).unwrap();
        assert!(
            e.floor9_repair_chamber(0)
                .unwrap()
                .contains("The Hoardstone")
        );
        assert!(e.floor9.chambers[0].facet);
    }
    #[test]
    fn chains_repair_and_roundtrip() {
        let mut e = Expedition::new();
        shelf(&mut e);
        e.floor9_file_proof(0).unwrap();
        e.floor9_repair_chamber(0).unwrap();
        chains(&mut e);
        e.floor9_file_proof(1).unwrap();
        e.floor9_repair_chamber(1).unwrap();
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn fourth_hint_repairs_without_facet() {
        let mut e = Expedition::new();
        shelf(&mut e);
        e.floor9.chambers[0].hints_used = 4;
        e.floor9_file_proof(0).unwrap();
        e.floor9_repair_chamber(0).unwrap();
        assert!(!e.floor9.chambers[0].facet);
    }
    #[test]
    fn old_work_defaults_and_hints_name_seams() {
        let w: HoardWork = serde_json::from_str(r#"{"watched":true}"#).unwrap();
        assert!(w.watched);
        assert_eq!(w.predictions, [[0; 2]; 8]);
        assert!(!w.judged);
        for c in 0..2 {
            assert!(crate::content::floor9_chamber_hints(c)[3].contains("seam"));
        }
    }
    #[test]
    fn every_off_by_one_and_unjudged_trace_refused() {
        let mut e = Expedition::new();
        shelf(&mut e);
        e.floor9.chambers[0].work.judged = false;
        assert!(e.floor9_file_proof(0).is_err());
        for row in 0..8 {
            for field in 0..2 {
                shelf(&mut e);
                e.floor9.chambers[0].work.predictions[row][field] += 1;
                assert!(!e.floor9_diagnosed(0));
                assert!(e.floor9_file_proof(0).unwrap_err().0.contains("CAPACITY"));
            }
        }
    }
    #[test]
    fn wrong_shared_tail_and_cycles_refused() {
        let mut e = Expedition::new();
        shelf(&mut e);
        e.floor9_file_proof(0).unwrap();
        e.floor9_repair_chamber(0).unwrap();
        chains(&mut e);
        e.floor9.chambers[1].work.slots[3] = 3;
        assert!(
            e.floor9_file_proof(1)
                .unwrap_err()
                .0
                .contains("shared tail")
        );
        for s in 0..6 {
            chains(&mut e);
            e.floor9.chambers[1].work.nexts[s] = s as u8;
            assert!(!e.floor9_diagnosed(1));
        }
    }
    #[test]
    fn premature_repairs_and_order_bypasses_refused() {
        let mut e = Expedition::new();
        assert!(e.floor9_repair_chamber(0).is_err());
        shelf(&mut e);
        assert!(e.floor9_repair_chamber(0).is_err());
        chains(&mut e);
        assert!(e.floor9_file_proof(1).is_err());
        assert!(e.floor9_repair_chamber(1).is_err());
        e.floor9.chambers[1].state = ChamberState::Diagnosed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
    #[test]
    fn forged_boundary_proof_and_repeat_repair_refused() {
        let mut e = Expedition::new();
        shelf(&mut e);
        e.floor9_file_proof(0).unwrap();
        e.floor9_repair_chamber(0).unwrap();
        assert!(e.floor9_repair_chamber(0).is_err());
        e.floor9.chambers[0].work.predictions[4][1] -= 1;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
}

#[cfg(test)]
mod floor9_step3_tests {
    use super::*;
    use crate::{content, puzzles};
    fn through_two() -> Expedition {
        let mut e = Expedition::new();
        e.floor9.chambers[0].work.predictions = puzzles::hoard_shelf_trace().0;
        e.floor9.chambers[0].work.judged = true;
        e.floor9_file_proof(0).unwrap();
        e.floor9_repair_chamber(0).unwrap();
        let (slots, nexts) = puzzles::hoard_chain_indices();
        e.floor9.chambers[1].work.slots = slots;
        e.floor9.chambers[1].work.nexts = nexts;
        e.floor9_file_proof(1).unwrap();
        e.floor9_repair_chamber(1).unwrap();
        e
    }
    fn cellar(e: &mut Expedition) {
        let w = &mut e.floor9.chambers[2].work;
        (w.probes, w.flood_cost) = puzzles::hoard_cellar_trace();
        w.judged = true;
    }
    fn through_three() -> Expedition {
        let mut e = through_two();
        cellar(&mut e);
        e.floor9_file_proof(2).unwrap();
        e.floor9_repair_chamber(2).unwrap();
        e
    }
    fn exact(e: &mut Expedition) {
        let w = &mut e.floor9.chambers[3].work;
        w.predicted = puzzles::hoard_steward_run().1;
        w.ran = true;
    }
    #[test]
    fn cellar_exact_repair_and_facet_roundtrip() {
        let mut e = through_two();
        cellar(&mut e);
        e.floor9.chambers[2].hints_used = 3;
        e.floor9_file_proof(2).unwrap();
        assert!(
            e.floor9_repair_chamber(2)
                .unwrap()
                .contains("The Hoardstone")
        );
        assert!(e.floor9.chambers[2].facet);
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn steward_first_exact_needs_no_miss_flags() {
        let mut e = through_three();
        exact(&mut e);
        assert!(e.floor9_diagnosed(3));
        e.floor9_file_proof(3).unwrap();
        e.floor9_repair_chamber(3).unwrap();
        assert!(
            e.floor9.chambers[3]
                .work
                .misses_explained
                .iter()
                .all(|&v| !v)
        );
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn steward_accepted_history_is_sticky_and_fourth_hint_loses_facet() {
        let mut e = through_three();
        exact(&mut e);
        e.floor9.chambers[3].work.misses_explained[content::STEWARD_TRAP_OP] = true;
        e.floor9.chambers[3].hints_used = 4;
        e.floor9_file_proof(3).unwrap();
        e.floor9_repair_chamber(3).unwrap();
        assert!(!e.floor9.chambers[3].facet);
        let loaded = Expedition::load_json(&e.save_json().unwrap()).unwrap();
        assert!(loaded.floor9.chambers[3].work.misses_explained[content::STEWARD_TRAP_OP]);
    }
    #[test]
    fn step3_fields_default_and_ladders_name_seam() {
        let w: HoardWork = serde_json::from_str(r#"{"watched":true}"#).unwrap();
        assert_eq!(w.probes, [0; 5]);
        assert_eq!(w.flood_cost, 0);
        assert_eq!(w.predicted, 0);
        assert!(!w.ran);
        assert!(!w.steward_missed);
        assert_eq!(w.misses_explained, [false; 10]);
        for c in 2..4 {
            assert!(content::floor9_chamber_hints(c)[3].contains("seam"));
        }
    }
    #[test]
    fn cellar_off_by_one_flood_undercount_and_premature_proofs_refuse() {
        let mut e = through_two();
        cellar(&mut e);
        e.floor9.chambers[2].work.judged = false;
        assert!(e.floor9_file_proof(2).is_err());
        e.floor9.chambers[2].work.judged = true;
        for i in 0..5 {
            let original = e.floor9.chambers[2].work.probes[i];
            for wrong in [original - 1, original + 1] {
                e.floor9.chambers[2].work.probes[i] = wrong;
                assert!(
                    e.floor9_file_proof(2)
                        .unwrap_err()
                        .0
                        .contains("PROBE TRACE")
                );
            }
            e.floor9.chambers[2].work.probes[i] = original;
        }
        e.floor9.chambers[2].work.flood_cost -= 1;
        assert!(!e.floor9_diagnosed(2));
    }
    #[test]
    fn steward_pending_miss_survives_correction_and_load() {
        let mut e = through_three();
        exact(&mut e);
        e.floor9.chambers[3].work.steward_missed = true;
        assert!(!e.floor9_diagnosed(3));
        assert!(e.floor9_file_proof(3).is_err());
        let loaded = Expedition::load_json(&e.save_json().unwrap()).unwrap();
        assert!(loaded.floor9.chambers[3].work.steward_missed);
        assert!(!loaded.floor9_diagnosed(3));
        e.floor9.chambers[3].work.misses_explained[content::STEWARD_TRAP_OP] = true;
        assert!(!e.floor9_diagnosed(3));
    }
    #[test]
    fn steward_wrong_flag_unrun_and_wrong_total_refuse() {
        let mut e = through_three();
        exact(&mut e);
        e.floor9.chambers[3].work.ran = false;
        assert!(!e.floor9_diagnosed(3));
        e.floor9.chambers[3].work.ran = true;
        e.floor9.chambers[3].work.misses_explained[(content::STEWARD_TRAP_OP + 1) % 10] = true;
        assert!(!e.floor9_diagnosed(3));
        e.floor9.chambers[3].work.misses_explained[content::STEWARD_TRAP_OP] = true;
        let total = puzzles::hoard_steward_run().1;
        for wrong in [total - 1, total + 1] {
            e.floor9.chambers[3].work.predicted = wrong;
            assert!(!e.floor9_diagnosed(3));
        }
    }
    #[test]
    fn step3_order_bypass_and_forged_saved_proofs_refuse() {
        let mut e = through_two();
        cellar(&mut e);
        exact(&mut e);
        assert!(e.floor9_file_proof(3).is_err());
        assert!(e.floor9_repair_chamber(3).is_err());
        e.floor9.chambers[3].state = ChamberState::Diagnosed;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        let mut e = through_three();
        exact(&mut e);
        e.floor9_file_proof(3).unwrap();
        e.floor9.chambers[3].work.steward_missed = true;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        assert!(!e.floor9_diagnosed(4));
    }
}

#[cfg(test)]
pub(crate) mod floor9_step4_tests {
    use super::*;
    use crate::{content, puzzles};
    pub(crate) fn ready() -> Expedition {
        let mut e = Expedition::new();
        e.floor9.chambers[0].work.predictions = puzzles::hoard_shelf_trace().0;
        e.floor9.chambers[0].work.judged = true;
        let (s, n) = puzzles::hoard_chain_indices();
        e.floor9.chambers[1].work.slots = s;
        e.floor9.chambers[1].work.nexts = n;
        let (p, f) = puzzles::hoard_cellar_trace();
        e.floor9.chambers[2].work.probes = p;
        e.floor9.chambers[2].work.flood_cost = f;
        e.floor9.chambers[2].work.judged = true;
        e.floor9.chambers[3].work.predicted = puzzles::hoard_steward_run().1;
        e.floor9.chambers[3].work.ran = true;
        for c in 0..4 {
            e.floor9_file_proof(c).unwrap();
            e.floor9_repair_chamber(c).unwrap();
        }
        e
    }
    fn fifth(e: &mut Expedition) {
        let w = &mut e.floor9.chambers[4].work;
        w.blocks = puzzles::hoard_intern_transcript(true).0;
        w.last_mile = puzzles::hoard_last_mile() as u8;
        w.suite_walked = true;
        e.floor9_file_proof(4).unwrap();
        e.floor9_repair_chamber(4).unwrap();
    }
    fn proof(e: &mut Expedition) {
        fifth(e);
        e.floor9_foe_exhibit(0).unwrap();
        e.floor9.foe.classes = puzzles::hoard_census().0;
        e.floor9_foe_exhibit(1).unwrap();
        e.floor9_foe_exhibit(2).unwrap();
        e.floor9_foe_prove().unwrap();
    }
    fn full(e: &mut Expedition) {
        proof(e);
        e.floor9.foe.trials = [true; 3];
        e.floor9.foe.adversaries = [true; 3];
        e.floor9.foe.gate_passed = e.floor9_foe_gate();
        e.floor9.foe.stamps = [1; 3];
        for i in 0..3 {
            e.floor9_foe_reissue(i).unwrap();
        }
    }
    #[test]
    fn fifth_proof_facet_and_loadback() {
        let mut e = ready();
        e.floor9.chambers[4].hints_used = 3;
        fifth(&mut e);
        assert!(e.floor9.chambers[4].facet);
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        assert!(content::floor9_chamber_hints(4)[3].contains("seam"));
    }
    #[test]
    fn ordered_census_gate_and_stamped_repair_fall_once() {
        let mut e = ready();
        full(&mut e);
        e.floor9_foe_arm_strike().unwrap();
        e.floor9_foe_confirm_strike("2026-11-11").unwrap();
        assert!(e.floor9_complete());
        assert_eq!(
            e.codex
                .iter()
                .filter(|s| *s == content::HOARDSTONE_TEXT)
                .count(),
            1
        );
        assert_eq!(
            e.pack
                .iter()
                .filter(|s| s.as_str() == "The Heapwarden's Trio")
                .count(),
            1
        );
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        assert!(e.floor9_foe_confirm_strike("again").is_err());
        assert!(e.floor9_foe_arm_strike().is_err());
    }
    #[test]
    fn pressure_is_bounded_and_preserves_identity_proof() {
        let mut e = ready();
        proof(&mut e);
        let census = e.floor9.foe.census.clone();
        for _ in 0..20 {
            e.floor9_foe_exhibit(2).unwrap();
        }
        assert_eq!(e.floor9.foe.pressure, 3);
        assert_eq!(e.floor9.foe.census, census);
        assert!(e.floor9_foe_proof());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn older_work_records_default_new_fields() {
        let w: HoardWork = serde_json::from_str("{}").unwrap();
        assert_eq!(w.blocks, [0; 8]);
        assert!(!w.suite_walked);
        let f: Floor9FoeProgress = serde_json::from_str("{}").unwrap();
        assert_eq!(f, Floor9FoeProgress::default());
        let mut e = ready();
        e.floor9.chambers[4].hints_used = 4;
        fifth(&mut e);
        assert!(!e.floor9.chambers[4].facet);
    }
    #[test]
    fn diagnosis_phase_and_each_wrong_block_refuse_final_proof() {
        let mut e = ready();
        fifth(&mut e);
        let valid = e.floor9.chambers[4].work.clone();
        for i in 0..8 {
            e.floor9.chambers[4].work = valid.clone();
            e.floor9.chambers[4].work.blocks[i] = valid.blocks[i].wrapping_add(1);
            assert!(!e.floor9_diagnosed(4));
        }
        e.floor9.chambers[4].work = valid.clone();
        e.floor9.chambers[4].work.blocks = puzzles::hoard_intern_transcript(false).0;
        assert!(e.floor9_file_proof(4).unwrap_err().0.contains("255"));
        e.floor9.chambers[4].work = valid.clone();
        e.floor9.chambers[4].work.suite_walked = false;
        assert!(!e.floor9_diagnosed(4));
        e.floor9.chambers[4].work = valid;
        e.floor9.chambers[4].work.last_mile = 255;
        assert!(!e.floor9_diagnosed(4));
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
    #[test]
    fn out_of_order_wrong_membership_and_premature_strikes_refuse() {
        let mut e = ready();
        assert!(e.floor9_foe_exhibit(0).is_err());
        fifth(&mut e);
        assert!(
            e.floor9_foe_exhibit(2)
                .unwrap_err()
                .0
                .contains("overlap classes")
        );
        assert!(
            e.floor9_foe_exhibit(1)
                .unwrap_err()
                .0
                .contains("three honest tallies")
        );
        assert!(e.floor9_foe_prove().is_err());
        assert!(e.floor9_foe_confirm_strike("x").is_err());
        e.floor9_foe_exhibit(0).unwrap();
        assert!(e.floor9_foe_exhibit(1).is_err());
        e.floor9.foe.classes = puzzles::hoard_census().0;
        for i in 0..6 {
            e.floor9.foe.classes[i] ^= 1;
            assert!(e.floor9_foe_exhibit(1).is_err());
            e.floor9.foe.classes[i] ^= 1;
        }
        assert!(e.floor9_foe_arm_strike().is_err());
        assert!(e.floor9_foe_exhibit(3).is_err());
    }
    #[test]
    fn forged_gate_stamp_census_and_missing_chamber_saves_refuse() {
        let mut e = ready();
        full(&mut e);
        for kind in 0..7 {
            let mut bad = e.clone();
            match kind {
                0 => bad.floor9.foe.gate_passed = false,
                1 => bad.floor9.foe.trials[1] = false,
                2 => bad.floor9.foe.adversaries[2] = false,
                3 => bad.floor9.foe.census = Some(puzzles::Stamped::seal(999, 0)),
                4 => bad.floor9.foe.reissued[0] = Some(puzzles::Stamped::seal(999, 0)),
                5 => bad.floor9.foe.classes[0] ^= 1,
                _ => bad.floor9.chambers[4].state = ChamberState::Unworked,
            }
            assert!(
                Expedition::load_json(&bad.save_json().unwrap()).is_err(),
                "forge {kind}"
            );
        }
        e.floor9.foe.stamps = [0; 3];
        e.floor9.foe.reissued = std::array::from_fn(|_| None);
        for i in 0..3 {
            assert!(e.floor9_foe_reissue(i).unwrap_err().0.contains("BARE"));
            e.floor9.foe.stamps[i] = 2;
            assert!(e.floor9_foe_reissue(i).is_err());
        }
        assert!(e.floor9_foe_reissue(3).is_err());
    }
    #[test]
    fn armed_strike_rechecks_provenance_and_chamber_order() {
        let mut e = ready();
        full(&mut e);
        e.floor9_foe_arm_strike().unwrap();
        e.floor9.foe.reissued[1] = None;
        assert!(e.floor9_foe_confirm_strike("x").is_err());
        assert_eq!(e.floor9.foe.state, FoeState::Exposed);
        let mut e = ready();
        e.floor9.chambers[3].state = ChamberState::Unworked;
        e.floor9.chambers[4].work.suite_walked = true;
        e.floor9.chambers[4].work.last_mile = puzzles::hoard_last_mile() as u8;
        e.floor9.chambers[4].work.blocks = puzzles::hoard_intern_transcript(true).0;
        assert!(e.floor9_file_proof(4).is_err());
        assert!(e.floor9_repair_chamber(4).is_err());
    }
}

#[cfg(test)]
mod floor10_scaffolding_tests {
    use super::*;

    #[test]
    fn version_nine_loads_fresh_treaty_and_preserves_earned_records() {
        let earned = include_str!("../tests/fixtures/floor7-earned.json");
        let expedition = Expedition::load_json(earned).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&expedition.save_json().unwrap()).unwrap();
        value["version"] = serde_json::json!(9);
        value.as_object_mut().unwrap().remove("floor10");
        let loaded = Expedition::load_json(&value.to_string()).unwrap();
        assert_eq!(loaded.floor10, Floor10Progress::new());
        assert_eq!(loaded.floor9, expedition.floor9);
        let resaved: serde_json::Value =
            serde_json::from_str(&loaded.save_json().unwrap()).unwrap();
        assert_eq!(resaved["version"], 12);
        for (key, old) in value.as_object().unwrap() {
            if key != "version" {
                assert_eq!(&resaved[key], old, "old record {key}");
            }
        }
        // Every field newly introduced in v10 accepts omission.
        let mut partial = resaved;
        partial["floor10"] = serde_json::json!({"chambers": [{}, {}, {}, {}, {}], "foe": {}});
        assert_eq!(
            Expedition::load_json(&partial.to_string()).unwrap().floor10,
            Floor10Progress::new()
        );
        partial["floor10"] = serde_json::json!({});
        assert_eq!(
            Expedition::load_json(&partial.to_string()).unwrap().floor10,
            Floor10Progress::new()
        );
    }

    #[test]
    fn stairs_23_needs_both_wardens_and_two_of_three() {
        let mut expedition = Expedition::new();
        assert!(!expedition.stairs_23());
        expedition.floor4.foe.state = FoeState::Fallen;
        expedition.floor5.foe.state = FoeState::Fallen;
        assert!(!expedition.stairs_23());
        expedition.floor6.foe.state = FoeState::Fallen;
        assert!(!expedition.stairs_23(), "one of three is not two");
        expedition.floor7.foe.state = FoeState::Fallen;
        assert!(expedition.stairs_23());
        // Floor 9 is Stratum III: its fallen foe cannot substitute
        // for a Stratum II leg.
        let mut expedition = Expedition::new();
        expedition.floor4.foe.state = FoeState::Fallen;
        expedition.floor5.foe.state = FoeState::Fallen;
        expedition.floor6.foe.state = FoeState::Fallen;
        expedition.floor9.foe.state = FoeState::Fallen;
        assert!(!expedition.stairs_23());
        // Both wardens are mandatory.
        let mut expedition = Expedition::new();
        expedition.floor5.foe.state = FoeState::Fallen;
        expedition.floor6.foe.state = FoeState::Fallen;
        expedition.floor7.foe.state = FoeState::Fallen;
        expedition.floor8.foe.state = FoeState::Fallen;
        assert!(!expedition.stairs_23());
        let mut expedition = Expedition::new();
        expedition.floor4.foe.state = FoeState::Fallen;
        expedition.floor6.foe.state = FoeState::Fallen;
        expedition.floor7.foe.state = FoeState::Fallen;
        expedition.floor8.foe.state = FoeState::Fallen;
        assert!(!expedition.stairs_23());
    }

    #[test]
    fn floor10_reachable_is_stairs_23() {
        let mut expedition = Expedition::new();
        assert!(!expedition.stairs_23());
        assert!(!expedition.floor10_reachable());
        assert_eq!(expedition.floor10_reachable(), expedition.stairs_23());
        expedition.floor4.foe.state = FoeState::Fallen;
        expedition.floor5.foe.state = FoeState::Fallen;
        expedition.floor6.foe.state = FoeState::Fallen;
        expedition.floor8.foe.state = FoeState::Fallen;
        assert!(expedition.stairs_23());
        assert!(expedition.floor10_reachable());
        assert_eq!(expedition.floor10_reachable(), expedition.stairs_23());
    }

    #[test]
    fn floor10_save_round_trips_and_tampered_chambers_refuse() {
        let expedition = Expedition::new();
        let loaded = Expedition::load_json(&expedition.save_json().unwrap()).unwrap();
        assert_eq!(loaded, expedition);
        let mut value: serde_json::Value =
            serde_json::from_str(&expedition.save_json().unwrap()).unwrap();
        value["floor10"]["chambers"].as_array_mut().unwrap().pop();
        assert!(Expedition::load_json(&value.to_string()).is_err());
        let mut value: serde_json::Value =
            serde_json::from_str(&expedition.save_json().unwrap()).unwrap();
        value["floor10"]["foe"]["fallen_date"] = serde_json::json!("x");
        assert!(Expedition::load_json(&value.to_string()).is_err());
    }
}

/// Floor 11 — The Second Tongue. Chamber fields land with their step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuneWork {
    #[serde(default)]
    pub watched: bool,
    #[serde(default)]
    pub predictions: [u8; 5],
    #[serde(default)]
    pub judged: bool,
    /// The Press chamber's filed verdicts: 0 = buildable, 1 = refused.
    #[serde(default)]
    pub verdicts: [u8; 5],
    /// One bit per occurrence: set = die-owned, clear = room-owned.
    #[serde(default)]
    pub marks: [u8; 4],
    /// The Derive Die chamber's filed derivations, one per suitable shape.
    #[serde(default)]
    pub derived: [bool; 2],
    /// The Derive Die chamber's located error line in the refused shape.
    #[serde(default)]
    pub error_line: u8,
    /// The Derive Die chamber's filed error reason.
    #[serde(default)]
    pub error_reason: u8,
    /// The Error Gallery chamber's filed exhibit-to-line matches.
    #[serde(default)]
    pub matches: [u8; 4],
    /// The Error Gallery chamber's Gentle Total flag.
    #[serde(default)]
    pub gentle_flagged: bool,
    /// The Error Gallery chamber's die-panic flag.
    #[serde(default)]
    pub panic_flagged: bool,
    #[serde(default = "rune_capture_not_yet")]
    pub capture_found: u8,
}
fn rune_capture_not_yet() -> u8 {
    crate::content::RUNE_CAPTURE_NOT_YET
}
impl Default for RuneWork {
    fn default() -> Self {
        Self {
            watched: false,
            predictions: [0; 5],
            judged: false,
            verdicts: [0; 5],
            derived: [false; 2],
            error_line: 0,
            error_reason: 0,
            matches: [0; 4],
            gentle_flagged: false,
            panic_flagged: false,
            marks: [0; 4],
            capture_found: rune_capture_not_yet(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor11ChamberProgress {
    #[serde(default = "floor11_unworked")]
    pub state: ChamberState,
    #[serde(default)]
    pub work: RuneWork,
    #[serde(default)]
    pub hints_used: u8,
    #[serde(default)]
    pub facet: bool,
}
fn floor11_unworked() -> ChamberState {
    ChamberState::Unworked
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor11FoeProgress {
    #[serde(default)]
    pub exhibits: [bool; 3],
    #[serde(default)]
    pub census_count: u8,
    #[serde(default)]
    pub census_names: [bool; 4],
    #[serde(default)]
    pub class_size: u8,
    #[serde(default)]
    pub arrival: u8,
    #[serde(default)]
    pub trials: [u8; 5],
    #[serde(default = "floor11_foe_table_unset")]
    pub table: [u8; 3],
    #[serde(default = "floor11_standing")]
    pub state: FoeState,
    #[serde(default)]
    pub gate_passed: bool,
    #[serde(default = "floor11_idle")]
    pub strike: StrikePhase,
    #[serde(default)]
    pub fallen_date: Option<String>,
}
fn floor11_standing() -> FoeState {
    FoeState::Standing
}
fn floor11_idle() -> StrikePhase {
    StrikePhase::Idle
}
fn floor11_foe_table_unset() -> [u8; 3] {
    [crate::content::FOE_TABLE_UNSET; 3]
}
impl Default for Floor11FoeProgress {
    fn default() -> Self {
        Self {
            exhibits: [false; 3],
            census_count: 0,
            census_names: [false; 4],
            class_size: 0,
            arrival: 0,
            trials: [0; 5],
            table: floor11_foe_table_unset(),
            state: FoeState::Standing,
            gate_passed: false,
            strike: StrikePhase::Idle,
            fallen_date: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor11Progress {
    #[serde(default = "floor11_chambers")]
    pub chambers: Vec<Floor11ChamberProgress>,
    #[serde(default)]
    pub foe: Floor11FoeProgress,
    #[serde(default)]
    pub foe_hints_used: u8,
}
fn floor11_chambers() -> Vec<Floor11ChamberProgress> {
    (0..5)
        .map(|_| Floor11ChamberProgress {
            state: ChamberState::Unworked,
            work: RuneWork::default(),
            hints_used: 0,
            facet: false,
        })
        .collect()
}
impl Floor11Progress {
    pub fn new() -> Self {
        Self {
            chambers: floor11_chambers(),
            foe: Floor11FoeProgress::default(),
            foe_hints_used: 0,
        }
    }
}
impl Default for Floor11Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Floor 12's work record: what the Cell's trials are made of.
/// Step 1 lands the watched flag; each chamber's fields land
/// with its step, always serde-defaulted.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CellWork {
    #[serde(default)]
    pub watched: bool,
    /// C1: the six store audits (0 = core-only, 1 = std-tainted).
    #[serde(default)]
    pub audit: [u8; 6],
    /// C1: the port trial walked on the Cell.
    #[serde(default)]
    pub ported: bool,
    /// C2: the boot walked, step by step (entry, greeting, halt).
    #[serde(default)]
    pub boot: [bool; 3],
    /// C2: the induced panic, handled per the handler's contract.
    #[serde(default)]
    pub panic_walked: bool,
    /// C3: the four register touches, walked in order.
    #[serde(default)]
    pub ops: [bool; 4],
    /// C3: the caching twin's failure, exhibited.
    #[serde(default)]
    pub twin_failed: bool,
    /// C3: the frozen class named (#10 The Ice Ledger).
    #[serde(default)]
    pub class_named: bool,
    /// C4: the storm's six beats, walked in order.
    #[serde(default)]
    pub storm: [bool; 6],
    /// C4: the storm judged (the ledger read against the sim).
    #[serde(default)]
    pub judged: bool,
    /// C5: the driver run on each road.
    #[serde(default)]
    pub roads: [bool; 2],
    /// C5: the two readings compared equal.
    #[serde(default)]
    pub readings_match: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor12ChamberProgress {
    #[serde(default = "floor12_unworked")]
    pub state: ChamberState,
    #[serde(default)]
    pub work: CellWork,
    #[serde(default)]
    pub hints_used: u8,
    #[serde(default)]
    pub facet: bool,
}
fn floor12_unworked() -> ChamberState {
    ChamberState::Unworked
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor12FoeProgress {
    #[serde(default)]
    pub exhibits: [bool; 3],
    /// The boot trial log, walked line by line in order.
    #[serde(default)]
    pub log: [bool; 5],
    /// The four parts assembled under one contract.
    #[serde(default)]
    pub parts: [bool; 4],
    /// A half-built dwelling offered and refused, exhibited.
    #[serde(default)]
    pub half_refused: bool,
    #[serde(default = "floor12_standing")]
    pub state: FoeState,
    #[serde(default)]
    pub gate_passed: bool,
    #[serde(default = "floor12_idle")]
    pub strike: StrikePhase,
    #[serde(default)]
    pub fallen_date: Option<String>,
}
fn floor12_standing() -> FoeState {
    FoeState::Standing
}
fn floor12_idle() -> StrikePhase {
    StrikePhase::Idle
}
impl Default for Floor12FoeProgress {
    fn default() -> Self {
        Self {
            exhibits: [false; 3],
            log: [false; 5],
            parts: [false; 4],
            half_refused: false,
            state: FoeState::Standing,
            gate_passed: false,
            strike: StrikePhase::Idle,
            fallen_date: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor12Progress {
    #[serde(default = "floor12_chambers")]
    pub chambers: Vec<Floor12ChamberProgress>,
    #[serde(default)]
    pub foe: Floor12FoeProgress,
    #[serde(default)]
    pub foe_hints_used: u8,
}
fn floor12_chambers() -> Vec<Floor12ChamberProgress> {
    (0..5)
        .map(|_| Floor12ChamberProgress {
            state: ChamberState::Unworked,
            work: CellWork::default(),
            hints_used: 0,
            facet: false,
        })
        .collect()
}
impl Floor12Progress {
    pub fn new() -> Self {
        Self {
            chambers: floor12_chambers(),
            foe: Floor12FoeProgress::default(),
            foe_hints_used: 0,
        }
    }
}
impl Default for Floor12Progress {
    fn default() -> Self {
        Self::new()
    }
}

impl Expedition {
    pub fn floor11_reachable(&self) -> bool {
        self.stairs_23() && self.floor2.foe.state == FoeState::Fallen
    }
    pub fn floor11_chambers_repaired(&self) -> usize {
        self.floor11
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }
    pub fn floor11_complete(&self) -> bool {
        self.floor11_chambers_repaired() == 5 && self.floor11.foe.state == FoeState::Fallen
    }
}

impl Expedition {
    /// Whether the Cell stands open: Stratum III entry
    /// (stairs_23) AND the Veilworks complete (SPEC §4
    /// Floor 12 — the contract's form governs over the
    /// brief's simpler floor5-only predicate).
    pub fn floor12_reachable(&self) -> bool {
        self.stairs_23() && self.floor5_complete()
    }
    pub fn floor12_chambers_repaired(&self) -> usize {
        self.floor12
            .chambers
            .iter()
            .filter(|c| c.state == ChamberState::Repaired)
            .count()
    }
    pub fn floor12_complete(&self) -> bool {
        self.floor12_chambers_repaired() == 5 && self.floor12.foe.state == FoeState::Fallen
    }
}

impl Expedition {
    /// Whether the Second Tongue's whole proof stands: five repairs,
    /// all diagnosed, three exhibits in sequence, the census and
    /// class and arrival exact, the die trials exact, and the table
    /// complete (the press accepts only the complete table).
    pub fn floor11_foe_proof(&self) -> bool {
        let f = &self.floor11.foe;
        self.floor11_chambers_repaired() == 5
            && (0..5).all(|c| self.floor11_diagnosed(c))
            && f.exhibits.iter().all(|v| *v)
            && crate::puzzles::foe_diagnosis_exact(
                f.census_count,
                &f.census_names,
                f.class_size,
                f.arrival,
            )
            && crate::puzzles::foe_trials_exact(&f.trials)
            && crate::puzzles::foe_table_exact(&f.table)
    }

    /// Whether the die trials stand walked: the filed totals match
    /// the C1 tables, both edge briefs included.
    pub fn floor11_foe_gate(&self) -> bool {
        crate::puzzles::foe_trials_exact(&self.floor11.foe.trials)
    }

    /// Exhibit one of the Second Tongue's three diagnosis exhibits,
    /// in sequence.
    pub fn floor11_foe_exhibit(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3 || self.floor11.foe.state == FoeState::Fallen {
            return Err(Refusal("No live exhibit at that index.".into()));
        }
        if self.floor11_chambers_repaired() != 5 {
            return Err(Refusal("Repair all five chambers first.".into()));
        }
        if index > 0 && !self.floor11.foe.exhibits[index - 1] {
            return Err(Refusal(format!(
                "First exhibit {}.",
                crate::content::F11_FOE_EXHIBITS[index - 1]
            )));
        }
        self.floor11.foe.exhibits[index] = true;
        Ok(crate::content::F11_FOE_EXHIBIT_TEXTS[index].into())
    }

    /// File the FOE proof: the Second Tongue stands exposed.
    pub fn floor11_foe_prove(&mut self) -> Result<String, Refusal> {
        if !self.floor11_foe_proof() {
            return Err(Refusal(
                "File all three ordered exhibits, the exact census, class, and \
                 arrival, the die trials, and the complete table after five repairs."
                    .into(),
            ));
        }
        if self.floor11.foe.state == FoeState::Standing {
            self.floor11.foe.state = FoeState::Exposed;
        }
        Ok(
            "The Second Tongue is EXPOSED: every destination is enumerated; no road is unnamed."
                .into(),
        )
    }

    /// Arm the strike once proof and trials stand complete.
    pub fn floor11_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        self.floor11.foe.gate_passed = self.floor11_foe_gate();
        if self.floor11.foe.state != FoeState::Exposed
            || !self.floor11_foe_proof()
            || !self.floor11_foe_gate()
        {
            return Err(Refusal(
                "The seal requires exposed proof and the die trials walked exactly.".into(),
            ));
        }
        self.floor11.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the Second Tongue falls.
    pub fn floor11_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor11.foe.strike != StrikePhase::Armed {
            return Err(Refusal("Press the proven seal first.".into()));
        }
        self.floor11_foe_arm_strike()?;
        self.floor11.foe.strike = StrikePhase::Idle;
        self.floor11.foe.state = FoeState::Fallen;
        self.floor11.foe.fallen_date = Some(date.into());
        if !self
            .codex
            .iter()
            .any(|s| s == crate::content::RUNESTONE_TEXT)
        {
            self.codex.push(crate::content::RUNESTONE_TEXT.into());
        }
        if !self.pack.iter().any(|s| s == "The Runesmith's Die") {
            self.pack.push("The Runesmith's Die".into());
        }
        Ok("The Second Tongue falls. The Runestone enters the codex; The Runesmith's Die enters the pack. Every road is named.".into())
    }

    /// How many of the Second Tongue's hint rungs have been read.
    pub fn floor11_foe_hints_used(&self) -> u8 {
        self.floor11.foe_hints_used
    }

    /// Read the next rung of the Second Tongue's ladder (the count
    /// is the ladder's memory, as on every floor).
    pub fn floor11_foe_view_hint(&mut self) {
        self.floor11.foe_hints_used = (self.floor11.foe_hints_used + 1).min(4);
    }
}

impl Expedition {
    /// Whether the Cell's whole proof stands: five repairs,
    /// all diagnosed (Chamber 1's diagnosis recomputed here
    /// is the poverty proof re-exhibited — its manifest
    /// reaches nothing past core), three exhibits in
    /// sequence, and the gate exact.
    pub fn floor12_foe_proof(&self) -> bool {
        let f = &self.floor12.foe;
        self.floor12_chambers_repaired() == 5
            && (0..5).all(|c| self.floor12_diagnosed(c))
            && f.exhibits.iter().all(|v| *v)
            && self.floor12_foe_gate()
    }

    /// Whether the gate accepts the dwelling: the boot
    /// trial log walked line by line, the four parts
    /// assembled under one contract, and a half offered and
    /// refused. Wholes only.
    pub fn floor12_foe_gate(&self) -> bool {
        let f = &self.floor12.foe;
        crate::puzzles::cell_gate_exact(&f.log, &f.parts, f.half_refused)
    }

    /// Exhibit one of the Cell's three diagnosis exhibits, in
    /// sequence.
    pub fn floor12_foe_exhibit(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 3 || self.floor12.foe.state == FoeState::Fallen {
            return Err(Refusal("No live exhibit at that index.".into()));
        }
        if self.floor12_chambers_repaired() != 5 {
            return Err(Refusal("Repair all five chambers first.".into()));
        }
        if index > 0 && !self.floor12.foe.exhibits[index - 1] {
            return Err(Refusal(format!(
                "First exhibit {}.",
                crate::content::F12_FOE_EXHIBITS[index - 1]
            )));
        }
        self.floor12.foe.exhibits[index] = true;
        Ok(crate::content::F12_FOE_EXHIBIT_TEXTS[index].into())
    }

    /// File the FOE proof: the Cell Without Windows stands
    /// exposed.
    pub fn floor12_foe_prove(&mut self) -> Result<String, Refusal> {
        if !self.floor12_foe_proof() {
            return Err(Refusal(
                "File all three ordered exhibits, walk the boot trial log, \
                 exhibit the half's refusal, and assemble the four parts \
                 after five repairs."
                    .into(),
            ));
        }
        if self.floor12.foe.state == FoeState::Standing {
            self.floor12.foe.state = FoeState::Exposed;
        }
        Ok(
            "The Cell Without Windows is EXPOSED: each half passed alone; the whole was never built."
                .into(),
        )
    }

    /// Arm the strike once proof and gate stand complete.
    pub fn floor12_foe_arm_strike(&mut self) -> Result<(), Refusal> {
        self.floor12.foe.gate_passed = self.floor12_foe_gate();
        if self.floor12.foe.state != FoeState::Exposed
            || !self.floor12_foe_proof()
            || !self.floor12_foe_gate()
        {
            return Err(Refusal(
                "The seal requires exposed proof and the boot trial log walked exactly.".into(),
            ));
        }
        self.floor12.foe.strike = StrikePhase::Armed;
        Ok(())
    }

    /// Confirm the strike: the Cell Without Windows falls.
    pub fn floor12_foe_confirm_strike(&mut self, date: &str) -> Result<String, Refusal> {
        if self.floor12.foe.strike != StrikePhase::Armed {
            return Err(Refusal("Press the proven seal first.".into()));
        }
        self.floor12_foe_arm_strike()?;
        self.floor12.foe.strike = StrikePhase::Idle;
        self.floor12.foe.state = FoeState::Fallen;
        self.floor12.foe.fallen_date = Some(date.into());
        if !self
            .codex
            .iter()
            .any(|s| s == crate::content::CELLSTONE_TEXT)
        {
            self.codex.push(crate::content::CELLSTONE_TEXT.into());
        }
        if !self.pack.iter().any(|s| s == "The Anchorite's Cell") {
            self.pack.push("The Anchorite's Cell".into());
        }
        Ok("The Cell Without Windows falls. The Cellstone enters the codex; The Anchorite's Cell enters the pack. What is built whole cannot be delivered in halves.".into())
    }

    /// How many of the Cell's hint rungs have been read.
    pub fn floor12_foe_hints_used(&self) -> u8 {
        self.floor12.foe_hints_used
    }

    /// Read the next rung of the Cell's ladder (the count is
    /// the ladder's memory, as on every floor).
    pub fn floor12_foe_view_hint(&mut self) {
        self.floor12.foe_hints_used = (self.floor12.foe_hints_used + 1).min(4);
    }
}

#[cfg(test)]
mod floor11_scaffolding_tests {
    use super::*;
    #[test]
    fn version_ten_loads_fresh_runes_preserving_earned_records() {
        let e =
            Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        old["version"] = serde_json::json!(10);
        old.as_object_mut().unwrap().remove("floor11");
        let loaded = Expedition::load_json(&old.to_string()).unwrap();
        assert_eq!(loaded.floor11, Floor11Progress::new());
        let saved: serde_json::Value = serde_json::from_str(&loaded.save_json().unwrap()).unwrap();
        assert_eq!(saved["version"], 12);
        for (key, value) in old.as_object().unwrap() {
            if key != "version" {
                assert_eq!(&saved[key], value, "{key}");
            }
        }
    }
    #[test]
    fn omitted_rune_fields_default_and_roundtrip() {
        let mut saved: serde_json::Value =
            serde_json::from_str(&Expedition::new().save_json().unwrap()).unwrap();
        for partial in [
            serde_json::json!({}),
            serde_json::json!({"chambers":[{},{},{},{},{}],"foe":{}}),
        ] {
            saved["floor11"] = partial;
            let e = Expedition::load_json(&saved.to_string()).unwrap();
            assert_eq!(e.floor11, Floor11Progress::new());
            assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        }
    }
    #[test]
    fn reachability_requires_each_independent_leg() {
        let mut e = Expedition::new();
        e.floor4.foe.state = FoeState::Fallen;
        e.floor5.foe.state = FoeState::Fallen;
        e.floor6.foe.state = FoeState::Fallen;
        e.floor7.foe.state = FoeState::Fallen;
        assert!(e.stairs_23());
        assert!(!e.floor11_reachable());
        e.floor2.foe.state = FoeState::Fallen;
        assert!(e.floor11_reachable());
        e.floor5.foe.state = FoeState::Standing;
        assert!(!e.floor11_reachable());
    }
    #[test]
    fn forged_scaffolding_and_future_writer_refuse() {
        for kind in 0..5 {
            let mut e = Expedition::new();
            match kind {
                0 => {
                    e.floor11.chambers.pop();
                }
                1 => e.floor11.chambers[0].state = ChamberState::Diagnosed,
                2 => e.floor11.chambers[0].facet = true,
                3 => e.floor11.foe.state = FoeState::Fallen,
                _ => e.floor11.chambers[0].hints_used = 5,
            }
            assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        }
        let mut v: serde_json::Value =
            serde_json::from_str(&Expedition::new().save_json().unwrap()).unwrap();
        v["version"] = serde_json::json!(13);
        assert_eq!(
            Expedition::load_json(&v.to_string()),
            Err(SaveError::FutureVersion { found: 13 })
        );
    }
}

impl Expedition {
    pub fn floor11_diagnosed(&self, index: usize) -> bool {
        let Some(p) = self.floor11.chambers.get(index) else {
            return false;
        };
        match index {
            0 => p.work.judged && crate::puzzles::rune_predictions_exact(&p.work.predictions),
            1 => crate::puzzles::rune_names_exact(&p.work.marks, p.work.capture_found),
            2 => p.work.judged && crate::puzzles::press_verdicts_exact(&p.work.verdicts),
            3 => crate::puzzles::derive_faces_exact(
                &p.work.derived,
                p.work.error_line,
                p.work.error_reason,
            ),
            4 => crate::puzzles::gallery_matches_exact(
                &p.work.matches,
                p.work.gentle_flagged,
                p.work.panic_flagged,
            ),
            _ => false,
        }
    }
    pub fn floor11_file_proof(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 5
            || !self.floor11_reachable()
            || (index > 0 && self.floor11.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "This proof is unavailable: open the floor and repair the prior chamber first."
                    .into(),
            ));
        }
        if !self.floor11_diagnosed(index) {
            return Err(Refusal(if index == 0 {
                "FIVE EXPANSION COUNTS mismatch: judge all five totals, including trailing marks and the empty page."
            } else if index == 1 {
                "OWNERSHIP MARKS + CAPTURE mismatch: mark every occurrence's resolved owner and select the single captured page."
            } else if index == 2 {
                "TRANSITION VERDICTS mismatch: judge all five proposals — buildable only when source and destination are in the census and no bound (source, input) pair is contradicted."
            } else if index == 3 {
                "DERIVATIONS + LOCATED ERROR mismatch: derive both owned shapes, and locate the refused shape's error — its line and its one true reason."
            } else {
                "MATCHES + FLAGS mismatch: match every exhibit to its plain-language line, flag the Gentle Total, and flag the die-panic."
            }.into()));
        }
        let p = &mut self.floor11.chambers[index];
        if p.state == ChamberState::Repaired {
            return Err(Refusal("Already repaired.".into()));
        }
        p.state = ChamberState::Diagnosed;
        Ok("Filed with Runesmith: the current work proves its claim.".into())
    }
    pub fn floor11_repair_chamber(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 5
            || !self.floor11_reachable()
            || !self.floor11_diagnosed(index)
            || (index > 0 && self.floor11.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "The seal sleeps: complete the ordered proof first.".into(),
            ));
        }
        let p = &mut self.floor11.chambers[index];
        if p.state != ChamberState::Diagnosed {
            return Err(Refusal(
                "File the proof before repairing; a repair cannot strike twice.".into(),
            ));
        }
        p.state = ChamberState::Repaired;
        p.facet = p.hints_used <= 3;
        Ok(if p.facet {
            "Repaired at full standard. A Runestone facet is earned."
        } else {
            "Repaired; the fourth hint named the seam, so no facet is earned."
        }
        .into())
    }
    pub fn floor11_reset_chamber(&mut self, index: usize) {
        if index >= 5 {
            return;
        }
        for p in self.floor11.chambers.iter_mut().skip(index) {
            p.work = RuneWork::default();
            p.state = ChamberState::Unworked;
            p.facet = false;
        }
        self.floor11.foe = Floor11FoeProgress::default();
    }
}

impl Expedition {
    pub fn floor12_diagnosed(&self, index: usize) -> bool {
        let Some(p) = self.floor12.chambers.get(index) else {
            return false;
        };
        match index {
            0 => crate::puzzles::cell_audit_exact(&p.work.audit) && p.work.ported,
            1 => crate::puzzles::cell_boot_exact(&p.work.boot, p.work.panic_walked),
            2 => {
                crate::puzzles::cell_door_exact(&p.work.ops, p.work.twin_failed, p.work.class_named)
            }
            3 => crate::puzzles::cell_storm_exact(&p.work.storm, p.work.judged),
            4 => crate::puzzles::cell_roads_exact(&p.work.roads, p.work.readings_match),
            _ => false,
        }
    }
    pub fn floor12_file_proof(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 5
            || !self.floor12_reachable()
            || (index > 0 && self.floor12.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "This proof is unavailable: open the floor and repair the prior chamber first."
                    .into(),
            ));
        }
        if !self.floor12_diagnosed(index) {
            return Err(Refusal(if index == 0 {
                "STORE AUDIT + PORT WALK mismatch: audit all six stores against their mechanisms — one secretly reaches for std — and run the port trial on the Cell."
            } else if index == 1 {
                "BOOT SEQUENCE + PANIC HANDLED mismatch: walk entry, greeting, and halt in order, then induce the panic the handler names and stops."
            } else if index == 2 {
                "REGISTER OPS + TWIN FAILURE + CLASS NAMED mismatch: walk the four touches in order until the real count reconciles, exhibit the caching twin's failure, and name the frozen class on the door's card."
            } else if index == 3 {
                "STORM LEDGER + ONE PRODUCER mismatch: walk the six beats in order and judge the ledger — complete, nothing lost, one producer at every beat."
            } else if index == 4 {
                "TWO ROADS + EQUAL READINGS mismatch: run the one driver on both roads and compare the readings."
            } else {
                "This trial awaits its commission: the Cell's proof cannot be filed yet."
            }.into()));
        }
        let p = &mut self.floor12.chambers[index];
        if p.state == ChamberState::Repaired {
            return Err(Refusal("Already repaired.".into()));
        }
        p.state = ChamberState::Diagnosed;
        Ok("Filed with Anchorite: the current work proves its claim.".into())
    }
    pub fn floor12_repair_chamber(&mut self, index: usize) -> Result<String, Refusal> {
        if index >= 5
            || !self.floor12_reachable()
            || !self.floor12_diagnosed(index)
            || (index > 0 && self.floor12.chambers[index - 1].state != ChamberState::Repaired)
        {
            return Err(Refusal(
                "The seal sleeps: complete the ordered proof first.".into(),
            ));
        }
        let p = &mut self.floor12.chambers[index];
        if p.state != ChamberState::Diagnosed {
            return Err(Refusal(
                "File the proof before repairing; a repair cannot strike twice.".into(),
            ));
        }
        p.state = ChamberState::Repaired;
        p.facet = p.hints_used <= 3;
        Ok(if p.facet {
            "Repaired at full standard. A Cellstone facet is earned."
        } else {
            "Repaired; the fourth hint named the seam, so no facet is earned."
        }
        .into())
    }
    pub fn floor12_reset_chamber(&mut self, index: usize) {
        if index >= 5 {
            return;
        }
        for p in self.floor12.chambers.iter_mut().skip(index) {
            p.work = CellWork::default();
            p.state = ChamberState::Unworked;
            p.facet = false;
        }
        self.floor12.foe = Floor12FoeProgress::default();
    }
}

#[cfg(test)]
mod floor11_step2_state_tests {
    use super::*;
    use crate::{content, puzzles};
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn first(e: &mut Expedition) {
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        e.floor11.chambers[0].work.judged = true;
        e.floor11_file_proof(0).unwrap();
        e.floor11_repair_chamber(0).unwrap();
    }
    #[test]
    fn partial_v11_work_defaults_capture_to_named_not_yet() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor11"]["chambers"][1]["work"] = serde_json::json!({"marks": [5,10,14,9]});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        assert_eq!(
            loaded.floor11.chambers[1].work.capture_found,
            content::RUNE_CAPTURE_NOT_YET
        );
        assert!(!loaded.floor11_diagnosed(1));
        assert_eq!(
            RuneWork::default().capture_found,
            content::RUNE_CAPTURE_NOT_YET
        );
    }
    #[test]
    fn ordered_proofs_roundtrip_and_fourth_hint_forfeits_only_its_facet() {
        let mut e = ready();
        first(&mut e);
        let p = &mut e.floor11.chambers[1];
        p.work.marks = content::RUNE_MARKS_KEY;
        p.work.capture_found = content::RUNE_CAPTURE_PAGE;
        p.hints_used = 4;
        e.floor11_file_proof(1).unwrap();
        e.floor11_repair_chamber(1).unwrap();
        assert!(e.floor11.chambers[0].facet);
        assert!(!e.floor11.chambers[1].facet);
        assert_eq!(e.floor11_chambers_repaired(), 2);
        assert!(!e.floor11_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        assert!(e.floor11_repair_chamber(1).is_err());
    }
    #[test]
    fn forged_proofs_order_facets_and_out_of_range_work_refuse_load() {
        let mut e = ready();
        first(&mut e);
        e.floor11.chambers[1].work.marks = content::RUNE_MARKS_KEY;
        e.floor11.chambers[1].work.capture_found = content::RUNE_CAPTURE_PAGE;
        e.floor11_file_proof(1).unwrap();
        e.floor11_repair_chamber(1).unwrap();
        for forge in 0..9 {
            let mut bad = e.clone();
            match forge {
                0 => bad.floor11.chambers[0].work.predictions[4] = 1,
                1 => bad.floor11.chambers[0].work.judged = false,
                2 => bad.floor11.chambers[1].work.marks[2] ^= 8,
                3 => bad.floor11.chambers[1].work.capture_found = content::RUNE_CAPTURE_NOT_YET,
                4 => bad.floor11.chambers[0].state = ChamberState::Unworked,
                5 => bad.floor11.chambers[1].hints_used = 4,
                6 => bad.floor11.chambers[2].state = ChamberState::Diagnosed,
                7 => bad.floor11.chambers[2].work.predictions[0] = 255,
                _ => bad.floor11.chambers[2].work.capture_found = 4,
            }
            assert!(
                Expedition::load_json(&bad.save_json().unwrap()).is_err(),
                "forge {forge}"
            );
        }
    }
    #[test]
    fn premature_unjudged_unreachable_and_invalid_index_proofs_refuse() {
        let mut e = ready();
        assert!(e.floor11_repair_chamber(0).is_err());
        assert!(e.floor11_file_proof(1).is_err());
        for i in [2, 4, 5, usize::MAX] {
            assert!(!e.floor11_diagnosed(i));
            assert!(e.floor11_file_proof(i).is_err());
            assert!(e.floor11_repair_chamber(i).is_err());
            e.floor11_reset_chamber(i);
        }
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        assert!(
            e.floor11_file_proof(0).is_err(),
            "prediction must be judged"
        );
        e.floor11.chambers[0].work.judged = true;
        e.floor2.foe.state = FoeState::Standing;
        assert!(e.floor11_file_proof(0).is_err());
        assert!(e.floor11_repair_chamber(0).is_err());
    }
}

#[cfg(test)]
mod floor11_step3_state_tests {
    use super::*;
    use crate::{content, puzzles};
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn first_two(e: &mut Expedition) {
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        e.floor11.chambers[0].work.judged = true;
        e.floor11_file_proof(0).unwrap();
        e.floor11_repair_chamber(0).unwrap();
        let p = &mut e.floor11.chambers[1];
        p.work.marks = content::RUNE_MARKS_KEY;
        p.work.capture_found = content::RUNE_CAPTURE_PAGE;
        e.floor11_file_proof(1).unwrap();
        e.floor11_repair_chamber(1).unwrap();
    }
    #[test]
    fn press_proof_repairs_in_order_and_roundtrips() {
        let mut e = ready();
        assert!(
            e.floor11_file_proof(2).is_err(),
            "prior chambers gate the press"
        );
        first_two(&mut e);
        e.floor11.chambers[2].work.verdicts = content::PRESS_VERDICTS;
        assert!(!e.floor11_diagnosed(2), "verdicts must be judged");
        assert!(e.floor11_file_proof(2).is_err());
        e.floor11.chambers[2].work.judged = true;
        assert!(e.floor11_diagnosed(2));
        e.floor11_file_proof(2).unwrap();
        e.floor11_repair_chamber(2).unwrap();
        assert_eq!(e.floor11_chambers_repaired(), 3);
        assert!(e.floor11.chambers[2].facet);
        assert!(!e.floor11_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn wrong_or_out_of_domain_press_work_cannot_prove_or_load() {
        let mut e = ready();
        first_two(&mut e);
        let mut wrong = content::PRESS_VERDICTS;
        wrong[3] = 0;
        e.floor11.chambers[2].work.verdicts = wrong;
        e.floor11.chambers[2].work.judged = true;
        assert!(!e.floor11_diagnosed(2));
        assert!(e.floor11_file_proof(2).is_err());
        let mut bad = e.clone();
        bad.floor11.chambers[2].work.verdicts[0] = 2;
        assert!(Expedition::load_json(&bad.save_json().unwrap()).is_err());
    }
    #[test]
    fn partial_v11_press_work_defaults_to_unjudged_zeros() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor11"]["chambers"][2]["work"] = serde_json::json!({});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        assert_eq!(loaded.floor11.chambers[2].work.verdicts, [0; 5]);
        assert!(!loaded.floor11.chambers[2].work.judged);
        assert!(!loaded.floor11_diagnosed(2));
    }
    fn first_three(e: &mut Expedition) {
        first_two(e);
        e.floor11.chambers[2].work.verdicts = content::PRESS_VERDICTS;
        e.floor11.chambers[2].work.judged = true;
        e.floor11_file_proof(2).unwrap();
        e.floor11_repair_chamber(2).unwrap();
    }
    #[test]
    fn derive_proof_repairs_in_order_and_roundtrips() {
        let mut e = ready();
        assert!(
            e.floor11_file_proof(3).is_err(),
            "prior chambers gate the die"
        );
        first_three(&mut e);
        let w = &mut e.floor11.chambers[3].work;
        w.derived = [true, true];
        w.error_line = content::DERIVE_ERROR_LINE;
        w.error_reason = content::DERIVE_ERROR_REASON;
        assert!(
            e.floor11_diagnosed(3),
            "the filed fields themselves are the proof — no judged flag"
        );
        e.floor11_file_proof(3).unwrap();
        e.floor11_repair_chamber(3).unwrap();
        assert_eq!(e.floor11_chambers_repaired(), 4);
        assert!(e.floor11.chambers[3].facet);
        assert!(!e.floor11_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn wrong_or_out_of_domain_derive_work_cannot_prove_or_load() {
        let mut e = ready();
        first_three(&mut e);
        let w = &mut e.floor11.chambers[3].work;
        w.derived = [true, false];
        w.error_line = content::DERIVE_ERROR_LINE;
        w.error_reason = content::DERIVE_ERROR_REASON;
        assert!(!e.floor11_diagnosed(3), "an un-derived shape fails");
        assert!(e.floor11_file_proof(3).is_err());
        e.floor11.chambers[3].work.derived = [true, true];
        e.floor11.chambers[3].work.error_line = 0;
        assert!(!e.floor11_diagnosed(3), "the beam's line is not the error");
        e.floor11.chambers[3].work.error_line = content::DERIVE_ERROR_LINE;
        e.floor11.chambers[3].work.error_reason = 2;
        assert!(!e.floor11_diagnosed(3), "a filed-name reason is not true");
        let mut bad = e.clone();
        bad.floor11.chambers[3].work.derived = [true, true];
        bad.floor11.chambers[3].work.error_reason = 4;
        assert!(Expedition::load_json(&bad.save_json().unwrap()).is_err());
        let mut bad_line = e.clone();
        bad_line.floor11.chambers[3].work.error_line = 3;
        assert!(Expedition::load_json(&bad_line.save_json().unwrap()).is_err());
    }
    #[test]
    fn partial_v11_derive_work_defaults_to_unfiled() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor11"]["chambers"][3]["work"] = serde_json::json!({});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        assert_eq!(loaded.floor11.chambers[3].work.derived, [false; 2]);
        assert_eq!(loaded.floor11.chambers[3].work.error_line, 0);
        assert_eq!(loaded.floor11.chambers[3].work.error_reason, 0);
        assert!(!loaded.floor11_diagnosed(3));
    }
}

#[cfg(test)]
mod floor11_gallery_state_tests {
    use super::*;
    use crate::{content, puzzles};
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn first_four(e: &mut Expedition) {
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        e.floor11.chambers[0].work.judged = true;
        e.floor11_file_proof(0).unwrap();
        e.floor11_repair_chamber(0).unwrap();
        let p = &mut e.floor11.chambers[1];
        p.work.marks = content::RUNE_MARKS_KEY;
        p.work.capture_found = content::RUNE_CAPTURE_PAGE;
        e.floor11_file_proof(1).unwrap();
        e.floor11_repair_chamber(1).unwrap();
        e.floor11.chambers[2].work.verdicts = content::PRESS_VERDICTS;
        e.floor11.chambers[2].work.judged = true;
        e.floor11_file_proof(2).unwrap();
        e.floor11_repair_chamber(2).unwrap();
        let p = &mut e.floor11.chambers[3];
        p.work.derived = [true, true];
        p.work.error_line = content::DERIVE_ERROR_LINE;
        p.work.error_reason = content::DERIVE_ERROR_REASON;
        e.floor11_file_proof(3).unwrap();
        e.floor11_repair_chamber(3).unwrap();
    }
    #[test]
    fn gallery_proof_repairs_in_order_and_roundtrips() {
        let mut e = ready();
        assert!(
            e.floor11_file_proof(4).is_err(),
            "prior chambers gate the gallery"
        );
        first_four(&mut e);
        assert_eq!(e.floor11_chambers_repaired(), 4);
        let p = &mut e.floor11.chambers[4];
        p.work.matches = content::GALLERY_MATCHES;
        p.work.gentle_flagged = true;
        p.work.panic_flagged = true;
        // The gallery's diagnosis carries no judged flag: matches + flags
        // alone prove the chamber (judged only displays the comparison).
        assert!(e.floor11_diagnosed(4));
        e.floor11_file_proof(4).unwrap();
        e.floor11_repair_chamber(4).unwrap();
        assert_eq!(e.floor11_chambers_repaired(), 5);
        assert!(e.floor11.chambers[4].facet);
        assert!(!e.floor11_complete(), "the FOE still stands");
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    #[test]
    fn wrong_or_out_of_domain_gallery_work_cannot_prove_or_load() {
        let mut e = ready();
        first_four(&mut e);
        {
            let p = &mut e.floor11.chambers[4];
            let mut wrong = content::GALLERY_MATCHES;
            wrong[0] = 0;
            p.work.matches = wrong;
            p.work.gentle_flagged = true;
            p.work.panic_flagged = true;
        }
        assert!(!e.floor11_diagnosed(4));
        assert!(e.floor11_file_proof(4).is_err());
        e.floor11.chambers[4].work.matches = content::GALLERY_MATCHES;
        e.floor11.chambers[4].work.panic_flagged = false;
        assert!(!e.floor11_diagnosed(4), "the panic flag is required");
        assert!(e.floor11_file_proof(4).is_err());
        let mut bad = e.clone();
        bad.floor11.chambers[4].work.matches[1] = 4;
        assert!(Expedition::load_json(&bad.save_json().unwrap()).is_err());
    }
    #[test]
    fn partial_v11_gallery_work_defaults_to_unmatched_unflagged() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor11"]["chambers"][4]["work"] = serde_json::json!({});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        assert_eq!(loaded.floor11.chambers[4].work.matches, [0; 4]);
        assert!(!loaded.floor11.chambers[4].work.gentle_flagged);
        assert!(!loaded.floor11.chambers[4].work.panic_flagged);
        assert!(!loaded.floor11_diagnosed(4));
    }
}
#[cfg(test)]
mod floor11_foe_state_tests {
    use super::*;
    use crate::{content, puzzles};

    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }

    fn repair_all(e: &mut Expedition) {
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        e.floor11.chambers[0].work.judged = true;
        e.floor11.chambers[1].work.marks = content::RUNE_MARKS_KEY;
        e.floor11.chambers[1].work.capture_found = content::RUNE_CAPTURE_PAGE;
        e.floor11.chambers[2].work.verdicts = content::PRESS_VERDICTS;
        e.floor11.chambers[2].work.judged = true;
        e.floor11.chambers[3].work.derived = [true, true];
        e.floor11.chambers[3].work.error_line = content::DERIVE_ERROR_LINE;
        e.floor11.chambers[3].work.error_reason = content::DERIVE_ERROR_REASON;
        e.floor11.chambers[4].work.matches = content::GALLERY_MATCHES;
        e.floor11.chambers[4].work.gentle_flagged = true;
        e.floor11.chambers[4].work.panic_flagged = true;
        for index in 0..5 {
            e.floor11_file_proof(index).unwrap();
            e.floor11_repair_chamber(index).unwrap();
        }
    }

    fn foe_ready(e: &mut Expedition) {
        for index in 0..3 {
            e.floor11_foe_exhibit(index).unwrap();
        }
        let f = &mut e.floor11.foe;
        f.census_count = content::FOE_CENSUS_COUNT;
        f.census_names = content::FOE_CENSUS_NAMES;
        f.class_size = content::FOE_CLASS_SIZE;
        f.arrival = content::FOE_ARRIVAL;
        f.trials = puzzles::rune_hashmark_totals();
        f.table = content::FOE_TABLE;
    }

    fn prepared() -> Expedition {
        let mut e = ready();
        repair_all(&mut e);
        foe_ready(&mut e);
        e
    }

    // validation: the default slate (table untouched, census empty,
    // arrival at a named keep) proves nothing and exhibits refuse
    // before the chambers are repaired.
    #[test]
    fn default_slate_proves_nothing() {
        let mut e = ready();
        assert_eq!(e.floor11.foe.table, [content::FOE_TABLE_UNSET; 3]);
        assert_eq!(puzzles::foe_table_missing(&e.floor11.foe.table), 3);
        assert!(!e.floor11_foe_proof());
        assert!(!e.floor11_foe_gate());
        assert!(e.floor11_foe_exhibit(0).is_err());
    }

    // validation: the three exhibits open only in sequence, after
    // all five chambers are repaired.
    #[test]
    fn exhibits_are_sequential() {
        let mut e = ready();
        repair_all(&mut e);
        assert!(e.floor11_foe_exhibit(1).is_err());
        let first = e.floor11_foe_exhibit(0).unwrap();
        assert!(first.contains("wax tablet"));
        assert!(e.floor11_foe_exhibit(2).is_err());
        e.floor11_foe_exhibit(1).unwrap();
        e.floor11_foe_exhibit(2).unwrap();
        assert!(e.floor11.foe.exhibits.iter().all(|v| *v));
    }

    // validation: the full proof exposes, arms, and fells the FOE;
    // stone and loot are recorded and the save round-trips.
    #[test]
    fn full_proof_exposes_arms_and_falls() {
        let mut e = prepared();
        assert!(e.floor11_foe_proof());
        assert!(e.floor11_foe_gate());
        e.floor11_foe_prove().unwrap();
        assert_eq!(e.floor11.foe.state, FoeState::Exposed);
        e.floor11_foe_arm_strike().unwrap();
        assert_eq!(e.floor11.foe.strike, StrikePhase::Armed);
        e.floor11_foe_confirm_strike("2026-11-14").unwrap();
        assert_eq!(e.floor11.foe.state, FoeState::Fallen);
        assert_eq!(e.floor11.foe.fallen_date.as_deref(), Some("2026-11-14"));
        assert!(e.codex.iter().any(|s| s == content::RUNESTONE_TEXT));
        assert!(e.pack.iter().any(|s| s == "The Runesmith's Die"));
        assert!(e.floor11_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }

    // adversarial: one unset cell refuses the proof — the press
    // accepts only the complete table.
    #[test]
    fn incomplete_table_refuses_proof() {
        let mut e = prepared();
        e.floor11.foe.table[2] = content::FOE_TABLE_UNSET;
        assert_eq!(puzzles::foe_table_missing(&e.floor11.foe.table), 1);
        assert!(!e.floor11_foe_proof());
        assert!(e.floor11_foe_prove().is_err());
    }

    // adversarial: filing the unreached keep D, or landing the
    // traveller at a named keep, each refuse the proof.
    #[test]
    fn wrong_census_or_arrival_refuses_proof() {
        let mut e = prepared();
        e.floor11.foe.census_names[2] = true;
        assert!(!e.floor11_foe_proof());
        e.floor11.foe.census_names[2] = false;
        e.floor11.foe.arrival = 0;
        assert!(!e.floor11_foe_proof());
    }

    // adversarial: forged FOE saves refuse to load — out-of-domain
    // filings, out-of-sequence exhibits, a gate claimed without the
    // trials, and a fall with no date.
    #[test]
    fn forged_foe_loads_refuse() {
        let mut e = prepared();
        e.floor11.foe.census_count = 9;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());

        let mut e = prepared();
        e.floor11.foe.table[0] = 9;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());

        let mut e = prepared();
        e.floor11.foe.trials[4] = 10;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());

        let mut e = prepared();
        e.floor11.foe.exhibits = [false, true, false];
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());

        let mut e = prepared();
        e.floor11.foe.trials = [0; 5];
        e.floor11.foe.gate_passed = true;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());

        let mut e = prepared();
        e.floor11.foe.state = FoeState::Fallen;
        assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
    }
}

#[cfg(test)]
mod floor12_scaffolding_tests {
    use super::*;
    // validation: a v11 save loads with the Cell fresh and every
    // older record preserved byte-for-byte.
    #[test]
    fn version_eleven_loads_fresh_cell_preserving_earned_records() {
        let e =
            Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        old["version"] = serde_json::json!(11);
        old.as_object_mut().unwrap().remove("floor12");
        let loaded = Expedition::load_json(&old.to_string()).unwrap();
        assert_eq!(loaded.floor12, Floor12Progress::new());
        let saved: serde_json::Value = serde_json::from_str(&loaded.save_json().unwrap()).unwrap();
        assert_eq!(saved["version"], 12);
        for (key, value) in old.as_object().unwrap() {
            if key != "version" {
                assert_eq!(&saved[key], value, "{key}");
            }
        }
    }
    // validation: omitted Cell fields default and roundtrip.
    #[test]
    fn omitted_cell_fields_default_and_roundtrip() {
        let mut saved: serde_json::Value =
            serde_json::from_str(&Expedition::new().save_json().unwrap()).unwrap();
        for partial in [
            serde_json::json!({}),
            serde_json::json!({"chambers":[{},{},{},{},{}],"foe":{}}),
        ] {
            saved["floor12"] = partial;
            let e = Expedition::load_json(&saved.to_string()).unwrap();
            assert_eq!(e.floor12, Floor12Progress::new());
            assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        }
    }
    // validation: reachability needs BOTH legs — Stratum III
    // entry and the Veilworks complete.
    #[test]
    fn reachability_requires_each_independent_leg() {
        let mut e = Expedition::new();
        e.floor4.foe.state = FoeState::Fallen;
        e.floor5.foe.state = FoeState::Fallen;
        e.floor6.foe.state = FoeState::Fallen;
        e.floor7.foe.state = FoeState::Fallen;
        for c in e.floor5.chambers.iter_mut() {
            c.state = ChamberState::Repaired;
        }
        assert!(e.stairs_23());
        assert!(e.floor5_complete());
        assert!(e.floor12_reachable());
        e.floor5.chambers[4].state = ChamberState::Unworked;
        assert!(!e.floor12_reachable(), "Veilworks incomplete bars the Cell");
        e.floor5.chambers[4].state = ChamberState::Repaired;
        e.floor7.foe.state = FoeState::Standing;
        e.floor6.foe.state = FoeState::Standing;
        assert!(!e.stairs_23());
        assert!(!e.floor12_reachable(), "Stratum III shut bars the Cell");
    }
    // adversarial: forged scaffolding refuses; a v13 writer is
    // refused by version, not by shape.
    #[test]
    fn forged_scaffolding_and_future_writer_refuse() {
        for kind in 0..5 {
            let mut e = Expedition::new();
            match kind {
                0 => {
                    e.floor12.chambers.pop();
                }
                1 => e.floor12.chambers[0].state = ChamberState::Diagnosed,
                2 => e.floor12.chambers[0].facet = true,
                3 => e.floor12.foe.state = FoeState::Fallen,
                _ => e.floor12.chambers[0].hints_used = 5,
            }
            assert!(Expedition::load_json(&e.save_json().unwrap()).is_err());
        }
        let mut v: serde_json::Value =
            serde_json::from_str(&Expedition::new().save_json().unwrap()).unwrap();
        v["version"] = serde_json::json!(13);
        assert_eq!(
            Expedition::load_json(&v.to_string()),
            Err(SaveError::FutureVersion { found: 13 })
        );
    }
}

#[cfg(test)]
mod floor12_step2_state_tests {
    use super::*;
    use crate::{content, puzzles};
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn first(e: &mut Expedition) {
        e.floor12.chambers[0].work.audit = content::CELL_AUDIT_KEY;
        e.floor12.chambers[0].work.ported = true;
        e.floor12_file_proof(0).unwrap();
        e.floor12_repair_chamber(0).unwrap();
    }
    // validation: a v11-era partial CellWork (watched only)
    // loads with the Step 2 fields defaulted and undiagnosed.
    #[test]
    fn partial_v12_work_defaults_step2_fields() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor12"]["chambers"][0]["work"] = serde_json::json!({"watched": true});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        let w = &loaded.floor12.chambers[0].work;
        assert!(w.watched);
        assert_eq!(w.audit, [0; 6]);
        assert!(!w.ported);
        assert_eq!(w.boot, [false; 3]);
        assert!(!w.panic_walked);
        assert!(!loaded.floor12_diagnosed(0));
        assert!(!puzzles::cell_audit_exact(&w.audit));
    }
    // validation: ordered proofs roundtrip; the fourth hint
    // forfeits only its own chamber's facet.
    #[test]
    fn ordered_proofs_roundtrip_and_fourth_hint_forfeits_only_its_facet() {
        let mut e = ready();
        first(&mut e);
        let p = &mut e.floor12.chambers[1];
        p.work.boot = [true, true, true];
        p.work.panic_walked = true;
        p.hints_used = 4;
        e.floor12_file_proof(1).unwrap();
        e.floor12_repair_chamber(1).unwrap();
        assert!(e.floor12.chambers[0].facet);
        assert!(!e.floor12.chambers[1].facet);
        assert_eq!(e.floor12_chambers_repaired(), 2);
        assert!(!e.floor12_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        assert!(e.floor12_repair_chamber(1).is_err());
    }
    // adversarial: forged proofs, order, facets, and
    // out-of-domain work refuse the load.
    #[test]
    fn forged_proofs_order_facets_and_out_of_domain_work_refuse_load() {
        let mut e = ready();
        first(&mut e);
        e.floor12.chambers[1].work.boot = [true, true, true];
        e.floor12.chambers[1].work.panic_walked = true;
        e.floor12_file_proof(1).unwrap();
        e.floor12_repair_chamber(1).unwrap();
        for forge in 0..8 {
            let mut bad = e.clone();
            match forge {
                0 => bad.floor12.chambers[0].work.audit[5] = 0,
                1 => bad.floor12.chambers[0].work.ported = false,
                2 => bad.floor12.chambers[1].work.boot = [true, false, true],
                3 => bad.floor12.chambers[1].work.panic_walked = false,
                4 => bad.floor12.chambers[0].state = ChamberState::Unworked,
                5 => bad.floor12.chambers[1].hints_used = 4,
                6 => bad.floor12.chambers[2].state = ChamberState::Diagnosed,
                _ => bad.floor12.chambers[2].work.audit[0] = 2,
            }
            assert!(
                Expedition::load_json(&bad.save_json().unwrap()).is_err(),
                "forge {forge}"
            );
        }
    }
    // adversarial: premature, unreachable, and invalid-index
    // proofs refuse; the audit without the port cannot file.
    #[test]
    fn premature_unwalked_unreachable_and_invalid_index_proofs_refuse() {
        let mut e = ready();
        assert!(e.floor12_repair_chamber(0).is_err());
        assert!(e.floor12_file_proof(1).is_err());
        for i in [2, 4, 5, usize::MAX] {
            assert!(!e.floor12_diagnosed(i));
            assert!(e.floor12_file_proof(i).is_err());
            assert!(e.floor12_repair_chamber(i).is_err());
            e.floor12_reset_chamber(i);
        }
        e.floor12.chambers[0].work.audit = content::CELL_AUDIT_KEY;
        assert!(e.floor12_file_proof(0).is_err(), "the port must be walked");
        e.floor12.chambers[0].work.ported = true;
        e.floor5.chambers[0].state = ChamberState::Unworked;
        assert!(!e.floor12_reachable());
        assert!(e.floor12_file_proof(0).is_err());
        assert!(e.floor12_repair_chamber(0).is_err());
    }
}

#[cfg(test)]
mod floor12_step3_state_tests {
    use super::*;
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn earn(e: &mut Expedition, index: usize) {
        let w = &mut e.floor12.chambers[index].work;
        match index {
            0 => {
                w.audit = crate::content::CELL_AUDIT_KEY;
                w.ported = true;
            }
            1 => {
                w.boot = [true; 3];
                w.panic_walked = true;
            }
            2 => {
                w.ops = [true; 4];
                w.twin_failed = true;
                w.class_named = true;
            }
            _ => {
                w.storm = [true; 6];
                w.judged = true;
            }
        }
        e.floor12_file_proof(index).unwrap();
        e.floor12_repair_chamber(index).unwrap();
    }
    fn through_three(e: &mut Expedition) {
        for i in 0..3 {
            earn(e, i);
        }
    }
    // validation: a partial CellWork loads with the Step 3
    // fields defaulted and undiagnosed.
    #[test]
    fn partial_v12_work_defaults_step3_fields() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor12"]["chambers"][2]["work"] =
            serde_json::json!({"ops": [true, true, false, false]});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        let w = &loaded.floor12.chambers[2].work;
        assert_eq!(w.ops, [true, true, false, false]);
        assert!(!w.twin_failed);
        assert!(!w.class_named);
        assert_eq!(w.storm, [false; 6]);
        assert!(!w.judged);
        assert!(!loaded.floor12_diagnosed(2));
        assert!(!loaded.floor12_diagnosed(3));
    }
    // validation: ordered proofs through C4 roundtrip; the
    // fourth hint forfeits only C4's facet.
    #[test]
    fn ordered_proofs_through_storm_roundtrip_and_facet_forfeit() {
        let mut e = ready();
        through_three(&mut e);
        e.floor12.chambers[3].hints_used = 4;
        earn(&mut e, 3);
        assert!(e.floor12.chambers[2].facet);
        assert!(!e.floor12.chambers[3].facet);
        assert_eq!(e.floor12_chambers_repaired(), 4);
        assert!(!e.floor12_complete());
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
        assert!(e.floor12_repair_chamber(3).is_err());
    }
    // adversarial: forged door and storm work refuses the
    // load — each filed truth is recomputed.
    #[test]
    fn forged_door_and_storm_work_refuse_load() {
        let mut e = ready();
        through_three(&mut e);
        earn(&mut e, 3);
        for forge in 0..7 {
            let mut bad = e.clone();
            match forge {
                0 => bad.floor12.chambers[2].work.ops[3] = false,
                1 => bad.floor12.chambers[2].work.twin_failed = false,
                2 => bad.floor12.chambers[2].work.class_named = false,
                3 => bad.floor12.chambers[3].work.storm[5] = false,
                4 => bad.floor12.chambers[3].work.judged = false,
                5 => bad.floor12.chambers[2].state = ChamberState::Unworked,
                _ => bad.floor12.chambers[4].state = ChamberState::Diagnosed,
            }
            assert!(
                Expedition::load_json(&bad.save_json().unwrap()).is_err(),
                "forge {forge}"
            );
        }
    }
    // adversarial: C4 cannot file before C3, and an
    // unjudged storm cannot file at all.
    #[test]
    fn premature_and_unjudged_proofs_refuse() {
        let mut e = ready();
        earn(&mut e, 0);
        earn(&mut e, 1);
        e.floor12.chambers[3].work.storm = [true; 6];
        e.floor12.chambers[3].work.judged = true;
        assert!(e.floor12_file_proof(3).is_err(), "prior chamber first");
        earn(&mut e, 2);
        e.floor12.chambers[3].work.judged = false;
        assert!(!e.floor12_diagnosed(3));
        assert!(e.floor12_file_proof(3).is_err(), "the storm must be judged");
        assert!(e.floor12_repair_chamber(3).is_err());
    }
}

#[cfg(test)]
mod floor12_step4_state_tests {
    use super::*;
    fn ready() -> Expedition {
        Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap()
    }
    fn earn(e: &mut Expedition, index: usize) {
        let w = &mut e.floor12.chambers[index].work;
        match index {
            0 => {
                w.audit = crate::content::CELL_AUDIT_KEY;
                w.ported = true;
            }
            1 => {
                w.boot = [true; 3];
                w.panic_walked = true;
            }
            2 => {
                w.ops = [true; 4];
                w.twin_failed = true;
                w.class_named = true;
            }
            3 => {
                w.storm = [true; 6];
                w.judged = true;
            }
            _ => {
                w.roads = [true; 2];
                w.readings_match = true;
            }
        }
        e.floor12_file_proof(index).unwrap();
        e.floor12_repair_chamber(index).unwrap();
    }
    fn earn_all(e: &mut Expedition) {
        for i in 0..5 {
            earn(e, i);
        }
    }
    fn fall_foe(e: &mut Expedition) {
        for i in 0..3 {
            e.floor12_foe_exhibit(i).unwrap();
        }
        e.floor12.foe.log = [true; 5];
        e.floor12.foe.parts = [true; 4];
        e.floor12.foe.half_refused = true;
        e.floor12_foe_prove().unwrap();
        e.floor12_foe_arm_strike().unwrap();
        e.floor12_foe_confirm_strike("2026-11-15").unwrap();
    }
    // validation: partial v12 records load with the Step 4
    // fields defaulted — C5 work and the foe filings.
    #[test]
    fn partial_v12_records_default_step4_fields() {
        let e = ready();
        let mut v: serde_json::Value = serde_json::from_str(&e.save_json().unwrap()).unwrap();
        v["floor12"]["chambers"][4]["work"] = serde_json::json!({"roads": [true, false]});
        v["floor12"]["foe"] = serde_json::json!({"exhibits": [false, false, false]});
        let loaded = Expedition::load_json(&v.to_string()).unwrap();
        let w = &loaded.floor12.chambers[4].work;
        assert_eq!(w.roads, [true, false]);
        assert!(!w.readings_match);
        assert!(!loaded.floor12_diagnosed(4));
        let f = &loaded.floor12.foe;
        assert_eq!(f.exhibits, [false; 3]);
        assert_eq!(f.log, [false; 5]);
        assert_eq!(f.parts, [false; 4]);
        assert!(!f.half_refused);
        assert!(!loaded.floor12_foe_gate());
    }
    // validation: the whole floor completes at state level
    // and roundtrips byte-stably.
    #[test]
    fn full_floor_completes_and_roundtrips() {
        let mut e = ready();
        earn_all(&mut e);
        fall_foe(&mut e);
        assert!(e.floor12_complete());
        assert!(e.codex.iter().any(|s| s == crate::content::CELLSTONE_TEXT));
        assert!(e.pack.iter().any(|s| s == "The Anchorite's Cell"));
        assert_eq!(e.floor12.foe.fallen_date.as_deref(), Some("2026-11-15"));
        assert_eq!(Expedition::load_json(&e.save_json().unwrap()).unwrap(), e);
    }
    // adversarial: forged foe filings refuse the load —
    // every filed truth is recomputed.
    #[test]
    fn forged_foe_filings_refuse_load() {
        let mut e = ready();
        earn_all(&mut e);
        fall_foe(&mut e);
        for forge in 0..7 {
            let mut bad = e.clone();
            match forge {
                0 => bad.floor12.foe.log[4] = false,
                1 => bad.floor12.foe.parts[0] = false,
                2 => bad.floor12.foe.half_refused = false,
                3 => bad.floor12.foe.exhibits[2] = false,
                4 => bad.floor12.foe.gate_passed = false,
                5 => bad.floor12.chambers[4].work.readings_match = false,
                _ => bad.floor12.chambers[4].work.roads[1] = false,
            }
            assert!(
                Expedition::load_json(&bad.save_json().unwrap()).is_err(),
                "forge {forge}"
            );
        }
    }
    // adversarial: the foe cannot be proven or struck early —
    // exhibits, gate pieces, and chambers each refuse.
    #[test]
    fn premature_foe_steps_refuse() {
        let mut e = ready();
        assert!(e.floor12_foe_exhibit(0).is_err(), "chambers first");
        earn_all(&mut e);
        assert!(e.floor12_foe_exhibit(1).is_err(), "exhibits in sequence");
        e.floor12_foe_exhibit(0).unwrap();
        e.floor12_foe_exhibit(1).unwrap();
        e.floor12_foe_exhibit(2).unwrap();
        assert!(e.floor12_foe_prove().is_err(), "no gate yet");
        e.floor12.foe.log = [true; 5];
        e.floor12.foe.parts = [true; 4];
        assert!(e.floor12_foe_prove().is_err(), "the half must be refused");
        assert!(e.floor12_foe_arm_strike().is_err());
        e.floor12.foe.half_refused = true;
        e.floor12_foe_prove().unwrap();
        assert_eq!(e.floor12.foe.state, FoeState::Exposed);
    }
}

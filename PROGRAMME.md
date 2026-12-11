# Chamber Battle Programme — the chamber redone as turn-based battle

**Ruling (v1).** Owner, 2026-11-18 12:15 PST: *"the chamber needs to
be redone to the dynamic battle rpg system with the complete removal
of the cream blocks."* Both cream blocks go, on every chamber: the
right-hand cream working panel (`rects::PANEL`, `pal.panel`) and the
in-room cream plate (the mechanism face in
`scene::build_stage_mechanism`).

**Ruling (v2, superseding v1's fight layer).** Owner, 2026-11-18
15:57 PST, judging the v1 pilot's verdict pack: *"they should be
fighting actual enemy monsters — and using turn based combat."*
Owner, 2026-11-18 16:00 PST, ruling the design's centre: *"it should
be turn based and there are different actions per character that
have rust snippets — with better code doing more effective damage
to each monster attack, or healing a party — with the option to
also write in as high risk high reward impact."*

**Superseded.** V1 of this programme (commit `fdc9e61`, pilot
`317ec0b`) made each chamber a **case**: the proof itself as
opponent, the ward derived from unsatisfied proof elements, judged
acts as `RefereeCase` events on the FOE engine's real-time beats.
The Owner sent it back at the verdict pack: the abstraction was
Pax's, and it is the wrong shape. What v1 built that **survives**
(§7): the cream removal, the stations standing in the room, the
stage hit-map registration and its round-trip law, the additive
save discipline, the verdict-pack discipline. What is **replaced**:
the whole CaseRecord fight layer — derived ward, case state,
judged-act combat events, case beats. It is removed, not left wired
in dead (§8).

**Ruling (v2.1, presentation only — mechanics unchanged).**
Owner, 2026-11-18 17:37 PST, judging the v2 pilot's first frame:
*"so theres no actual monsters there and its not in a separate
rpg battle mode so please fix that"*. Two failures, both
presentational: (1) the v2 monsters were HP/intent readouts on
cards in the room — no drawn creatures; (2) the fight ran as an
overlay inside the room — not a separate battle scene. §13
records the fix. The mechanics of §§1–6, the save discipline of
§8 and the Judged treatment of §2 stand untouched; where §13
contradicts §7/§11, §13 governs.

**Branch.** `local/chamber-battle-20261118` from the boundaries
commit `1198476`. Local-only, never pushed. **Status:** v2 design
lands with this document; the v2 re-pilot (Floor 1 Chamber 1) lands
with it; Rungs 2–13 are re-specified under v2, not built.

---

## 0. Ground truth (verified against the code, 2026-11-18)

V1's §0 census holds and is not repeated. The v2 facts:

- **The shipped game already contains this ruling's mechanism, at
  FOE scale.** The FOE fights take *player-written Rust*: an
  in-game editor holds a draft (`editor_code`, seeded from
  `GATE_SCAFFOLD`); `El::RunGate` files it; the shell runs
  `gate::run_gate` on a thread — a real cargo project in a scratch
  directory, a hidden test suite (half validation, half
  adversarial), then `cargo clippy --all-targets -- -D warnings`;
  the `GateReport` returns and `combat::strike_for_gate` translates
  it into ward damage (pass 40, lantern-fail 20, glancing 5,
  bonuses to a 60 cap). Floor 1's own intro text says it: *"Prove
  its plan broken, write the Hoard that should replace it, and
  strike."* V2 generalizes this shipped pattern from three FOE
  gates to chamber encounters. It invents no judging machinery.
- **Canon party shape.** FULL-DESIGN §1.2: exploration is
  *party-of-one* — the delver-cartographer alone. The only other
  characters in a chamber are its **keeper**, standing at their
  post in the room (Floor 1: **the Oathwarden**, `KEEPER_NAME`),
  and FULL-DESIGN gives the character arcs to the keepers. §1 of
  this programme composes the fight party from exactly those two.
- **A canon tension, recorded, not hidden.** FULL-DESIGN's risk
  table (§8) says the game forbids "text input of code" (§1.2,
  §2.4). The shipped build already departed from that line at the
  FOE gates (editor drafts and real gate runs are shipped,
  gated, and probe-pinned), and the Owner's 16:00 ruling orders
  code-bearing actions in chambers explicitly. V2 follows the
  shipped build and the Owner's ruling; the §2.4 line is flagged
  here for a canon amendment at the Owner's word. Nothing in v2
  touches the FOE gates themselves.
- **Turn-based has a determinism dividend.** The FOE layer's beats
  are wall-clock display ticks (0.5 s), frozen during gate runs
  because "cargo's duration costs 0 ticks on every machine"
  (`combat.rs`). A turn-based fight removes the clock entirely:
  nothing in a chamber encounter advances except on a filed
  action. An idle chamber is a still chamber — which is also what
  keeps the core probe byte-identical (§9).

## 1. What a chamber fight is

A chamber's flawed mechanism is **held by monsters** — creatures of
the chamber's own failure class, standing in the room. The party
fights them in turns, with code.

- **Party: the delver and the chamber's keeper.** Two characters,
  each with their own poise (fight-local health, as `POISE_MAX`
  already scopes it: "there is deliberately no campaign health"),
  their own action set, and their own snippet drafts. The keeper
  fights beside the delver in their own chamber — the custodian
  defending their room — and a different keeper, with different
  actions, waits on every floor. Exploration stays party-of-one;
  the fight party is the room's company.
- **Monsters: actual enemy monsters, authored per chamber.** A
  chamber's encounter is a content row (`CHAMBER_ENCOUNTERS`):
  one to three monsters, each with a name from the chamber's
  failure-class texture, hit points, and one attack (name +
  poise damage). Floor 1 Chamber 1 (failure class #12, *The Plank
  Promised Twice*): **the Second Holder** (60 HP; *Double Grip*,
  12) — a vault-hollow still gripping a saw that was given to
  another — and **the Tallier's Echo** (40 HP; *Recount*, 8) — a
  copy that counts itself twice. Later rungs author each
  chamber's row from its own texture under the same rule: the
  monsters are what the chamber's flaw looks like with a body.
- **Turn structure.** A **round**: each living party character
  acts once, in either order (the player chooses; an acted
  character's buttons dim). Then each living monster acts once,
  in authored order. Then the next round begins. No initiative
  roll, no clock, no randomness — the estate's fights are
  deterministic, and a recorded fight replays exactly.
- **Monster intent, telegraphed.** Before the party acts, each
  monster's intent stands on its card: what it will do and to
  whom. Target rule (deterministic, stated on the card): *a
  monster answers the character who most recently damaged it;
  if none has, it strikes the delver.* Intent is recomputed at
  each round's start and changes only by that rule. A monster
  whose target falls turns on the other character.
- **Win:** every monster at 0 HP. The room clears; §6 governs
  what that opens.
- **Lose (Dynamic only):** both characters at 0 poise — the
  party is **driven back** to the floor hub, in the FOE layer's
  own shape: the encounter resets whole (monsters and party at
  full, round 0, write-ins restored), the party's snippet
  **drafts are kept** (the FOE rule: the draft survives every
  verdict), a defeat is recorded on the encounter, and **no
  solving progress is ever spent** — the proof state is not the
  fight's to touch. **Withdraw** (a fight-level button where
  Reset stands) leaves the same way without the defeat record.
- **No other basics.** Beyond snippet actions and the write-in,
  exactly one non-code act: **Hold** — pass the character's
  turn and recover 4 poise. Justification: a turn must always
  be passable (a character whose code the player does not want
  to file this round cannot be forced to file it), and Hold is
  that pass, priced as a breather rather than a free heal
  (4 ≪ any mend tier).

## 2. The Judged/Dynamic question — answered for v2

V1's layering stands, restated in turn terms. The presentation —
monsters in the room, the turn-based fight, snippet actions, the
write-in — is **mode-independent**: every chamber, both modes,
because the ruling names one chamber system. The **economy** is
Dynamic-only, exactly as the FOE layer already scopes it ("Judged
removes even the economy of it"):

- **Dynamic (default; new saves start here, DP-1):** the full
  fight — poise, monster damage, drive-back, write-in backlash.
- **Judged:** *no beats, no ward, no poise* honoured as **no
  player-side economy**. Turns still alternate and monsters
  still take theirs, but a monster's blow in Judged is a verdict,
  not a cost: it is written to the fight log and deals no poise
  damage; the party cannot be driven back; backlash (§4) is
  inert. Monster HP remains in both modes — it is the fight's
  progress, as v1's struck elements were shown in Judged — and
  poise is displayed but can only be spent by nothing and
  restored by mends, so a Judged fight is the fight's shape
  with the stakes removed, exactly what a Judged FOE fight is.
  The alternative reading (the whole fight exists only in
  Dynamic) would put two different chambers in the two modes;
  the ruling's "the chamber needs to be redone" names one.

## 3. Snippet actions — per character, graded by real gates

### 3.1 An action

Each character has authored actions (`CHAMBER_ACTIONS`, per
chamber). An action is:

- a **name** and a **kind**: *Strike* (damage one monster) or
  *Mend* (healing to one party member);
- a **base effect** (§5);
- a **snippet**: a small pure Rust function, the character's own
  draft of the move, seeded into the in-game editor when the
  action is chosen. The seeded draft is *honest but flawed* —
  it compiles and passes some of its contract, and stands below
  the top tier (a lantern refuses it, or an adversarial case
  fails). Firing it unedited is legal and lands its authored
  tier; **editing it toward correctness and cleanliness is how
  the player makes the character stronger.** Drafts persist per
  action in the save (§8) — a player's improved snippet is
  theirs, kept across sessions and defeats;
- a **contract suite**: hidden tests, half validation and half
  adversarial, in the estate's standing split — the same
  discipline as the FOE gates' suites.

The pilot's four (Floor 1 Chamber 1; the floor's lesson is
ownership, and every contract is that lesson as a function):

| Actor | Action | Kind | Base | The snippet's contract |
|---|---|---|---|---|
| Delver | One Holder | Strike | 40 | `promised_twice(plan) -> Vec<u32>`: the items promised to more than one distinct holder |
| Delver | Return to the Ledger | Mend | 30 | `due_back(loans, day) -> Vec<u32>`: the loans whose term has run out by `day` |
| Oathwarden | The Audit | Strike | 30 | `first_unbalanced(columns) -> Option<usize>`: the first column whose entries do not sum to zero |
| Oathwarden | Copies Cost Nothing | Mend | 40 | `copies_for(requests, copiable) -> Vec<u32>`: every request for a copiable thing, copied freely, in order |

The delver strikes harder; the keeper mends harder. Later rungs
author each chamber's sets in its floor's idiom — a keeper's
actions are that keeper's craft, which is what "different actions
per character" compounds into across twelve floors.

### 3.2 Filing and grading — the runtime mechanism

Filing an action is the FOE gate's own flow, at snippet scale:

1. The player picks the action (and its target: a monster card
   for a strike, a party card for a mend). The action's draft
   opens in the **existing editor overlay**; the player edits
   or not, then presses **File the action**.
2. The shell runs the gate on its thread (`IoRequest::RunSnippet`
   → `gate::run_snippet`): the draft is assembled into a scratch
   cargo project under the same OS-boundary discipline as every
   gate (separate argv, drained capped output, deadline with
   process-group kill, `#![forbid(unsafe_code)]` prepended,
   64 KiB draft bound), and judged by **three lanterns** — the
   dialect's standing checks (§2.1 of the design: formatting,
   lint, tests): `cargo test` against the action's contract
   suite, `cargo clippy --all-targets -- -D warnings`, and
   `cargo fmt --check`. The verdict is a `GateReport`, the
   shipped type, unmodified.
3. The tier is read off the report by one pure function
   (`battle::tier_of`), mirroring `strike_for_gate` branch for
   branch:

   | Tier | Report | Effect |
   |---|---|---|
   | **Full** | tests pass, clippy clean, fmt clean | base |
   | **Lantern** | tests pass; a lantern refuses | base / 2 |
   | **Glancing** | some tests pass (run > 0, not all) | 5 |
   | **Failed** | no compile, timeout, or no test stands | 0 — the turn is spent |

4. **Clean bonus:** the encounter's first Full-tier effect
   carries +15 (the FOE layer's `BONUS_CLEAN`, at chamber
   scale), once; a write-in backlash or a fallen character
   forfeits it first.

Determinism: the same draft against the same suite yields the
same report fields, and only the report's discrete fields —
never a duration, never a string — enter the fight math. A gate
run's wall-clock cost is real (seconds, on a tiny crate) and is
the shipped FOE pattern's known price; the fight simply waits,
as a turn-based fight can. **This is the whole mechanism: no
embedded interpreter, no probabilistic judging, no LLM anywhere
near the shipped game.**

### 3.3 What the pilot implements vs later rungs

Pilot: the four actions above, one encounter, the full
file→grade→effect loop in both shells, drafts persisted.
Later rungs: more actions per character (a third action per
keeper is Rung 2's question), per-floor snippet idioms, and —
only if filing latency proves out in play — a pre-warmed
scratch target directory (named here as the known lever; not
built speculatively).

## 4. The write-in — high risk, high reward

On their turn, either character may **write in** instead of
firing an authored action: **once per character per encounter.**

- The editor opens on the write-in contract, stated on its
  face: write `pub fn improvise(power: u16) -> u16` — return
  the percentage of the write-in base (50) the blow or mend
  should carry. The player also chooses the write-in's kind
  and target (strike a monster / mend an ally) when filing.
- The hidden suite grades it as an action (§3.2), and checks
  the contract's properties: it compiles; it returns at
  least 100 on the validation powers; it never panics on the
  adversarial powers (0, 1, `u16::MAX` — overflow is a panic
  in the gate's debug profile, and a panic is a failed test);
  it never returns more than **400** on any power the suite
  probes — *the vault honours at most fourfold; a claim past
  that is unbalanced and the ledger refuses it whole.*
- **Reward:** the filed value at the contract's power (25) is
  read from a bounded value run and applied: effect = 50 ×
  value% — up to **200**, four times the strongest authored
  base, deliberately past the FOE layer's 60 strike cap (the
  cap is a FOE-gate rule; the write-in's ceiling is its own
  contract's 400). Tier still applies: Lantern tier halves the
  payout; Glancing pays 5; the clean bonus does not ride a
  write-in.
- **Risk — the named cost of a failed write-in** (no compile,
  timeout, a panicking or refused suite, a value past the
  cap): **backlash.** The author takes **20 poise** damage,
  and **every living monster immediately takes a free act**
  against its current target. In Judged the backlash is inert
  (no poise economy, §2) — the write-in is spent and the
  failure stands in the log; that asymmetry is Judged's
  definition, not an oversight.

## 5. Numbers

- Party poise: 100 each (the FOE layer's `POISE_MAX`).
- Monster HP (Floor 1 scale): 40–60; encounter total ≈ 100 —
  two to three Full-tier strikes, or a longer fight of edited
  and unedited filings. Deeper floors scale by authored rows,
  as FOE wards do.
- Bases: strikes 30–40, mends 30–40 (§3.1); glancing flat 5;
  clean bonus +15 once; Hold +4.
- Monster attacks (Floor 1): 8–12 poise. A party that files
  carelessly can be driven back; a party that files its
  seeded drafts unedited wins slowly and heals through the
  keeper — the intended first-fight shape.
- Write-in: base 50, value cap 400% → 200; backlash 20.

## 6. The proof — the programme's proposal

**Proposal: the fight gates the proof.** While any monster
stands, the chamber's stations are barred — not laid out, not
accepted; the room is held. Victory clears the room, the
stations open, and the proof is performed exactly as v1 built
it (stations in the room, `file_proof`, the STRIKE seal,
Diagnosed → Repaired), unchanged in every particular.

Reasoning, from the Owner's words and canon:

- The rulings describe **how chambers fight**; neither says
  the proof dies. The 12:15 ruling's scope was the battle redo
  and the cream; the 16:00 ruling specifies combat's centre
  (turns, per-character snippets, the write-in). Reading them
  to abolish the proof would delete sixty authored puzzles on
  an inference.
- Canon makes the proof the chamber's identity: *"a floor is
  finished when its proof is produced, and not before"*
  (FULL-DESIGN §1.8); the core loop is diagnose → assemble the
  proof → strike the repair (§1.6), at chamber scale and FOE
  scale alike. A chamber whose fight *replaced* its proof
  would break the loop's rhyme with its own floor's FOE.
- The fight is not alien to the proof: it is fought **with
  the floor's own lesson, written as code** (§3.1) — the
  chamber's second teacher, standing in front of the first.

**Flagged for the Owner's judgement with the re-pilot pack.**
The gate point is one seam (stations barred while the
encounter stands). If the Owner rules victory-repairs or an
interleaved fight/proof instead, later rungs move that seam;
the encounter layer does not change. The pilot builds the
gates-the-proof shape and the pack is judged against it.

## 7. Presentation — what v1 built that stands

- **Cream:** gone, and stays gone. The panel and the plate do
  not return in any mode or state. The mechanism's face stays
  the pilot's dark slate; v1's case pips/tracks on it are
  removed (they displayed case state; there is no case state).
- **Stations:** v1's room stations, geometry, hit-map
  registration and round-trip law stand verbatim — they are
  the proof's body, and §6 keeps them behind the fight.
- **The fight's body (new):** in the room, at design geometry
  (§11): the monsters as dark cards standing on the room's
  west floor (name, HP track, intent line); the party's cards
  below them (name, poise track, acted dimming); the battle
  band where the proof band stood (round, and the fight's last
  events in words); two action rows on the south floor — one
  per character, labelled — carrying Strike / Mend / Write-in
  / Hold buttons; Withdraw at the room's north-east, where
  Reset stands after victory. The editor overlay is the
  shipped one; its File button reads *File the action* while
  a snippet filing is pending, and its draft is the action's.
- **Stage hit map:** while the encounter stands, the chamber's
  hits are the battle stations (monster cards, party cards,
  action buttons, withdraw) registered by the pilot's own law
  (design rect through the chamber camera's inverse, core =
  design centre); once it falls, the station hits return.
  §9 records the probe consequence.
- **TUI:** the chamber screen carries the battle block (party,
  monsters, intents, round, the fight log's tail) while the
  encounter stands, and the action rows as labelled elements;
  the v1 case line is replaced by it. After victory the TUI
  is the pilot's.

## 8. Save format — the case record is replaced

- `SaveFile.cases: CaseRecord` is **removed**, and in its
  place, at the same position after `combat`:
  `battles: BattleRecord` — sixty `EncounterState`s under the
  identical discipline: `#[serde(default =
  "battle_record_at_rest", skip_serializing_if =
  "battle_record_is_pristine")]`. An encounter at rest is the
  authored fresh encounter (monsters and party at full, round
  0, not won, no write-in spent, drafts at their scaffolds,
  log at its authored opening). **A save with no battle
  progress is byte-for-byte the pre-programme save; version
  stays 12.**
- An `EncounterState` carries: monster HPs (≤ 3), party
  poise (2), round, won, defeats, write-ins spent (2),
  clean-bonus standing, acted-this-round (2), the per-action
  drafts (2 actors × strike/mend/write-in, each bounded by
  the gate's 64 KiB), and a bounded fight log (24 lines, the
  oldest fall away — the transcript discipline, in words the
  shells can draw verbatim).
- **Migration: none is owed.** The v1 pilot never shipped —
  it exists only on this local branch and in gate scratch.
  A pilot-era save carrying a `cases` field is refused by
  `deny_unknown_fields`, as any unknown field is; a pilot-era
  save without case progress has no such field and loads
  whole. Shipped (pre-programme) saves load whole: their
  missing `battles` defaults to the at-rest record. A load
  never invents fight state: the round trip stays
  byte-identical for every save, and `reset_chamber` restores
  the chamber's encounter to rest with its work, as v1's did.
- **Removed with the case layer:** `CaseRecord` and its serde
  helper, `sync_case_ward`, `content::case_behaviour`, the
  `case_*` state seams and beat update, the judged-act call
  sites, the mechanism face's case display, the TUI case
  line, and the case-only element helpers in `puzzles.rs`
  (the judges themselves are untouched — they are the proof).
  The FOE engine (`FightState`, `apply_event`, `strike_for_gate`)
  is untouched: it was never the case layer's to change.

## 9. Probe protocol

Probes and baselines as v1 §7 (core `e780954c…`, stage
`25ef6378…` → pilot `58c787dd…`, hub-clicks `6597f819…`).

- **Core probe: byte-identical, by design.** Its script enters
  Chamber 1, clicks (400, 300) and idles 40 updates. Under v2:
  no battle layout rect covers (400, 300) (§11); turns advance
  only on filed actions, so 1.6 idle seconds move nothing;
  the battle record at rest is omitted from the save. The
  digest must equal `e780954c…` exactly.
- **Hub-clicks: byte-identical** (the hub is untouched).
- **Stage probe: deliberate re-baseline, the second for this
  chamber.** On a fresh game the Chamber(0) section now lists
  the **battle** hits in place of the station hits — a fresh
  chamber presents its encounter, and the station hits exist
  only once it falls (§7). Additions/removals confined to the
  Chamber(0) section; old and new digests recorded in the rung
  report with this reason, under the Owner's 15:57/16:00
  rulings.
- **The case probe is retired; a battle probe replaces it**
  (same untracked, copied-in-for-the-run discipline): a
  scripted Dynamic win of F1C1 through the Game API with
  synchronous snippet runs (the shipped gate-test pattern),
  then the station solve and seal. Its dumped save is the
  migration's two-sided evidence: the no-act prefix omits
  `battles`; the final save carries it, encounter won,
  chamber Repaired. It also asserts the post-victory hit map
  carries the station hits again.

## 10. Rung breakdown (v2)

- **Rung 1 — re-pilot (this landing).** `battle.rs` (turn
  rules, tier translation), the content rows (encounter +
  actions + suites) for Floor 1 Chamber 1, `gate::run_snippet`
  and the write-in value run, the save swap (§8), both shells'
  fight presentation, the battle probe. F1C1 only; every other
  chamber byte-identical in behaviour.
- **Rung 2 — Floor 1, chambers 2–5.** Encounter + action rows
  per chamber (kinds: borrowing schedules, lease chains, the
  steward's run, the gauntlet). The performed chambers' proofs
  stay performed; the fight still gates them. Third-action
  question (§3.3) taken here. Floor 1's panel builder retires.
- **Rungs 3–13 — Floors 2–12**, one floor per rung as v1 §8,
  each authoring five encounters and ten-plus actions in the
  floor's idiom, its keeper's set being that floor's craft.
  **Rung 13** adds the cream retirement: `pal.panel` /
  `rects::PANEL` removed, the grep proof, closing pack.
  FOE fights are untouched by every rung — they are already
  battle, and now the chambers rhyme with them.

## 11. Pilot geometry (Floor 1 Chamber 1, battle stations)

Room `rects::ROOM` = (16, 76, 760, 588). All inside the room;
none covers the Desk (520, 208, 124, 124), the Stone, or the
core probe's click point (400, 300):

- Monster cards (west floor, stacked): (48, 140, 300, 105)
  and (48, 258, 300, 105). A third monster (later chambers)
  stands at (364, 140, 300, 60) — east of the first, its foot
  at y = 200, above the desk's top edge (208).
- Party cards (west floor, below the monsters): delver
  (48, 376, 300, 58); keeper (48, 442, 300, 58).
- Battle band (round + last events): the proof band's rect
  (40, 392, 460, 32) is **not** reused — the band stands at
  (364, 376, 372, 124), east of the party cards, its top
  below the desk's foot (332). (Final placement is the
  implementation's to verify against the drawn room; the
  constraints above are the law, the numbers its first
  satisfying assignment.)
- Action rows (south floor): delver label (40, 520); buttons
  (40, 546, 160, 36), (208, 546, 160, 36), (376, 546, 160,
  36), (544, 546, 160, 36) — Strike, Mend, Write-in, Hold.
  Keeper label (40, 592); buttons (40, 618, 160, 36), (208,
  618, …), (376, 618, …), (544, 618, …). The room's south edge
  is 664; the keeper row ends at 654.
- Withdraw: the case reset's rect (620, 88, 140, 30), the
  room's north-east — Reset proof takes the same rect back
  once the room clears.

## 12. Named risks and open questions

- **Filing latency.** Every filed action is a real cargo run
  (test + clippy + fmt on a one-function crate). The FOE
  pattern pays it once per attempt; a chamber fight pays it
  per action. If play shows the wait breaking the fight's
  rhythm, the levers, in order: shrink suites, pre-warm the
  scratch target dir (§3.3), or let an unedited re-file of an
  unchanged draft reuse its last verdict (the draft's hash is
  the verdict's key — deterministic, and named here so a
  later rung can adopt it deliberately). The pilot measures
  and reports the latency it sees; it does not hide it.
- **Snippet difficulty.** The contracts are Floor 1's lesson
  at function scale; a player who cannot yet write them can
  still win slowly on seeded drafts and Hold, and the hint
  ladder is untouched. Whether action suites should have
  hint rungs of their own is Rung 2's question, with play
  evidence.
- **The keeper's exposure.** A keeper at 0 poise falls for
  the rest of the fight (their actions close; monsters turn
  on the delver). Canon has not priced a keeper's fall
  outside a fight; v2 prices it at nothing — the fight ends
  or is won, and the keeper stands at their post again, as
  FOE attempts already cost nothing (§1.9). Recorded as a
  choice, open to the Owner's correction.

---

## 13. v2.1 — the battle is a place (Owner verdict, 2026-11-18 17:37)

The v2 pilot put the fight's *readouts* in the room and called
them monsters. The Owner's verdict names the two failures
exactly: no actual monsters, and no separate battle mode. This
section fixes the presentation. Nothing in §§1–6 changes: the
turn structure, the gate-graded snippet actions and their
tiers, the write-in and its backlash, Hold/Withdraw, the
fight-gates-the-proof proposal (§6), the `battles` record (§8),
and the Judged-mode treatment (§2) all stand as written.

### 13.1 A separate battle mode

- The encounter now lives on its own screen, `Screen::Battle`
  — a dedicated battle scene in the classic turn-based shape:
  the party stands at the west, the monsters at the east, the
  round band and the action rows below, the snippet editor and
  the write-in inside the mode (the shipped editor overlay,
  unchanged, standing over the battle scene instead of the
  room).
- **Entry.** Opening a chamber door whose encounter stands
  (`El::DoorChamber(0)` on Floor 1) routes to `Screen::Battle`
  instead of the room. Chambers without a standing encounter
  open as rooms, exactly as before; once the encounter is won,
  the same door opens the room with its stations live.
- **Exit.** Victory returns to the chamber room
  (`Screen::Chamber(0)`) with the stations open — the proof
  follows as §6 designs. Withdraw and a driven-back party
  return to the hub with the encounter reset, exactly as §1
  specifies; the handlers were screen-agnostic and did not
  move.
- **Transitions.** Both directions are screen changes, so both
  ride the shell's standing room-transition veil: a 20-tick
  (800 ms) flicker-free dissolve, above the D-785/OE-1b floor
  of 600 ms; the reduced-motion setting turns it into a wipe.
  No flashes, no strobing — the standing rule, honoured by
  construction rather than by new code.
- **Hit surface.** The battle is not a stage screen: its hit
  surface is the core `layout()` in design space (1280×800),
  the same surface the title screen uses. The stage hit map no
  longer carries battle stations; on `Screen::Chamber(0)` the
  map is the room's own stations, always. §7's "stage hit map"
  paragraph and §11's in-room geometry are superseded by
  §13.2's scene geometry. The activate-guard stands: while an
  encounter stands, the room's station elements refuse from
  any surface, as before.

### 13.2 The scene and its geometry

One volume, per the D-1658 embeddedness bar: a code-rasterized
backdrop (the chamber's own vault and floor, drawn dark in the
scene rasterizer on the `hub_backdrop` pattern) behind every
figure; party and monsters stand on the same floor line under
the same light. Nothing is a cutout on a void.

Design-space geometry (the fight's body; replaces §11):

- **Monsters (east).** Drawn figures (§13.3) with their plates
  beneath: name, epithet, HP track and number, and the
  telegraphed intent in words. The figure itself is the target
  (`El::BattleTarget`) — clicking the creature aims at it; the
  plate carries the readout the v2 card carried.
- **Party (west).** The delver and the chamber keeper stand as
  figures — the shipped character sheets, at battle scale —
  facing the monsters; their plates beneath carry name, poise
  track and number, acted dimming, and the standing line. The
  figure is the ally target (`El::BattleAlly`).
- **Band.** The round and the fight's last events in words,
  south-west, where a JRPG message window sits.
- **Actions.** Two rows on the south floor, one per character,
  labelled, carrying Strike / Mend / Write-in / Hold — the
  same `El::BattleAction` elements, the same editor flow.
- **Withdraw** stands at the scene's north-east.
- The core probe's click point (400, 300) stays element-free,
  as §11 required of the room: the probe's save digest is
  unchanged by this move (§13.4).

### 13.3 The monsters are drawn

The game's art route for creatures is the deterministic
code-drawn sheet: PIL scripts under `tools/` emitting PNG
sheets into `assets/art/`, consumed through the sprite
contracts in `src/sprites.rs` — the route the delver, the
Oathwarden and the token already ship by. The FOE fights draw
no foe figure (their body is the editor and the gate); there
was no monster sheet to reuse. The two F1C1 monsters are
therefore authored on the established route, one sheet each
(`tools/gen_monster_sheets.py`), in the token palette, at
96×128 cells with two idle frames on the Oathwarden contract
(frame 1 settles a pixel down):

- **The Second Holder** — a broad, hunched figure in a slate
  cloak, both arms forward, gripping a long saw with both
  hands: the saw that was given to another, still gripped.
  Tally-red sash; the blade pale steel, teeth down.
- **The Tallier's Echo** — a gaunt, upright tally clerk in a
  paper-pale robe, tally stick held upright — and behind it,
  offset, its own translucent double: a copy that counts
  itself twice, drawn as the canon line says.

The two silhouettes are deliberately unlike — bulk and hunch
against height and doubling — not recolors of one shape. The
TUI paints the same sheets as half-block pieces beside the
battle block, so both surfaces show the same creatures.

### 13.4 Probe consequences (deliberate, recorded)

- **Core probe:** unchanged script, unchanged digest — the
  battle move does not touch the expedition the probe hashes;
  its (400, 300) click lands on empty scene floor by §13.2's
  geometry law.
- **Hub-clicks probe:** unchanged.
- **Stage probe:** re-baselined with reason. Its middle leg
  drove DoorChamber(0) and read the chamber's stage hits;
  that door now opens the battle (not a stage screen), so the
  leg now evidences the mode change itself — `screen=Battle`,
  no stage hits, full-frame camera. The chamber's station hits
  are evidenced after victory by the battle probe, as they
  were in v2's post-victory assertions.
- **Battle probe:** its in-fight assertions move from the
  stage hit map to the battle scene's `layout()` (the mode's
  hit surface): the fight's elements present, the room's
  stations absent; its post-victory station assertions and
  every mechanical assertion (filings, tiers, the capped
  write-in, the proof, the seal, the save) are unchanged.

# Chamber Battle Programme — the chamber redone as dynamic battle

**Ruling.** Owner, 2026-11-18 12:15 PST, replying to the boundaries
pack's chamber frame: *"the chamber needs to be redone to the dynamic
battle rpg system with the complete removal of the cream blocks."*
This programme is option (a) of the boundaries CENSUS-DESIGN workstream
B — the full programme, not the reskin. Both cream blocks go, on every
chamber: the right-hand cream working panel (`rects::PANEL`,
`pal.panel`) and the in-room cream plate (the mechanism face in
`scene::build_stage_mechanism`). The mapping gate's three failures are
programme scope, accepted under the ruling: combat generalizes beyond
Floor-1 foes, chamber fight state enters the save, and the affected
probes are re-baselined deliberately, each change recorded with its
reason (§7). Unintended change is still failure.

**Branch.** `local/chamber-battle-20261118` from the boundaries commit
`1198476`. Local-only, never pushed. **Status:** Rung 1 (pilot) lands
with this document; Rungs 2–13 are specified, not built.

---

## 0. Ground truth (census verified against the code, 2026-11-18)

The CENSUS-DESIGN census was re-verified line by line before this
design was written. It holds, with these precisions:

- Proof state lives in per-chamber `work` structs (`state.rs`), judged
  by pure functions in `puzzles.rs`; `file_proof(chamber)` re-judges on
  every filing; `Verb::Prove` → Diagnosed; the STRIKE seal
  (`press_seal`/`confirm_seal`) → Repaired. ~40 `El` verb families
  carry the chambers' moves, all laid out in the cream panel — with
  one precedent exception: Floor 3 Chamber 1's pair buttons
  (`geom::f3_pair`) already stand in the room, right of the desk.
- `combat.rs` (948 lines) is a complete fight engine: `FightState`
  {ward, poise, advance, tick, broken, engaged, gate_in_flight,
  emboldened, driven_back, verdicts_this_attempt, clean_forfeited,
  transcript ≤ 256}, `apply_event` pure, `FightEvent::{Beat,
  GateFiled, GateVerdict, RefereeCase}`. Only the Floor 1 FOE is
  wired: `CombatRecord { fights: [FightState; 12] }`, seams
  `combat_beat/combat_gate_filed/combat_gate_verdict` hard-code floor
  1's FOE. `RefereeCase` — a direct strike for a judged act, correct
  or wrong — has **zero** references outside `combat.rs`.
  `fight_snapshot` is never called by drawing code.
- Beats run only on `Screen::Foe`, only in Dynamic mode
  (`combat_beat_update`, `BEAT_SECONDS = 0.5`).
- `CombatMode` doctrine (`core.rs`): *"Judged is the shipped game —
  untimed, verdicts only. Dynamic (D-1535) lays the combat layer over
  the same judges: pressure on combat ticks, verdicts dealing damage.
  Pressure is a mode, never a wall: Judged removes even the economy of
  it."* Judged's own doc: *"The shipped game: no beats, no ward, no
  poise."* `Settings::default().combat_mode = Dynamic` — **new saves
  already start in Dynamic (DP-1)**; Judged is one settings cycle away.
- The save already carries the FOE fights: `SaveFile.combat` with
  `#[serde(default, skip_serializing_if =
  "combat_record_is_pristine")]` — a no-progress save stays
  byte-for-byte a pre-combat save, and **the save version stayed 12**
  when combat landed. That landing is this programme's migration
  precedent (§6).
- FULL-DESIGN.md §1 fixes the shape this programme generalizes: the
  FOE fight is *"the same three-beat shape at boss scale: diagnose
  under the FOE's pressure, assemble the floor-scale proof, strike
  the repair."* Chambers were always that shape at chamber scale —
  diagnose, assemble the proof, strike the seal. The panel was a
  form for performing the middle beat. This programme gives the
  middle beat its battle form.

## 1. What a chamber fight is

A chamber fight — a **case** — is the chamber's proof puzzle performed
as a fight against the chamber's own flawed artefact, personified by
its keeper:

- **Opponent:** the case itself — the flawed plan, the crooked
  charter, the unreconciled ledger — standing in the room where the
  mechanism stands. The keeper tends it; the case resists by being
  wrong in specific, enumerable ways.
- **Moves:** the chamber's existing verbs, unchanged. Every judged
  act the player already performs (toggle a holder, choose a toll,
  cycle a block, step a lease, seat an exhibit…) is a move in the
  case. No new verbs are invented for the battle layer.
- **Win:** the proof is complete. Each element of the proof that
  stands satisfied is a strike landed on the case's ward; when the
  ward reaches zero the case is **broken**, and the chamber's own
  judge (`file_proof`) confirms Diagnosed exactly as today. The seal
  strike then repairs the chamber, as today.
- **Lose:** there is no lose state, by the standing doctrine —
  pressure is a mode, never a wall. Under Dynamic beats the case
  presses back (advance, poise drain, surges on wrong moves); a full
  advance **drives the case back**: pressure resets, the case returns
  emboldened (its pressure quickens), and — critically — **no solving
  progress is ever lost** (§3, the ward invariant). A chamber remains
  completable in its FULL-DESIGN 3–10 minutes, at the player's pace,
  in either mode.

## 2. The Judged/Dynamic question — answered

**Question.** Judged mode is defined as "no beats, no ward, no poise."
The ruling says the chamber is redone to the *dynamic battle* system
with the cream removed on *every* chamber. Does the redesign put a
ward inside Judged, contradicting its definition?

**Answer: no contradiction, and Judged's definition is untouched.**
The redesign has two layers, and the ruling's two clauses map onto
them one-to-one:

1. **The presentation redo is mode-independent.** The cream blocks
   are presentation, not mode semantics — Judged was never defined
   as "the mode with the panel." Every chamber, in both modes, loses
   the panel and the plate; the proof is performed at stations in
   the room and its state is read from the room (§5). In Judged the
   room shows the proof's elements standing satisfied or unsatisfied
   — the same information the panel's rows carried, in battle form —
   with no ward track, no poise, no advance, because Judged has none.
2. **The fight economy is Dynamic-only, exactly as the FOE's already
   is.** `core.rs` defines the layering: Dynamic "lays the combat
   layer over the same judges"; "Judged removes even the economy of
   it." Case beats, ward pressure, poise, drive-back and emboldening
   exist only in Dynamic. In Judged, no case event ever fires, the
   case record stays pristine (§6: it is then omitted from the save),
   and Diagnosed → seal → Repaired is today's flow, byte-for-byte.

The default experience is the ruled one: new saves start in Dynamic
(DP-1, already landed), so the dynamic battle chamber is what a new
player meets; Judged remains one settings cycle away, defined exactly
as before. **The one reading this design does not take:** if "dynamic
battle system" were read to require the beat/ward economy *inside*
Judged, that would contradict Judged's definition in `core.rs` and
FULL-DESIGN's untimed-chamber guarantees, and would need an Owner
re-ruling. The programme proceeds on the doctrine-consistent reading
above and records the alternative here, once.

## 3. How combat generalizes

### 3.1 The case record

A second cross-cutting record beside `CombatRecord`:

```rust
pub struct CaseRecord { pub fights: [FightState; 60] }
```

indexed `(floor − 1) * 5 + chamber`. `FightState` is reused verbatim —
a case *is* a fight with a referee, and reusing the type reuses its
serialization, its transcript, and every combat test's worth of
hardening. Chambers without an authored row (§3.2) hold an inert
fresh `FightState` forever: no seam touches them until their rung.

### 3.2 Behaviour rows

`content::case_behaviour(floor, chamber) -> Option<&'static
FoeBehaviour>` sits beside the FOE table in `content.rs`; `None` until
a chamber's rung authors its row. A row names the case's posture (from
the existing `Posture` set — Examiner for audits, Weaver for looms,
and so on), its pressure profile, and its `case_strike`: the ward
damage of one satisfied element. `ward_max` is never free-standing:
it is `case_strike × element_count` (§3.3), so a row and its puzzle
cannot drift apart — the rung that authors a row derives `ward_max`
from the chamber's element count and a test asserts the equality.

### 3.3 Elements and the ward invariant

Every chamber judge already decomposes its proof into enumerable
failures — `puzzles.rs` judges return problem lists, and each problem
is one unsatisfied **element** of the proof. A chamber's elements are
defined by its judge's own decomposition (per kind, §4):

> **Invariant: `ward == case_strike × (unsatisfied elements)`,**
> maintained by derivation, not by bookkeeping.

The case seams (`state.rs`, mirroring `combat_beat` /
`combat_gate_filed` / `combat_gate_verdict` as `case_beat` /
`case_referee` / `case_snapshot`) work thus:

- At `Expedition::new` and at `reset_chamber`, the seam **pre-strikes
  silently**: ward is set to `case_strike × unsatisfied_initial`,
  `engaged = false`, transcript empty. Elements the flawed initial
  state already satisfies are struck before the player arrives — the
  case stands exactly as wrong as the puzzle says it is.
- A judged act that flips an element violated → satisfied fires
  `FightEvent::RefereeCase { correct: true }` (ward −= case_strike;
  at zero, `broken = true`); satisfied → violated fires
  `RefereeCase { correct: false }` (the case surges: pressure jumps,
  no ward change from the event itself). After **every** case event
  the seam re-derives ward from the current unsatisfied count, so the
  invariant holds by construction and strikes cannot be farmed by
  toggling an element off and on: the ward is a function of the
  proof's state, never of the player's click history.
- **Engagement** begins at the first judged act — not on entry, not
  on reading the desk. A player who only looks has no fight.
  (`apply_event`'s Beat arm engages a fight by itself — the FOE's
  design, whose screen is entered to fight — so the case seam
  refuses beats until the case stands engaged; engagement itself is
  set by the first referee event.)
- **Beats** (`case_beat_update` in `game.rs`, paralleling
  `combat_beat_update`): Dynamic mode, the chamber's screen, the case
  engaged and unbroken, no modal overlay — the case presses: advance
  climbs, poise drains per posture. At full advance, `apply_event`
  returns DrivenBack; the seam then re-derives the ward (solving
  progress intact), pressure resets, `emboldened` climbs (cap 2) and
  the case presses faster. This is the whole lose loop.
- `RefereeCase`'s arm in `apply_event` does not honour
  `reseal_on_surge` (only the GateVerdict arm does). For cases this
  asymmetry is **subsumed by the derivation**: resealing *is*
  re-derivation. Case rows set `reseal_on_surge: 0` and the programme
  records the asymmetry as a known `combat.rs` property, not a defect
  to fix under this ruling.

### 3.4 Performed proofs

Some chambers' proofs are *performed* rather than assembled — runs,
inspection sequences, rites (kind 5/9, §4). Their steps already
produce verdict-shaped outcomes; those chambers map their step
verdicts through `strike_for_gate`-style translation to `GateVerdict`
events on the case (with `GateFiled` at the performance's start), so
the case takes damage from verdicts exactly as a FOE does. The pilot
does not include a performed chamber; Rung 2's Floor 1 Chamber 4 is
the first.

### 3.5 The seal gate

The FOE needs an explicit arm-strike gate (`foe_arm_strike`) because
its two claims are separable states. A chamber's proof and its case
are **one** state: Diagnosed is reachable only through `file_proof`,
and in Dynamic a complete proof means ward 0 — the case is broken by
the same acts that complete the proof. So no new seal condition is
needed **provided the chamber's initial state is not already
satisfied** (true of every chamber's authored flawed start). A rung
converting any chamber whose proof could complete without case
engagement must either prove the implication for that chamber or add
the mirrored gate — this is a standing rule of the programme, checked
per rung.

### 3.6 Hints

Spending a hint inside a chamber is not a judged act and fires no
case event in the pilot. Whether a hint should mark the case's
`clean_forfeited` (mirroring the FOE's clean-bonus economy) is
deferred to Rung 2, where the facet rule (`hints_used ≤ 3`) is
re-examined alongside; the pilot records the non-interaction here so
the decision is visible, not accidental.

## 4. Per-chamber-kind mapping

The puzzle's logic is the content; the battle dynamic is how the
player performs it. Nine kinds cover the 60 chambers (kinds assigned
per chamber in each rung's table, from its judge):

| # | Kind | Elements | Judged acts → case events | Examples |
|---|------|----------|---------------------------|----------|
| 1 | Assignment set | one per assignable item | per-item satisfaction flip → RefereeCase | F1C1 packing |
| 2 | Counted choice | the single choice | choice becomes/leaves the reconciled value → RefereeCase | F1C1 toll, charter picks |
| 3 | Cycle picks | one per person/lever | per-slot satisfaction flip → RefereeCase | F1C2 blocks |
| 4 | Range steppers | one per range (or per field, per rung) | range enters/leaves its required interval → RefereeCase | F1C3 leases |
| 5 | Performed run | one per checkpoint | step verdicts → GateFiled/GateVerdict (§3.4) | F1C4 runs, F2 runs |
| 6 | Records & slots | one per record | record matches/mismatches the ledger → RefereeCase | F1C5 records |
| 7 | Slate entries | one per slate line | committed line graded → RefereeCase | F4 predict-and-measure |
| 8 | Exhibit/case/card picks | one per exhibit | correct seat/pick → RefereeCase correct; wrong → wrong | F5/F6 FOE-side kinds in chambers |
| 9 | Rite/sequence | one per rite step | step verdicts → GateVerdict (§3.4) | F12 edition rite |

Opponent posture, `case_strike`, and pressure numbers are authored
per chamber in its rung, from the chamber's texture, under two
programme-wide bounds: a case presses **gentler than its floor's
FOE** (the FOE is the boss of the shape), and `case_strike` divides
`ward_max` evenly by construction (§3.2).

## 5. Presentation — the cream goes

Per chamber, at its rung:

- **Panel:** `layout()` stops emitting panel-geometry rects
  (`PANEL`, `SLOT`, `geom::panel_tab`, the `build_cN` widget
  geometry, panel `SEAL`/`RESET_BTN`) for that chamber; the same
  `El`s are emitted at **room stations** — new `geom::case_*` rects
  inside `rects::ROOM`, styled as room objects (dark stone, wax,
  chalk), never `pal.panel`. `hit_test` is untouched: it consumes
  `layout()`, as do the TUI's labels — the TUI follows each chamber's
  conversion automatically and gains a case-state line (ward/poise/
  advance in Dynamic; elements standing in Judged).
- **Plate:** `scene::build_stage_mechanism` stops filling the
  mechanism's inner face with `pal.panel` for that chamber. The face
  becomes dark slate carrying the case's tracks: element pips (one
  per element, struck = satisfied) in both modes; in Dynamic, the
  ward/advance/poise tracks from `case_snapshot` — the first drawing
  code ever to consume a fight snapshot. The keeper apparition and
  the sheet evaluators are **not** touched by the pilot (their poses
  are probe-pinned); a later rung may teach the keeper to react to
  pressure, as its own gated change.
- **Seal and reset** move into the room with the stations (the seal
  is a wax disc on the room's floor; confirm/cancel beside it).
- `pal.panel` itself, and `rects::PANEL`, retire only at Rung 13,
  when the last chamber converts; until then they serve the
  unconverted chambers, and each rung's report names the chambers
  still on the panel. **Final cream-removal proof (Rung 13):**
  `grep -rn "pal.panel\|rects::PANEL" src/` returns only the palette
  definition's removal commit — i.e., no uses remain.

**Stage hit map:** the pilot registers its stations in
`stage::hit_map` (`case_station_hits`). The panel widgets never
needed this — they stood outside the room, where pointer input
is not stage-translated — but a chamber's pointer input arrives
camera-unprojected through `stage_to_core`, and an unregistered
in-room control is unreachable by mouse: the click falls through
to the floor mapping and walks the delver. (The first pilot
design omitted the registration on the panel analogy; the first
capture convicted it, and the registration is the cure.) Each
station's hit rect is its design rect carried through the
chamber camera's inverse — the stations are drawn in design
space, so the hit region tracks the drawn region under the
input transform, the same law the mechanism's stage-authored
hit obeys — and its core is the design centre, which the layout
hit-tests as the station. Desk and Stone are unchanged; the
stage probe's Chamber(0) section gains exactly the station
entries (§7).

## 6. Save format — the byte-shape change

Following the combat landing's precedent exactly:

- `SaveFile` gains one field, after `combat`:
  `cases: CaseRecord`, with
  `#[serde(default = "case_record_at_rest", skip_serializing_if =
  "case_record_is_pristine")]`.
- **A save with no case progress is byte-for-byte the pre-programme
  save** (the field is omitted). "Pristine" for a case record means
  **at rest**, not fresh: each authored case rests with its initially
  satisfied elements already struck (§3.3), so the pristine value is
  the at-rest record, computed once in the state layer — and the
  serde default is that same at-rest record, so a pre-programme
  save's missing field defaults to exactly what a fresh expedition
  holds. Judged play never moves a case off rest.
- **Save version stays 12.** No version bump: the field is additive
  with a default, as `combat` was.
- **Old saves load:** a v12 save written before this programme has
  no `cases` key; serde's default supplies the at-rest record, and
  at rest it stays. A load never invents fight state: the shipped
  round trip (save → load → save) is byte-identical for every
  save, Judged saves included, and that invariant outranks a
  derived first impression. A chamber part-solved before the
  programme therefore meets its case at the canonical rest; the
  ward re-derives exactly at the player's first judged act in
  the chamber, and the elements the face shows are read live
  from the work at all times, so the pips are never stale —
  only the pressure number waits for the first act. A programme
  save's record is trusted verbatim (suspend-and-resume, DP-5).
  (The pilot's first implementation derived wards at load; the
  shipped `save_round_trips_byte_identically` gate convicted
  it, and the migration was corrected to this shape before the
  rung landed.)
- **A save carrying case progress** serializes as
  `"cases":{"fights":[<FightState> × 60]}` with `FightState`'s
  existing field shape (the same object the `combat` field already
  writes). Such a save will not load in a pre-programme build
  (unknown field) — the same stated trade the combat landing made;
  recorded here so it is a decision, not a surprise.
- `reset_chamber` restores the chamber's case to its pre-strike
  derivation (§3.3) along with its work struct; a repaired chamber's
  case stays as it fell (broken, transcript kept) — the transcript
  is the chamber's fight history and is kept like the FOE's.

## 7. Probe protocol

Probes: core (`zz_gates_probe`, baseline sha256
`e780954c46970334373bfd46eae8acf469ccb99b0c80ba88716d7a1fd9fafab0`),
stage (`zz_stage_probe`, baseline
`25ef63788da09f71e1ae587968eecfa9b606cb73b5c3c507f877d8b82a597f4f`),
hub-clicks (baseline
`6597f81975779e97831681e91c232fdfd9ef2409fc2024480f6be4c84d591fe5`).

**Pilot expectation: the core and hub-clicks probes
byte-identical; the stage probe re-baselines once, for the pilot
chamber's hit registrations.** The core probe script enters
Chamber 1, clicks the room (400,300 — no station stands there),
and idles: no judged act occurs, the case never engages, the
record stays at rest and is omitted from the save — byte-identical,
as landed. The stage delta is the one the ruling permits, and the
pilot does need it: a chamber's pointer input arrives
camera-unprojected through `stage_to_core`, so a control drawn in
the room is reachable by mouse only if the stage hit map
registers it (the first pilot capture convicted the
layout-space-only assumption — clicks on the stations fell
through to the floor mapping and walked the delver). Rung 1
therefore registers the pilot's stations in `stage::hit_map`
(stage rects = the stations' design rects carried through the
chamber camera's inverse, cores = their design centres), and the
stage probe's Chamber(0) section gains exactly those entries —
additions only, recorded in the rung report with old and new
digests. Every other section, and the save migration's negative
side, stays byte-identical.

**New evidence, not a re-baseline:** a case probe (scripted Dynamic
solve of F1C1: toggles + toll + file + seal, dumping `save_json`)
joins the suite at Rung 1. Its digest is new, recorded in the rung
report; it is the migration's positive evidence — the save it dumps
carries `"cases"` with the F1C1 fight broken, while the same script's
no-act prefix dumps byte-identical to the core baseline.

**Later rungs:** a rung re-baselines a probe only for a chamber it
converts, only for the section that chamber owns (stage Chamber hit
maps are per-screen; the core probe touches Floor 1 only), and the
rung report records: probe, old digest, new digest, the chamber, and
the reason tied to this ruling. Any other movement is failure.

## 8. Rung breakdown

- **Rung 1 — pilot (this landing).** Infrastructure: `CaseRecord`,
  `content::case_behaviour`, the `case_*` seams, `case_beat_update`,
  the ward derivation, the case probe. Floor 1 Chamber 1 ("Moves and
  Copies", the Issue Desk) converted: kind 1 + kind 2 (packing +
  toll), 9 elements, row: Examiner, `case_strike` 10, `ward_max` 90,
  advance 1/beat, surge 12, embolden step 1. Cream panel + plate
  removed for this chamber only; all other chambers byte-identical
  in behaviour and probes.
- **Rung 2 — Floor 1, chambers 2–5.** Kinds 3, 4, 5, 6. First
  performed proof (C4) proves §3.4. Hint/`clean_forfeited` decision
  (§3.6) taken here. Floor 1's panel builder (`build_c2..c5`) retires.
- **Rung 3 — Floor 2** (5 chambers; runs + kennel kinds).
- **Rung 4 — Floor 3** (5; C1's stations already stand in the room —
  its case presentation completes the conversion).
- **Rung 5 — Floor 4** (5; slate kind 7 first appears).
- **Rung 6 — Floor 5** (5). **Rung 7 — Floor 6** (5).
  **Rung 8 — Floor 7** (5). **Rung 9 — Floor 8** (5).
  **Rung 10 — Floor 9** (5). **Rung 11 — Floor 10** (5).
  **Rung 12 — Floor 11** (5). **Rung 13 — Floor 12** (5; rite kind 9)
  **+ cream retirement**: `pal.panel`/`rects::PANEL` removed, the
  §5 grep proof run, full-suite gates, closing verdict pack.

Each rung: behaviour rows + element tables for its five chambers,
seams wired per kind, presentation converted, probes per §7, verdict
pack with SHOULD-BE-SEEN before capture, commit citing this ruling.
FOE fights are untouched by every rung — they are already battle.

## 9. Pilot geometry (Floor 1 Chamber 1, room stations)

Room `rects::ROOM` = (16, 76, 760, 588). Stations (`geom::case_*`),
all inside the room, none covering the core probe's click (400, 300)
or the Desk (520, 208, 124, 124) / Stone:

- Proof band (the desk's wants; a statement, not a control —
  filing is the Prove verb, as on the panel it replaces):
  (40, 392, 460, 32).
- Porter legend (packing view, text): (40, 428).
- View tabs (packing / toll): (40 + view×148, 446, 140, 30).
- Packing rows: two columns of four — (40 or 408, 488 + (i%4)×40,
  328, 36); porter chips inside each row's east end at
  (row.x + 188 + porter×45, row.y + 5, 42, 26).
- Toll: the keepers' lists as room text at (40, 488), 400 wide;
  candidates stacked east of them — (472, 488 + i×40, 264, 36).
- Seal disc: (664, 340, 76, 76); confirm (524, 344, 128, 34);
  cancel (524, 386, 128, 34) — shown only while armed, west of
  the seal, clear of the desk above and the proof band below.
- Reset proof: (620, 88, 140, 30), the room's north-east corner.

The mechanism face (stage space) carries the element pips and, in
Dynamic, the ward/advance/poise tracks (§5).

## 10. Named risks and open questions

- **Poise recovery:** `apply_event`'s Beat arm drains poise per
  posture; cases inherit combat's poise behaviour as-is. If play
  shows a case can stall at zero poise with no recovery path, that
  is a tuning question for Rung 2 — the pilot does not invent a
  recovery rule.
- **Transcript growth:** a long solving session appends per act;
  combat's existing 256 cap already bounds it (the oldest events
  fall away past the cap), inherited unchanged.
- **The keeper's stillness:** the apparition does not yet react to
  the fight (§5). The chamber may read quieter than the FOE screen
  until a later rung teaches it — accepted for the pilot, named so
  the verdict pack is judged against this scope.

# Floor 12 — Step report (The Cell Without Windows)

Branch: `local/floor12-build-20261115` on primo worktree
`~/.local/share/pax/niflheim-f12-wt-20261115`, forked from
`4ead2d5` (tip of `local/floor11-build-20261110`; Floors 1–11
complete, suite 462/0). All commits LOCAL ONLY — no merge, no
rebase, no push, per CONTRACT-F12. Commission of record:
`~/workspace/niflheim-completion-spec-20261110/CONTRACT-F12.md`;
SPEC.md §3 + §4 Floor 12 govern. Origin lane: qompass-general.
Content label: general.

## Contract rulings recorded before Step 1

- **Reachability:** CONTRACT-F12 pins
  `floor12_reachable()` = `stairs_23()` AND
  `floor5_complete()`; FLOOR12-BRIEF.md's simpler
  `floor5_complete()`-only form loses (contract is law).
- **Stone name:** SPEC §4 pins **The Cellstone** ("Wholes
  that cannot be built in halves."); the brief's "The Twin
  Bells Stone" is the failure class's name (#4 Twin Bells),
  not the stone's. §4 governs.
- **Chamber names/fields/judges:** §4's five chambers (The
  Quarry Ported, The Two Panic Doors, The Volatile Door,
  The Storm Bell, The Two Roads Driver) and §4's work
  fields govern over the brief's Vec<String> sketches.
- **Door spot (Step 1 design task):** Floor 5's hub y=150
  door row is full (F10 x40, F9 x240, F7 x440, F6 x640,
  all 124×124; the panel starts x=792). The Cell's door
  stands at **(440, 292)**, 124×124 (`geom::door_floor12`):
  clear of the chamber row (ends y=136), the door row
  (ends y=274), the camp stone (x 334–396, y 332–394 —
  44 px west clearance), Floor 5's FOE door (x 600–768,
  y 292–416 — 36 px east clearance), and the panel
  (x from 792). The Step 1 scaffold GUI test asserts the
  rect overlaps NO other element rect in Floor 5's hub
  layout and hit-tests to itself.

## Step 1 — Scaffolding (save v12)

Implementation: `SAVE_FORMAT_VERSION` 11 → 12 (core.rs's
only edit, §5.2). `CellWork` (Step 1: the watched flag;
per-step fields land serde-defaulted with their steps),
`Floor12ChamberProgress`, `Floor12FoeProgress` (exhibits,
state, gate, strike, fallen date; filings land Step 4),
`Floor12Progress`; the four save touch-points.
`floor12_reachable/chambers_repaired/complete`;
`floor12_diagnosed` (no judge landed — always false at
Step 1), `floor12_file_proof/repair_chamber/reset_chamber`;
the FOE arc methods (`floor12_foe_proof/gate/exhibit/
prove/arm_strike/confirm_strike`, hints) with the gate
judge stubbed false until Step 4. `validate_invariants`
gains its Floor 12 clause only (five chambers, hint/facet
domains, ordered proofs, exhibit sequence, gate/strike/
fall recomputation, Cellstone + "The Anchorite's Cell"
required on a fall). Version fixtures ride the bump: the
eight `\"version\":11` current-version assertions, the
floor 9/10/11 resaved-version assertions, and Floor 11's
future-version forge (12 → 13) updated; Floor 12's own
scaffolding tests pin v11-loads-fresh and v13-refused.

Surfaces: `Screen::Floor12Hub/Chamber/Foe`;
`El::DoorFloor12/Floor12Door(u8)/DoorFoe12/F12Return/
F12Watch`; `geom::door_floor12()` + `floor12_return()`;
Floor 5 hub layout + drawn block ("FLOOR 12 · The Cell
Without Windows", OPEN/BARRED); `build_floor12_hub/
chamber/foe` in shell.rs; the map's Floor 12 square
(index 11, status from the floor's own progress);
content header: `FLOOR12_NAME/KEEPER/INTRO`,
`CELL_CHAMBERS` (all five ChamberMeta), `F12_EXAMINE_
TEXTS`, the hint ladders at the frontier (every chamber
awaits its commission), `CELLSTONE_TEXT`, the FOE
examine/exhibit consts. Chamber doors at Step 1 refuse
with "This press awaits its commissioned trial."
(`floor12_frontier()` = 0; grows per step). Six new
permanent tests: four state (3 validation / 1 adversarial
bundle) + two GUI scaffold (1 validation / 1 adversarial).

| Gate | Step 1 result |
| --- | --- |
| fmt + fmt --check | PASS, exit 0 |
| clippy --all-targets -- -D warnings | PASS, exit 0 (two findings cured in place: derived CellWork Default; frontier as fn after clippy's absurd-comparison lint) |
| FULL cargo test | PASS: 463 unit + 2 F9 playthrough + 2 F11 playthrough + 1 doctest = 468 total, 0 failed, 0 ignored (+6 over the 462 base) |
| Theodolite | PASS: producer first in niflheim-f12-bacon; same-session planted theodolite_route_control count=3, all E0308; core.rs count=0 during control; SHA-verified restore; core/state/content/game/shell each count=0 (step1-theodolite.json) |
| Determinism | PASS: two normal-load/real-door probes (fixture → F4 hub → F5 hub → Cell hub), saves 27,072 B byte-identical, sha256 a00d4b1548c7f6ff51eb8ddaaef54769db87e99b5601fed95986356f3cc9f751; load-back equal; transient probe removed |
| Android debug | PASS: cargo build --target aarch64-linux-android, exit 0; libniflheim.so 1,356,685,600 B |
| Linux / Xvfb | PASS: exit 124 as expected under timeout; cold_start_ms=821; zero panic lines |
| Frozen surface / whitespace | PASS: src/gate.rs, Cargo.toml, Cargo.lock byte-identical to 4ead2d5; git diff --check clean; diff touches only core/state/content/game/shell + FLOOR12-BRIEF.md |

Gates dir: /home/phaedrus/.local/share/pax/niflheim-f12-gates-20261115/
(step1-* artifacts). Step 1 commit: recorded in the
Step 2 section.

## Step 2 — Chambers 1–2 (The Quarry Ported, The Two Panic Doors)

Step 1 commit: e6b757d.

Implementation: `CellWork` gains `audit: [u8; 6]`,
`ported: bool` (C1) and `boot: [bool; 3]`,
`panic_walked: bool` (C2), all serde-defaulted.
**C1 — The Quarry Ported:** `CELL_STORES` names the Hoard
arena's six parts in bench order (the Shelf, the Chain,
the Cellar, the Steward's Counter, the Tally Scrolls, the
Interner's Map), each with the mechanism the player reads;
`CELL_AUDIT_KEY = [0,0,0,0,0,1]` — the Interner's Map
secretly reaches for std (its hash seed is std's
RandomState, drawn from the system random source; core
has no random source and no such map). Judges in
puzzles.rs: `cell_audit_exact` (domain first),
`cell_audit_comparison` (generated from the same table,
never panics), `cell_port_summary` — the port walked is
Floor 9's real `hoard_shelf_trace` rendered for the Cell
(reserve 4, seals [101..108], copy costs and their total
computed from the trace, never typed). Controls:
`F12Audit(u8)` toggles, `F12Port`, `F12Judge`. **C2 —
The Two Panic Doors:** `BOOT_STEPS`/`BOOT_STEP_TEXTS`
(entry → greeting → halt) and `PANIC_RITE_TEXT` (the
handler names the panic and stops; no unwind);
`F12Boot(u8)` presses are refused out of order with the
missing prior named, `F12Panic` refuses before a complete
boot; judge `cell_boot_exact`. `floor12_diagnosed` arms
0–1 land; `floor12_file_proof` mismatch texts name the
proof kinds in caps; the validate clause gains the audit
domain (any verdict > 1 is corrupt). Frontier 0 → 2; the
Step 1 scaffold GUI test's frontier tail was updated to
the grown frontier (door 0 enters, door 2 still pending).
Tests: +20 (puzzles 12 = 6/chamber, half adversarial;
state 4; GUI 4 — pointer-earn + repair + roundtrip per
chamber, order/refusal/reset adversarial).

| Gate | Step 2 result |
| --- | --- |
| fmt + fmt --check | PASS, exit 0 |
| clippy --all-targets -- -D warnings | PASS, exit 0 |
| FULL cargo test | PASS: 483 unit + 2 F9 + 2 F11 playthrough + 1 doctest = 488 total, 0 failed (+20) |
| Theodolite | PASS: planted control count=3 E0308; state/content/puzzles/game each count=0; SHA-verified restore (step2-theodolite.json) |
| Determinism | PASS: twin probes through C1+C2 pointer-earned; saves 27,488 B byte-identical, sha256 bf72ce1ea14bb7bff20a8a1b23541f2e18a8e7685242400c7f18711ded05ecb5 |
| Android debug | PASS: exit 0; libniflheim.so 1,356,771,384 B |
| Linux / Xvfb | PASS: exit 124 expected; cold_start_ms=1000; zero panic lines |
| Frozen surface / whitespace | PASS: gate.rs/Cargo.toml/Cargo.lock byte-identical to base; git diff --check clean |

Step 2 commit: recorded in the Step 3 section.

## Step 3 — Chambers 3–4 (The Volatile Door, The Storm Bell)

Step 2 commit: 8e576bf.

Implementation: `CellWork` gains `ops: [bool; 4]`,
`twin_failed: bool`, `class_named: bool` (C3) and
`storm: [bool; 6]`, `judged: bool` (C4), all
serde-defaulted. **C3 — The Volatile Door:** `DOOR_OPS`
authors the four register touches (write 3, read, write
9, read); `door_final_count()` reconciles the real count
from the table's last write (9). `F12Op` presses walk in
order with the missing prior named; `F12Twin` exhibits
`TWIN_EXHIBIT_TEXT` — the caching twin reads its cached 3
after the second write and fails; `F12NameClass` offers
the three classes attested across SPEC §4 (#4 The Twin
Bells, #10 The Ice Ledger, #12 The Gentle Total) and only
#10 files `class_named` (the secondary §4 names for this
door). Judge `cell_door_exact` + `cell_door_comparison`,
both derived from the same tables. **C4 — The Storm
Bell:** `STORM_BEATS` are §4's six beats; `F12Beat`
presses walk in order. `storm_sim()` runs the storm as a
real two-phase write (ledger 40 → shadow 41, two
interrupts, the handler — the queue's only producer —
enqueues both bells, commit lands 41); the judge
`cell_storm_exact` requires the walk, the `F12Judge`
judgement, and the sim's three truths (ledger complete,
bells lost 0, producers total 1), and
`cell_storm_comparison` renders the sim's per-beat record
rather than a typed table. Frontier 2 → 4; the Step 1
scaffold test's pending-door assertion moves to door 4.
Tests: +20 (puzzles 12, state 4, GUI 4), half adversarial
throughout. Two build findings cured in place: the Step 3
GUI module first used shorthand element names (the tree's
real API is the free `hit_test(g, …)`, `El::F12Watch`,
`El::OverlayClose`), and a fixed-array partial in the
defaults test was corrected to a full-length array with
the remaining fields absent (serde rejects short arrays
for `[bool; 4]` — the test's point is the absent fields'
defaults).

| Gate | Step 3 result |
| --- | --- |
| fmt + fmt --check | PASS, exit 0 |
| clippy --all-targets -- -D warnings | PASS, exit 0 |
| FULL cargo test | PASS: 503 unit + 2 F9 + 2 F11 playthrough + 1 doctest = 508 total, 0 failed (+20) |
| Theodolite | PASS: planted control count=3 E0308; state/content/puzzles/game each count=0; SHA-verified restore (step3-theodolite.json) |
| Determinism | PASS: twin probes through C1–C4 pointer-earned state path; saves 28,140 B byte-identical, sha256 81f3b8cd739a799e5e950b18ac3c1133a7e616000121b38eaaf78171daacbd76 |
| Android debug | PASS: exit 0; libniflheim.so 1,356,944,720 B |
| Linux / Xvfb | PASS: exit 124 expected; cold_start_ms=1290; zero panic lines |
| Frozen surface / whitespace | PASS: gate.rs/Cargo.toml/Cargo.lock byte-identical to base; git diff --check clean |

Step 3 commit: recorded in the Step 4 section.

## Step 4 — Chamber 5 (The Two Roads Driver) and the FOE

Step 3 commit: d412105.

Implementation: `CellWork` gains `roads: [bool; 2]` and
`readings_match: bool` (C5). **C5 — The Two Roads
Driver:** puzzles.rs carries a real generic driver —
`trait Road` with `PolledRoad` (asks the register) and
`InterruptRoad` (a handler-fed queue), and `drive<R:
Road>` totals the authored `ROAD_STREAM` [4, 1, 7] on
either; `road_readings()` drives both (12 and 12,
computed, never typed). `F12Road` runs a road, `F12Compare`
files `readings_match` from the driven readings and
refuses with fewer than two. **The FOE:** the Step 1
skeleton's gate stub is replaced by the real composite —
`Floor12FoeProgress` gains `log: [bool; 5]`,
`parts: [bool; 4]`, `half_refused: bool` (all
serde-defaulted). `BOOT_LOG` authors the five lines
(banner, one contract, bells 1 then 2, clean exit) with
`BOOT_LOG_BELLS` [0, 0, 1, 2, 2] and `BELL_THRESHOLD` 2
(the Twin Bells); `cell_gate_exact` = log exact + four
parts under one contract + the half's refusal exhibited
(`HALF_REFUSAL_TEXT`: wholes only). `CellAction`
(Exhibit/LogLine/Part/OfferHalf) and `El::F12Foe` mirror
Floor 11's RuneAction pattern: log lines gated on all
three exhibits and walked in order, parts gated on the
completed log, `gate_passed` recomputed after every
action; the poverty proof is structural — `floor12_foe_proof`
recomputes all five diagnoses, Chamber 1's among them
(its manifest reaches nothing past core). The foe hint
ladder lands in full. Frontier 4 → 5; the scaffold test's
last frontier tail now asserts the ordered-door refusal
("Repair the prior chamber first") since no commissioned
trial remains pending. Tests: +30 (puzzles 22 = 6 roads +
16 FOE judge, half adversarial; state 4; GUI 4 — pointer
earn for C5, full pointer fall of the FOE with stone and
loot asserted, ordered refusals at both levels). Three
test-authoring findings cured in place during the gate
run: the strike flow needs prove → arm → confirm (the
helper skipped arm), a foe object with an exhibit filed
and no repairs is corrupt by design (the defaults test
now files none), and the scaffold door tail predated the
ordered-door rule.

| Gate | Step 4 result |
| --- | --- |
| fmt + fmt --check | PASS, exit 0 |
| clippy --all-targets -- -D warnings | PASS, exit 0 |
| FULL cargo test | PASS: 533 unit + 2 F9 + 2 F11 playthrough + 1 doctest = 538 total, 0 failed (+30) |
| Theodolite | PASS: planted control count=3 E0308; state/content/puzzles/game each count=0; SHA-verified restore (step4-theodolite.json) |
| Determinism | PASS: twin probes through the whole floor incl. the FOE's fall; saves 28,528 B byte-identical, sha256 ea5a7564bec88b00a048ed7ff4ff1bef74f700bda8cadfe10d5e3472687017db |
| Android debug | PASS: exit 0; libniflheim.so 1,357,048,176 B |
| Linux / Xvfb | PASS: exit 124 expected; cold_start_ms=1177; zero panic lines |
| Frozen surface / whitespace | PASS: gate.rs/Cargo.toml/Cargo.lock byte-identical to base; git diff --check clean |

Step 4 commit: recorded in the Step 5 section.

## Step 5 — Whole-floor playthrough and close-out

Step 4 commit: 5612eb6.

Implementation: `tests/floor12_playthrough.rs` (permanent)
mirrors Floor 11's: `ready()` loads the floor7-earned
fixture (Floor 5 complete + the reachability FOEs fallen,
Floor 12 fresh), navigates DoorFloor4 → DoorFloor5 →
DoorFloor12, pointer-earns all five chambers through the
real layout/hit-test/pointer path, exhibits the FOE's
three exhibits in sequence, walks the five boot-log
lines, offers the half (refused, exhibited), assembles
the four parts, proves, seals, and confirms the fall —
asserting floor12_complete(), Fallen, CELLSTONE_TEXT in
the codex, "The Anchorite's Cell" in the pack, and a
byte-equal save/load roundtrip. The adversarial companion
test asserts the FOE door is barred before the five
repairs with the refusal naming its condition. No source
files changed in this step. The floor's close-out report
is CONTRACT-F12-BUILD-REPORT.md (same tree): §4 checklist
line by line, the gates table, playthrough evidence, two
named REVIEWs (the step-report hash-chain convention;
C3's card offering exactly the three §4-attested classes),
and provenance, including the named worktree deviation
(the dispatching brief directed a new worktree from the
contract's base tip rather than the partb worktree).

| Gate | Step 5 result |
| --- | --- |
| fmt + fmt --check | PASS, exit 0 |
| clippy --all-targets -- -D warnings | PASS, exit 0 |
| FULL cargo test | PASS: 533 unit + 2 F9 + 2 F11 + 2 F12 playthrough + 1 doctest = 540 total, 0 failed (+2 playthrough) |
| Theodolite | PASS: planted control count=3 E0308; core/state/content/puzzles/game/shell each count=0; SHA-verified restore (step5-theodolite.json) |
| Determinism | PASS: twin probes through the whole floor incl. the FOE's fall; saves 28,528 B byte-identical, sha256 ea5a7564bec88b00a048ed7ff4ff1bef74f700bda8cadfe10d5e3472687017db — identical to the Step 4 digest |
| Android debug | PASS: exit 0; libniflheim.so 1,357,048,176 B |
| Linux / Xvfb | PASS: exit 124 expected; cold_start_ms=932; zero panic lines |
| Frozen surface / whitespace | PASS: gate.rs/Cargo.toml/Cargo.lock byte-identical to base; git diff --check clean |

Floor 12 is complete: suite 540/0, five step commits
(e6b757d, 8e576bf, d412105, 5612eb6, and this Step 5
commit), local only.

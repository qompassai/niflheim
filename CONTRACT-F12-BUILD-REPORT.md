# CONTRACT-F12 BUILD REPORT — Floor 12, The Cell Without Windows (no_std & embedded)

Worktree: primo `~/.local/share/pax/niflheim-f12-wt-20261115`,
branch `local/floor12-build-20261115`. Base: 4ead2d5 (tip of
`local/floor11-build-20261110`; Floors 1–11 complete, suite
462/0). Per-step record: FLOOR12-STEP-REPORT.md (same tree).
All commits LOCAL ONLY — no merge, no rebase, no push, per
contract.

Commits: Step 1 e6b757d; Step 2 8e576bf; Step 3 d412105;
Step 4 5612eb6; Step 5 this commit (the Step 5 close-out
commit; git log -1 on local/floor12-build-20261115).

Named deviation, with authority: the contract names the
partb worktree and branch `local/floor12-build-20261110`;
the dispatching brief (Owner order 2026-11-15) directed a
NEW worktree from the same tip and forbade working in the
partb worktree. The brief governed; base, pattern, and
gates are otherwise exactly the contract's.

## §4 checklist (SPEC §4, Floor 12), line by line

- Keeper **Anchorite**; primary class **#4 Twin Bells** —
  as built (CELL_CHAMBERS keeper line; F12_FOE exhibits).
- Loot **The Anchorite's Cell** — awarded to the pack on
  the FOE's fall (playthrough asserts it).
- Stone **The Cellstone** — "Wholes that cannot be built
  in halves." (CELLSTONE_TEXT; enters the codex on the
  fall; playthrough asserts it). The brief's alternate
  name ("The Twin Bells Stone") loses to §4, as recorded
  in the Step 1 report section.
- Prerequisites: `floor12_reachable()` = `stairs_23()` AND
  `floor5_complete()` — the contract's form (the brief's
  simpler floor5-only predicate loses; recorded Step 1).
- Door on **Floor 5's hub** (`geom::door_floor12()` =
  Rect(440, 292, 124, 124), a Step 1 design task; the
  scaffold GUI test asserts no overlap with any other
  Floor 5 hub element).
- Save **v12**; Work: `CellWork` — as specified (core.rs's
  only edit is the version bump, per §5.2).
- C1 **The Quarry Ported**: audit of the Hoard arena's six
  stores (CELL_STORES in bench order, mechanisms read by
  the player) + the port walked. The secretly-std store is
  the Interner's Map (its hash seed is std's RandomState);
  CELL_AUDIT_KEY = [0,0,0,0,0,1]; judge = audit exact +
  port walked. The port renders Floor 9's real
  `hoard_shelf_trace` (real-facts rule). `Hoard` was
  consumed READ-ONLY throughout — no Hoard change was
  needed, so no §8 R-1 amendment arose.
- C2 **The Two Panic Doors**: boot sequence entry →
  greeting → halt (order enforced, the missing prior
  named on refusal), then the induced panic the handler
  names and stops (PANIC_RITE_TEXT; no unwind); fields
  boot [bool; 3], panic_walked bool — as specified.
- C3 **The Volatile Door**: secondary **#10 The Ice
  Ledger** named on the door's card (the card offers the
  three classes attested across §4 — #4, #10, #12 — and
  only #10 files); four register touches under volatile
  discipline (DOOR_OPS: write 3, read, write 9, read; the
  real count reconciles at the last write, computed);
  the caching twin reads its cached 3 after the second
  write and fails, exhibited (TWIN_EXHIBIT_TEXT); fields
  ops [bool; 4], twin_failed bool, class_named bool — as
  specified.
- C4 **The Storm Bell**: the six beats walked in order
  (write begins / interrupt / handler queues / resume /
  interrupt / write completes); `storm_sim()` runs the
  two-phase write (40 → shadow 41, two interrupts, both
  bells queued by the handler — the queue's only
  producer); judge = ledger complete (41), nothing lost
  (0), producer count 1, all from the simulation; fields
  storm [bool; 6], judged bool — as specified.
- C5 **The Two Roads Driver**: one driver generic over
  two road kinds (`trait Road`: PolledRoad, InterruptRoad;
  `drive<R: Road>`), run on both; readings driven, not
  typed (ROAD_STREAM [4, 1, 7] → 12 and 12); judge =
  both run + readings equal; fields roads [bool; 2],
  readings_match bool — as specified.
- FOE **The Cell Without Windows**: diagnosis exhibits IN
  SEQUENCE — (1) half A passes its trials, (2) half B
  passes its trials, (3) the join mismatch (the whole's
  boot stops at the join; the failing line names it).
  Gate: the boot trial log walked line by line — five
  lines verified in order (BOOT_LOG: banner, one
  contract, bell 1, bell 2 reaching BELL_THRESHOLD 2,
  clean exit) — plus the four parts assembled under ONE
  contract and a half offered and refused, exhibited
  (wholes only). Poverty proof: the foe proof recomputes
  all five chamber diagnoses, Chamber 1's stores-manifest
  among them (nothing reaches past core). Stone + loot
  recorded on the fall — as specified.

## Gates (Step 5 battery; artifacts in the gates dir)

| Gate | Result |
| --- | --- |
| fmt + fmt --check | PASS (cargo fmt --check exit 0 on the final tree) |
| clippy --all-targets -- -D warnings | PASS (cargo clippy --all-targets -- -D warnings, exit 0) |
| FULL cargo test | PASS (540 total: 533 unit + 2 Floor 9 playthrough + 2 Floor 11 playthrough + 2 Floor 12 playthrough + 1 doctest; 0 failed, 0 ignored — step5-test.log) |
| Theodolite | PASS (producer-first bacon; same-session planted control count=3, all E0308; core/state/content/puzzles/game/shell each count=0; SHA-verified restore — step5-theodolite.json) |
| Determinism | PASS (twin probes through all five chambers + the FOE's fall; saves 28,528 B byte-identical, sha256 ea5a7564bec88b00a048ed7ff4ff1bef74f700bda8cadfe10d5e3472687017db — identical to the Step 4 digest) |
| Android debug | PASS (debug build exit 0; libniflheim.so 1,357,048,176 B — step5-extras.log) |
| Linux / Xvfb | PASS (Xvfb smoke exit 124 as expected under timeout; cold_start_ms=932; zero panic lines — step5-extras.log) |
| Frozen surface / whitespace | PASS (src/gate.rs, Cargo.toml, Cargo.lock byte-identical to 4ead2d5; git diff --check clean) |

Gates dir: /home/phaedrus/.local/share/pax/niflheim-f12-gates-20261115/
(step1–step5 artifacts). Per-step batteries: Step 1 468,
Step 2 488, Step 3 508, Step 4 538, Step 5 540 tests, all
0 failed, each with its own theodolite/determinism/
Android/Xvfb pass recorded in FLOOR12-STEP-REPORT.md.

## Playthrough evidence

tests/floor12_playthrough.rs (permanent): two tests —
floor12_whole_floor_playthrough (pointer-earns all five
chambers and the FOE from the floor7-earned fixture
through the real layout/hit-test/pointer path; asserts
five repairs, floor12_complete(), Fallen state, Cellstone
in codex, The Anchorite's Cell in pack, save/load
roundtrip byte-equal) and
floor12_foe_door_is_barred_before_the_five_repairs
(adversarial: the FOE door refuses by name before the
repairs). Both pass in the Step 5 battery run.

## Open items (named REVIEWs)

- REVIEW-F12-1: FLOOR12-STEP-REPORT.md records each step's
  commit hash in the FOLLOWING step's section (the house
  convention from F11); the Step 5 hash is recorded here.
  No content gap.
- REVIEW-F12-2: C3's card offers three candidate classes —
  the three attested across SPEC §4 (#4 Twin Bells, #10
  The Ice Ledger, #12 The Gentle Total). No fourth
  candidate was invented; if the design later names the
  full class register, the card can grow without a judge
  change (the judge reads DOOR_CLASS_INDEX).
- No §4 design item is unbuilt. Untracked worktree residue
  (.bacon-locations, the theodolite producer's locations
  file) is gate infrastructure, left as found; the
  worktree's target/ was removed at close-out per the
  brief.

## Build provenance

Built directly by Pax (subagent) on primo under the
2026-11-15 dispatch, one commit per step, Tiger Style
Rust, theodolite-validated per step with the planted
control. No GPU, no model calls. Incidents disclosed: a
sandbox restart wiped the local /tmp mirror mid-Step 3
(rebuilt from primo's tree; no work lost — primo is the
source of truth throughout); one gate rerun was killed
with its wrapper and the battery re-run detached with a
done-file; three test-authoring defects in Step 4's new
tests were cured in place and are disclosed in the Step 4
report section. Theodolite Rust-route zeros are valid
only with the same-session planted control — observed at
every step battery (control count=3, all E0308). Host:
primo; toolchain rustc 1.99.0; builds under
RUSTC_WRAPPER= (sccache bypass) per the estate trap
record, under the night build lock, nice -n 10.

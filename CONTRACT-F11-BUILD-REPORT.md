# CONTRACT-F11 BUILD REPORT — Floor 11, The Second Tongue (Macros)

Worktree: primo `~/.local/share/pax/niflheim-partb-wt`, branch
`local/floor11-build-20261110`. Base: freeze commit ccb8f63.
Per-step record: FLOOR11-STEP-REPORT.md (same tree). All commits
LOCAL ONLY — no merge, no rebase, no push, per contract.

Commits: C1 close-out ccb8f63 (Steps 1+2: 77ec3e1, 8573d6f);
Step 3 6a9d5ca; Step 4 ba513a2; Step 5 this commit (the Step 5 close-out commit; git log -1 on local/floor11-build-20261110).

## §4 checklist (SPEC §4, Floor 11), line by line

- Keeper **Runesmith**; primary class **#3 Forester's List** —
  as built (RUNE_CHAMBERS keeper line; F11_FOE exhibits).
- Loot **The Runesmith's Die** — awarded to the pack on the
  FOE's fall (playthrough asserts it).
- Stone **The Runestone** — "Exhaustiveness is a census."
  (RUNESTONE_TEXT; enters the codex on the fall; playthrough
  asserts it).
- Prerequisites: `floor11_reachable()` = `stairs_23()` AND
  FOE 2 fallen — as specified.
- Door on **Floor 2's hub** (El::DoorFloor11 from Floor 2's
  hub; playthrough navigates it).
- Save **v11**; Work: `RuneWork` — as specified.
- C1 **The Hashmark Die**: five briefs incl. trailing-marks
  and empty-page edges; authored expansion tables
  (RUNE_EXPANSIONS hashmark totals [1, 3, 4, 5, 0]); judge =
  all five predicted exactly; fields predictions [u8; 5],
  judged bool — as specified.
- C2 **The Foreign Scriptorium**: four worked pages, hygienic
  vs room names marked per page, capture on page 2
  (RUNE_CAPTURE_PAGE = 2) with the not-yet default
  (u8::MAX); judge = marks exact + capture found; fields
  marks [u8; 4], capture_found u8 — as specified.
- C3 **The State-Machine Press**: five transition briefs,
  verdicts buildable/refused, PRESS_VERDICTS = [0, 0, 1, 1, 0];
  judge = all five right; field verdicts [u8; 5] — as
  specified.
- C4 **The Derive Die**: three shapes, two suitable; the
  unsuitable (Loom) refuses with a located, legible error —
  DERIVE_ERROR_LINE = 1, DERIVE_ERROR_REASON = 1 (the borrowed
  `thread` kind); judge = both shapes derived + error located
  and read truly; fields derived [bool; 2], error_line u8,
  error_reason u8 — as specified.
- C5 **The Error Gallery**: secondary **#12 The Gentle Total**;
  four exhibits matched to span and line
  (GALLERY_MATCHES = [1, 3, 2, 0]); the gentle exhibit (a
  five-hashmark rune praised as four) flagged
  (GALLERY_GENTLE = 2); the die-panic anti-example flagged;
  judge = matches exact + both flags; fields matches [u8; 4],
  gentle_flagged bool, panic_flagged bool — as specified.
- FOE **The Second Tongue**: diagnosis exhibits IN SEQUENCE —
  (1) census of keeps (count 3; names B, C, unnamed end; D is
  the trap), (2) the default-routed class (size 3), (3) the
  traveller on the default road (arrival = the unnamed end);
  gate = die trials walked against the C1 tables
  (rune_hashmark_totals); repair = the exhaustive table
  (FOE_TABLE = [3, 3, 1]) — the press accepts ONLY the
  complete table and refuses an incomplete one with the
  missing count named — as specified.

## Gates (Step 5 battery; artifacts in the gates dir)

| Gate | Result |
| --- | --- |
| fmt + fmt --check | PASS (cargo fmt --check exit 0 on the final tree; the new playthrough test needed one cargo fmt pass at first check, cured in place and disclosed in the Step 5 report section) |
| clippy --all-targets -- -D warnings | PASS (cargo clippy --all-targets -- -D warnings, exit 0) |
| FULL cargo test | PASS (462 total: 457 unit + 2 Floor 9 playthrough + 2 Floor 11 playthrough + 1 doctest; 0 failed, 0 ignored; final full run on the formatted tree, rc=0 — step5-final-test.log) |
| Theodolite | PASS (producer-first bacon; same-session planted control count=3, all E0308; state/content/puzzles/game/shell each count=0; SHA-verified restore — step5-theodolite.json) |
| Determinism | PASS (twin pointer-earned probes incl. all five chambers + FOE; saves 26,582 B byte-identical, sha256 9eee88f337378897e0b9d09aedf3d836e1c13e0bc031faaca98fc6e35dbbb777 — the Step 4 digest) |
| Android debug | PASS (debug build exit 0; libniflheim.so 1,355,405,528 B — step5-android.log) |
| Linux / Xvfb | PASS (Xvfb smoke exit 124 as expected under timeout; cold_start_ms=631; zero panic lines — step5-smoke.log) |
| Frozen surface / whitespace | PASS (src/gate.rs, Cargo.toml, Cargo.lock byte-identical to ccb8f63; git diff --check clean) |

Gates dir: /home/phaedrus/.local/share/pax/niflheim-f11-c1r-gates/
(step5-* artifacts; step5-gate-status.json carries the machine
record). Step 4 battery (for the integrated tree through Step 4):
460 tests, determinism SHA-256
9eee88f337378897e0b9d09aedf3d836e1c13e0bc031faaca98fc6e35dbbb777.

## Playthrough evidence

tests/floor11_playthrough.rs (permanent): two tests —
floor11_whole_floor_playthrough (pointer-earns all five
chambers and the FOE from the floor7-earned fixture through
the real layout/hit-test/pointer path; asserts five repairs,
floor11_complete(), Fallen state, Runestone in codex, Die in
pack, save/load roundtrip byte-equal) and
floor11_foe_door_is_barred_before_the_five_repairs
(adversarial: the FOE door refuses by name before the repairs).
Both pass in the Step 5 battery run.

## Open items (named REVIEWs)

- REVIEW-F11-1: FLOOR11-STEP-REPORT.md's Step 3 section
  predates the Step 3 commit hash; the hash (6a9d5ca) is
  recorded in the Step 4 section and here. No content gap.
- No §4 design item is unbuilt. Untracked worktree residue
  (.bacon-locations, AMENDMENT-F11-authored-die-tables.md,
  FLOOR11-C1.done, f11-ref/, src/.lane-backups/) predates this
  contract's close and is left as found.

## Build provenance

Built by the local trio (rose/phlow, 64K-context config v6)
under per-chamber commissions gated by Pax, with Pax
integrating every chamber and curing gate defects in place
(trio test pads rejected and rewritten at the Derive Die,
Gallery, and FOE gates; FOE judge refusals cured at
integration). Incidents disclosed: Commission 1's stale
premise (D-1476 — the commission was already complete when
re-proposed; corrected before dispatch); Run 3's PHLOW EXIT=1
traced to a missing RUN.md registration, not content; Run 4's
PHLOW EXIT=1 from phlow's verification-coverage layer, the
required content check having passed. Theodolite Rust-route
zeros are valid only with the same-session planted control —
observed at every step battery (control count=3, all E0308).
Host: primo; toolchain rustc 1.99.0; builds under
RUSTC_WRAPPER= (sccache bypass) per the estate trap record.

# FLOOR 12 BRIEF — The Cell Without Windows (Niflheim Part B, PB-3)

## Overview

You are building Floor 12 of Niflheim on top of the completed Floor 11 build (Floor 11 complete at the integrated tip of the programme branch; the branch continues — do not fork a new one without Pax's word). Floor 11's boundary is Pax-verified: suite re-run passed with 0 failures, determinism saves byte-identical, earned save at version 11.

Local commits only — NEVER push. The per-rung gates are the programme's: cargo test (counts grow, 0 failures), clippy `-D warnings`, fmt, theodolite 0 error diagnostics on touched files (verified zeros: producer first, same-session-shape positive control, per the cured Rust route), determinism (two state-level playthrough runs, byte-identical saves), Android lib build under the pinned toolchain (rustc 1.99.0, `~/.cargo/bin` first on PATH), Xvfb launch smoke. File the step report in FLOOR12-STEP-REPORT.md in-tree as you go.

Method (D-1190): coordinator-authored blocks + splicer, anchors asserted exactly once before any write, as Floors 2–6. Build contract of record: the completion spec (~/workspace/niflheim-completion-spec-20261110/SPEC.md), §3 standing pattern + §4 Floor 12; its DS decisions bind.

## The Floor (Design of Record: FULL-DESIGN.md, Floor 12 — The Cells of the Wanting-Nothing + §5.2/§5.4/§5.6)

- **Domain · Class:** 12, no_std & embedded · Anchorite.
- **Stratum / Region:** Stratum III — a frontier hermitage: small stone cells where Anchorites keep mechanisms that run on almost nothing.
- **Prerequisites (§5.2):** Floor 5. (Floor 9 recommended.) `floor12_reachable() = floor5_complete()`. (Floor 9 is advisory — its hearts are this floor's furniture — text only, never a gate.) The door's refusal speaks the unmet condition, never a buzz.
- **Navigation (standing coordinator ruling):** each floor's door stands on its deepest prerequisite's hub, on open ground, never occluding text. Floor 12's door stands on **Floor 5's hub** (SPEC §4 Floor 12); `geom::door_floor12()`, stairs-stone size (124×124), `El::DoorFloor12`, drawn "FLOOR 12 / The Cell Without Windows" with an OPEN/BARRED tag. The spec does not name the spot: Floor 6's door already stands at the (640, 150) ground Floor 5's door proved, and Floor 7's door stands at the spot Floor 7 Step 1 chose on Floor 5's hub — choosing and verifying this door's open ground — against the hub's camp stone, chamber row, the FOE door below, and Floors 6 & 7's doors — is a Step 1 design task, recorded in the step report like Floor 6 Step 1 recorded its spot.
- **Learning Objective:** the standard library is a provision, not a law of nature — a mechanism can be built to need almost nothing, and everything it *does* need is named.
- **Floor Theme:** cells with `core` alone: no stores, no servants, no ambient anything — what a mechanism needs, it carries in its hands, stated.
- **Primary Failure Class:** #4, The Twin Bells of the Water Gate — halves installed separately, each looking complete.
- **Secondary Class:** #10, The Ice Ledger — during the bell-hearth's critical section, the whole cell goes quiet (the origin frozen) and the player must route their own actions around the freeze rather than through it.
- **Mastery Unlock:** from here down, allocation becomes opt-in — taken deliberately, with its cost stated — never ambient.
- **Stairs Relevance:** load-bearing — the Stratum III stairs require this FOE fallen.
- **Platform / Input Notes:** the scripted demonstration log is a text record the player steps through; the storm trial is turn-stepped, never real-time (§7.7).

### Chambers (Ordinary Encounters, in Spec Order)

All five follow the standing resolution model (§5.4): work fields on the chamber's progress record, a pure judge over authored tables in content.rs, proof = the spec's proof for that chamber, repair through the shared seal. Work record: `CellWork`. Hint ladders: four rungs each, the fourth naming the seam. The keeper throughout is **Anchorite**.

1. **Core Alone** — the player ports the Floor 9 quarry (the arena) into a cell: it must work with the cell's provisions only, and the cell's stores-manifest proves nothing extra crept in — the manifest (the dependency tree, shown as a stores list) is the chamber's proof.
   - Work: `manifest: Vec<String>`, `judged: bool`.
2. **Panic Handlers and Entry** — a bare cell-dwelling (firmware): the player gives it its own way to begin and its own way to fail, and it calls its greeting out of the cell's speaking-tube and departs cleanly, on cue, in the scripted demonstration.
   - Work: `boot_script: Vec<String>`, `failure_rite: Vec<String>`, `judged: bool`.
3. **Volatile and Memory-Mapped Doors** — registers are not memory: the cell's message-door (a UART) is worked through a practice door-frame, every touch made deliberately and justified; a "helpfully optimized" twin that caches the door's status is shown failing the same test its honest twin passes.
   - Work: `practice_touches: Vec<String>`, `twin_judged: bool`.
4. **Interrupts and Critical Sections** — a bell-timer interrupts the cell's work to feed a counter-hearth; the shared state is arranged so the race is impossible by construction (one producer, by design), and the player interleaves bell and work adversarially and loses nothing.
   - Work: `interleaving: Vec<String>`, `judged: bool`.
5. **Driver Shape** — a sense-organ (a sensor driver) built generic over two kinds of road (I2C/SPI analogues), proven against practice organs, structured so swapping the practice road for a real one changes nothing inside the driver.
   - Work: `practice_road: String`, `real_road: String`, `judged: bool`.

### The FOE — The Cell Without Windows

Two builders: one fitted its bell (its entry and greeting), another its clapper (its panic handler and exit rite), each builder signing their half complete. Assembled, the dwelling stands silent: it can begin, or it can fail loudly, but as delivered it can do neither reliably — under trial it sometimes greets, sometimes hangs, and its failure rite was cut for a different bell.

- **The Seam:** the dwelling was never whole: two halves, each internally complete, never constructed as one thing — the clapper's contract names a bell the first builder did not hang. Nothing is *broken*; the whole was simply never built, and every inspection that examined a half reported green.
- **Diagnosis (the exhibits, IN SEQUENCE):** (1) the boot trial itself, run as the syllabus prescribes in spirit: the scripted demonstration log containing the greeting banner, the bell-count reaching its stated threshold, and the clean exit — plus the poverty proofs (stores-manifest shows `core` only; the failure rite is defined in-cell), and the storm trial: bells arriving during a long critical section lose no count beyond the documented bound. Exhibiting out of sequence is refused with the missing prior exhibit named.
- **Proof Required:** the boot trial log (greeting banner, bell-count threshold, clean exit) + poverty proofs (stores-manifest, in-cell failure rite) + storm trial (no count lost beyond bound).
- **Repair Strike:** rebuild the dwelling as a single construction: one builder's rite, one contract — the cell is re-founded so its entry, failure rite, and exit are a single artifact that cannot be delivered in halves; the hermitage's gate thereafter accepts only whole dwellings, and a half-delivered one locks at the door rather than half-working.
- **Codex Stone:** *The Twin Bells Stone.* **Wholes that cannot be built in halves.** A structure that can only be constructed complete makes the half-installed state unrepresentable. It works because a failure class that cannot be constructed cannot be encountered: there is no path that meets a half-made mechanism.
- **Loot:** **The Anchorite's Cell** — the firmware skeleton: boot, failure rite, bell, and exit as one whole.
- **Wielded Later:** Floor 14 (it is the Kernel's chassis), Floor 17 (built through a hand-written road-spec).

## Steps

1. **Scaffolding.** Save format v12 (DS-2's one bump); `Floor12Progress` + `CellWork` (empty but the watched flag) + `Floor12FoeProgress`; `Screen::Floor12Hub`, `El::DoorFloor12` / `Floor12Door(u8)`; `geom::door_floor12()` on Floor 5's hub on verified open ground (see Navigation — the spot is this step's design task); `build_floor12_hub` in shell.rs; the map's Floor 12 square; `floor12_reachable() = floor5_complete()` gating the door. The v12 fixture updates ride the bump, as they did for v11 — Floor 11's records carry forward.
2. **Chambers 1–2** — Core Alone and Panic Handlers and Entry.
3. **Chambers 3–4** — Volatile and Memory-Mapped Doors and Interrupts and Critical Sections.
4. **Chamber 5 + the FOE** — Driver Shape, the exhibits, the boot trial log, the poverty proofs, the storm trial, the strike.
5. **Integration** — the shipped whole-floor GUI playthrough (all five chambers and the FOE on the GUI surface), full gates, the floor's close-out. Floor 12 completes there.

Per-step gates (the Floor 11 set, evidence in `~/.local/share/pax/niflheim-floor12-step<N>-build-20261110/` on primo): `cargo fmt --check` clean; `cargo test` — counts grow from the Floor 11 boundary, 0 failures, no test deleted, skipped, or weakened; `cargo clippy --all-targets -- -D warnings` exit 0; theodolite (cured protocol) — planted run seen in-session, restore sha256-verified, clean run count=0 on all touched files; determinism — the state-level playthrough probe run twice, saves byte-identical (probe transient per DS-9: copied into `tests/` for the gate run, removed after, never committed); Android `cargo build --target aarch64-linux-android --lib` exit 0; Xvfb smoke — zero panics, cold-start recorded; `#![forbid(unsafe_code)]` intact. Per-step local commit on the branch; this brief is committed with the Step 1 commit, as Floor 11's was.

## Standing Cautions (from the Earlier Lanes' Record)

- Splicer anchors assert exactly once against the CURRENT tree before any write; an anchor carrying a closing brace puts inserted code outside the item; insert-before at a match-arm boundary can land between arms. A new `Screen` variant has more match sites than the obvious ones — exhaustiveness errors are the census; expect them in places like layout()'s tab-bar match.
- The local splice mirrors are unformatted: after shipping to primo, `cargo fmt` (apply) then `cargo fmt --check`; primo's committed tree is the fmt-clean source of truth.
- Theodolite: the locations file must exist and be current WHEN THE SESSION STARTS — producer (`bacon --headless -j bacon-ls`) first, then the bridge; a zero counts as verified only with a same-session-shape positive control. A warm-up diagnostics call is never evidence. The lane's bacon producer session is `niflheim-bacon` on primo (started at dispatch; Floor 11's was stopped at its boundary) — if it is gone, restart it before the first theodolite session of a step, and stop it at this floor's boundary.
- Real facts only: any count the game asserts comes from a real simulation, enumeration, or exploration in puzzles.rs — never from a hand-typed answer table.
- Primo good-neighbour rules: one heavy job at a time, `nice -n 10`, the Owner's interactive work wins.

# The modules, one by one

The crate's law, from `lib.rs`: game logic never depends on the
engine. Only `shell` (Bevy UI) and `platform` (OS paths, clock,
logging) touch the outside world. This chapter walks the modules in
dependency order and checks the law against the imports each module
actually makes.

## core (505 lines) — the bounded foundation

A string interner, a zero-copy line index, the lending-plan census,
player settings, and the typed errors every layer shares. Everything
is deterministic and capped — named constants bound lines, distinct
strings, holders per item. `core` depends on nothing in the crate. It
is also the curriculum made real: the Interner's Hoard the player
builds at Floor 1's boss *is* this machinery, so the foundation module
doubles as the reference implementation the game teaches from.

## content (5,153 lines) — data, not decisions

Every word and number the floors present: inscriptions, chamber
metadata, rosters, the gate scaffolds and hidden test suites the boss
fights run on. The module header states its discipline — *nothing
here decides anything* — and the structure honours it: constants and
plain data structs, no state, no IO. Keeping authored content out of
the logic modules means a wording change is a data diff a reviewer
can read, and the validators can be tested against data they do not
own.

## puzzles (4,527 lines + submodules) — the judges

Pure validators for the chambers' proofs: functions over content +
player work that return either silence (the proof holds) or a refusal
worded as the fiction would word it — because in this design a
refusal is a lesson and must carry specific knowledge. No state lives
here; `state` owns transitions, `puzzles` only judges. The split is
the chapter's transferable idea: *judgement* and *transition* are
different responsibilities, and separating them is what makes the
validators unit-testable in bulk (134 test attributes in this module
alone). Two submodules show the growth pattern: `executor` (a
deterministic, turn-stepped executor for Floor 8 — no host runtime,
no callbacks) and `hour` (Floor 8's projections over the executor's
event log), plus an inline `loom` module. When a floor's machinery
develops its own gravity, it becomes a file — see
[the layout chapter](src-layout.md).

## state (8,984 lines) — the machine and the save

One `Expedition` value holds the whole descent; every transition
validates before it commits, and a refused transition returns the
fiction's wording with the published state untouched — the Tiger
Style state discipline (validate → prepare → commit → observe) as a
game mechanic. The save format lives here too: a single portable
JSON file, magic + version header (`NIFLHEIM-SAVE`, format version
9), fixed field order, identical bytes on every platform, and a save
that breaks a design invariant is refused as corrupt rather than
repaired by guessing. Save-format versioning is the crate's real
compatibility contract — far more binding than the crate version in
the manifest.

## gate (955 lines) — running the player's code safely

The boss-gate runner: it assembles the player's crate into a scratch
cargo project, runs the hidden suite (half validation, half
adversarial) and clippy at `-D warnings`, and reads the verdict. Its
header is a Tiger Style checklist made flesh: subprocesses spawned
with separate argv, never a shell; stdout/stderr drained on their own
threads into capped buffers; a deadline on every run; process-group
kill so a hostile test binary cannot outlive its cargo. This module
is why `platform` provides a gate scratch root, and it is the one
place the game *executes* untrusted code — so it is the module whose
bounds matter most.

## game (13,582 lines) — the engine-independent game

Screens, overlays, input semantics, layout, and every interaction
rule that is not the state machine. The shell translates native input
into this module's calls and services its `Game::io` requests (save
reads/writes, gate runs) — the game's only asks of the outside world,
modelled as data. Because the rules live here, the same game can be
driven by any shell, and a playthrough can be scripted end to end —
which is exactly what the integration test does. Inline submodules
(`rects`, `geom`) hold the layout geometry. The module imports Bevy
*types* nowhere; that absence is the layering law's proof.

## present (828 lines) — presentation as data

The portrait-over-world surface's engine-independent half: panel
census, expression recipe table, the blink subsystem, reaction rows,
name substitution, layout. It exists as its own module — rather than
inside `game` — because a dated Owner ruling fixed the presentation
standard, and the standard's machinery (reset-then-apply recipes,
family-prefixed panel sections, joint reaction rows) deserves a
boundary a reviewer can audit. Only `shell` renders what this module
decides.

## shell (12,470 lines) — the Bevy boundary

Window, input translation, save IO, the gate thread, and the Bevy-UI
rendering of the shared game's state. The split is deliberate and
historical (carried from an early spike): every rule lives in
`game`/`state`; this module only translates. Pointer and touch route
through the shared `game::hit_test`; the editor is the game's own
text model. Accessibility constraints from the design are enforced
here — no flashing sequences, reduced motion as a first-class
setting, state carried by shape and text as well as colour — because
this is the layer where they physically happen.

## platform (107 lines) — the honest thin layer

Save-file location, atomic writes (temp file + rename), the gate
scratch root, the calendar date (read here, at the IO layer, so
challenge logic stays deterministic), and run logging. The smallest
module and the only one besides `shell` allowed to know the
operating system exists. Its thinness is the design: every platform
difference the game will ever meet is supposed to arrive here first,
in a module a reviewer can read in one sitting.

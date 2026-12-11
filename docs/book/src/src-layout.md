# The src/ layout — flat, and why

```
src/
  main.rs            5 lines — the desktop entry shim
  lib.rs            44 lines — crate docs + the module list
  core.rs          505 — bounded text machinery
  content.rs     5,153 — authored game data
  puzzles.rs     4,527 — proof validators (+ submodules)
  puzzles/executor.rs  489 — deterministic executor (Floor 8)
  puzzles/hour.rs      189 — Floor 8 projections
  state.rs       8,984 — state machine + save format
  gate.rs          955 — the cargo gate runner
  game.rs       13,582 — engine-independent game logic
  present.rs       828 — presentation data/machinery
  shell.rs      12,470 — the Bevy shell
  platform.rs      107 — OS glue
tests/
  floor9_playthrough.rs  184 — scripted end-to-end playthrough
  fixtures/floor7-earned.json
```

## The decision: files, not folders

Rust gives every module two homes: `foo.rs` or `foo/mod.rs`. This tree
uses the flat form throughout — a module is a file, and the only
subdirectory (`puzzles/`) exists because `puzzles.rs` genuinely owns
submodules. Flat layout is the right default at this scale: the tree
*is* the module map, `ls src` is the architecture diagram, and no
reader plays "which file in this folder is the real one." The cost
arrives with size — a directory listing stops being scannable around
a few dozen files — and this tree, at thirteen, is well inside the
flat regime.

## The honest problem: file size

Three files exceed ten thousand lines would be a crisis; here two
files (`game.rs`, `shell.rs`) exceed *twelve thousand lines each*,
and `state.rs` is nearing nine. State the consideration plainly:

- A large module file is not automatically a defect. These files are
  large because their domains are large and internally cohesive —
  `game.rs` is one interaction model, `shell.rs` one translation
  layer — and Rust compiles, searches, and reviews a module as a unit
  regardless of which files its items sit in.
- The real costs are merge contention (two workers cannot comfortably
  edit one 13k-line file), review load, and the slow pressure toward
  "just put it in game.rs" becoming the path of least resistance for
  *unrelated* code.
- The tree's own pressure valve is visible in `puzzles/`: when a
  subdomain grew its own centre of gravity (the Floor 8 executor), it
  became a submodule *file* without disturbing the flat scheme. That
  is the pattern to repeat — split by domain gravity, never by line
  count alone, and never pre-emptively: a module split is a decision
  about what a thing *is*, and line count is only a hint about where
  to look for one.

## What the layout refuses

There is no `utils.rs` (the traditional junk drawer — `core.rs` is a
*domain*, bounded text machinery, with a contract), no `types.rs`
(types live with the layer that owns them), and no per-floor directory
tree (floors are data in `content.rs` and state in `state.rs`, not
code structure — the game's content axis and code axis are kept
perpendicular on purpose, so adding a floor does not add a module).

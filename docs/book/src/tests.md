# Tests — where the proof lives

## The census

The battery runs **374 tests**: 371 unit tests compiled from the
source modules, 2 in the integration file, and 1 doc test — all
passing in the gate run recorded with this book. A grep census of
`#[test]` attributes by file (state 138, puzzles 134, game 82,
content 29, gate 16, present 14, core 9, executor 9, hour 5,
platform 3) overstates the compiled count, because `content.rs`
embeds whole gate suites as string data; treat the per-file numbers
as a map of where proof *concentrates*, and the run total as the
fact. The concentration is the design's fingerprint either way: the
heaviest proof sits on the state machine and the validators — the
modules whose correctness the whole game stands on.

## Inline unit tests: the default, chosen

Rust offers two homes for unit tests: a `#[cfg(test)]` module inside
the file, or the `tests/` directory. This tree's default is inline,
and the consideration is proximity: a test that lives beside the code
can reach private items without widening their visibility, and a
reader of the module meets its contract and its evidence in one
place. The step-shaped test module names (`floor9_step3_tests`,
`floor6_census_tests`, …) record the build's own history — each
tranche of work landed its proof under its own name, which makes the
suite archaeologically legible at some cost to tidiness.

## The one integration test, and why it earns its place

`tests/floor9_playthrough.rs` drives the public crate API the way a
player would: it clicks — literally, by hit-testing layout rectangles
and sending pointer events — through a scripted Floor 9 playthrough.
Integration tests may only use the *public* API, so this file is also
the standing proof that the all-public module surface
([lib chapter](lib.md)) is sufficient to drive the game. One
end-to-end path, kept green, is worth more than a matrix of shallow
ones; the unit suites carry the depth.

## Fixtures

`tests/fixtures/floor7-earned.json` is a captured earned-state file:
tests that need a realistic late-game state load evidence instead of
reconstructing it. Fixtures are the honest middle ground between
mocking the world and replaying it.

## What is absent: benches and examples

There are no `benches/` and no `examples/`. Both absences are
defensible today and both have named triggers. Benchmarks exist to
defend a performance claim; this project makes none that a bench
would settle (its performance discipline is *bounds*, not speed), and
a bench nobody reads is a liability dressed as rigour. Examples exist
to teach a library's consumers; the crate's teaching surface is the
game itself and this book. **Change triggers:** a frame-time budget
dispute (benches), or the core ever being published for other
consumers (examples).

## The gates, as run for this book

The project's own battery, run through the flake's environment of
record (`nix develop -c …`) under the estate heavy broker:
`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test`, `cargo check --release`. The build record shipped with
this book's branch records the outcomes verbatim, including any
pre-existing failures — a gate report that only shows green is a
press release, not evidence.

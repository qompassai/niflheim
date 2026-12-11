# Cargo.toml — the crate's constitution

Start with the whole file. It is 34 lines, and every line is a decision
someone has to be able to defend:

```toml
[package]
name = "niflheim"
version = "0.1.0"
edition = "2024"
description = "Niflheim — a descent RPG that teaches deep Rust. Floor 1: The Lending Vaults (Domain 1, Ownership)."
license = "Apache-2.0"

[lib]
name = "niflheim"
crate-type = ["cdylib", "rlib"]

[[bin]]
name = "niflheim"
path = "src/main.rs"

[dependencies]
bevy = { version = "0.20", default-features = false, features = [
    "2d",
    "ui",
    "android-game-activity",
] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[target.'cfg(target_os = "android")'.dependencies]
bevy_android = "0.20"

[package.metadata.android]
apk_name = "Niflheim"
assets = "assets"

[profile.release]
lto = "thin"
```

## The package block: identity before code

`name`, `version`, `edition`, `license` look like boilerplate. They are
the crate's legal and linguistic identity:

- **Edition 2024** is a *language* decision, not a version number.
  Editions are Rust's way of letting the language evolve without
  breaking old code: each edition can change keywords and idioms, and
  the compiler keeps every edition's rules available forever. Choosing
  2024 buys the current idiom (and current tooling defaults) at the
  price of requiring a recent compiler — which is why the edition and
  the toolchain pin ([chapter 4](toolchain.md)) are one decision seen
  from two sides.
- **Version 0.1.0** is SemVer in the development register: the `0.`
  prefix is a public promise that the surface may still move. For a
  game whose "API" is mostly itself, the number's real audience is the
  save format and the gate contracts, not library consumers.
- **`license = "Apache-2.0"`** must match the `LICENSE` file at the
  root (it does). Cargo metadata that disagrees with the shipped
  licence file is a defect registries and auditors both catch.

## One package, not a workspace

There is no `[workspace]` table. The game is a *single* package with a
library and a binary. The alternative — a workspace of crates
(`niflheim-core`, `niflheim-state`, …) — buys hard compile-time
boundaries and parallel compilation, and costs ceremony: every module
boundary becomes a crate boundary with its own manifest, version, and
public API surface to maintain.

This tree gets the same architectural separation cheaper: the module
system enforces the layering (see [the modules](modules.md)), and the
whole crate compiles as one unit, which keeps a teaching project —
where the reader is the point — navigable in one tree. **What would
change the choice:** compile times that hurt iteration, or a second
consumer of the core (a level editor, a server) that should depend on
the logic without the game. Either one earns the workspace split; the
module boundaries were drawn so the split stays mechanical.

## The lib/bin pair, and why the lib is two crate types

`crate-type = ["cdylib", "rlib"]` is the most load-bearing line in the
file.

- An `rlib` is Rust's own library format — what `cargo test`, the
  desktop binary, and any Rust consumer link against.
- A `cdylib` is a C-ABI dynamic library — what *Android* loads. The
  Android game-activity framework starts the app by loading a native
  library and calling its entry point; there is no executable to run.

One library, two shapes, because the game ships on both kinds of
platform from one source. The `[[bin]]` is then deliberately trivial:
a five-line shim that calls the library's app runner
([lib.rs chapter](lib.md)). Keeping the binary thin means *all* logic
— including the entry points — is testable through the library, and
the desktop and mobile entries cannot drift apart.

## Dependencies: three, chosen like a budget

The dependency list is short enough to read as a policy:

- **Bevy 0.20 with `default-features = false`.** This is the chapter's
  central lesson. Bevy's default features pull in the whole engine —
  3D, audio, asset pipelines, and more. Turning defaults off and
  naming exactly `2d`, `ui`, and `android-game-activity` is a bounded-
  work decision: the compile graph, the binary, and the audit surface
  contain only what this 2D game uses. The cost is real — every Bevy
  capability the game later wants must be deliberately admitted by
  editing this list, and feature interactions are the maintainer's
  problem, not the defaults'. The tree accepts that cost because the
  game's own doctrine (Tiger Style: no hidden behaviour, bounded
  everything) treats an unexamined default as a liability. The lockfile
  still resolves **562 packages** ([next chapter](cargo-lock.md)) —
  that number is what "just Bevy" actually means, and it is the honest
  price of an engine.
- **serde + serde_json.** The save format is JSON
  ([state module](modules.md)), so serialisation is a first-class
  dependency, not an afterthought. `derive` is admitted as a feature
  because hand-writing `Serialize` impls for the whole campaign state
  would be thousands of lines of error-prone ceremony.
- **`bevy_android` behind a target cfg.** Platform dependencies are
  declared where they apply: `cfg(target_os = "android")` keeps the
  Android glue out of desktop builds entirely — not merely unused, but
  *absent from the graph*.

What is *not* here is also policy. There is no `[features]` table: the
crate offers no optional capabilities, so there is exactly one
configuration to test — a teaching game does not need a feature matrix.
There is no `[lints]` table and no `build.rs`: lint policy currently
lives in gate commands (`cargo clippy -- -D warnings`, run by the
game's own gate runner and by CI habit), and nothing needs build-time
code generation. Both absences are decisions with a known price —
lint policy in commands can drift between runners in a way a
`[lints]` table cannot — and the [decision index](decisions-index.md)
names the trigger that would move them into the manifest.

## package.metadata.android: the manifest inside the manifest

`apk_name` and `assets` are not Cargo keys; they are read by the
Android packaging tooling. They live here because Cargo metadata is
the one configuration surface every Rust Android tool already reads.
The lesson generalises: `[package.metadata.*]` is the sanctioned
escape hatch for tool-specific configuration — prefer it over
inventing a new config file, and document which tool consumes it,
because Cargo itself will silently ignore a misspelled table.

## profile.release: one knob, deliberately

`lto = "thin"` is the only release tuning. Link-time optimisation lets
the compiler inline and prune across crate boundaries; `thin` gets
most of that win at a fraction of `fat` LTO's link time and memory.
For a game that ships a binary whose hot paths cross the engine
boundary constantly, some LTO is worth it; for a project whose
developers iterate on one workstation, `fat`'s link cost is not.
No `panic`, `codegen-units`, or `opt-level` overrides: the defaults
are the audited choice, and every override you add is a behaviour you
must re-justify at each compiler upgrade. **Change trigger:** a
measured frame-time or binary-size problem traced to a specific
profile knob — never vibes.

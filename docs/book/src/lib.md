# lib.rs — the crate's front door

`src/lib.rs` is 44 lines, and a third of them are the crate's own
summary of itself. Read it as three decisions:

## 1. The crate documentation is the architecture statement

The `//!` doc comment at the top of `lib.rs` is where a Rust crate
states what it is. This one does real work: it names the game's state
(which floors stand, what is scaffolded), and — critically — it states
the *layering law*: which modules are engine-independent and which two
touch the outside world. Putting the law in the crate docs rather than
a wiki means the law versions with the code, is reviewed with the
code, and is the first thing `cargo doc` shows a new reader. The cost:
prose in a source file drifts if the code moves without it, which is
why this book treats drift between the doc comment and the tree as a
defect class, not a nuisance.

## 2. `#![forbid(unsafe_code)]` — a promise the compiler enforces

The crate forbids unsafe code outright. For a game whose later floors
*teach* unsafe Rust, this looks paradoxical; it is actually the
lesson applied to the teacher. The game's own machinery needs no
unsafe (the engine encapsulates the sharp edges), so the crate takes
the strongest available position: not "we are careful," but "the
compiler refuses." Player code written inside the fiction is a
different artefact with its own gates. **Change trigger:** a measured
need the safe API cannot meet — at which point the forbid becomes a
scoped `allow` on one module with the safety obligations written
beside it, per Tiger Style, never a crate-wide retreat.

## 3. Every module is public — a deliberate exposure

All nine modules are `pub mod`. For a library with external consumers
that would be an API-surface smell: everything public is a promise.
This crate's consumers are its own binary, its tests, and its
players-as-readers — the game's source is itself teaching material, and
a reader who cannot see a module cannot learn from it. The
integration test in `tests/` *depends* on this exposure (it drives
`niflheim::game` directly). The cost is real and accepted: there is no
encapsulation boundary the compiler will defend inside the crate, so
the layering law is enforced by review and by the dependency
direction the modules actually use — which the
[next chapter](modules.md) audits.

## The two entry points

`lib.rs` also carries the *mobile* entry: `#[bevy_main] pub fn main()`
generates the `android_main` the cdylib must export. The desktop
`src/main.rs` is a five-line shim calling `niflheim::shell::run_app()`.
Two entries, one body of logic — the pattern that keeps platform
startup code from forking the game. Note the division of labour: the
library's mobile entry exists because Android loads a *library*; the
binary exists because desktops run *executables*. The crate-type line
in [Cargo.toml](cargo-toml.md) and these two entries are one design
seen from three sides.

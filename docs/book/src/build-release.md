# Building and releasing

## The three build shapes

1. **Day-to-day:** `nix develop`, then plain cargo. The shell
   provides the pinned compiler (1.99.0), the native libraries, and
  the tools; cargo does what cargo does. Contributors outside Nix
   use rustup with the same `rust-toolchain.toml` and provide their
   own native libraries — the flake chapter's table is the list of
   what their machine must answer for.
2. **The gates:** `cargo fmt --check`, `cargo clippy --all-targets
   -- -D warnings`, `cargo test`, `cargo check --release` — the same
   battery the game's own gate runner applies to player code, applied
   to the game. On the estate workstation these run under the heavy
   broker, because a Bevy workspace build is a heavy job and the
   broker is how heavy jobs share the machine fairly.
3. **Release:** `cargo build --release` with the manifest's thin-LTO
   profile for desktop; the Android targets through the
   `.cargo/config.toml` NDK wiring for the cdylib the Android shell
   loads; the Windows target cross-linked by the shell's MinGW.

## Platform promises vs tree reality

The README promises Android, Linux, and Windows, phone-first, fully
offline, and "an owned, in-repo Gradle template" producing the Play
AAB and itch APK from one pipeline. The tree today contains **no
Gradle template and no CI configuration** — the packaging layer is
designed and promised, not yet landed. This book records that as the
project's largest known gap between document and tree, because a
tutorial that repeats the promise as fact would be laundering it.
The Rust side of the Android story (cdylib crate type, target pins,
NDK linker wiring, package metadata) is real and in place; the
Gradle wrapper that consumes it is future work with a name already
waiting for it.

## CI parity

There is no `.github/workflows` in this tree. The flake is what makes
CI *possible* to add honestly — a workflow that runs
`nix develop -c cargo test` tests the environment of record instead
of a CI image's accidents — but until it exists, "the gates pass"
means "the gates pass on the estate workstation, in the flake shell."
Naming that scope is the difference between evidence and ambience.

//! Thin Android platform binary (SPEC section 4): the GameActivity
//! entry point over `etrian-shell`. All behaviour lives in the shell
//! and the core; this crate exists so the Android `.so` and the Linux
//! binary stay separate thin shims over the same crates — the estate's
//! proven pattern (Niflheim's lib does the same).

#[allow(unused_imports)]
use bevy::prelude::*;

/// Android entry point (`android_main` via `#[bevy_main]`). On other
/// targets the attribute degrades to a plain `main`, so the crate
/// still type-checks in host builds and clippy runs.
#[bevy_main]
fn main() {
    etrian_shell::run();
}

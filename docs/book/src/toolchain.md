# rust-toolchain.toml — the pin the flake serves

```toml
[toolchain]
channel = "1.99.0"
targets = [
    "x86_64-unknown-linux-gnu",
    "aarch64-linux-android",
    "x86_64-linux-android",
]
```

## Why pin at all

"Use the latest stable" is not a toolchain policy; it is a decision to
let the calendar change your compiler. A pin means every build, test,
editor session, and gate run uses the compiler the code was verified
against — and a compiler *upgrade* becomes a deliberate, reviewable
event with the full battery as its admission test, instead of a
surprise that arrives with a distro update. This matters doubly for a
teaching project: the game's own puzzles ask the player to predict
compiler behaviour, so the compiler is part of the curriculum.

## The shape of the pin

- **A released version (`1.99.0`), not a nightly date.** Tiger Style's
  default is an exact reviewed nightly, because estate services track
  nightly features deliberately. This tree needs nothing nightly —
  edition 2024 is stable — so it pins a stable release and takes the
  smaller moving surface. The consideration, stated generally: pin
  the *least powerful* toolchain that serves the code; every nightly
  is a subscription to other people's unfinished work.
- **Targets are part of the pin.** The two Android targets are listed
  because the Android build is a first-class output, not a port.
  Listing a target here means the flake (via fenix) and rustup both
  install its standard library up front; discovering a missing target
  mid-release is the failure this prevents. Note the asymmetry:
  Windows is a release platform too, but it is built by *cross*
  compilation from Linux (see [cargo-config](cargo-config.md)), so no
  Windows *Rust* target is pinned — the target list answers "which
  standard libraries must exist," not "which platforms do we ship."
- **No `components` key.** rustfmt and clippy come with the fenix
  toolchain the flake serves; a rustup user gets them from their own
  profile. If a component ever becomes load-bearing for a gate, it
  gets named here — an absent key should mean "nothing extra is
  required," and today that is true.

## Who reads this file

Three audiences: rustup (for contributors outside Nix), fenix (for
the flake), and humans reviewing a toolchain bump. That triple
audience is why the file survives the flake's arrival — it is the
*interface*, and the flake is one implementation of it.

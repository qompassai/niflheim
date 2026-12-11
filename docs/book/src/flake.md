# The flake — environment as standard

A developer machine is a pile of silent variables: which compiler
happens to be installed, which libraries the linker finds, which NDK
a path points at. Two machines with "the same setup" build different
games. The Nix flake exists to delete that class of bug: it declares
the *entire* build environment — compiler, linkers, system libraries,
tools — as code, pinned by `flake.lock`, so `nix develop` puts every
contributor (and every CI run) in the same room.

The estate standard (Owner ruling, 2026-12-09) is that the flake is
the environment of record. This chapter answers the natural follow-up
question — *can the flake own all the Rust config files?* — surface by
surface, with evidence. The short answer: **the flake owns the
environment; it does not own the crate.** Trying to make it own both
is the classic overreach, and the table below is the boundary.

## The per-surface ruling

| Surface | Flake owns it? | Why |
|---|---|---|
| Toolchain (rustc/cargo + targets) | **Yes — via fenix** | `fenix.fromToolchainFile` reads `rust-toolchain.toml` itself, so the pin lives in exactly one file and the flake serves it. Verified: the shell reports rustc/cargo **1.99.0**, including the Android std targets. |
| System build dependencies (ALSA, Wayland, X11, Vulkan, udev, fontconfig…) | **Yes** | These are environment, not crate. They were previously whatever the host distro had installed; now they are `buildInputs`, pinned by `flake.lock`. |
| Tools (mdBook, pkg-config, clang/lld, MinGW cross compiler) | **Yes** | Same reasoning. The MinGW compiler `.cargo/config.toml` names is now provided by the shell instead of assumed on the host. |
| Dev shell + flake check | **Yes** | `devShells.default`; `checks.devShell` makes `nix flake check` prove the shell builds. Both verified green. |
| `Cargo.toml` (deps, features, profiles, metadata) | **No** | That is the crate's own declaration, consumed by Cargo, crates.io, and every Rust tool. Restating it in Nix would create two sources of truth that *can* disagree — the exact disease the flake exists to cure. |
| `Cargo.lock` | **No** | Cargo's resolution record. (A future *hermetic package build* would consume it via `importCargoLock`, but the file stays Cargo's.) |
| `rust-toolchain.toml` | **Stays, by design** | It is the toolchain of record *because* non-Nix consumers (rustup users, editors) read it directly. The flake defers to it instead of replacing it. |
| `.cargo/config.toml` host settings | **Mostly vacuous** | The file carries no host build settings today — only cross targets (below). |
| `.cargo/config.toml` Windows linker | **Partially** | The flake provides the compiler; the config still names it. The name is stable (`x86_64-w64-mingw32-gcc`), so the split is honest. |
| `.cargo/config.toml` Android NDK paths | **No — not yet** | The paths are absolute into a host-installed SDK (`/opt/android-sdk/ndk/28.0.12674087/…`). Nix *can* compose an Android SDK, but pinning this exact NDK inside the flake and re-pointing the config is a migration with its own failure modes (SDK licence handling, NDK version availability, cargo-apk interplay). It is named here as the known remainder rather than silently half-done. |
| Hermetic `nix build` package | **Not yet** | The dev shell is the standard today; a sandboxed package build for a wgpu/Bevy GUI stack is follow-on work across the estate (the same limitation is recorded in the lumen and eigenstyle flakes). The project's gates run *through* the shell: `nix develop -c cargo test`. |

## How the toolchain serving works

`fenix` is a Nix flake that republishes the official Rust distribution
as Nix packages. `fromToolchainFile` parses the repo's own
`rust-toolchain.toml` — channel, targets, components — and selects the
matching distribution; the `sha256` beside it in `flake.nix` is the
hash of that channel's manifest, so a silent upstream change to what
"1.99.0" means fails the build instead of drifting it. Bumping the
compiler is therefore a one-file change: edit `rust-toolchain.toml`,
update the manifest hash, re-lock, run the gates. The flake never
names a Rust version itself.

## What the shell must contain, and why each piece earns its place

Bevy's Linux build is a native-dependency census: ALSA (audio sys
crate), Wayland and X11 (windowing — both, because winit supports
both), `libxkbcommon` (keyboard), Vulkan loader (wgpu), `libudev`
(gamepads), fontconfig/freetype (text). Each `buildInputs` entry
answers to a `*-sys` crate in the lockfile; if a future dependency
needs a new native library, the failure appears as a link error in
the shell and the fix is a line here — visible, reviewable, and
identical on every machine. `LD_LIBRARY_PATH` is set for the dynamic
libraries the running game `dlopen`s (Wayland, Vulkan, xkbcommon):
build-time finding and run-time finding are different mechanisms,
and conflating them is a common flake bug.

## The honest limits

A flake freezes the environment *on Nix machines*. It does not make
the Android SDK reproducible (above), it does not help a contributor
on a non-Nix setup beyond what `rust-toolchain.toml` already gives
them, and its first build downloads the world — the estate's binary
caches soften that, they do not repeal it. Those are the costs. The
benefit is the sentence this project could not say before: *the gates
pass in the environment of record* — and the gates chapter
([tests](tests.md)) records the run that proved it.

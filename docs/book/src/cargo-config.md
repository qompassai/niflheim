# .cargo/config.toml — cross-build wiring

Cargo reads `.cargo/config.toml` from the project directory upward —
configuration that applies to *this* tree's builds, as opposed to the
manifest, which describes the crate anywhere. This tree's file does
exactly one job: it tells Cargo which linker to use for targets the
host cannot link natively.

```toml
[target.x86_64-pc-windows-gnu]
linker = "x86_64-w64-mingw32-gcc"

[target.aarch64-linux-android]
linker = "/opt/android-sdk/ndk/28.0.12674087/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang"
# …and the matching x86_64 Android entry, plus [env] AR/CC/CXX
# variables pointing at the same NDK's tools.
```

## The decisions inside

- **Windows via MinGW, not MSVC.** Cross-building to
  `x86_64-pc-windows-gnu` from Linux needs only a GCC cross toolchain;
  the MSVC target would need Microsoft's SDK and a Windows-shaped
  environment. The GNU target is the price of a Linux-only build
  farm. The flake now *provides* that compiler
  ([flake chapter](flake.md)); the config still names it, because
  "which linker for this target" is Cargo's question, not Nix's.
- **Android via the NDK's versioned clang wrappers, API 24.** The
  linker names encode two facts: the NDK version (28.0.12674087) and
  the minimum Android API (24). The `[env]` block exists because
  `cc-rs` — the build helper C-dependency crates use — derives an
  *unversioned* compiler name this NDK does not ship; the variables
  point it at the versioned wrappers that exist. This is the kind of
  configuration that looks like clutter and is actually a scar: each
  line answers a specific historical failure.
- **Absolute paths are the known debt.** `/opt/android-sdk/...` means
  "the machine the author used," frozen in text. On any other machine
  the Android build breaks at link time with a missing file. The
  flake chapter explains why this surface was *not* moved into Nix in
  this pass; the interim mitigation is that the failure is immediate
  and legible, and the path names the exact NDK version to install.

## What is not here

No `[build] rustflags`, no target-cpu tuning, no sccache wrapper, no
registry replacement. Every one of those is a knob with a constituency
that will eventually demand it; the file's discipline is that a knob
enters only with the failure that requires it, and the commit that
adds it says which failure that was.

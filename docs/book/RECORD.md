# Build record — mdBook decision tutorial + flake standard (2026-12-10)

Commission: Owner request 2026-12-10 18:46 PT.

## Tree of record

- Canonical repo: QompassAI/niflheim (the Qompass originals are the
  repo of record per the 2026-11-11 de-link; the NTRanch mirror is a
  stale copy). Code lineage tip: branch
  `pax/teaching-update-t2-20261207` @ `23c0c563b8c5b61f93b6476dec10ab147fdf4602`
  — the newest tree that actually carries the Rust project
  (origin/main `c1c3263` carries no Cargo project at all; the book is
  therefore based on the teaching-update lineage, and this branch
  descends from it). Working clone: primo
  `~/workspace/niflheim-mdbook-20261210`, clean at clone time; the
  pre-existing primo mirror's dirty floor2 checkout was not touched.
- This work: branch `pax/niflheim-mdbook-flake-20261210`.

## Census (the tree as found)

- Single package, no workspace: `Cargo.toml` (lib cdylib+rlib, bin
  shim, Bevy 0.20 minimal features, serde/serde_json, Android target
  deps + metadata, release thin-LTO), `Cargo.lock` v4 / 562 packages.
- `rust-toolchain.toml`: stable 1.99.0, targets host + 2 Android.
- `.cargo/config.toml`: Windows MinGW linker; Android NDK 28.0.12674087
  absolute linker paths + [env] AR/CC/CXX for cc-rs.
- Absent: flake.nix/flake.lock, build.rs, [features], [lints],
  rustfmt/clippy/deny/bacon configs, benches/, examples/, CI, docs/,
  Gradle template (promised by README, not landed — named in the book).

## Flake rulings (summary; full table in book chapter "The flake")

- Owns: toolchain via fenix `fromToolchainFile` (rust-toolchain.toml
  stays the pin of record; manifest sha256
  `zm3dyIY2T414ZRR3EhLOvptzG6gta4WZUcawzMUWtqI=`), system build deps,
  tools (mdbook, pkg-config, clang/lld, MinGW cc), devShell + check.
- Does not own: Cargo.toml, Cargo.lock (Cargo's surfaces), Android
  NDK absolute paths (named remainder), hermetic package build
  (devShell is the standard; GUI-stack sandbox build is estate-wide
  follow-on work).

## Proof

- `nix flake check`: PASS (all checks passed).
- `nix develop -c rustc --version`: rustc 1.99.0 (b940084d7 2026-09-28);
  cargo 1.99.0; mdbook 0.5.4; MinGW gcc on PATH; Android std targets
  realised by fenix from the toolchain file.
- `nix develop -c mdbook build docs/book`: PASS — 14 chapters rendered
  (18 HTML files incl. index/print/toc/404).
- Project gates through the flake shell, brokered (cpu class,
  12 GiB declared; admitted at attempt 101 after ~40 min of C-3b
  fairness queueing behind an aged waiter — never bypassed):
  `cargo fmt --all -- --check` rc=0; `cargo clippy --all-targets --
  -D warnings` rc=0; `cargo test` rc=0 — **374 passed / 0 failed**
  (371 unit + 2 integration + 1 doc); `cargo check --release` rc=0.

## Files

- `flake.nix`, `flake.lock` (new)
- `docs/book/` (new): book.toml, RECORD.md, src/ — 14 chapters.
- `.gitignore`: + `/docs/book/book` (build output).
- `README.md`: + Builder's Book pointer.
- Removed at task end: gates.sh / gates-driver.sh / gates*.log
  (run scratch, not deliverables).

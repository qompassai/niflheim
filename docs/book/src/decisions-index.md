# Decision index — every choice and its price

The fast path back to any single decision. "Change trigger" is the
evidence that would reopen the question.

| # | Decision | Chosen | Price accepted | Change trigger |
|---|---|---|---|---|
| 1 | Crate shape | One package, lib + bin | No crate-level boundaries; one compile unit | Second consumer of the core; compile time pain |
| 2 | Edition | 2024 | Recent-compiler floor | — (editions only move forward) |
| 3 | Lib crate types | `cdylib` + `rlib` | Two artefact shapes to verify | Android packaging route changes |
| 4 | Engine features | Bevy defaults OFF, named features | Every new capability is a manual admission | Feature friction exceeding audit value |
| 5 | Dependency count | 3 direct / 562 resolved | Engine supply-chain weight | A capability the engine cannot serve |
| 6 | Lockfile | Committed, updated deliberately | Update diffs are review load | — (application rule) |
| 7 | Feature flags | None | One configuration to ship | A real optional capability appears |
| 8 | Lint policy | In gate commands, not `[lints]` | Runners can drift | First drift incident |
| 9 | Release profile | `lto = "thin"` only | Defaults elsewhere, unexamined by design | A measured profile-traceable problem |
| 10 | Toolchain pin | Stable 1.99.0 in `rust-toolchain.toml` | No nightly features | A nightly feature the code truly needs |
| 11 | Environment of record | Nix flake (fenix serves the pin) | Nix-only reproducibility; first-build download weight | Estate standard changes |
| 12 | Android NDK paths | Absolute host paths in `.cargo/config.toml` | Android build is machine-bound until the flake migration | The NDK-in-flake migration (named remainder) |
| 13 | Windows route | MinGW cross from Linux | GNU-target ABI constraints | An MSVC-only dependency or store requirement |
| 14 | Source layout | Flat files, split by domain gravity | Two 12k+ line files; merge contention | Contention incidents; a domain earning a folder |
| 15 | Module visibility | All `pub` | No compiler-defended internal boundaries | An external consumer needing a stable API |
| 16 | Unsafe | `#![forbid(unsafe_code)]` | Engine must encapsulate all sharp edges | A measured safe-API impossibility |
| 17 | Save format | One JSON file, magic + version, refuse-don't-repair | Format migrations are explicit work | — (contract of record) |
| 18 | Tests | Inline unit suites + one scripted playthrough | Test archaeology in module names | Suite runtime or navigation pain |
| 19 | Benches / examples | Absent | No perf-claim defence; no consumer docs | A perf dispute; a published core |
| 20 | CI | Absent; flake makes it addable honestly | Gates are workstation-scoped evidence | The first non-estate contributor or release |

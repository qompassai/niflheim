# Etrian — clean-room rebuild workspace

A clean-room reimplementation of the Etrian Odyssey HD titles (EO I +
EO III) in Rust, built from written specifications derived by static
reverse engineering. Programme of record:
`~/workspace/etrian-animation-re-20261115/FULL-PROGRAMME-SPEC.md`
(local-only study programme; no extracted assets; no distribution).

Architecture (SPEC section 4), one shared core with per-title data:

| Crate | Owns |
|---|---|
| `etrian-core` | Fixed-tick simulation: traversal/chart, FOE, battle resolution. No rendering, no platform. |
| `etrian-data` | Authored data packs + loaders; the rebuild's own open, versioned data format. |
| `etrian-shell` | Bevy presentation shell: UI, menus, town, presentation. |
| `etrian-audio` | Original score/SE playback rules and engine binding. |
| `etrian-eo1` | EO I data pack + behaviour deltas. |
| `etrian-eo3` | EO III data pack + deltas + EO III-only modules (sailing, Limit, subclassing, ...). |
| `etrian-android` | Thin Android platform binary (cdylib) over the shell. |

The Linux binary is `etrian-shell`'s `[[bin]]`. Android is built from
`etrian-android` via the estate cargo-ndk route at API pin 26.

Determinism law (SPEC section 4): the simulation is a pure function of
(tick, seed, inputs) — no wall-clock, no floats in resolution paths.
`etrian-core`'s determinism tests are the S0 exit gate: a scripted input
transcript replays byte-identical, at any wall-clock pace.

Specifications live in `specs/` under the provenance discipline stated
in `specs/README.md`: every value carries its evidence class, and the
unrecovered constants are entered as labelled PROXY rows in
`specs/proxies.md` (Owner ruling DP-5).

Build / test:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --target aarch64-linux-android -p etrian-android
```

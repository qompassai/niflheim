#![forbid(unsafe_code)]
//! `etrian-eo1` — the EO I data pack and behaviour deltas (SPEC
//! sections 2 and 4).
//!
//! Owned: EO I's tables, dungeon layouts, class/skill definitions, and
//! enemy definitions as original data authored from the specs in
//! `etrian/specs/`, plus any EO I-only behaviour deltas over
//! `etrian-core`. Per the census verdict (SPEC section 2), nothing
//! structural is EO I-only — this crate is expected to stay data-heavy
//! and code-light.
//!
//! S0 state: contract only. The data pack lands at S12, on S2's specs.

/// Title identifier used in data-pack headers and save routing.
pub const TITLE_ID: &str = "eo1";

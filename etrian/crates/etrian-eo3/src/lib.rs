#![forbid(unsafe_code)]
//! `etrian-eo3` — the EO III data pack, behaviour deltas, and the
//! EO III-only modules (SPEC sections 2 and 4): sailing and harbour,
//! sea quests (solo-complete equivalent, Owner ruling DP-9), the Limit
//! system, subclassing, stratum-gimmick floor states, and guild-card
//! exchange — each plugging into the shared shell over `etrian-core`.
//!
//! S0 state: contract only. Modules land at their programme stages
//! (subclassing S7, sailing S9, content S12).

/// Title identifier used in data-pack headers and save routing.
pub const TITLE_ID: &str = "eo3";

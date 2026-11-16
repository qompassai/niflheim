#![forbid(unsafe_code)]
//! `etrian-data` — authored data packs and their loaders (SPEC
//! section 4).
//!
//! Owned: the rebuild's own data in an open, versioned format —
//! tables, dungeon layouts, class/skill definitions, enemy
//! definitions — authored from the written specifications in
//! `etrian/specs/`. The TBB-derived specs live as documents; nothing in
//! this crate reads the originals' binaries, and no extracted data
//! enters the build (programme boundary).
//!
//! S0 state: contract only. The loaders land with S2's data specs,
//! over the table inventory S1 produces.

/// Version of the rebuild's own data-pack format. Owned by this
/// crate; bumped only by data-format changes, never by content stages
/// (SPEC section 4 save/data discipline).
pub const DATA_FORMAT_VERSION: u32 = 1;

#![forbid(unsafe_code)]
//! `etrian-data` — authored data packs and their loaders (SPEC
//! section 4).
//!
//! Owned: the rebuild's own data in an open, versioned format —
//! tables, dungeon layouts, class/skill definitions, enemy
//! definitions — authored from the written specifications in
//! `etrian/specs/`.
//!
//! S2 state: the MasterData format layer. [`container`],
//! [`aidata`], [`enemyshake`], and [`text`] are format reference
//! implementations over byte slices: they decode the originals'
//! table formats (TBB1/TBL1 containers, the shared battle-AI
//! layout, the EnemyShake tracks, MTBL message tables) so the
//! layouts can be specified exactly and proven by round-trip. The
//! parsers ship no data and read no files; the census that proves
//! them against the study tree's copies runs as an env-gated
//! integration test (`ETRIAN_STUDY_DATA_DIR`), never in the build.
//! No extracted data enters the build (programme boundary).

pub mod aidata;
pub mod container;
pub mod enemyshake;
pub mod error;
pub mod text;

pub use aidata::{AiAct, AiCondition, AiData, AiDead, AiEvent};
pub use container::{TbbFile, Tbl1};
pub use enemyshake::{EnemyShake, PosXy};
pub use error::{DataError, Result};
pub use text::Mtbl;

/// Version of the rebuild's own data-pack format. Owned by this
/// crate; bumped only by data-format changes, never by content stages
/// (SPEC section 4 save/data discipline).
pub const DATA_FORMAT_VERSION: u32 = 1;

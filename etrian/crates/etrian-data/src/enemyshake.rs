//! EnemyShake — EO I MasterData table #140
//! (`MasterTbbData.EnemyShake`): the battle enemy-shake offset
//! tracks.
//!
//! The file holds three TBL1 sub-tables, each twenty `POS_XY_S16`
//! records (`i16 x, i16 y` — one frame's anchored-position offset in
//! pixels). The sub-tables are the per-type tracks in
//! `EffectMess.eShakeType` order — index 0 = Normal (type 1),
//! 1 = Critical (type 2), 2 = Bst/bad-status (type 3) — proven at S2
//! by an exact 60/60-sample match against the table ShakeController's
//! named cctor builds from code immediates and its named `DoShake`
//! iterator consumes at `(type - 1) * 20 + frame`. Playback: 20
//! frames at 60 Hz with linear interpolation between samples. The
//! full mechanism, with evidence classes, is in
//! `specs/data-layer.md`.

use crate::container::{TbbFile, Tbl1, build_tbb, build_tbl1, read_i16};
use crate::error::{DataError, Result};

/// Frames per shake track (the cctor's named constant 20).
pub const TRACK_LEN: usize = 20;
/// Number of shake tracks (one per `eShakeType` after None).
pub const TRACK_COUNT: usize = 3;
/// Record size of a `POS_XY_S16` record (`i16 x, i16 y`).
pub const POS_XY_RECORD_SIZE: u32 = 4;

/// One frame's shake offset: `x` and `y` in pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PosXy {
    /// Horizontal offset in pixels.
    pub x: i16,
    /// Vertical offset in pixels.
    pub y: i16,
}

/// The decoded EnemyShake table: three 20-frame offset tracks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnemyShake {
    /// The tracks in `eShakeType` order: Normal, Critical, Bst.
    pub tracks: [[PosXy; TRACK_LEN]; TRACK_COUNT],
}

impl EnemyShake {
    /// Parse the EnemyShake entry (a whole TBB1 file).
    ///
    /// # Errors
    /// Returns [`DataError`] on any container failure, a sub-table
    /// count other than three, a record size other than 4, or a
    /// track holding other than [`TRACK_LEN`] records.
    pub fn parse(entry: &[u8]) -> Result<EnemyShake> {
        let tbb = TbbFile::parse(entry)?;
        let subs = tbb.sub_tables();
        if subs.len() != TRACK_COUNT {
            return Err(DataError::RecordCount {
                context: "EnemyShake sub-tables",
                expected: TRACK_COUNT,
                found: subs.len(),
            });
        }
        let mut tracks = [[PosXy { x: 0, y: 0 }; TRACK_LEN]; TRACK_COUNT];
        for (index, sub) in subs.iter().enumerate() {
            let table = Tbl1::parse(sub)?;
            if table.record_size() != POS_XY_RECORD_SIZE {
                return Err(DataError::RecordSize {
                    context: "EnemyShake track",
                    expected: POS_XY_RECORD_SIZE,
                    found: table.record_size(),
                });
            }
            if table.record_count() != TRACK_LEN {
                return Err(DataError::RecordCount {
                    context: "EnemyShake track",
                    expected: TRACK_LEN,
                    found: table.record_count(),
                });
            }
            let data = table.data();
            for (frame, slot) in tracks[index].iter_mut().enumerate() {
                let at = frame * POS_XY_RECORD_SIZE as usize;
                *slot = PosXy {
                    x: read_i16(data, at, "EnemyShake record")?,
                    y: read_i16(data, at + 2, "EnemyShake record")?,
                };
            }
        }
        Ok(EnemyShake { tracks })
    }

    /// Re-serialize to the exact TBB1 file bytes (round-trip
    /// partner of [`EnemyShake::parse`]).
    pub fn serialize(&self) -> Vec<u8> {
        let mut blocks = Vec::with_capacity(TRACK_COUNT);
        for track in &self.tracks {
            let mut data = Vec::with_capacity(TRACK_LEN * POS_XY_RECORD_SIZE as usize);
            for pos in track {
                data.extend_from_slice(&pos.x.to_le_bytes());
                data.extend_from_slice(&pos.y.to_le_bytes());
            }
            blocks.push(build_tbl1(POS_XY_RECORD_SIZE, &data));
        }
        build_tbb(&blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small well-formed EnemyShake value: track 0 ramps `x`,
    /// track 1 ramps `y`, track 2 sits at the origin.
    fn fixture() -> EnemyShake {
        let mut tracks = [[PosXy { x: 0, y: 0 }; TRACK_LEN]; TRACK_COUNT];
        for (index, track) in tracks.iter_mut().enumerate() {
            for (frame, slot) in track.iter_mut().enumerate() {
                *slot = match index {
                    0 => PosXy {
                        x: frame as i16,
                        y: 0,
                    },
                    1 => PosXy {
                        x: 0,
                        y: -(frame as i16),
                    },
                    _ => PosXy { x: 0, y: 0 },
                };
            }
        }
        EnemyShake { tracks }
    }

    #[test]
    fn round_trip_is_byte_identical() {
        let value = fixture();
        let bytes = value.serialize();
        let parsed = EnemyShake::parse(&bytes).expect("fixture parses");
        assert_eq!(parsed, value);
        assert_eq!(parsed.tracks[0][19], PosXy { x: 19, y: 0 });
        assert_eq!(parsed.tracks[1][19], PosXy { x: 0, y: -19 });
        assert_eq!(parsed.serialize(), bytes);
    }

    #[test]
    fn rejects_truncation_at_every_prefix() {
        let bytes = fixture().serialize();
        for cut in 0..bytes.len() {
            assert!(
                EnemyShake::parse(&bytes[..cut]).is_err(),
                "prefix of {cut} bytes must not parse"
            );
        }
    }

    #[test]
    fn rejects_short_track() {
        let mut blocks = Vec::new();
        for _ in 0..TRACK_COUNT {
            blocks.push(build_tbl1(
                POS_XY_RECORD_SIZE,
                &[0u8; (TRACK_LEN - 1) * POS_XY_RECORD_SIZE as usize],
            ));
        }
        let bytes = build_tbb(&blocks);
        assert!(matches!(
            EnemyShake::parse(&bytes),
            Err(DataError::RecordCount {
                context: "EnemyShake track",
                ..
            })
        ));
    }

    #[test]
    fn rejects_two_tracks() {
        let bytes = build_tbb(&[
            build_tbl1(POS_XY_RECORD_SIZE, &[0u8; 80]),
            build_tbl1(POS_XY_RECORD_SIZE, &[0u8; 80]),
        ]);
        assert!(matches!(
            EnemyShake::parse(&bytes),
            Err(DataError::RecordCount {
                context: "EnemyShake sub-tables",
                ..
            })
        ));
    }
}

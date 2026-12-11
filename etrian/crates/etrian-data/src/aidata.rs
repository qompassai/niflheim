//! The shared battle-AI table layout (`MasterTbbData.AiData`),
//! carried by EO I MasterData entries #0–#137 (138 tables).
//!
//! An AiData file holds four TBL1 sub-tables, in the order the
//! managed struct's `AiTableIdx` enum names them:
//!
//! | # | Sub-table | Record | Count |
//! |---|---|---|---|
//! | 0 | EVENT | `DATA_EVENT`: 4 × `u16` | exactly 1 |
//! | 1 | DEAD | `DATA_DEAD`: 2 × `u16` | exactly 1 |
//! | 2 | JP_TABLE conditions | `DATA_CONDITION`: 2 × `u16` | varies |
//! | 3 | ACT_SET actions | `DATA_ACT`: `u8, u8, u16, u8, u8, u16` | varies |
//!
//! The managed `DATA_JP_TABLE` is a singleton wrapper — one JP table
//! per file, its condition array the flat sub-table 2 — and
//! `DATA_ACT_SET` likewise wraps the flat sub-table 3. Field
//! semantics beyond the layout are not asserted here: the record
//! fields are named by position, with the value distributions
//! observed at S2 recorded in `specs/data-layer.md` at INFERENCE
//! class. Census at S2: all 138 files parse end-to-end and
//! re-serialize byte-identically.

use crate::container::{TbbFile, Tbl1, build_tbb, build_tbl1, read_u16};
use crate::error::{DataError, Result};

/// Record size of the EVENT sub-table (`DATA_EVENT`, 4 × `u16`).
pub const EVENT_RECORD_SIZE: u32 = 8;
/// Record size of the DEAD sub-table (`DATA_DEAD`, 2 × `u16`).
pub const DEAD_RECORD_SIZE: u32 = 4;
/// Record size of the conditions sub-table (`DATA_CONDITION`).
pub const CONDITION_RECORD_SIZE: u32 = 4;
/// Record size of the actions sub-table (`DATA_ACT`).
pub const ACT_RECORD_SIZE: u32 = 8;
/// Bound on conditions per file (EO I maximum observed: 35).
pub const MAX_CONDITIONS: usize = 100_000;
/// Bound on actions per file (EO I maximum observed: 115).
pub const MAX_ACTS: usize = 100_000;

/// Sub-table 0: the file's single `DATA_EVENT` record (4 × `u16`;
/// field semantics undecoded).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiEvent {
    /// The four `u16` fields, in file order.
    pub fields: [u16; 4],
}

/// Sub-table 1: the file's single `DATA_DEAD` record (2 × `u16`;
/// field semantics undecoded).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiDead {
    /// The two `u16` fields, in file order.
    pub fields: [u16; 2],
}

/// One `DATA_CONDITION` record of sub-table 2 (2 × `u16`; field
/// semantics undecoded).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiCondition {
    /// First `u16` field.
    pub first: u16,
    /// Second `u16` field.
    pub second: u16,
}

/// One `DATA_ACT` record of sub-table 3: `u8, u8, u16, u8, u8, u16`
/// at byte offsets 0, 1, 2, 4, 5, 6. Fields are named by offset;
/// semantics undecoded (see the module docs).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiAct {
    /// Byte at offset 0.
    pub byte0: u8,
    /// Byte at offset 1.
    pub byte1: u8,
    /// `u16` at offset 2.
    pub word2: u16,
    /// Byte at offset 4.
    pub byte4: u8,
    /// Byte at offset 5.
    pub byte5: u8,
    /// `u16` at offset 6.
    pub word6: u16,
}

/// One decoded battle-AI table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiData {
    /// The EVENT record.
    pub event: AiEvent,
    /// The DEAD record.
    pub dead: AiDead,
    /// The JP_TABLE condition records, in file order.
    pub conditions: Vec<AiCondition>,
    /// The ACT_SET action records, in file order.
    pub acts: Vec<AiAct>,
}

/// Check one sub-table's record size against the layout.
fn expect_record_size(table: &Tbl1<'_>, expected: u32, context: &'static str) -> Result<()> {
    if table.record_size() != expected {
        return Err(DataError::RecordSize {
            context,
            expected,
            found: table.record_size(),
        });
    }
    Ok(())
}

/// Check one sub-table's record count against the layout.
fn expect_record_count(table: &Tbl1<'_>, expected: usize, context: &'static str) -> Result<()> {
    if table.record_count() != expected {
        return Err(DataError::RecordCount {
            context,
            expected,
            found: table.record_count(),
        });
    }
    Ok(())
}

impl AiData {
    /// Parse one AiData entry (a whole TBB1 file).
    ///
    /// # Errors
    /// Returns [`DataError`] on any container failure, a sub-table
    /// count other than four, a record size that differs from the
    /// layout's, an EVENT or DEAD record count other than one, or a
    /// condition/action count over its cap.
    pub fn parse(entry: &[u8]) -> Result<AiData> {
        let tbb = TbbFile::parse(entry)?;
        let subs = tbb.sub_tables();
        if subs.len() != 4 {
            return Err(DataError::RecordCount {
                context: "AiData sub-tables",
                expected: 4,
                found: subs.len(),
            });
        }
        let event_table = Tbl1::parse(subs[0])?;
        expect_record_size(&event_table, EVENT_RECORD_SIZE, "AiData EVENT")?;
        expect_record_count(&event_table, 1, "AiData EVENT")?;
        let dead_table = Tbl1::parse(subs[1])?;
        expect_record_size(&dead_table, DEAD_RECORD_SIZE, "AiData DEAD")?;
        expect_record_count(&dead_table, 1, "AiData DEAD")?;
        let condition_table = Tbl1::parse(subs[2])?;
        expect_record_size(&condition_table, CONDITION_RECORD_SIZE, "AiData conditions")?;
        if condition_table.record_count() > MAX_CONDITIONS {
            return Err(DataError::CountOverCap {
                context: "AiData conditions",
                count: condition_table.record_count(),
                cap: MAX_CONDITIONS,
            });
        }
        let act_table = Tbl1::parse(subs[3])?;
        expect_record_size(&act_table, ACT_RECORD_SIZE, "AiData actions")?;
        if act_table.record_count() > MAX_ACTS {
            return Err(DataError::CountOverCap {
                context: "AiData actions",
                count: act_table.record_count(),
                cap: MAX_ACTS,
            });
        }

        let event_data = event_table.data();
        let event = AiEvent {
            fields: [
                read_u16(event_data, 0, "AiData EVENT")?,
                read_u16(event_data, 2, "AiData EVENT")?,
                read_u16(event_data, 4, "AiData EVENT")?,
                read_u16(event_data, 6, "AiData EVENT")?,
            ],
        };
        let dead_data = dead_table.data();
        let dead = AiDead {
            fields: [
                read_u16(dead_data, 0, "AiData DEAD")?,
                read_u16(dead_data, 2, "AiData DEAD")?,
            ],
        };
        let condition_data = condition_table.data();
        let mut conditions = Vec::with_capacity(condition_table.record_count());
        for index in 0..condition_table.record_count() {
            let at = index * CONDITION_RECORD_SIZE as usize;
            conditions.push(AiCondition {
                first: read_u16(condition_data, at, "AiData condition")?,
                second: read_u16(condition_data, at + 2, "AiData condition")?,
            });
        }
        let act_data = act_table.data();
        let mut acts = Vec::with_capacity(act_table.record_count());
        for index in 0..act_table.record_count() {
            let at = index * ACT_RECORD_SIZE as usize;
            let record = act_table.record(index).ok_or(DataError::Truncated {
                context: "AiData action",
                needed: at + ACT_RECORD_SIZE as usize,
                actual: act_data.len(),
            })?;
            acts.push(AiAct {
                byte0: record[0],
                byte1: record[1],
                word2: read_u16(record, 2, "AiData action")?,
                byte4: record[4],
                byte5: record[5],
                word6: read_u16(record, 6, "AiData action")?,
            });
        }
        Ok(AiData {
            event,
            dead,
            conditions,
            acts,
        })
    }

    /// Re-serialize to the exact TBB1 file bytes the layout
    /// prescribes (round-trip partner of [`AiData::parse`]).
    pub fn serialize(&self) -> Vec<u8> {
        let mut event_data = Vec::with_capacity(EVENT_RECORD_SIZE as usize);
        for field in self.event.fields {
            event_data.extend_from_slice(&field.to_le_bytes());
        }
        let mut dead_data = Vec::with_capacity(DEAD_RECORD_SIZE as usize);
        for field in self.dead.fields {
            dead_data.extend_from_slice(&field.to_le_bytes());
        }
        let mut condition_data = Vec::with_capacity(self.conditions.len() * 4);
        for condition in &self.conditions {
            condition_data.extend_from_slice(&condition.first.to_le_bytes());
            condition_data.extend_from_slice(&condition.second.to_le_bytes());
        }
        let mut act_data = Vec::with_capacity(self.acts.len() * 8);
        for act in &self.acts {
            act_data.push(act.byte0);
            act_data.push(act.byte1);
            act_data.extend_from_slice(&act.word2.to_le_bytes());
            act_data.push(act.byte4);
            act_data.push(act.byte5);
            act_data.extend_from_slice(&act.word6.to_le_bytes());
        }
        build_tbb(&[
            build_tbl1(EVENT_RECORD_SIZE, &event_data),
            build_tbl1(DEAD_RECORD_SIZE, &dead_data),
            build_tbl1(CONDITION_RECORD_SIZE, &condition_data),
            build_tbl1(ACT_RECORD_SIZE, &act_data),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small well-formed AiData value.
    fn fixture() -> AiData {
        AiData {
            event: AiEvent {
                fields: [0, 0, 0, 0],
            },
            dead: AiDead { fields: [0, 0] },
            conditions: vec![
                AiCondition {
                    first: 20,
                    second: 1,
                },
                AiCondition {
                    first: 20,
                    second: 2,
                },
            ],
            acts: vec![
                AiAct {
                    byte0: 100,
                    byte1: 1,
                    word2: 0,
                    byte4: 0,
                    byte5: 21,
                    word6: 0,
                },
                AiAct {
                    byte0: 40,
                    byte1: 2,
                    word2: 400,
                    byte4: 0,
                    byte5: 23,
                    word6: 0,
                },
            ],
        }
    }

    #[test]
    fn round_trip_is_byte_identical() {
        let value = fixture();
        let bytes = value.serialize();
        let parsed = AiData::parse(&bytes).expect("fixture parses");
        assert_eq!(parsed, value);
        assert_eq!(parsed.serialize(), bytes);
    }

    #[test]
    fn rejects_truncation_at_every_prefix() {
        let bytes = fixture().serialize();
        for cut in 0..bytes.len() {
            assert!(
                AiData::parse(&bytes[..cut]).is_err(),
                "prefix of {cut} bytes must not parse"
            );
        }
    }

    #[test]
    fn rejects_wrong_condition_record_size() {
        // Rebuild the fixture with sub-table 2 framed at record
        // size 8 instead of 4: the layout check must refuse it.
        let value = fixture();
        let mut condition_data = Vec::new();
        for condition in &value.conditions {
            condition_data.extend_from_slice(&condition.first.to_le_bytes());
            condition_data.extend_from_slice(&condition.second.to_le_bytes());
            condition_data.extend_from_slice(&[0, 0, 0, 0]);
        }
        let bytes = build_tbb(&[
            build_tbl1(EVENT_RECORD_SIZE, &[0, 0, 0, 0, 0, 0, 0, 0]),
            build_tbl1(DEAD_RECORD_SIZE, &[0, 0, 0, 0]),
            build_tbl1(8, &condition_data),
            build_tbl1(ACT_RECORD_SIZE, &[]),
        ]);
        assert!(matches!(
            AiData::parse(&bytes),
            Err(DataError::RecordSize {
                context: "AiData conditions",
                ..
            })
        ));
    }

    #[test]
    fn rejects_two_event_records() {
        let bytes = build_tbb(&[
            build_tbl1(EVENT_RECORD_SIZE, &[0; 16]),
            build_tbl1(DEAD_RECORD_SIZE, &[0, 0, 0, 0]),
            build_tbl1(CONDITION_RECORD_SIZE, &[]),
            build_tbl1(ACT_RECORD_SIZE, &[]),
        ]);
        assert!(matches!(
            AiData::parse(&bytes),
            Err(DataError::RecordCount {
                context: "AiData EVENT",
                ..
            })
        ));
    }

    #[test]
    fn rejects_three_sub_tables() {
        let bytes = build_tbb(&[
            build_tbl1(EVENT_RECORD_SIZE, &[0; 8]),
            build_tbl1(DEAD_RECORD_SIZE, &[0, 0, 0, 0]),
            build_tbl1(CONDITION_RECORD_SIZE, &[]),
        ]);
        assert!(matches!(
            AiData::parse(&bytes),
            Err(DataError::RecordCount {
                context: "AiData sub-tables",
                ..
            })
        ));
    }
}

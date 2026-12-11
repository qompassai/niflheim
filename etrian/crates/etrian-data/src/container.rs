//! The TBB1/TBL1 container framing shared by MasterData tables.
//!
//! Layout (S1 inventory, re-verified at S2 against all 472 EO I
//! MasterData entries):
//!
//! - A TBB1 file is a 16-byte header — magic `TBB1`, header length
//!   16, sub-table count, logical length (the end of the last
//!   sub-table's data region) — followed by that many `u32` sub-table
//!   offsets relative to the file start. The header region is
//!   zero-padded to a 16-byte boundary, where the first sub-table
//!   begins.
//! - A TBL1 sub-table is a 16-byte header — magic `TBL1`, header
//!   length 16, data length, record size — followed by the record
//!   bytes (the data length is an exact multiple of the record
//!   size). The next sub-table starts at the next 16-byte boundary:
//!   the zero padding sits between sub-tables and belongs to the
//!   preceding sub-table's range. The file's logical length ends
//!   exactly at the last sub-table's data end, unpadded.
//!
//! Parsers borrow the input slice; serializers rebuild the framing
//! from the decoded parts, recomputing offsets and zero padding, so
//! a parse/serialize round-trip is byte-identical exactly when the
//! input was framed by these rules.

use crate::error::{DataError, Result};

/// Magic of a TBB1 container file.
pub const TBB_MAGIC: &[u8; 4] = b"TBB1";
/// Magic of a TBL1 record sub-table.
pub const TBL_MAGIC: &[u8; 4] = b"TBL1";
/// Fixed header length of both container headers, in bytes.
pub const HEADER_LEN: usize = 16;
/// Container alignment: header regions, sub-tables, and string
/// regions are padded to a multiple of this many bytes.
pub const ALIGNMENT: usize = 16;
/// Bound on sub-tables per TBB1 file (EO I maximum observed: 8;
/// checked before any allocation is sized by the count).
pub const MAX_SUB_TABLES: usize = 256;
/// Bound on one sub-table's declared data length, in bytes
/// (EO I maximum observed: 73,600).
pub const MAX_DATA_LEN: usize = 1 << 26;

/// Smallest multiple of [`ALIGNMENT`] that is `>= value`.
///
/// Callers guarantee `value` is far below `usize::MAX` (every input
/// length passed the caps in this module first), so the addition
/// cannot overflow.
pub fn align_up(value: usize) -> usize {
    debug_assert!(value <= MAX_DATA_LEN + ALIGNMENT);
    (value + (ALIGNMENT - 1)) & !(ALIGNMENT - 1)
}

/// Read a little-endian `u32` at `offset`, or fail typed.
pub fn read_u32(bytes: &[u8], offset: usize, context: &'static str) -> Result<u32> {
    let end = offset.checked_add(4).ok_or(DataError::Truncated {
        context,
        needed: usize::MAX,
        actual: bytes.len(),
    })?;
    let slice = bytes.get(offset..end).ok_or(DataError::Truncated {
        context,
        needed: end,
        actual: bytes.len(),
    })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Read a little-endian `u16` at `offset`, or fail typed.
pub fn read_u16(bytes: &[u8], offset: usize, context: &'static str) -> Result<u16> {
    let end = offset.checked_add(2).ok_or(DataError::Truncated {
        context,
        needed: usize::MAX,
        actual: bytes.len(),
    })?;
    let slice = bytes.get(offset..end).ok_or(DataError::Truncated {
        context,
        needed: end,
        actual: bytes.len(),
    })?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

/// Read a little-endian `i16` at `offset`, or fail typed.
pub fn read_i16(bytes: &[u8], offset: usize, context: &'static str) -> Result<i16> {
    Ok(read_u16(bytes, offset, context)? as i16)
}

/// Check a four-byte magic at the start of `bytes`.
fn check_magic(bytes: &[u8], magic: &[u8; 4], context: &'static str) -> Result<()> {
    let found: [u8; 4] =
        bytes
            .get(0..4)
            .map(|s| [s[0], s[1], s[2], s[3]])
            .ok_or(DataError::Truncated {
                context,
                needed: 4,
                actual: bytes.len(),
            })?;
    if &found != magic {
        return Err(DataError::BadMagic { context, found });
    }
    Ok(())
}

/// A parsed TBB1 container: its sub-table byte ranges, borrowed from
/// the input slice.
#[derive(Clone, Debug)]
pub struct TbbFile<'a> {
    offsets: Vec<u32>,
    sub_tables: Vec<&'a [u8]>,
    logical_len: usize,
    trailing: &'a [u8],
}

impl<'a> TbbFile<'a> {
    /// Parse the TBB1 framing of one MasterData entry.
    ///
    /// # Errors
    /// Returns [`DataError`] on a bad magic, a header length other
    /// than 16, a sub-table count over [`MAX_SUB_TABLES`], a logical
    /// length past the end of the slice, or any sub-table offset
    /// outside `[header_end, logical_len]` or out of order.
    pub fn parse(entry: &'a [u8]) -> Result<TbbFile<'a>> {
        check_magic(entry, TBB_MAGIC, "TBB1 header")?;
        let header_len = read_u32(entry, 4, "TBB1 header length")?;
        if header_len as usize != HEADER_LEN {
            return Err(DataError::BadHeaderLength {
                context: "TBB1 header",
                found: header_len,
            });
        }
        let count = read_u32(entry, 8, "TBB1 sub-table count")? as usize;
        if count > MAX_SUB_TABLES {
            return Err(DataError::CountOverCap {
                context: "TBB1 sub-table count",
                count,
                cap: MAX_SUB_TABLES,
            });
        }
        let logical_len = read_u32(entry, 12, "TBB1 logical length")? as usize;
        if logical_len > entry.len() {
            return Err(DataError::LengthMismatch {
                context: "TBB1 logical length",
                declared: logical_len,
                actual: entry.len(),
            });
        }
        let header_end = align_up(HEADER_LEN + 4 * count);
        let mut offsets = Vec::with_capacity(count);
        let mut sub_tables = Vec::with_capacity(count);
        for index in 0..count {
            let offset = read_u32(entry, HEADER_LEN + 4 * index, "TBB1 sub-table offset")?;
            let start = offset as usize;
            if start < header_end || start > logical_len {
                return Err(DataError::OffsetOutOfRange {
                    context: "TBB1 sub-table offset",
                    offset,
                    limit: logical_len,
                });
            }
            if let Some(&previous) = offsets.last()
                && offset < previous
            {
                return Err(DataError::NonMonotonicOffsets {
                    context: "TBB1 sub-table offsets",
                    index,
                });
            }
            offsets.push(offset);
            let end = if index + 1 < count {
                // The next offset is read now only for the range end;
                // it is validated on its own iteration as well.
                read_u32(entry, HEADER_LEN + 4 * (index + 1), "TBB1 sub-table offset")? as usize
            } else {
                logical_len
            };
            if end < start || end > logical_len {
                return Err(DataError::OffsetOutOfRange {
                    context: "TBB1 sub-table end",
                    offset: u32::try_from(end).unwrap_or(u32::MAX),
                    limit: logical_len,
                });
            }
            sub_tables.push(&entry[start..end]);
        }
        Ok(TbbFile {
            offsets,
            sub_tables,
            logical_len,
            trailing: &entry[logical_len..],
        })
    }

    /// The sub-table byte ranges, in file order.
    pub fn sub_tables(&self) -> &[&'a [u8]] {
        &self.sub_tables
    }

    /// The sub-table offsets relative to the file start, in file
    /// order.
    pub fn offsets(&self) -> &[u32] {
        &self.offsets
    }

    /// The declared logical length: the end of the last sub-table.
    pub fn logical_len(&self) -> usize {
        self.logical_len
    }

    /// Bytes past the logical length inside the entry slice
    /// (MasterData-level padding; all zero in EO I).
    pub fn trailing(&self) -> &'a [u8] {
        self.trailing
    }
}

/// Rebuild a TBB1 file from its sub-table byte blocks, recomputing
/// the offset table and the zero padding. Each block starts at the
/// next 16-byte boundary; the logical length ends at the last
/// block's end, unpadded.
pub fn build_tbb(sub_tables: &[Vec<u8>]) -> Vec<u8> {
    assert!(
        sub_tables.len() <= MAX_SUB_TABLES,
        "sub-table count over cap is an internal invariant violation"
    );
    let header_end = align_up(HEADER_LEN + 4 * sub_tables.len());
    let mut offsets = Vec::with_capacity(sub_tables.len());
    let mut cursor = header_end;
    for block in sub_tables {
        cursor = align_up(cursor);
        offsets.push(u32::try_from(cursor).expect("sub-table offset fits u32"));
        cursor += block.len();
    }
    let logical_len = cursor;
    let mut out = vec![0u8; logical_len];
    out[0..4].copy_from_slice(TBB_MAGIC);
    out[4..8].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    out[8..12].copy_from_slice(&(sub_tables.len() as u32).to_le_bytes());
    out[12..16].copy_from_slice(&(logical_len as u32).to_le_bytes());
    for (index, offset) in offsets.iter().enumerate() {
        let at = HEADER_LEN + 4 * index;
        out[at..at + 4].copy_from_slice(&offset.to_le_bytes());
    }
    for (index, block) in sub_tables.iter().enumerate() {
        let at = offsets[index] as usize;
        out[at..at + block.len()].copy_from_slice(block);
    }
    out
}

/// A parsed TBL1 sub-table: fixed-size records over a borrowed data
/// region, plus the sub-table's trailing padding bytes.
#[derive(Clone, Debug)]
pub struct Tbl1<'a> {
    record_size: u32,
    data: &'a [u8],
    tail: &'a [u8],
}

impl<'a> Tbl1<'a> {
    /// Parse the TBL1 framing of one sub-table.
    ///
    /// # Errors
    /// Returns [`DataError`] on a bad magic, a header length other
    /// than 16, a zero record size, a data length over
    /// [`MAX_DATA_LEN`] or past the end of the slice, or a data
    /// length that is not an exact multiple of the record size.
    pub fn parse(sub_table: &'a [u8]) -> Result<Tbl1<'a>> {
        check_magic(sub_table, TBL_MAGIC, "TBL1 header")?;
        let header_len = read_u32(sub_table, 4, "TBL1 header length")?;
        if header_len as usize != HEADER_LEN {
            return Err(DataError::BadHeaderLength {
                context: "TBL1 header",
                found: header_len,
            });
        }
        let data_len = read_u32(sub_table, 8, "TBL1 data length")? as usize;
        if data_len > MAX_DATA_LEN {
            return Err(DataError::CountOverCap {
                context: "TBL1 data length",
                count: data_len,
                cap: MAX_DATA_LEN,
            });
        }
        let record_size = read_u32(sub_table, 12, "TBL1 record size")?;
        if record_size == 0 {
            return Err(DataError::RecordSize {
                context: "TBL1 record size",
                expected: 1,
                found: 0,
            });
        }
        if !data_len.is_multiple_of(record_size as usize) {
            return Err(DataError::DataLengthNotMultiple {
                context: "TBL1 data",
                data_len,
                record_size,
            });
        }
        let data_end = HEADER_LEN
            .checked_add(data_len)
            .ok_or(DataError::LengthMismatch {
                context: "TBL1 data length",
                declared: data_len,
                actual: sub_table.len(),
            })?;
        if data_end > sub_table.len() {
            return Err(DataError::LengthMismatch {
                context: "TBL1 data length",
                declared: data_len,
                actual: sub_table.len().saturating_sub(HEADER_LEN),
            });
        }
        Ok(Tbl1 {
            record_size,
            data: &sub_table[HEADER_LEN..data_end],
            tail: &sub_table[data_end..],
        })
    }

    /// The declared record size in bytes.
    pub fn record_size(&self) -> u32 {
        self.record_size
    }

    /// The number of whole records in the data region.
    pub fn record_count(&self) -> usize {
        self.data.len() / self.record_size as usize
    }

    /// The raw record bytes.
    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    /// One record's bytes by index, or `None` when out of range.
    pub fn record(&self, index: usize) -> Option<&'a [u8]> {
        let size = self.record_size as usize;
        let start = index.checked_mul(size)?;
        let end = start.checked_add(size)?;
        self.data.get(start..end)
    }

    /// Bytes past the data region inside the sub-table's range:
    /// the zero padding before the next sub-table's 16-byte
    /// boundary (all zero in EO I; empty for the last sub-table).
    pub fn tail(&self) -> &'a [u8] {
        self.tail
    }
}

/// Rebuild a TBL1 sub-table block from a record size and the raw
/// record bytes: header + data, no trailing padding (the padding
/// between sub-tables is [`build_tbb`]'s concern).
pub fn build_tbl1(record_size: u32, data: &[u8]) -> Vec<u8> {
    assert!(record_size > 0, "record size is an internal invariant");
    assert!(
        data.len().is_multiple_of(record_size as usize),
        "data length must be a multiple of the record size"
    );
    let mut out = vec![0u8; HEADER_LEN + data.len()];
    out[0..4].copy_from_slice(TBL_MAGIC);
    out[4..8].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    out[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
    out[12..16].copy_from_slice(&record_size.to_le_bytes());
    out[HEADER_LEN..HEADER_LEN + data.len()].copy_from_slice(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a small well-formed TBB1 file with two TBL1 sub-tables.
    fn fixture() -> Vec<u8> {
        let first = build_tbl1(4, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let second = build_tbl1(2, &[9, 10]);
        build_tbb(&[first, second])
    }

    #[test]
    fn tbb_round_trip_is_byte_identical() {
        let bytes = fixture();
        let parsed = TbbFile::parse(&bytes).expect("fixture parses");
        assert_eq!(parsed.sub_tables().len(), 2);
        assert_eq!(parsed.logical_len(), bytes.len());
        assert!(parsed.trailing().is_empty());
        let rebuilt = build_tbb(
            &parsed
                .sub_tables()
                .iter()
                .map(|s| s.to_vec())
                .collect::<Vec<_>>(),
        );
        assert_eq!(rebuilt, bytes);
    }

    #[test]
    fn tbl_round_trip_is_byte_identical() {
        let bytes = build_tbl1(4, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let parsed = Tbl1::parse(&bytes).expect("fixture parses");
        assert_eq!(parsed.record_size(), 4);
        assert_eq!(parsed.record_count(), 3);
        assert_eq!(parsed.record(1), Some(&[5, 6, 7, 8][..]));
        assert_eq!(parsed.record(3), None);
        // A standalone block carries no padding; the padding sits
        // between sub-tables inside a TBB file.
        assert!(parsed.tail().is_empty());
        assert_eq!(build_tbl1(parsed.record_size(), parsed.data()), bytes);
    }

    #[test]
    fn tbb_places_padding_between_sub_tables_not_after_last() {
        // First block is 16 + 8 = 24 bytes: the second must start
        // at the next 16-byte boundary (offset 64 in a two-table
        // file whose header region ends at 32), and the logical
        // length must end at the second block's data end.
        let first = build_tbl1(4, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let second = build_tbl1(4, &[9, 10, 11, 12]);
        let bytes = build_tbb(&[first, second]);
        assert_eq!(bytes.len(), 64 + 20);
        let parsed = TbbFile::parse(&bytes).expect("fixture parses");
        let subs = parsed.sub_tables();
        assert_eq!(subs[0].len(), 32); // 24 data bytes + 8 padding
        assert_eq!(subs[1].len(), 20); // last block: no padding
        let first_tbl = Tbl1::parse(subs[0]).expect("first parses");
        assert_eq!(first_tbl.tail(), &[0u8; 8][..]);
        let second_tbl = Tbl1::parse(subs[1]).expect("second parses");
        assert!(second_tbl.tail().is_empty());
    }

    #[test]
    fn tbb_rejects_bad_magic() {
        let mut bytes = fixture();
        bytes[0] = b'X';
        assert!(matches!(
            TbbFile::parse(&bytes),
            Err(DataError::BadMagic { .. })
        ));
    }

    #[test]
    fn tbb_rejects_truncation_at_every_prefix() {
        let bytes = fixture();
        for cut in 0..bytes.len() {
            assert!(
                TbbFile::parse(&bytes[..cut]).is_err(),
                "prefix of {cut} bytes must not parse"
            );
        }
    }

    #[test]
    fn tbb_rejects_offset_past_logical_len() {
        let mut bytes = fixture();
        // Second sub-table offset (index 1) lives at byte 20.
        bytes[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            TbbFile::parse(&bytes),
            Err(DataError::OffsetOutOfRange { .. })
        ));
    }

    #[test]
    fn tbb_rejects_count_over_cap() {
        let mut bytes = fixture();
        bytes[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            TbbFile::parse(&bytes),
            Err(DataError::CountOverCap { .. })
        ));
    }

    #[test]
    fn tbl_rejects_data_length_not_multiple_of_record_size() {
        let mut bytes = build_tbl1(4, &[1, 2, 3, 4]);
        bytes[8..12].copy_from_slice(&6u32.to_le_bytes());
        assert!(matches!(
            Tbl1::parse(&bytes),
            Err(DataError::DataLengthNotMultiple { .. })
        ));
    }

    #[test]
    fn tbl_rejects_zero_record_size() {
        let mut bytes = build_tbl1(4, &[1, 2, 3, 4]);
        bytes[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            Tbl1::parse(&bytes),
            Err(DataError::RecordSize { .. })
        ));
    }

    #[test]
    fn tbl_rejects_declared_data_past_slice() {
        let bytes = build_tbl1(4, &[1, 2, 3, 4]);
        // Cut inside the data region: the header still declares 4
        // data bytes but only 2 remain.
        let cut = &bytes[..bytes.len() - 2];
        assert!(matches!(
            Tbl1::parse(cut),
            Err(DataError::LengthMismatch { .. })
        ));
    }
}

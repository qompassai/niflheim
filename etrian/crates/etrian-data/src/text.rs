//! MTBL message/name tables (`MasterMbbData.MTBL_Data`): the
//! string tables inside MasterData's MBB/CBIN message files
//! (39 sub-tables across 30 EO I files).
//!
//! Layout, proven at S2 against all 39 sub-tables:
//!
//! - A 16-byte header — magic `MTBL`, header length 16, data
//!   length, slot count — followed by the data region.
//! - The data region opens with one `u32` field whose semantics are
//!   undecoded (named `field_a` here; observed values include 0, 1,
//!   9, 100, 190, 200, 1009, 4001), then `count` `u32` offsets
//!   relative to the data region's start. An offset of 0 marks an
//!   empty slot; the table is sparse in most files.
//! - String records begin at the first 16-byte boundary after the
//!   offset table; the first non-empty slot's offset always equals
//!   that boundary. A record runs to the next non-empty offset (or
//!   the data region's end) and holds `u16` code units, zero-padded.
//!   The code units are glyph indices in the game's font encoding,
//!   not Unicode: mapping them to text needs the font's character
//!   map, which lives in the asset data, not in MasterData. Some
//!   files use code units with the high bit set (e.g. the `0x8068`
//!   record prefix in `_Event_EventProgramMes_mbb`), consistent
//!   with control/flag codes inside message text.
//!
//! The managed struct's fifth header word is the data region's
//! first word (`field_a`): `MTBL_FILEHEADER` is five `u32`s wide,
//! and its last field overlaps what the framing reads as data.

use crate::container::{HEADER_LEN, align_up, read_u32};
use crate::error::{DataError, Result};

/// Magic of an MTBL sub-table.
pub const MTBL_MAGIC: &[u8; 4] = b"MTBL";
/// Bound on slots per MTBL sub-table (EO I maximum observed:
/// 4,512; checked before any allocation is sized by the count).
pub const MAX_SLOTS: usize = 100_000;
/// Bound on one MTBL data region, in bytes (EO I maximum observed:
/// 73,600).
pub const MAX_DATA_LEN: usize = 1 << 26;

/// A parsed MTBL sub-table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mtbl {
    field_a: u32,
    offsets: Vec<u32>,
    records: Vec<Option<Vec<u16>>>,
    tail: Vec<u8>,
}

impl Mtbl {
    /// Parse one MTBL sub-table (the slice starts at the `MTBL`
    /// magic).
    ///
    /// # Errors
    /// Returns [`DataError`] on a bad magic, a header length other
    /// than 16, a data length over [`MAX_DATA_LEN`] or past the end
    /// of the slice, a slot count over [`MAX_SLOTS`], an offset
    /// pointing into the offset table or past the data region,
    /// offsets out of order, a first record that does not start at
    /// the string region's base, or a record with an odd byte
    /// length.
    pub fn parse(sub_table: &[u8]) -> Result<Mtbl> {
        let found: [u8; 4] = sub_table
            .get(0..4)
            .map(|s| [s[0], s[1], s[2], s[3]])
            .ok_or(DataError::Truncated {
                context: "MTBL header",
                needed: 4,
                actual: sub_table.len(),
            })?;
        if &found != MTBL_MAGIC {
            return Err(DataError::BadMagic {
                context: "MTBL header",
                found,
            });
        }
        let header_len = read_u32(sub_table, 4, "MTBL header length")?;
        if header_len as usize != HEADER_LEN {
            return Err(DataError::BadHeaderLength {
                context: "MTBL header",
                found: header_len,
            });
        }
        let data_len = read_u32(sub_table, 8, "MTBL data length")? as usize;
        if data_len > MAX_DATA_LEN {
            return Err(DataError::CountOverCap {
                context: "MTBL data length",
                count: data_len,
                cap: MAX_DATA_LEN,
            });
        }
        let count = read_u32(sub_table, 12, "MTBL slot count")? as usize;
        if count > MAX_SLOTS {
            return Err(DataError::CountOverCap {
                context: "MTBL slot count",
                count,
                cap: MAX_SLOTS,
            });
        }
        let data_end = HEADER_LEN
            .checked_add(data_len)
            .ok_or(DataError::LengthMismatch {
                context: "MTBL data length",
                declared: data_len,
                actual: sub_table.len(),
            })?;
        if data_end > sub_table.len() {
            return Err(DataError::LengthMismatch {
                context: "MTBL data length",
                declared: data_len,
                actual: sub_table.len().saturating_sub(HEADER_LEN),
            });
        }
        let data = &sub_table[HEADER_LEN..data_end];
        let table_bytes = 4usize
            .checked_add(4 * count)
            .ok_or(DataError::CountOverCap {
                context: "MTBL slot count",
                count,
                cap: MAX_SLOTS,
            })?;
        if data_len < table_bytes {
            return Err(DataError::LengthMismatch {
                context: "MTBL offset table",
                declared: table_bytes,
                actual: data_len,
            });
        }
        let field_a = read_u32(data, 0, "MTBL field A")?;
        let mut offsets = Vec::with_capacity(count);
        for index in 0..count {
            offsets.push(read_u32(data, 4 + 4 * index, "MTBL offset")?);
        }
        let base = align_up(table_bytes);
        if data_len < base {
            return Err(DataError::LengthMismatch {
                context: "MTBL string region",
                declared: data_len,
                actual: base,
            });
        }
        // Validate the offset table before deriving any record
        // range from it: non-empty offsets are non-decreasing, lie
        // inside the string region, and the first one is the base.
        let mut previous: Option<u32> = None;
        for (index, &offset) in offsets.iter().enumerate() {
            if offset == 0 {
                continue;
            }
            if (offset as usize) < base || offset as usize >= data_len {
                return Err(DataError::OffsetOutOfRange {
                    context: "MTBL string offset",
                    offset,
                    limit: data_len,
                });
            }
            if let Some(prev) = previous {
                if offset < prev {
                    return Err(DataError::NonMonotonicOffsets {
                        context: "MTBL string offsets",
                        index,
                    });
                }
            } else if offset as usize != base {
                return Err(DataError::OffsetOutOfRange {
                    context: "MTBL first string offset",
                    offset,
                    limit: base,
                });
            }
            previous = Some(offset);
        }
        let mut records: Vec<Option<Vec<u16>>> = Vec::with_capacity(count);
        for index in 0..count {
            let offset = offsets[index] as usize;
            if offset == 0 {
                records.push(None);
                continue;
            }
            let end = offsets[index + 1..]
                .iter()
                .copied()
                .find(|&next| next != 0)
                .map_or(data_len, |next| next as usize);
            let byte_len = end - offset;
            if !byte_len.is_multiple_of(2) {
                return Err(DataError::OddDataLength {
                    context: "MTBL string record",
                    data_len: byte_len,
                });
            }
            let mut units = Vec::with_capacity(byte_len / 2);
            for at in (offset..end).step_by(2) {
                let lo = data[at];
                let hi = data[at + 1];
                units.push(u16::from_le_bytes([lo, hi]));
            }
            records.push(Some(units));
        }
        Ok(Mtbl {
            field_a,
            offsets,
            records,
            tail: sub_table[data_end..].to_vec(),
        })
    }

    /// The data region's first `u32` (semantics undecoded).
    pub fn field_a(&self) -> u32 {
        self.field_a
    }

    /// The slot count (empty slots included).
    pub fn slot_count(&self) -> usize {
        self.offsets.len()
    }

    /// The raw offset of one slot (0 = empty), or `None` when the
    /// slot index is out of range.
    pub fn offset(&self, slot: usize) -> Option<u32> {
        self.offsets.get(slot).copied()
    }

    /// One slot's raw code units, including zero padding, or `None`
    /// for an empty slot or an out-of-range index.
    pub fn record(&self, slot: usize) -> Option<&[u16]> {
        self.records.get(slot).and_then(|r| r.as_deref())
    }

    /// One slot's code units with trailing zero padding removed —
    /// the message's glyph-code sequence as authored.
    pub fn codes(&self, slot: usize) -> Option<&[u16]> {
        let record = self.record(slot)?;
        let mut end = record.len();
        while end > 0 && record[end - 1] == 0 {
            end -= 1;
        }
        Some(&record[..end])
    }

    /// Bytes past the data region inside the sub-table slice
    /// (none in EO I: the sub-table ends exactly at the data
    /// region's end).
    pub fn tail(&self) -> &[u8] {
        &self.tail
    }

    /// Re-serialize to the exact sub-table bytes (round-trip
    /// partner of [`Mtbl::parse`]).
    pub fn serialize(&self) -> Vec<u8> {
        let count = self.offsets.len();
        let base = align_up(4 + 4 * count);
        let mut data_len = base;
        for record in self.records.iter().flatten() {
            data_len += record.len() * 2;
        }
        let mut out = vec![0u8; HEADER_LEN + data_len + self.tail.len()];
        out[0..4].copy_from_slice(MTBL_MAGIC);
        out[4..8].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());
        out[8..12].copy_from_slice(&(data_len as u32).to_le_bytes());
        out[12..16].copy_from_slice(&(count as u32).to_le_bytes());
        let mut at = HEADER_LEN;
        out[at..at + 4].copy_from_slice(&self.field_a.to_le_bytes());
        at += 4;
        for offset in &self.offsets {
            out[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            at += 4;
        }
        // The zero padding between the offset table and the string
        // region is already in place (out is zero-filled); records
        // follow contiguously in slot order.
        let mut cursor = HEADER_LEN + base;
        for (index, record) in self.records.iter().enumerate() {
            let Some(units) = record else { continue };
            assert_eq!(
                self.offsets[index] as usize,
                cursor - HEADER_LEN,
                "record offsets must be contiguous in slot order"
            );
            for unit in units {
                out[cursor..cursor + 2].copy_from_slice(&unit.to_le_bytes());
                cursor += 2;
            }
        }
        assert_eq!(
            cursor,
            HEADER_LEN + data_len,
            "records fill the data region"
        );
        out[HEADER_LEN + data_len..].copy_from_slice(&self.tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a well-formed MTBL sub-table: three slots, the middle
    /// one empty.
    fn fixture() -> Vec<u8> {
        let count = 3usize;
        let base = align_up(4 + 4 * count); // 16
        let first: [u16; 4] = [0x03AD, 0x056C, 0x0000, 0x0000]; // 8 bytes
        let third: [u16; 2] = [0x0014, 0x0000]; // 4 bytes
        let data_len = base + 8 + 4;
        let mut out = vec![0u8; HEADER_LEN + data_len];
        out[0..4].copy_from_slice(MTBL_MAGIC);
        out[4..8].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());
        out[8..12].copy_from_slice(&(data_len as u32).to_le_bytes());
        out[12..16].copy_from_slice(&(count as u32).to_le_bytes());
        let mut at = HEADER_LEN + 4;
        for offset in [base as u32, 0, (base + 8) as u32] {
            out[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            at += 4;
        }
        let mut cursor = HEADER_LEN + base;
        for unit in first {
            out[cursor..cursor + 2].copy_from_slice(&unit.to_le_bytes());
            cursor += 2;
        }
        for unit in third {
            out[cursor..cursor + 2].copy_from_slice(&unit.to_le_bytes());
            cursor += 2;
        }
        out
    }

    #[test]
    fn round_trip_is_byte_identical() {
        let bytes = fixture();
        let parsed = Mtbl::parse(&bytes).expect("fixture parses");
        assert_eq!(parsed.slot_count(), 3);
        assert_eq!(parsed.field_a(), 0);
        assert_eq!(parsed.record(0), Some(&[0x03AD, 0x056C, 0, 0][..]));
        assert_eq!(parsed.record(1), None);
        assert_eq!(parsed.codes(0), Some(&[0x03AD, 0x056C][..]));
        assert_eq!(parsed.codes(2), Some(&[0x0014][..]));
        assert_eq!(parsed.codes(3), None);
        assert!(parsed.tail().is_empty());
        assert_eq!(parsed.serialize(), bytes);
    }

    #[test]
    fn rejects_truncation_at_every_prefix() {
        let bytes = fixture();
        for cut in 0..bytes.len() {
            assert!(
                Mtbl::parse(&bytes[..cut]).is_err(),
                "prefix of {cut} bytes must not parse"
            );
        }
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = fixture();
        bytes[1] = b'X';
        assert!(matches!(
            Mtbl::parse(&bytes),
            Err(DataError::BadMagic { .. })
        ));
    }

    #[test]
    fn rejects_offset_into_offset_table() {
        let mut bytes = fixture();
        // Slot 0's offset lives at byte 20; point it into the
        // offset table (below the string region's base of 16).
        bytes[20..24].copy_from_slice(&8u32.to_le_bytes());
        assert!(matches!(
            Mtbl::parse(&bytes),
            Err(DataError::OffsetOutOfRange { .. })
        ));
    }

    #[test]
    fn rejects_non_monotonic_offsets() {
        // Four slots with offsets [32, 48, 40, 0]: the third
        // non-empty offset drops below the second.
        let count = 4usize;
        let base = align_up(4 + 4 * count); // 32
        let data_len = base + 48;
        let mut bytes = vec![0u8; HEADER_LEN + data_len];
        bytes[0..4].copy_from_slice(MTBL_MAGIC);
        bytes[4..8].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());
        bytes[8..12].copy_from_slice(&(data_len as u32).to_le_bytes());
        bytes[12..16].copy_from_slice(&(count as u32).to_le_bytes());
        let mut at = HEADER_LEN + 4;
        for offset in [32u32, 48, 40, 0] {
            bytes[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            at += 4;
        }
        assert!(matches!(
            Mtbl::parse(&bytes),
            Err(DataError::NonMonotonicOffsets { .. })
        ));
    }

    #[test]
    fn rejects_slot_count_over_cap() {
        let mut bytes = fixture();
        bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            Mtbl::parse(&bytes),
            Err(DataError::CountOverCap { .. })
        ));
    }
}

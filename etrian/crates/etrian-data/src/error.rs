//! Typed parse failures for the MasterData formats.
//!
//! Every parser in this crate returns [`DataError`] on malformed
//! input: external data is never indexed, sliced, or unwrapped
//! without a preceding bounds check, so a corrupt table fails with a
//! named error instead of a panic (Tiger Style: typed errors for
//! external data, assertions for internal invariants).

use core::fmt;

/// One named way a MasterData byte slice can fail to parse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataError {
    /// The slice ends before a required field or record.
    Truncated {
        /// What was being read when the slice ran out.
        context: &'static str,
        /// Bytes the read required.
        needed: usize,
        /// Bytes actually present.
        actual: usize,
    },
    /// A four-byte magic did not match the expected format magic.
    BadMagic {
        /// Which format's magic was expected.
        context: &'static str,
        /// The four bytes found instead.
        found: [u8; 4],
    },
    /// A header's declared header length is not the format's fixed
    /// header length.
    BadHeaderLength {
        /// Which format's header was read.
        context: &'static str,
        /// The declared header length found.
        found: u32,
    },
    /// A declared length disagrees with the slice it must fit in.
    LengthMismatch {
        /// Which length was checked.
        context: &'static str,
        /// The declared length.
        declared: usize,
        /// The length available.
        actual: usize,
    },
    /// A TBL1 sub-table's record size is not the size the typed
    /// layout requires.
    RecordSize {
        /// Which sub-table was checked.
        context: &'static str,
        /// The record size the layout requires.
        expected: u32,
        /// The record size found.
        found: u32,
    },
    /// A fixed-count sub-table holds a different number of records.
    RecordCount {
        /// Which sub-table was checked.
        context: &'static str,
        /// The record count the layout requires.
        expected: usize,
        /// The record count found.
        found: usize,
    },
    /// A TBL1 data length is not an exact multiple of its record
    /// size, so the record framing is ambiguous.
    DataLengthNotMultiple {
        /// Which sub-table was checked.
        context: &'static str,
        /// The declared data length.
        data_len: usize,
        /// The declared record size.
        record_size: u32,
    },
    /// A count field exceeds the crate's named bound for that count;
    /// checked before any allocation is sized by it.
    CountOverCap {
        /// Which count was checked.
        context: &'static str,
        /// The count found.
        count: usize,
        /// The bound it exceeded.
        cap: usize,
    },
    /// An offset points outside the region it must index.
    OffsetOutOfRange {
        /// Which offset was checked.
        context: &'static str,
        /// The offset value found.
        offset: u32,
        /// The exclusive upper bound it had to stay under.
        limit: usize,
    },
    /// An offset table is not monotonic (empty slots excluded), so
    /// record ranges cannot be derived from it.
    NonMonotonicOffsets {
        /// Which offset table was checked.
        context: &'static str,
        /// Index of the first offset that breaks monotonicity.
        index: usize,
    },
    /// A byte length that must hold whole `u16` code units is odd.
    OddDataLength {
        /// Which region was checked.
        context: &'static str,
        /// The odd length found.
        data_len: usize,
    },
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DataError::Truncated {
                context,
                needed,
                actual,
            } => write!(
                f,
                "truncated {context}: needed {needed} bytes, have {actual}"
            ),
            DataError::BadMagic { context, found } => {
                write!(f, "bad magic for {context}: {found:?}")
            }
            DataError::BadHeaderLength { context, found } => {
                write!(f, "bad header length for {context}: {found}")
            }
            DataError::LengthMismatch {
                context,
                declared,
                actual,
            } => write!(
                f,
                "length mismatch for {context}: declared {declared}, available {actual}"
            ),
            DataError::RecordSize {
                context,
                expected,
                found,
            } => write!(
                f,
                "record size mismatch for {context}: expected {expected}, found {found}"
            ),
            DataError::RecordCount {
                context,
                expected,
                found,
            } => write!(
                f,
                "record count mismatch for {context}: expected {expected}, found {found}"
            ),
            DataError::DataLengthNotMultiple {
                context,
                data_len,
                record_size,
            } => write!(
                f,
                "data length {data_len} is not a multiple of record size {record_size} for {context}"
            ),
            DataError::CountOverCap {
                context,
                count,
                cap,
            } => write!(f, "count {count} exceeds cap {cap} for {context}"),
            DataError::OffsetOutOfRange {
                context,
                offset,
                limit,
            } => write!(
                f,
                "offset {offset} out of range for {context}: limit {limit}"
            ),
            DataError::NonMonotonicOffsets { context, index } => {
                write!(f, "non-monotonic offsets for {context} at index {index}")
            }
            DataError::OddDataLength { context, data_len } => {
                write!(f, "odd data length {data_len} for {context}")
            }
        }
    }
}

impl std::error::Error for DataError {}

/// Parse result for this crate.
pub type Result<T> = std::result::Result<T, DataError>;

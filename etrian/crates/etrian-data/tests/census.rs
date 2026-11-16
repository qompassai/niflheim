#![forbid(unsafe_code)]
//! Env-gated census: prove the format decoders against the study
//! tree's copies of EO I's MasterData (S1's data directory).
//!
//! Runs only when `ETRIAN_STUDY_DATA_DIR` names a directory holding
//! `MasterData.bin` and `MasterOffset.bin`; otherwise every test
//! returns immediately. No original data is read by the build and
//! none is stored in this repository — this test is the S2 gate's
//! evidence run, executed on primo against the quarantined study
//! copies.

use std::env;
use std::fs;
use std::path::PathBuf;

use etrian_data::aidata::AiData;
use etrian_data::container::{TbbFile, build_tbb};
use etrian_data::enemyshake::EnemyShake;
use etrian_data::text::Mtbl;

/// MasterData entry count (MasterOffset holds one `u32` word
/// offset per entry).
const ENTRY_COUNT: usize = 472;
/// Entries that are TBB1 containers (S1 census).
const TBB_COUNT: usize = 199;
/// Battle-AI tables sharing the AiData layout (entries #0–#137).
const AI_COUNT: usize = 138;
/// MTBL sub-tables across all entries (S1 census).
const MTBL_COUNT: usize = 39;

/// The study data directory, when the gate is armed.
fn study_dir() -> Option<PathBuf> {
    env::var_os("ETRIAN_STUDY_DATA_DIR").map(PathBuf::from)
}

/// Load MasterData and slice it into entries by MasterOffset
/// (word offsets, ×4 bytes).
fn load_entries() -> Option<Vec<Vec<u8>>> {
    let dir = study_dir()?;
    let master_data = fs::read(dir.join("MasterData.bin")).expect("MasterData.bin readable");
    let master_offset = fs::read(dir.join("MasterOffset.bin")).expect("MasterOffset.bin readable");
    assert_eq!(master_offset.len(), ENTRY_COUNT * 4);
    let mut offsets = Vec::with_capacity(ENTRY_COUNT);
    for index in 0..ENTRY_COUNT {
        let at = index * 4;
        offsets.push(
            u32::from_le_bytes([
                master_offset[at],
                master_offset[at + 1],
                master_offset[at + 2],
                master_offset[at + 3],
            ]) as usize
                * 4,
        );
    }
    let mut entries = Vec::with_capacity(ENTRY_COUNT);
    for index in 0..ENTRY_COUNT {
        let start = offsets[index];
        let end = if index + 1 < ENTRY_COUNT {
            offsets[index + 1]
        } else {
            master_data.len()
        };
        entries.push(master_data[start..end].to_vec());
    }
    Some(entries)
}

#[test]
fn census_tbb_round_trip_all_entries() {
    let Some(entries) = load_entries() else {
        return;
    };
    let mut tbb_seen = 0usize;
    for entry in &entries {
        if !entry.starts_with(b"TBB1") {
            continue;
        }
        tbb_seen += 1;
        let parsed = TbbFile::parse(entry).expect("every TBB1 entry parses");
        let rebuilt = build_tbb(
            &parsed
                .sub_tables()
                .iter()
                .map(|s| s.to_vec())
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            rebuilt,
            entry[..parsed.logical_len()],
            "TBB round-trip is byte-identical"
        );
        assert!(
            parsed.trailing().iter().all(|&b| b == 0),
            "MasterData-level padding is all zero"
        );
    }
    assert_eq!(tbb_seen, TBB_COUNT);
}

#[test]
fn census_ai_data_all_138() {
    let Some(entries) = load_entries() else {
        return;
    };
    let mut total_conditions = 0usize;
    let mut total_acts = 0usize;
    for entry in entries.iter().take(AI_COUNT) {
        let parsed = AiData::parse(entry).expect("every AI table parses");
        total_conditions += parsed.conditions.len();
        total_acts += parsed.acts.len();
        let tbb = TbbFile::parse(entry).expect("AI entry is a TBB file");
        assert_eq!(
            parsed.serialize(),
            entry[..tbb.logical_len()],
            "AiData round-trip is byte-identical"
        );
    }
    assert!(total_conditions > 0, "conditions were decoded");
    assert!(total_acts > 0, "actions were decoded");
}

#[test]
fn census_enemy_shake_140() {
    let Some(entries) = load_entries() else {
        return;
    };
    let parsed = EnemyShake::parse(&entries[140]).expect("EnemyShake parses");
    // The three tracks as extracted at S2 (serialized values; the
    // identical sequence is built from immediates by
    // ShakeController's cctor — see specs/data-layer.md).
    let expected: [[(i16, i16); 20]; 3] = [
        [
            (-1, 0),
            (-2, -1),
            (-1, -2),
            (0, -2),
            (1, -2),
            (2, 0),
            (1, 2),
            (-1, 3),
            (-3, 2),
            (-4, -1),
            (-3, -4),
            (0, -5),
            (4, -4),
            (6, 0),
            (5, 6),
            (-1, 7),
            (-6, 4),
            (-5, -1),
            (-2, -3),
            (0, -2),
        ],
        [
            (-2, -1),
            (0, -2),
            (1, -1),
            (2, 1),
            (-1, 2),
            (-3, 1),
            (-3, -3),
            (0, -5),
            (4, -2),
            (3, 3),
            (-2, 5),
            (-6, 1),
            (-6, -5),
            (2, -9),
            (9, -3),
            (6, 7),
            (-3, 7),
            (-6, 1),
            (-3, -3),
            (0, -2),
        ],
        [
            (1, 1),
            (-1, 0),
            (0, -1),
            (-1, 0),
            (1, 1),
            (0, 0),
            (2, -1),
            (-4, 0),
            (4, 1),
            (-1, 0),
            (2, -1),
            (-4, 0),
            (5, 1),
            (-1, 0),
            (5, -1),
            (-8, 0),
            (6, 1),
            (-2, 0),
            (1, -1),
            (-1, 0),
        ],
    ];
    for (samples, want_samples) in parsed.tracks.iter().zip(expected.iter()) {
        for (pos, want) in samples.iter().zip(want_samples.iter()) {
            assert_eq!((pos.x, pos.y), *want);
        }
    }
    assert_eq!(parsed.serialize(), entries[140]);
}

#[test]
fn census_mtbl_all() {
    let Some(entries) = load_entries() else {
        return;
    };
    let mut mtbl_seen = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        if !entry.starts_with(b"TBB1") {
            continue;
        }
        let tbb = TbbFile::parse(entry).expect("entry parses");
        for sub in tbb.sub_tables() {
            if !sub.starts_with(b"MTBL") {
                continue;
            }
            mtbl_seen += 1;
            let parsed = Mtbl::parse(sub).expect("every MTBL parses");
            assert_eq!(
                parsed.serialize(),
                *sub,
                "MTBL round-trip is byte-identical"
            );
            assert!(parsed.tail().is_empty(), "MTBL sub-tables have no tail");
            // Observed invariant: every non-empty offset is
            // 16-byte aligned.
            for slot in 0..parsed.slot_count() {
                let offset = parsed.offset(slot).expect("slot exists");
                assert!(offset == 0 || offset.is_multiple_of(16));
            }
            if index == 330 {
                // _Param_GovernmentMissionName_cbin: all 20 slots
                // filled; record 0's glyph codes as extracted.
                assert_eq!(parsed.slot_count(), 20);
                for slot in 0..20 {
                    assert!(parsed.record(slot).is_some());
                }
                assert_eq!(
                    parsed.codes(0),
                    Some(
                        &[
                            0x03AD, 0x056C, 0x0593, 0x027F, 0x033A, 0x00B7, 0x03AA, 0x04D5
                        ][..]
                    )
                );
            }
        }
    }
    assert_eq!(mtbl_seen, MTBL_COUNT);
}

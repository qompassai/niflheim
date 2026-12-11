# Data layer (MasterData TBB / sq3data) — spec

Status: EO I MasterData formats WRITTEN (S2, 2026-11-15), from the
S1 table inventory, the managed struct definitions in `dump.cs`,
named consumer code, and byte-level censuses of the study copies.
The reference decoders live in the `etrian-data` crate (`container`,
`aidata`, `enemyshake`, `text` modules); every layout below is
proven by parse + byte-identical re-serialization over the full EO I
census, not by sampling. EO III's sq3data shares the index shell and
forks at the payload layer (S1 rung 2); its payload formats are
separate work and nothing below transfers to them.

- Programme stage: S1 (inventory) / S2 (this spec + decoders)
- Evidence base: DOSSIER section 6; S1-TABLE-INVENTORY.md;
  DECODER-REPORT.md; S2 extraction records (study tree
  `s2-records/`)

## Container framing (SERIALIZED)

- `MasterOffset.bin` holds 472 `u32` **word offsets (×4 bytes)**
  into `MasterData.bin`, in `MasterDataTypes.DataEnum` order; entry
  *i* spans `[offset[i]×4, offset[i+1]×4)`. The 472 entry sizes sum
  exactly to the 4,019,808-byte payload.
- A **TBB1** file: 16-byte header (magic `TBB1`, header length 16,
  sub-table count, logical length), then that many `u32` sub-table
  offsets relative to the file start. The header region is
  zero-padded to a 16-byte boundary, where the first sub-table
  begins. A sub-table's range runs to the next offset; the logical
  length ends exactly at the last sub-table's data end.
- A **TBL1** sub-table: 16-byte header (magic `TBL1`, header length
  16, data length, record size), then the record bytes. The data
  length is an exact multiple of the record size (640/640 at S1).
  The next sub-table starts at the next 16-byte boundary — the zero
  padding sits between sub-tables and belongs to the preceding
  sub-table's range.
- Container kinds across the 472 entries: TBB 199, CBIN 141,
  FBIN 125, SCC 7 (S1). MTBL string tables ride inside TBB files as
  sub-tables (below).

## Battle-AI tables — `MasterTbbData.AiData` (SERIALIZED layout)

Entries #0–#137 (138 files, all `_Battle_ai_*_tbb`) share one
layout: four TBL1 sub-tables in `AiTableIdx` order. Census at S2:
**138/138 parse end-to-end and re-serialize byte-identically.**

| # | Sub-table | Record layout | Count |
|---|---|---|---|
| 0 | EVENT (`DATA_EVENT`) | 4 × `u16` (8 B) | exactly 1 |
| 1 | DEAD (`DATA_DEAD`) | 2 × `u16` (4 B) | exactly 1 |
| 2 | JP_TABLE conditions (`DATA_CONDITION`) | 2 × `u16` (4 B) | varies, multiple of 5, max 30 |
| 3 | ACT_SET actions (`DATA_ACT`) | `u8, u8, u16, u8, u8, u16` (8 B) | varies, multiple of 5, max 115 |

The managed `DATA_JP_TABLE` and `DATA_ACT_SET` are singleton
wrappers: one JP table per file whose condition array is the flat
sub-table 2, and one act set whose action array is the flat
sub-table 3. There is no further serialized grouping to decode; how
the engine groups conditions at runtime is behaviour, for S5.

Field semantics are **not** decoded; the decoder names fields by
offset. Observed distributions across all 138 files (INFERENCE —
recorded as authoring-shape evidence, not semantics):

- `DATA_ACT` byte 0 ∈ {0, 5, 10, …, 100} plus {33, 34} —
  percentage-shaped.
- byte 1 ∈ 0–5; `u16` at 2 is 0 or an id in the low hundreds;
  byte 4 ∈ {0, 1, 2}; byte 5 ∈ 0–25 (14 unattested); `u16` at 6 ∈
  {0–10, 100}.
- EVENT and DEAD records are all-zero in the sampled files.
- Condition and action counts are multiples of 5 in 138/138 files.

## EnemyShake — table #140, and how the shake plays

Layout (SERIALIZED): three TBL1 sub-tables of twenty `POS_XY_S16`
records (`i16 x, i16 y`) — one frame's anchored-position offset in
pixels per record. Track order is `EffectMess.eShakeType` order:
**0 = Normal, 1 = Critical, 2 = Bst** (bad status).

| Frame | Normal (x, y) | Critical (x, y) | Bst (x, y) |
|---|---|---|---|
| 0 | (−1, 0) | (−2, −1) | (1, 1) |
| 1 | (−2, −1) | (0, −2) | (−1, 0) |
| 2 | (−1, −2) | (1, −1) | (0, −1) |
| 3 | (0, −2) | (2, 1) | (−1, 0) |
| 4 | (1, −2) | (−1, 2) | (1, 1) |
| 5 | (2, 0) | (−3, 1) | (0, 0) |
| 6 | (1, 2) | (−3, −3) | (2, −1) |
| 7 | (−1, 3) | (0, −5) | (−4, 0) |
| 8 | (−3, 2) | (4, −2) | (4, 1) |
| 9 | (−4, −1) | (3, 3) | (−1, 0) |
| 10 | (−3, −4) | (−2, 5) | (2, −1) |
| 11 | (0, −5) | (−6, 1) | (−4, 0) |
| 12 | (4, −4) | (−6, −5) | (5, 1) |
| 13 | (6, 0) | (2, −9) | (−1, 0) |
| 14 | (5, 6) | (9, −3) | (5, −1) |
| 15 | (−1, 7) | (6, 7) | (−8, 0) |
| 16 | (−6, 4) | (−3, 7) | (6, 1) |
| 17 | (−5, −1) | (−6, 1) | (−2, 0) |
| 18 | (−2, −3) | (−3, −3) | (1, −1) |
| 19 | (0, −2) | (0, −2) | (−1, 0) |

Playback mechanism (CODE-IMMEDIATE, from the named
`ShakeController.<DoShake>d__5` MoveNext, `ShakeController.SetShake`,
and `Enemy.EnemyShake`):

- ShakeController's named cctor builds the same 60 samples as a
  60-element `(int, int)` array from immediates — the components are
  the serialized values reduced mod 256 (255 ≡ −1, 254 ≡ −2, …).
  S2's extraction matches the serialized tracks **60/60 samples,
  both components**. (The dossier's "(duration, amplitude) pairs,
  leading 60" reading is corrected in `S2-DECOY-AUDIT.md`: 60 is the
  array length.)
- A shake runs **20 frames at 60 Hz** (the iterator steps while
  `timer × 60 < 20`; 20 is also the cctor class's named constant).
  The sample index is `(type − 1) × 20 + frame`; the offset is the
  linear interpolation between that sample and the next (the
  next-sample index is clamped at 20, as compiled), with the
  fractional part of `timer × 60` as the lerp parameter.
- Each interpolated component `v` is mapped `v ↦ (v − 128) × 0.125`
  px, then passed through `SetShake` (which applies two further
  constant factors, 0.45 and 0.9, passed by the iterator; their
  axis assignment was not traced) to `Enemy.EnemyShake(x, y)`, which
  adds the offset to the enemy body's stored base anchored
  position. On completion the iterator calls `SetShake` with
  (0, 0), resetting the offset.

## MTBL message/name tables (SERIALIZED layout)

39 sub-tables across 30 files (message and name text). Layout,
proven against all 39 with byte-identical round-trips:

- 16-byte header: magic `MTBL`, header length 16, data length,
  slot count. (The managed `MTBL_FILEHEADER` is five `u32`s wide;
  its fifth word is the data region's first word below.)
- Data region: one `u32` field (**semantics undecoded** — observed
  values 0, 1, 9, 100, 190, 200, 1009, 4001; the decoder carries it
  as `field_a`), then `count` `u32` offsets relative to the data
  region's start. Offset 0 = empty slot; the table is sparse in
  most files (e.g. CampText: 38 of 705 slots filled; EnemyName:
  199 of 199).
- String records start at the first 16-byte boundary after the
  offset table; the first non-empty offset always equals that
  boundary, non-empty offsets are non-decreasing and 16-aligned,
  and a record runs to the next non-empty offset or the data
  region's end. The sub-table ends exactly at the data region's
  end.
- A record is a sequence of `u16` **glyph code units**, zero-padded.
  These are indices into the game's font encoding, **not Unicode**;
  rendering them as text needs the font character map, which lives
  in the asset data, not MasterData (sequenced with the asset
  census). Some files use code units with the high bit set (e.g.
  the `0x8068` record prefix in `_Event_EventProgramMes_mbb`),
  consistent with control/flag codes inside message text
  (INFERENCE).

Worked example — #330 `_Param_GovernmentMissionName_cbin`: 20
slots, all filled, `field_a` = 0; record 0's glyph codes are
`03AD 056C 0593 027F 033A 00B7 03AA 04D5`.

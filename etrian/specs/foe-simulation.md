# FOE simulation — spec

Status: WRITTEN (S4 rung 1, 2026-11-17), replacing the S0
placeholder. The implementation lives in `etrian-core` (`foe`
module, wired through `sim.rs` / `save.rs`); differential tests run
against this spec (`crates/etrian-core/tests/foe.rs`). Every value
below carries its evidence class (see README.md); a value without a
class does not enter the spec.

- Programme stage: S4 (rung 1: the simulation core — routes,
  chase, sleep, A* over chips, the encounter trigger)
- Evidence base: DOSSIER sections 2.1, 3, 5.1 (as cited by the S4
  rung-1 brief); the study tree read directly at this rung —
  `dossier/il2cpp/out2/dump.cs` (EO I metadata),
  `dossier/classes/{DungeonCamera,FEnemyAStar,FoeManager,FoeController}.cs`,
  `dossier/ar-mb-values.json` (the serialized FoeManager instance),
  `eo3/il2cpp/dump.cs` and `eo3/census/` (EO III); `proxies.md`
  rows 2 and 8–10.

## The honesty line

The FOE **fields** are measured; the FOE **rules** are, almost
entirely, not. Every decision method that would settle a rule
(`FEnemyAStar`, `FoeManager`, `FEnemyAi`) sits behind
`__BB_OBFUSCATOR_*` bodies and obfuscated member names: census-only
(FULL-PROGRAMME-SPEC section 1.1, FOE row). Any `__BB_OBFUSCATOR_*`
value is presumed a decoy until a named twin or a serialized source
corroborates it (DOSSIER section 7 correction; S2 decoy audit) —
this rung reads no value out of one. The behaviour below is
therefore mostly INFERENCE — a stated model chosen to be the
simplest one consistent with the measured fields — and every number
those models need that the evidence does not give is a labelled
PROXY row in `proxies.md`, never a measured claim here.

Evidence-class note: `CENSUS` below marks an existence fact (a
class, method, or enum is present in the shipped tree) — it carries
no value. `PLACEHOLDER` marks a test-fixture assignment or an
engineering bound of the core — not a claim about the originals.

## The FOE state model (field existence SERIALIZED; semantics as classed)

FoeManager carries the template `pFEnemyCtrl` (type
`FEnemyTypes.FoeCtrl`), serialized on the FoeManager MonoBehaviour
with **16 `EnemyObj` slots** (`FEnemyTypes.FENEMY_OBJ`, all zeroed in
the shipped instance) and **32 `LockFg` slots** (SERIALIZED,
`ar-mb-values.json`, the FoeManager structure; the obfuscated
metadata constants `FEnemyTypes` 16 and 32 agree, CODE-IMMEDIATE).
The core's FOE capacity per world is therefore **16** (SERIALIZED).

Per-FOE state, mapped field by field to `FENEMY_OBJ` (dump.cs,
TypeDefIndex 9767). Field existence and name: SERIALIZED (the
serialized template carries every name below). Semantics: as
classed per row.

| Template field | Core field | Semantics (class) |
|---|---|---|
| `UniqueId` | `id: u32` | Stable identity; names the FOE in an `Encounter` (INFERENCE from the name). Distinct per world. |
| `NowIdxX` / `NowIdxY` | `cell` | Current cell, unit-tile grid (INFERENCE from the name; ChipLength-scaled presentation is S6). |
| `OldIdxX` / `OldIdxY` | `old_cell` | The cell before the FOE's most recent tile move; equals `cell` until it first moves (INFERENCE). |
| `BornIdxX` / `BornIdxY` | `born_cell` | Spawn cell; the home a route-less FOE returns to after an abandoned chase (INFERENCE). |
| `DirType` | `facing` | Direction of the FOE's most recent tile move; authored `North` at spawn (INFERENCE). Sight does not read it (see Chase). |
| `RouteIdx` | `route_idx` | Index of the waypoint the FOE is heading for (INFERENCE). |
| `RouteVec`, `OldRouteVec`, `RouteNo`, `OldRouteIdx` | — (not modelled) | Plausibly route direction / route selection; with the loop wrap chosen below there is no direction to store. Recorded, not built (INFERENCE). |
| `ChaseFg` | `chasing: bool` | Set while the FOE is in chase mode (INFERENCE from the name). |
| `OldChaseVec` | — (not modelled) | Recorded. |
| `SleepFg` | `asleep: bool` | Set while the FOE sleeps (INFERENCE from the name). |
| `BornHour` / `BornMin` | `born_hour`, `born_min` | Carried as authored data (validated 0–23 / 0–59) and persisted; **no rule reads them this rung**. The born-type enum (`E_FENEMY_BORN_TYPE_TIME`, `_TIME_GROUP`, CODE-IMMEDIATE) suggests a spawn-time role — spawning is not this rung's scope. |
| `TotalTurn` | `total_turn: u32` | FOE phases this FOE has taken part in (awake or asleep) since spawn; saturating (INFERENCE from the name). |
| `AiModeTurn` | `ai_mode_turn: u32` | Phases spent in the current mode: in route mode, phases since route mode began; in chase mode, **consecutive phases without sight** (the lose-sight counter) (INFERENCE from the name). |
| `Status` | `engaged: bool` | `FEnemyTypes.E_STAT` has exactly `E_STAT_NORMAL = 0`, `E_STAT_BATTLE = 1` (CODE-IMMEDIATE). The core marks a FOE **engaged** (= BATTLE) when it triggers an encounter; that `Status` holds `E_STAT` is INFERENCE. |
| `AiMode`, `AiIdx`, `CtrlId`, `Level`, `Height`, `EveCnt`, `OldTurn`, `FloorId`, `PrioDrawFg`, `updatePos`, `isSkipProc` | — (not modelled) | Recorded. `AI_MODE` is `AI_MODE_NORMAL = 0` / `AI_MODE_EX = 1` (CODE-IMMEDIATE); its role is unrecovered. |
| (authored data) | `route` | Waypoint list, capacity **32** (PLACEHOLDER — an engineering bound; the master record's route-shaped `POINT[]` is variable-length and name-obfuscated). |
| (authored data) | `speed` | `Normal` (1 tile per phase) or `Double` (2 tiles per phase). See "Speed". |
| (authored data) | `sleep_schedule` | Optional (`sleep_hour`, `wake_hour`). See "Sleep". |

Per-world FOE state (`FoeCtrl`): `Turn` → `phase_count: u32`, FOE
phases resolved in this world (INFERENCE from the name; saturating);
plus the game clock (see "The step clock"). `DispFg`, `FloorNo`,
`LiveNum`, `LockFg`, `AStarData` / `AStarDataList` are recorded, not
modelled.

All FOE state is simulation state: it is covered by the state hash
and persists in the save envelope (additive section; format version
stays 1 — see "Persistence").

## The step clock (INFERENCE)

FOEs move on the player's step clock (DOSSIER section 3.1). The
core's contract:

- **The FOE phase resolves once per completed party tile-step**:
  on the tick the traversal step cycle returns to rest after a tile
  change — the 1-tick post-glide wait expiring. This includes the
  step out of a door wait (the door wait, its glide, and its wait
  are one step: exactly one FOE phase, at the step's completion).
- **Turns in place do not advance the FOE clock**, and **blocked
  steps do not advance it** (a blocked step enters no phase).
  Rejected inputs change nothing, so they cannot advance it either.
- Reasoning: the dossier's model is that FOEs advance with the
  party's steps, not with wall time; the only discrete "the party
  stepped" event the core has is the cycle's return to rest after
  a tile change. Resolving the phase at rest — not mid-glide —
  keeps every FOE move on a whole-cell state in which the party's
  cell is settled. Whether the originals resolve FOE movement at
  the start or the end of the party's glide is unrecovered; this
  is the rung's chosen contract.

The game clock (`hour` 0–23, `step` 0–5 within the hour) advances
by one step per FOE phase; **6 completed steps make one game hour**
(PROXY, `proxies.md` row 10). The clock exists only to drive sleep
transitions this rung. Placeholder start: hour 0, step 0
(PLACEHOLDER).

## The move-phase counters 28 / 10 (CODE-IMMEDIATE; recorded, not built on)

- `DungeonCamera.FENEMY_MOVE_NORMAL_START_CNT = 28` and
  `DungeonCamera.FENEMY_MOVE_DOUBLE_START_CNT = 10`
  (CODE-IMMEDIATE, metadata literals, `DungeonCamera.cs` lines
  100–101; DOSSIER section 2.1).
- They live on DungeonCamera, the dungeon's **presentation**
  manager. The dossier infers they are step-counter thresholds at
  which normal / double-speed FOE movement phases engage; it does
  not settle whether they count simulation steps or frames inside
  the presentation pipeline.
- This rung's reading: **presentation-side**. Both numbers sit
  below the party's 33-tick step cycle, and against the 16-frame
  FOE glide (`FoeController.<FoeObjMove>d__38`, DOSSIER section
  3.1) they read naturally as the frame within the party's step at
  which a FOE's glide begins (a double-speed FOE needs to start
  earlier to fit two glides). That reading is itself INFERENCE and
  is S6's to test. Nothing in this rung's evidence compels a
  simulation reading, so the core does **not** build on 28 / 10:
  FOE movement resolves whole-tile at the step clock above, and
  speed is per-FOE data.

## Routes (INFERENCE; wrap behaviour flagged)

- A routing FOE advances **one tile per FOE phase** along its
  authored route (a waypoint list), per its speed (DOSSIER section
  3.1: FOEs follow authored routes).
- Each move: if the FOE stands on its current waypoint, `route_idx`
  advances to the next waypoint first; then the FOE takes **the
  first step of an A* path** (below) from its cell to that
  waypoint. An adjacent waypoint is the one-step case of the same
  rule.
- **Wrap: loop.** After the last waypoint, `route_idx` returns to 0.
  Loop versus ping-pong is **not recovered** (INFERENCE — flagged
  for Pax's gate). The census holds both a `E_FENEMY_AI_B_WALK` and
  a `E_FENEMY_AI_B_R_WALK` behaviour (CODE-IMMEDIATE enum names) and
  the template carries `RouteVec`; a reverse-walk mode may exist,
  and its rule is unrecovered.
- A route of one waypoint is a post: the FOE walks to it and holds.
  An empty route is a stander (`E_FENEMY_AI_B_STAND` exists,
  CODE-IMMEDIATE): its target is its born cell.
- A spawn need not lie on the route; the FOE paths to waypoint 0
  first.

## Chase (rule INFERENCE; numbers PROXY)

- **Sight rule.** An awake, non-engaged FOE sees the party when the
  two share a row or a column, the distance between them is at most
  **4 tiles** (PROXY, `proxies.md` row 8), and every cell strictly
  between them is FOE-passable (walls and closed doors block sight).
  Sight is omnidirectional along the line: facing is not consulted
  (INFERENCE). Census corroboration that a straight-line eye exists
  as one shipped kind: EO III's `E_FENEMY_EYE_TYPE` is `EAR = 0`,
  `CONE = 1`, `LINE = 2` (CODE-IMMEDIATE, EO III); EO I's invoke
  table names `E_INVOKE_TYPE_EYE_PL_FIND` / `_EYE_PL_LOST`
  (CODE-IMMEDIATE). Which eye a given FOE has, and the cone's
  shape, are unrecovered; the core models the line only.
- Sight is evaluated once per FOE per phase, before that FOE moves.
- **Engage.** On sight, a FOE that is not chasing sets `chasing`,
  resets `ai_mode_turn` to 0, and leaves its route.
- **Pursue.** A chasing FOE paths by A* to the party's **current**
  cell and takes the first step (per its speed), whether or not it
  sees the party this phase (INFERENCE: the pursuit target is the
  party, not a last-seen cell).
- **Lose sight.** Each phase a chasing FOE does not see the party,
  `ai_mode_turn` increments; a sighting resets it to 0. When it
  reaches **3 consecutive phases** (PROXY, `proxies.md` row 9) the
  FOE abandons the chase in that same phase: `chasing` clears,
  `ai_mode_turn` resets, `route_idx` is set to the **nearest route
  point** (least Manhattan distance from the FOE's cell, ties to the
  lowest index — INFERENCE), and the FOE moves per the route rule
  that same phase. A route-less FOE heads for its born cell.
- Chase-run / escape behaviours (`E_FENEMY_AI_B_CHASE_RUN`,
  `_ESCAPE`, `_ESCAPE_RUN`, CODE-IMMEDIATE) are recorded, not
  modelled.

## Speed (data; INFERENCE)

- Per-FOE speed is authored data: `Normal` moves one tile per phase;
  `Double` moves **two tiles per phase**, re-evaluating its target
  (route or chase) before each tile, encounter-checked after each
  tile. Sight is not re-checked between the two tiles.
- Which template field carries speed is **not recovered**. The
  brief's pointer is the `AiModeTurn` family; the census adds the
  AI behaviour enum's `*_RUN` members (`E_FENEMY_AI_B_CHASE_RUN`,
  `_ESCAPE_RUN`) as a candidate. The core keeps speed as its own
  authored field and uses `AiModeTurn` only as the mode counter
  above (INFERENCE, flagged).

## Sleep (INFERENCE; rate PROXY)

- A FOE authored asleep (`SleepFg`) **does not move, see, or
  chase** while asleep. Its `total_turn` still counts phases.
- Wake / sleep transitions ride the step clock. A FOE may carry a
  sleep schedule (`sleep_hour`, `wake_hour`, distinct, each 0–23).
  When a FOE phase's clock advance **enters** `wake_hour`, a
  sleeping scheduled FOE wakes; when it enters `sleep_hour`, an
  awake scheduled FOE falls asleep (and any chase clears). The
  transition applies at the start of that phase, so a FOE that wakes
  acts in the same phase (INFERENCE). A FOE without a schedule never
  changes its sleep state this rung.
- The rate — 6 completed steps per game hour — is PROXY
  (`proxies.md` row 10). The time-of-day AI members
  (`E_FENEMY_AI_A_TIME_MORNING` / `_DAYTIME` / `_SUNSET` /
  `_NIGHT`, CODE-IMMEDIATE) corroborate that FOE behaviour keys on
  time of day; the schedules themselves are unrecovered.
- **Contact with a sleeping FOE still triggers an encounter**
  (INFERENCE).

## The encounter trigger (INFERENCE)

- If at any FOE-phase boundary a non-engaged FOE and the party share
  a cell, the phase records a typed `Encounter` naming the FOE
  (`UniqueId`), the cell, the tick, and the contact kind:
  - **party stepped in** — checked first in the phase, before any
    FOE moves (lowest FOE index wins if several share the cell);
  - **FOE stepped on** — checked after each tile a FOE moves.
- On an encounter the FOE phase **stops**: remaining FOEs do not
  move (or count a turn) that phase.
- The encountered FOE becomes **engaged** (`Status` =
  `E_STAT_BATTLE`, INFERENCE): it is inert — it does not move, see,
  block other FOEs, or trigger further encounters — until battle
  resolution (S5) settles it. The party is not stopped: the core
  has no battle this rung, and the traversal machine is unaffected.
- **Adjacency is not contact.** Only a shared cell triggers.
- The transcript records every encounter (tick, FOE, cell, kind)
  and verification re-derives them; battle resolution is S5.

## A* over chips (mechanism CENSUS; passability and determinism INFERENCE)

- `FEnemyAStar` exists in both titles' trees, with entry points
  `FEnemyAStarCalcScore` / `FEnemyAStarGetNextRoot` and a node flag
  enum `AStarFlag { FG_NONE = 0, FG_OPEN = 1, FG_CLOSE = 2 }`
  (CENSUS + CODE-IMMEDIATE); the chart family carries
  `DgMapGetChipAttrFoeAStar` (EO I `(byte)`, EO III `(byte, byte)`)
  (CENSUS): FOE pathfinding is A* over chip attributes. The
  chip-attribute cost table is **not recovered**; the obfuscated
  `FEnemyAStar` constant 1050 has no recovered role and is not used.
- **Passability** (INFERENCE — FOE/door interaction is
  unrecovered): a cell is FOE-passable when it is inside the grid,
  not a wall, and either carries no door or carries an **open**
  door. A closed door is impassable to FOEs; FOEs never open doors.
  All passable cells cost 1 (no cost table).
- Another non-engaged FOE's cell is not an A* obstacle (the search
  is over chips only); if the first step of the path lands on one,
  the FOE holds that tile (typed `BlockedByFoe`).
- **Determinism contract**: Manhattan heuristic; neighbour
  expansion order **North, East, South, West**; the open node with
  the lowest f = g + h is expanded next, **ties to the node pushed
  first** (first-found); each cell is closed at most once, so a
  search expands at most grid-area nodes (bounded); the FOE takes
  the first step of the found path. A target equal to the FOE's
  cell is "arrived" (hold). **An unreachable target is a typed
  outcome — the FOE holds position** — never a hang or a panic.

## Construction validation (core contract)

A world's FOEs are validated before any state is built; every
violation is a typed error, never a panic (the S3 door precedent):
more than 16 FOEs; a FOE spawned off-grid, on a wall, or on a door
cell; two FOEs spawned on one cell; a FOE spawned on the party's
cell; a duplicated `UniqueId`; a route waypoint off-grid or on a
wall; a route longer than its capacity (32); a sleep schedule with
an hour out of 0–23 or equal sleep / wake hours; a born time out of
range. The party spawn must be a free cell (typed error).

## Persistence

FOE state is an additive save section with a `present` flag: a save
written before FOEs existed (S3 rung 1 or rung 2, or an S0 walker
save) carries none, and restores as a world **without FOEs** —
exactly the world it was written in (the S3 rung-2 door-vintage
precedent). Format version stays 1. Every FOE word is validated on
restore — capacity, cells, routes, indices, schedule, clock ranges,
no two active FOEs on one cell, a FOE on a door cell only if the
door is open; corruption is a typed `SaveError`, never a panic.

## Placeholder FOE assignment (PLACEHOLDER — a test fixture, not evidence)

The placeholder world (8 x 8, perimeter-walled, party spawn (3, 3),
doors at (5, 0) class A and (5, 7) class B) carries two FOEs:

- **FOE 1** (`UniqueId` 1): a router on a small loop in the
  south-west corner — spawn (1, 5), route (2, 5) → (2, 6) → (1, 6)
  → (1, 5), speed Normal, awake, no schedule.
- **FOE 2** (`UniqueId` 2): asleep, a stander at (6, 1), speed
  Normal, no schedule (it sleeps for the life of the fixture).

Neither spawns on a door or the party's spawn cell. FOEs never block
the party (an encounter is a recorded trigger, not a stop), so every
S3 traversal contract (cells, budgets, doors, chart) holds unchanged;
S3 transcripts that pass near the fixture FOEs may now also record
encounters, which no S3 contract forbids.

## Recorded, out of scope

- **Presentation (S6)**: the 16-frame linear FOE glide
  (`FoeController.<FoeObjMove>d__38`, DOSSIER section 3.1, CODE
  corroborated — never the party step, see traversal spec), the
  particle body (`FoeController.bodyPs`), the dither fade, the
  `FOE_COLOR` enum (`BLACK = 0`, `RED = 310404`, `ORANGE = 311505`,
  CODE-IMMEDIATE), and the chart-icon blink **0.5 s per toggle**
  (CODE-POOL-corroborated, `proxies.md` row 2).
- **Spawning / erasure** (born, erace, invoke tables —
  `E_FENEMY_BORN_TYPE`, `E_FENEMY_ERACE_TYPE`,
  `E_FENEMY_INVOKE_TYPE`, CODE-IMMEDIATE enum names): recorded; the
  core spawns its authored FOEs at construction only.
- **The game clock's real rate**: `GameTime` carries name-obfuscated
  constants (2, 60, 2, 10, 0, 16383, 32767, 49151, CODE-IMMEDIATE);
  their roles are unrecovered and none is used.
- **Battle** (S5): the encounter is a trigger only.
- **EO III** (CENSUS note): the `FEnemy*` family (`FEnemy`,
  `FEnemyAStar`, `FEnemyAi`, `FEnemyInvoke`, `FEnemyObj`,
  `FEnemyTypes`, `FEnemyUtil`, `MasterFEnemyDataTypes`) is shared
  with EO I; EO III adds `MasterFEnemyDataTypes.eE_FENEMY_MOVETYPE`
  (`NORMAL = 0`, `FLY = 1`) and `SeaFoeState : DungeonState`. **Sea
  FOEs are deferred to S9.**

# Traversal & charting — spec

Status: WRITTEN (S3 rung 1, 2026-11-15), from DOSSIER sections 2
and 5.1, DECODER-REPORT section 4.3, and the S2-upgraded proxy
corpus (`proxies.md` row 1). Doors added at S3 rung 2 (2026-11-16),
from DOSSIER sections 2.3 and 2.4. The implementation lives in
`etrian-core` (`traversal` module); differential tests run against
this spec's tick budgets (`crates/etrian-core/tests/traversal.rs`).
Every value below carries its evidence class (see README.md); a
value without a class does not enter the spec.

- Programme stage: S3
- Evidence base: DOSSIER sections 2, 5.1; DECODER-REPORT section
  4.3; CENSUS RE tree (DungeonManager, DungeonTween, DungeonCamera,
  DgMap*); proxies.md row 1 (value in force)

## The grid (SERIALIZED + CODE-IMMEDIATE)

- Tile size **ChipLength = 4.0 world units**, written as an
  immediate in DungeonCamera's static constructor and loaded
  independently inside FoeObjMove — two sites agree (DOSSIER
  section 2.1). Presentation fact (S6); the core's grid is unit
  tiles.
- Movement is four-directional on the tile grid. Diagonal movement
  does not exist in the originals' traversal model — no diagonal
  input, constant, or clip appears anywhere in the dossier's
  traversal evidence (DOSSIER section 2). The core has no diagonal
  step.
- The core's world is a bounded rectangle of floor and wall cells.
  Real floor layouts arrive with the data stages; rung 1 runs
  against a placeholder room (perimeter-walled, 8 x 8) that exists
  only to exercise the machine.

## The step (CODE-POOL-corroborated)

- Step duration **32/60 = 0.5333 s per tile**, a deltaTime-driven
  linear lerp with **no easing**: `DungeonCamera$$SlowMove` ->
  `MoveProc`, progress = deltaTime / duration;
  `get_normalMoveTime` = ctor field / 60 = 32/60 (DECODER-REPORT
  section 4.3; DOSSIER section 7.1 as corrected; proxies.md row 1,
  the value in force).
- At the programme's 60 Hz tick (SPEC section 4), the step is
  **32 ticks per tile**. The core's position is fixed-point
  thirty-seconds of a tile — the tick quantization of the measured
  lerp; one tick of glide is one thirty-second, linear, matching
  the source's linearity exactly.
- **This is not the FOE glide.** The 16-frame linear glide
  (DOSSIER section 3.1, `FoeObjMove`, CODE corroborated) is the FOE
  presentation idiom and belongs to `foe-simulation.md` (S4). It
  was adopted as a proxy for the player step at S0, when the player
  value was unrecovered (DOSSIER section 2.2); the decoder recovery
  superseded it, and the S3 rung-1 first dispatch stopped on the
  confusion (see the rung report). The 16-frame value must never
  be used for the party step.

## The wait after a step (SERIALIZED + CODE-POOL-corroborated)

- The serialized **MoveWaitTime reads 0** (DungeonCamera instance,
  DOSSIER section 2.1, SERIALIZED).
- The named getter's floor is one frame: `get_moveWaitTime` =
  ctor field / 60 = **1/60 s** (DECODER-REPORT section 4.3;
  proxies.md row 1 records both values).
- The core implements the getter's effective value — **1 tick
  between moves** — per the Owner's ruling of 2026-11-15: after a
  glide completes, the machine spends exactly 1 tick in the wait
  phase before resting. A step's full cycle is therefore 33 ticks
  (32 glide + 1 wait); four chained steps glide for exactly
  128 ticks in total, arriving on ticks 32, 65, 98, 131 of the
  chain. Both serialized and getter values stay recorded here;
  the ruling chooses which one the core implements, it does not
  erase the other.
- Slow-mode waits (`get_slowFastMoveWaitTime` /
  `get_slowNormalMoveWaitTime` = 6/60 = 0.1 s, DECODER-REPORT
  section 4.3) and `ChangeMoveTime` (dash/slow retiming) are
  recorded and out of scope for rung 1.

## The turn (SERIALIZED)

- **RotateTime = 0.3 s** for a 90-degree turn; **RotateWaitTime =
  0.2 s** settle after the turn (DungeonCamera instance, DOSSIER
  section 2.1). At 60 Hz: **18 ticks rotating + 12 ticks settling
  = 30 ticks per quarter turn**. Facing takes its new value when
  the rotate phase completes; the settle is part of the turn's
  locked duration, not a separate action.
- A 180-degree turn is two chained quarter turns = **60 ticks**
  (INFERENCE: arithmetic on the serialized per-90-degree value;
  no separate 180-degree constant exists in the data).

## Input lock and blocked steps (CODE + INFERENCE)

- The transition skeleton forbids input for the whole transition:
  `DungeonManager.<WaitTime>d__116` opens with
  `InputManager.ForbidInput()` + `TouchInputManager.ForbidInput()`
  (DOSSIER section 2.4, CODE). Core contract: while a step, its
  wait, a turn, or its settle is in flight, further step/turn
  actions are **rejected with a typed reason** — never queued,
  never partially applied (INFERENCE: the rejection shape is the
  core's typed rendering of the ForbidInput behaviour).
- A step whose target cell is a wall or outside the grid is
  **blocked**: it resolves in its own tick, enters no phase, and
  changes nothing — position, facing, and chart all stand
  (INFERENCE: no move coroutine starts against a wall in the
  original; the core renders that as a typed `Blocked` outcome on
  the issuing tick).
- Stepping does not change facing; turning is a separate action
  (INFERENCE: the dossier does not isolate the input mapping; this
  is the rung's model, flagged for later RE if a consumer needs
  the original's exact key semantics).

## Doors (S3 rung 2)

- 17 `DungeonDoorObject` instances (sharedassets1.assets), each
  with one serialized field, `waitTime`, in exactly two values:
  **0.35 s x 11** and **0.61 s x 6** (SERIALIZED, DOSSIER
  section 2.3). Two door timing classes, below as class A
  (0.35 s) and class B (0.61 s).
- **Which door models take which class is UNRECOVERED**: the
  serialized data alone does not distinguish them (DOSSIER
  section 2.3), and no mapping is asserted here. The class is a
  property of each placed door, recorded with it when floor data
  is authored.
- Core model: a door occupies a cell — a cell is floor, wall, or
  door, never two of those. A closed door is impassable, an open
  door is passable. A step into a closed door cell at rest starts
  a **door-wait phase**: input locked for the whole wait (the
  transition skeleton, DOSSIER section 2.4, CODE), actions
  rejected with the typed door-wait reason. When the wait
  expires the door opens and the pending step executes as a
  normal step (32-tick glide + 1-tick wait). A door cell is
  never Blocked: walls block, doors wait (the core's rendering,
  consistent with the input-lock contract above).
- Wait budgets at the 60 Hz tick: class A **21 ticks** (0.35 s x
  60, exact — arithmetic on the SERIALIZED value). Class B
  **37 ticks** (INFERENCE-from-mechanism: the serialized 0.61 s
  is not a whole tick count; under the original's deltaTime-wait
  mechanism — WaitForSeconds stores the value verbatim
  (DECODER-REPORT) — the wait ends on the first frame whose
  accumulated time reaches 0.61 s: 36 frames accumulate 0.600 s,
  37 frames 0.6167 s). Full step-into-door budgets, arrival /
  rest: class A **53 / 54 ticks**, class B **69 / 70 ticks**
  (arithmetic on the wait + step budgets).
- **Doors never close once opened** (INFERENCE — an assumption
  of this rung's model: no door-closing behaviour is evidenced
  in the dossier; flagged for later RE if a consumer needs it).
- Doors are bidirectional: the wait is a property of the door
  object, not of an approach side, so the same wait runs from
  either side (INFERENCE from the serialized shape — `waitTime`
  sits on the door instance, DOSSIER section 2.3).
- Door motion itself rides the dungeonmodel
  AnimatorControllers/clips (DOSSIER sections 2.3, 2.5) —
  presentation, S6; the core models state and timing only.
- Placeholder assignment (PLACEHOLDER, a test fixture, not
  evidence about any original floor): the placeholder world
  carries one door of each class in its perimeter — class A at
  (5, 0), class B at (5, 7).

## Floor transitions (recorded, not implemented)

Recorded here for the later rung that builds floor transitions;
nothing in the core models them yet.

- Floor-change clips: **FloorChange_Down_In / _Down_Out /
  _Up_Out / _Up_In, 1.0 s each** (SERIALIZED, DOSSIER
  section 2.3, sharedassets4.assets).
- Entering a floor plays **FloorStart, 2.3333 s** (140 frames at
  60 fps) and **AreaStart, 5.0 s** (300 frames) (SERIALIZED,
  DOSSIER section 2.3).
- The transition skeleton (DOSSIER section 2.4): the generic
  wait coroutine opens with `InputManager.ForbidInput()` +
  `TouchInputManager.ForbidInput()` — input locked for the
  whole transition (CODE) — yields `WaitForSeconds` on a
  caller-supplied duration, then fades out over **0.2 s**
  (CODE-POOL, corroborated).

## Charting — DgMap behaviour (mechanism DOSSIER section 5.1; rule INFERENCE)

- The chart is drawn in code as the party steps; no chart
  animation clips exist; chart motion is the step rhythm itself,
  and per-cell chart reveal timing is the step timing — there is
  no separate chart tween (DOSSIER section 5.1).
- Core model (INFERENCE, the rung's rendering of that mechanism,
  to be refined if deeper DgMap RE lands): each cell is
  **Unseen**, **Seen**, or **Charted**. When the machine is at
  rest — at spawn, and when a step's wait or a turn's settle
  completes — the occupied cell becomes **Charted** and the
  faced adjacent cell becomes at least **Seen**. Reveal is
  monotone: a cell never returns to a lower state. The chart is
  simulation state: it is covered by the state hash and persists
  in the save envelope.
- Door cells chart by the same rules as floor cells — Seen when
  faced at rest, Charted when occupied; there is no door-specific
  chart state (S3 rung 2; the reveal rule above applied to the
  door model in "Doors").
- FOE icons ride the chart (blink per `proxies.md` row 2) — FOE
  work, S4, out of scope here.

## Recorded, out of scope

- Camera: cameraHeight = 1.0 (SERIALIZED); smoothing constants
  0.999 / 0.001 and 0.15 (CODE-IMMEDIATE; roles INFERENCE,
  DOSSIER section 2.1) — presentation, S6.
- AutoPilotWaitTime = 0.1 s (CODE-IMMEDIATE, static constructor,
  DOSSIER section 2.1) — the auto-move feature; not modelled.
- Split-view viewport fractions (0.573 / 0.427, DOSSIER section
  2.1) — the HD layout; presentation, S6/S10.
- EO III sea movement (per-index `List<int>/60` table) — recorded
  in the S1 rung-2 census; lands with the EO III data pack, not
  this rung.

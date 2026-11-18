# Unrecovered constants — PROXY rows (DP-5)

Owner ruling DP-5: the unrecovered constants ship as tuned proxies,
labelled PROXY wherever they appear; a Beebyte constant-decoder stage
is commissioned in the plan with a kill criterion and upgrades rows
to measured classes where it lands. Table-held values may also be
upgraded by S1's TBB parser. Source: DOSSIER section 7 (consolidated
gaps), which states each gap plainly with its proxy.

**S2 upgrade (2026-11-15):** the decoder stage falsified its premise
(no transform exists on the genuine code path — the specimens were
decoy constants in `__BB_OBFUSCATOR_*` duplicate bodies; see
DECODER-REPORT.md) and recovered gaps 1–3 from named methods; S2's
extraction closed gap 4. Rows 1–4 below are upgraded at their
measured classes and are no longer proxies. Rows 5–7 remain PROXY.
The decoy sweep behind these upgrades is `S2-DECOY-AUDIT.md` (beside
the dossier).

**S4 rung 1 (2026-11-17):** rows 8–10 added — the numbers the FOE
simulation model needs that the evidence does not give (the FOE
fields are serialized; their decision rules are census-only). They
are PROXY from birth; tests assert them as proxies.

| # | Value | Class | Value in force | Citation |
|---|---|---|---|---|
| 1 | Player step duration + easing | CODE-POOL-corroborated | Step = 32/60 = **0.5333 s per tile**, a deltaTime-driven linear lerp — **no easing**. Slow-mode waits = 6/60 = **0.1 s**; moveWaitTime = 1/60 s (the serialized MoveWaitTime reads 0; the getter's floor is one frame — both recorded). | DECODER-REPORT §4.3 (named `DungeonCamera` getters over ctor fields); DOSSIER §7.1 |
| 2 | BlinkFOEIcon period | CODE-POOL-corroborated | **0.5 s per toggle** (1.0 s full on/off cycle): the named `get_blinkInterval` constructs `WaitForSeconds(0.5)`. The 987.0 s read was the decoy getter and is struck. | DECODER-REPORT §4.2; DOSSIER §7.2 (§3.3) |
| 3 | DamageNumber rise/hold/fade seconds | CODE-POOL-corroborated | NumType 5: pop scale (1.0, 0.8, 1.0); rise **+84.0 over 0.767 s**, ease 15 (OutQuint); fade-in to 1.0 over **0.167 s** Linear; hold **0.4 s**; fade-out to 0.0 over **0.2 s** Linear. The fade track totals exactly 0.767 s, the rise duration. The dossier's NumType-8 branch, (1603, 1143, 1045) scale, and −64 ease were decoy artifacts and are struck. | DECODER-REPORT §4.1 (named `DamageNumber$$NumAnim`); DOSSIER §7.3 (§4.3) |
| 4 | Shake duration/amplitude per type | SERIALIZED + CODE-IMMEDIATE | Three 20-frame (x, y) pixel-offset tracks (Normal / Critical / Bst), tabled in full in `data-layer.md`. Playback: 20 frames at 60 Hz, index `(type − 1) × 20 + frame`, linear interpolation between samples (next-sample index clamped at 20 as compiled); the compiled table's components map `v ↦ (v − 128) × 0.125` px before SetShake's 0.45 / 0.9 factors and application via `Enemy.EnemyShake`. The serialized tracks and the cctor's compiled table are the same 60 samples (S2 extraction, 60/60 match). | S2 extraction (named `ShakeController` cctor + `<DoShake>d__5` MoveNext + `Enemy$$EnemyShake`); DOSSIER §7.4 (§4.2) |
| 5 | FlashScreen duration | PROXY | The measured fade-family primitive, 0.2 s, stands in. | DOSSIER §7.5 (§2.4) |
| 6 | Battle turn pacing beyond UI slides | PROXY | UI slide times are measured and final (0.08 s standard, 0.8 s chara-info); inter-action waits are tuned at S5/S6. | DOSSIER §7.6 (§4.5) |
| 7 | DungeonTween per-call timings | PROXY | The mechanism is measured; per-call durations are tuned per gimmick at S6. | DOSSIER §7.7 (§2.6) |
| 8 | FOE sight range | PROXY | **4 tiles** along a shared row or column, line unobstructed by walls or closed doors (`foe-simulation.md`, "Chase"). The sight rule's shape is INFERENCE; the range is a tuned stand-in. Census: EO III `E_FENEMY_EYE_TYPE` EAR / CONE / LINE, EO I `E_INVOKE_TYPE_EYE_PL_FIND` — rule bodies obfuscated. | DOSSIER §3 (FOE simulation fields; rules census-only, FULL-PROGRAMME-SPEC §1.1) — S4 rung 1 |
| 9 | FOE lose-sight patience | PROXY | **3 consecutive FOE phases** without sight, then the chase is abandoned and the FOE returns to its nearest route point (`foe-simulation.md`, "Chase"). Counted in the `AiModeTurn` field (its semantics INFERENCE). | DOSSIER §3 (`ChaseFg` / `AiModeTurn` serialized; decision rule census-only) — S4 rung 1 |
| 10 | Steps per game hour | PROXY | **6 completed party steps = 1 game hour**; the clock drives FOE sleep / wake transitions only (`foe-simulation.md`, "The step clock", "Sleep"). `GameTime`'s name-obfuscated constants (2, 60, 2, 10, …) have no recovered role and are not used. | DOSSIER §3 (`SleepFg`, `BornHour` / `BornMin` serialized) — S4 rung 1 |

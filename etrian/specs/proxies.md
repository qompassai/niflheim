# Unrecovered constants — PROXY rows (DP-5)

Owner ruling DP-5: the unrecovered constants ship as tuned proxies,
labelled PROXY wherever they appear; a Beebyte constant-decoder stage
is commissioned in the plan with a kill criterion and upgrades rows
to measured classes where it lands. Table-held values may also be
upgraded by S1's TBB parser. Source: DOSSIER section 7 (consolidated
gaps), which states each gap plainly with its proxy.

| # | Value | Class | Proxy in force | Dossier citation |
|---|---|---|---|---|
| 1 | Player step duration + easing | PROXY | Player movement uses the measured FOE glide — 16 ticks per tile, linear (the S0 core walker already runs on it); turn feel anchored to the measured turn 0.3 s + 0.2 s settle, MoveWaitTime 0. | DOSSIER §7.1 (proxies per §3.1, §2.1) |
| 2 | BlinkFOEIcon period | PROXY | Tuned placeholder: 60-tick blink period, chosen at S0, to be tuned against the measured mechanism at S4/S6. The mechanism itself (range-gated visibility toggle) is measured; only the cadence is a proxy. The 987.0 s pool read is rejected as a transformed specimen and is not used. | DOSSIER §7.2 (§3.3) |
| 3 | DamageNumber rise/hold/fade seconds | PROXY | Tuned split of the measured sequence shape (rise → fade → hold → fade, one Linear ease); the split is tuned at S6 and asserted as a proxy until then. | DOSSIER §7.3 (§4.3) |
| 4 | Shake duration/amplitude per type | PROXY | Tuned per-type (x, y) offset tracks. The table structure is located — EnemyShake is MasterData table #140, and ShakeController's table exists — so this row is first in line for upgrade by S1's TBB parser or the decoder stage. | DOSSIER §7.4 (§4.2, §6) |
| 5 | FlashScreen duration | PROXY | The measured fade-family primitive, 0.2 s, stands in. | DOSSIER §7.5 (§2.4) |
| 6 | Battle turn pacing beyond UI slides | PROXY | UI slide times are measured and final (0.08 s standard, 0.8 s chara-info); inter-action waits are tuned at S5/S6. | DOSSIER §7.6 (§4.5) |
| 7 | DungeonTween per-call timings | PROXY | The mechanism is measured; per-call durations are tuned per gimmick at S6. | DOSSIER §7.7 (§2.6) |

# Spec corpus — provenance discipline

The written specifications in this directory are the rebuild's oracle
(SPEC section 5): every system is implemented from its spec, and
differential tests run against spec-derived case tables — never
against the shipped binaries at runtime beyond what static RE has
already established.

## Evidence classes (binding)

Every value in a finished spec carries exactly one evidence class:

| Class | Meaning |
|---|---|
| `SERIALIZED` | Read from the originals' serialized data (assets, MonoBehaviour fields, tables). |
| `CODE-IMMEDIATE` | A literal in disassembled code (IL2CPP code-immediates). |
| `CODE-POOL-corroborated` | From the constant pool, corroborated by structure or a second read. |
| `INFERENCE` | Derived from measured behaviour by a stated argument. |
| `PROXY` | Not recovered. A tuned stand-in, labelled, with its dossier citation. |

**A value without a class does not enter a spec.** A PROXY value is
never laundered into a measured claim: tests assert the proxy *as* a
proxy, and the DP-5 decoder stage (or S1's TBB parser, for table-held
values) upgrades a row only by replacing the class with the measured
class and its citation.

## Files

One file per system of SPEC section 1. At S0 they are titled
placeholders naming the stage that writes the spec; the method is
uniform — spec-from-disassembly, then clean-room module, then
differential validation (SPEC section 3).

- `traversal-charting.md` — grid movement, turns, doors, chart (S3)
- `foe-simulation.md` — routes, chase, sleep, move phases (S4)
- `battle-engine.md` — turn order, resolution, AI (S5)
- `skills-status-ailments.md` — skill/status data specs (S2)
- `classes-skill-trees.md` — rosters, trees, progression (S2/S7)
- `items-equipment-economy.md` — items, equipment, shops (S2/S8)
- `quests.md` — EO I guild missions; EO III quest + mission tracks (S2/S8)
- `save-profile.md` — what persists; behavioural parity only (S13)
- `ui-shell.md` — menus, town facilities, title/opening flows (S10)
- `audio.md` — playback rules: assignment, loops (S11)
- `dungeon-environment.md` — gimmicks, ambience (S6)
- `data-layer.md` — MasterData TBB / sq3data formats (S1)
- `sailing.md` — EO III sea map, outfitting, harbour (S9)
- `sea-quests.md` — EO III sea quests, solo-complete shape (S9, DP-9)
- `limit-system.md` — EO III Limit system (S7)
- `subclassing.md` — EO III subclass / custom skill trees (S7)
- `guild-cards.md` — guild cards and exchange (S8)
- `proxies.md` — the unrecovered constants and their proxies (DP-5)

Evidence base: `DOSSIER.md` and `CENSUS.md` (EO I), `CENSUS-3.md`
(EO III), in `~/workspace/etrian-animation-re-20261115/`; study tree on
primo at `~/.local/share/pax/etrian-study-20261115/` (quarantined).

# id-rpg-core

Zero-dependency pure Roc primitives for RPG gameplay systems: vitality and
status effects, bounded inventory and equipment, scheduled NPCs with dialogue
and vendor hooks, DAG-validated quest journals, and deterministic combat
resolution.

Use `rpg: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## Modules

- **`Health`**: HP, shield, lives, mana, and stamina pools with damage/heal/overheal clamping, saturating arithmetic, status effects (`Poison`, `Regen`, `Stun`, `Buff` with tick durations), invulnerability frames, true damage, death/revive invariants, and `invariants_hold`.
- **`Inventory`**: Capacity- and weight-bounded bag, stackable and unique items, equipment slots (`Weapon`, `Armor`, `Helm`, `Ring`, `Trinket`, `Tool`), atomic equip/unequip with slot swap and full rollback on full bag or overweight, durability wear/repair (broken items cannot be equipped and contribute zero stats), item tags, and `invariants_hold`.
- **`Npc`**: NPC definitions, cyclic or linear tick schedules, clamped reputation mapped to discrete disposition tiers (`Hostile` through `Allied`), priority-ordered conditioned dialogue lookup, atomic vendor buy/sell with overflow checks, and reputation/flag-gated quest hooks (`Giver`, `TurnIn`, `Both`).
- **`Quest`**: Validated quest/storyline DAG (rejects duplicates, missing prerequisites, and cycles via iterative topological peel), multi-objective tracking (`Collect`, `Defeat`, `Reach`, `Talk`, `Craft`), branching state machine (`Locked` -> `Available` -> `Active` -> `Completed` / `Failed`) with mutually exclusive `fails_if_completed` rules, and reward accumulation.
- **`Combat`**: Deterministic combat resolver reusing `Health` state and a zero-safe xorshift64 seed step, covering:
  - **Multi-phase Boss Fights**: Descending HP-threshold phases, telegraphed single-target or AoE attacks, enrage tick bonus, and deterministic loot tables.
  - **1v1 Duels**: Lobby readiness, stake handling, forfeit from lobby (refunded) or active play (stake paid), speed-ordered rounds with deterministic tie-breaks, knockout and decision endings.
  - **Team Battles**: Squads, target priorities (`LowestHp`, `HighestAttack`, `Frontline`, `Random`), single-target and AoE actions, status ticks, victory and round-limit decision checks.

## Test

```sh
roc test tests/package.roc
```

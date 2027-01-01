# id-rpg-core

Pure Roc primitives (exposed in [`package.roc`](package.roc) and depending only on sibling [`id-foundation`](../id-foundation/package.roc) via
`foundation: "../id-foundation/package.roc"`, with no host imports) for RPG gameplay systems: vitality and
status effects, bounded inventory and equipment, scheduled NPCs with dialogue
and vendor hooks, DAG-validated quest journals, and deterministic combat
resolution.

Use `rpg: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## Modules

- **[`Health`](Health.roc)**: HP, shield, lives, mana, and stamina pools with damage/heal/overheal clamping, saturating arithmetic, status effects (`Poison`, `Regen`, `Stun`, `Buff` with tick durations), invulnerability frames, true damage, death/revive invariants, and `invariants_hold`.
  - Types: `StatusKind`, `StatusEffect`, `Config`, `State`, `DamageOutcome`, `HealOutcome`, `ShieldOutcome`, `TickOutcome`.
  - Exports: `new` (`InvalidMaxHp`/`InvalidMaxLives`), `is_alive`, `is_game_over`, `is_invulnerable`, `is_stunned`, `buff_total`, `missing_hp`, `missing_shield`, `effective_hp`, `has_effect`, `effect_count`, `can_spend_mana`, `can_spend_stamina`, `can_revive`, `grant_invuln`, `apply_damage`, `apply_true_damage`, `heal`, `restore_shield`, `spend_mana` (`Dead`/`InsufficientMana`), `restore_mana`, `spend_stamina` (`Dead`/`InsufficientStamina`), `restore_stamina`, `add_effect` (`Dead`/`ZeroDuration`), `remove_effect_kind`, `clear_effects`, `tick`, `revive` (`AlreadyAlive`/`NoLivesRemaining`/`InvalidReviveHp`), `invariants_hold`.
- **[`Inventory`](Inventory.roc)**: Capacity- and weight-bounded bag, stackable and unique items, equipment slots (`Weapon`, `Armor`, `Helm`, `Ring`, `Trinket`, `Tool`), atomic equip/unequip with slot swap and full rollback on full bag or overweight, durability wear/repair (broken items cannot be equipped and contribute zero stats), item tags, and `invariants_hold`.
  - Types: `Slot`, `Stats`, `ItemDef`, `ItemStack`, `Equipment`, `State`.
  - Exports: `zero_stats`, `empty_equipment`, `new`, `used_slots`, `remaining_slots`, `bag_weight`, `equipped_weight`, `total_weight`, `remaining_weight`, `is_bag_empty`, `is_bag_full`, `has_tag`, `has_item`, `count_by_id`, `count_by_id_total`, `find_by_tag`, `get_slot`, `is_slot_occupied`, `equipped_count`, `add_item` (`ZeroQuantity`/`DuplicateUnique`/`BagFull`/`OverWeight`/`InvalidMaxStack`), `remove_item` (`ZeroQuantity`/`InsufficientItems`), `equip_from_bag` (`InvalidIndex`/`NotEquippable`/`BrokenItem`/`BagFull`/`OverWeight`), `unequip` (`SlotEmpty`/`BagFull`/`OverWeight`), `damage_equipped_durability` (`SlotEmpty`/`Indestructible`), `repair_equipped` (`SlotEmpty`/`Indestructible`), `total_stats`, `invariants_hold`.
- **[`Npc`](Npc.roc)**: NPC definitions, cyclic or linear tick schedules, clamped reputation mapped to discrete disposition tiers (`Hostile` through `Allied`), priority-ordered conditioned dialogue lookup, atomic vendor buy/sell with overflow checks, and reputation/flag-gated quest hooks (`Giver`, `TurnIn`, `Both`).
  - Types: `ScheduleEntry`, `Disposition`, `Condition`, `DialogueLine`, `VendorItem`, `QuestHook`, `NpcDef`, `State`, `WorldContext`.
  - Exports: `default_condition`, `new`, `new_with_bounds` (`InvalidBounds`), `disposition`, `adjust_reputation`, `location_at`, `advance_to_tick`, `lookup_dialogue` (`NoMatchingDialogue`), `talk` (`NoMatchingDialogue`), `available_vendor_items`, `buy_item` (`ItemNotFound`/`ZeroQuantity`/`InsufficientReputation`/`OutOfStock`/`InsufficientGold`/`CostOverflow`), `sell_item` (`ItemNotFound`/`ZeroQuantity`), `available_quest_hooks`, `quests_to_give`, `quests_to_turn_in`.
- **[`Quest`](Quest.roc)**: Validated quest/storyline DAG (rejects duplicates, missing prerequisites, and cycles via iterative topological peel), multi-objective tracking (`Collect`, `Defeat`, `Reach`, `Talk`, `Craft`), branching state machine (`Locked` -> `Available` -> `Active` -> `Completed` / `Failed`) with mutually exclusive `fails_if_completed` rules, and reward accumulation.
  - Types: `Status`, `ObjectiveKind`, `Objective`, `ItemReward`, `ReputationReward`, `Reward`, `QuestDef`, `QuestEntry`, `Journal`, `Event`.
  - Exports: `empty_reward`, `new_journal` (`DuplicateQuestId`/`MissingPrerequisite`/`CyclicDependency`), `get_quest` (`QuestNotFound`), `get_status` (`QuestNotFound`), `list_by_status`, `accept` (`QuestNotFound`/`InvalidTransition`), `record_event`, `record_objective` (`QuestNotFound`/`QuestNotActive`/`ObjectiveNotFound`), `all_required_done`, `objective_progress` (`QuestNotFound`/`ObjectiveNotFound`), `complete` (`QuestNotFound`/`InvalidTransition`/`ObjectivesIncomplete`), `fail` (`QuestNotFound`/`InvalidTransition`), `refresh_availability`.
- **[`Combat`](Combat.roc)**: Deterministic combat resolver reusing `Health` state and a zero-safe xorshift64 seed step (`step_seed`, `compute_damage`), covering:
  - **Types**: `TargetPriority`, `Combatant`, `BossPhase`, `Telegraph`, `LootDrop`, `LootGrant`, `BossStatus`, `BossEvent`, `BossFight`, `DuelStatus`, `DuelSide`, `DuelReason`, `DuelRoundLog`, `DuelOutcome`, `DuelState`, `TeamSide`, `TeamAction`, `TeamStatus`, `TeamTurnLog`, `TeamBattle`.
  - **Multi-phase Boss Fights**: `init_boss_fight` (`NoPartyMembers`/`BossNotAlive`/`InvalidPhases`), `boss_hp_pct`, `current_boss_phase`, `boss_queue_telegraph` (`FightEnded`/`TelegraphAlreadyActive`/`InvalidChargeTicks`), `boss_party_attack` (`FightEnded`/`AttackerNotFound`/`AttackerDead`), `boss_tick` (`FightEnded`), and `resolve_loot`.
  - **1v1 Duels**: `new_duel` (`InvalidMaxRounds`/`CombatantDead`), `duel_set_ready` (`DuelNotInLobby`), `duel_start` (`DuelNotInLobby`/`PlayersNotReady`), `duel_forfeit` (`DuelAlreadyOver`), `duel_step_round` (`DuelNotActive`), and `duel_run_to_end` (`DuelNotActive`).
  - **Team Battles**: `new_team_battle` (`EmptyTeam`/`InvalidMaxRounds`), `team_living_count`, `team_check_victory`, `team_select_target` (`NoLivingTargets`), `team_step_action` (`BattleEnded`/`ActorNotFound`/`ActorDead`/`ActorStunned`), `team_step_round` (`BattleEnded`), and `team_run_to_end` (`BattleEnded`) with target priorities (`LowestHp`, `HighestAttack`, `Frontline`, `Random`).

## Test

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-rpg-core/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-rpg-core/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-rpg-core/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-rpg-core/tests/package.roc
```

The [package manifest](package.roc) includes 7 inline `expect` checks across the 5 library modules (4 in [`Health.roc`](Health.roc), 3 in [`Inventory.roc`](Inventory.roc), and 0 in [`Npc.roc`](Npc.roc), [`Quest.roc`](Quest.roc), and [`Combat.roc`](Combat.roc)), and the [consumer test manifest](tests/package.roc) runs [`tests/Consumer.roc`](tests/Consumer.roc) (15 `expect`s, 22 total).

## Package export boundary and test entry list

- **Exposed package modules ([`package.roc`](package.roc))**: `package [Health, Inventory, Npc, Quest, Combat] { foundation: "../id-foundation/package.roc" }` (all five modules import `foundation.Sat`; [`Combat.roc`](Combat.roc) also imports `Health`).
- **Test entry list ([`tests/package.roc`](tests/package.roc))**: `package [Consumer] { rpg: "../package.roc" }` ([`tests/Consumer.roc`](tests/Consumer.roc)).

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` packages are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch`.
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch`.
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.

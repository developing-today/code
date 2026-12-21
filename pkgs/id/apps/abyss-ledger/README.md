# Abyss Ledger

A pure, deterministic, persistent Roc roguelike inspired by *NetHack*, *Brogue*, *Caves of Qud*, and *Hades*. Built on `id-roguelike`, `id-rpg-core`, and `id-replay-overlay`.

## Features

- **4 Playable Classes** (`class <name>`):
  - `warden` — High HP/shield defender with *Aegis Bash* (`Iron Halberd`, `Chain Hauberk`).
  - `arcanist` — High-mana spellcaster with *Void Bolt* (`Runed Staff`, `Scholar Hood`).
  - `scout` — Fast evade-focused striker with *Shadow Step* (`Twin Daggers`, `Scout Ring`).
  - `artificer` — Balanced tinkerer with *Turret Pulse* (`Brass Wrench`, extra tonics/gold).
- **Seeded Multi-Floor Procedural Dungeon (`Progression`)**:
  - 19×11 dungeon grid generated deterministically from `(run_seed, floor, heat_level)`.
  - Biomes: `crypt`, `catacombs`, `foundry`, `sanctum`, `abyss`.
  - Features: walls `#`, floor `.`, stairs `>`, shrines `+`, NPC merchant `M`, loot chests `$`, enemies `e`/`E`, death ghosts `g`, and bosses `B`.
  - Multi-phase bosses (`Combat.BossFight` + `Health`) every 5th floor (Floors 5 & 10) with 3 phases, telegraphed attacks, enrage timer, and deterministic loot tables.
- **Inventory & Equipment (`Inventory`)**:
  - Weight- and slot-bounded bag (12 slots / 60 weight), 6 gear slots (`weapon`, `armor`, `helm`, `ring`, `trinket`, `tool`), durability wear, and consumables (`tonic`, `ether`, `ward_scroll`).
- **NPCs & Quests (`Npc`, `Quest`)**:
  - *Vespera the Ledger-Keeper* (`M`) with schedule updates, reputation tiers, conditioned dialogue, atomic vendor stock trading, and quest hooks.
  - Validated Quest DAG with prerequisite unlocking, automatic event tracking, and rewards.
- **Persistent Run Ledger, Death Ghosts & Meta-Progression (`RunHistory`, `Progression`)**:
  - Records every attempt (`Cleared`, `Failed`, `Abandoned`), death cause, `(floor, x, y)`, loadout, score, streaks, and top nemesis.
  - Spawns visible death ghost markers (`g`) from previous failed runs on the matching floor.
  - Earns *Abyssal Shards* for persistent unlocks (`unlock <perk>`) and scales difficulty/score via Ascension Heat (`heat <0-20>`).
- **Simultaneous Replay Overlay Export (`Overlay`)**:
  - `records` exports canonical JSON containing `app_result`, `history`, `ghosts`, `stats`, `profile`, `heat_mods`, and `overlay` (`id.replay-overlay/v1`, compatible with `replay-overlay.mjs`).

## Controls

| Command | Action |
|---|---|
| `w`/`a`/`s`/`d` or `up`/`down`/`left`/`right` | Move, bump enemy/boss to strike, bump `M` to talk, step on `$`/`+`/`>` |
| `x` / `wait` | Wait one turn (ticks status effects, enemies, boss telegraph) |
| `f` / `skill` | Use class signature skill |
| `z` / `use tonic\|ether\|ward` | Use a consumable |
| `class <warden\|arcanist\|scout\|artificer>` | Select class (turn 0 or between runs) |
| `heat <0-20>` | Set ascension heat level (turn 0 or between runs) |
| `unlock <perk>` | Purchase meta-progression perk/relic with shards |
| `inv` / `i`, `equip <idx>`, `unequip <slot>`, `drop <idx>` | Manage inventory & equipment |
| `talk`, `shop`, `buy <item_id>` | Interact and trade with Vespera |
| `quests` / `q`, `ghosts`, `ledger` / `stats` / `perks`, `help` | Inspect panels |
| `abandon` | Abandon current run and log it to `RunHistory` |
| `reset` / `restart` | Start a new run preserving ledger, ghosts, and meta-progression |
| `records` | Emit JSON record bundle (including `overlay` JSON) in stdio mode |

## Targets & Verification

- `program/main.roc` (`roc-world`)
- `web/main.roc` + `web/build.sh` (`roc-web-wasm`)
- `stdio/main.roc` (`roc-stdio`, uses `Game.stdio_program`)

```bash
python3 -I pkgs/id/scripts/roc_app_census.py --check --app abyss-ledger
```

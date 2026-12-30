# Abyss Ledger

A pure, deterministic, persistent Roc roguelike inspired by _NetHack_, _Brogue_, _Caves of Qud_, and _Hades_. Built on `id-roguelike`, `id-rpg-core`, and `id-replay-overlay`.

## Features

- **4 Playable Classes** (`class <name>`):
  - `warden` — High HP/shield defender with _Aegis Bash_ (`Iron Halberd`, `Chain Hauberk`).
  - `arcanist` — High-mana spellcaster with _Void Bolt_ (`Runed Staff`, `Scholar Hood`).
  - `scout` — Fast evade-focused striker with _Shadow Step_ (`Twin Daggers`, `Scout Ring`).
  - `artificer` — Balanced tinkerer with _Turret Pulse_ (`Brass Wrench`, extra tonics/gold).
- **Seeded Multi-Floor Procedural Dungeon (`Progression`)**:
  - 19×11 dungeon grid generated deterministically from `(run_seed, floor, heat_level)`.
  - Biomes: `crypt`, `catacombs`, `foundry`, `sanctum`, `abyss`.
  - Features: walls `#`, floor `.`, stairs `>`, shrines `+`, NPC merchant `M`, loot chests `$`, enemies `e`/`E`, death ghosts `g`, and bosses `B`.
  - Multi-phase bosses (`Combat.BossFight` + `Health`) every 5th floor (Floors 5 & 10) with 3 phases, telegraphed attacks, enrage timer, and deterministic loot tables.
- **Inventory & Equipment (`Inventory`)**:
  - Weight- and slot-bounded bag (12 slots / 60 weight), 6 gear slots (`weapon`, `armor`, `helm`, `ring`, `trinket`, `tool`), durability wear, and consumables (`tonic`, `ether`, `ward_scroll`).
- **NPCs & Quests (`Npc`, `Quest`)**:
  - _Vespera the Ledger-Keeper_ (`M`) with schedule updates, reputation tiers, conditioned dialogue, atomic vendor stock trading, and quest hooks.
  - Validated Quest DAG with prerequisite unlocking, automatic event tracking, and rewards.
- **Persistent Run Ledger, Death Ghosts & Meta-Progression (`RunHistory`, `Progression`)**:
  - Records every attempt (`Cleared`, `Failed`, `Abandoned`), death cause, `(floor, x, y)`, loadout, score, streaks, and top nemesis.
  - Spawns visible death ghost markers (`g`) from previous failed runs on the matching floor.
  - Earns _Abyssal Shards_ for persistent unlocks (`unlock <perk>`) and scales difficulty/score via Ascension Heat (`heat <0-20>`).
- **Simultaneous Replay Overlay Export (`Overlay`)**:
  - `records` exports canonical JSON containing `app_result`, `history`, `ghosts`, `stats`, `profile`, `heat_mods`, and `overlay` (`id.replay-overlay/v1`, compatible with `replay-overlay.mjs`).

## Controls

| Command                                                                                 | Action                                                                                                                                |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `w`/`a`/`s`/`d`, `up`/`down`/`left`/`right`, `y`/`u`/`b`/`n`                            | Move (incl. diagonals), bump enemy/boss to strike, bump `M` to talk, step on `$`/`+`/`>`                                              |
| `descend` / `stairs` / `>`                                                              | Step onto adjacent stairs, or report their direction + ward progress                                                                  |
| `hint`                                                                                  | Contextual next step (ward kills, boss, low HP, stairs); no turn, but +15 pts hint debt (cap 150) deducted from score                 |
| `x` / `wait`                                                                            | Wait one turn (ticks status effects, enemies, boss telegraph)                                                                         |
| `f` / `skill`                                                                           | Use class signature skill                                                                                                             |
| `z` / `heal` / `potion`, `use tonic\|ether\|ward`                                       | Use a consumable (kept, no turn spent, if already full)                                                                               |
| `class <warden\|arcanist\|scout\|artificer>`                                            | Select class (turn 0 or between runs)                                                                                                 |
| `heat <0-20>`                                                                           | Set ascension heat level (turn 0 or between runs)                                                                                     |
| `unlock <perk>`                                                                         | Purchase meta-progression perk/relic with shards                                                                                      |
| `inv` / `i` / `bag`, `equip <idx>`, `unequip <slot>`, `drop <idx>`                      | Manage inventory & equipment                                                                                                          |
| `talk`, `shop`, `buy <item_id>`                                                         | Interact and trade with Vespera                                                                                                       |
| `quests` / `q`, `ghosts`, `ledger` / `stats` / `perks`, `help` / `menu`, `map` / `look` | Inspect panels                                                                                                                        |
| `abandon`                                                                               | Abandon current run and log it to `RunHistory` (no shards)                                                                            |
| `next` / `again` / `continue`                                                           | After a win/loss/abandon, start the next run, same class; a clear escalates heat +1 (cap 20), a fall/abandon retries at the same heat |
| `reset` / `restart` / `new`                                                             | Start a new run preserving class, heat, ledger, ghosts, and shards; mid-run it asks twice (any other command cancels)                 |
| `records`                                                                               | Emit JSON record bundle (including `overlay` JSON) in stdio mode                                                                      |

The view always shows a `GOAL:` line (clear floor 10; each floor's ward needs 2 kills, then `>`, with any boss defeated first), a `DANGER:` line (adjacent/closing foes, poison, boss telegraph/enrage), and verbatim state-aware `Buttons:` rows — only commands valid right now (movement/skill/wait always in a run; `[z]` only with a tonic and HP missing, `[descend]` beside the stairs, `[talk] [shop]` beside Vespera, class/heat setup buttons on turn 0, `[next]` only once the run has ended); the text box and Quake terminal accept the same commands. Finished runs grade S–F (clear by score, deep fall D, mid fall E, early fall/shallow abandon F) in the notice, view, and `records` JSON. Commands are case-insensitive, take at most one argument (a stray argument to a no-argument verb, e.g. `w junk`, is a loud `ERROR:` with zero state change), and rejected actions (walls, warded stairs, missing mana/items, full-HP tonic, empty/overlong input) explain themselves without giving enemies a free turn. A no-progress floor-1 death (no kills) earns no shards, so entrance suicides cannot farm meta-progression.

## Snapshot, Restore & Capabilities

- **Snapshot / Restore (`game/Game.roc`):** `snapshot` emits `AL1|<base_seed>|<fnv1a64_checksum>|<escaped_cmds>` where `%`, `|`, and `\n` in commands are percent-escaped (`%25`, `%7C`, `%0A`) and `<fnv1a64_checksum>` is the 64-bit FNV-1a digest of `<base_seed>|<escaped_cmds>`. `restore` verifies the `AL1|` prefix and checksum, replays the command log from `init(seed)`, and requires an exact round-trip match (`snapshot(replayed) == raw`), falling back to `init(0)` on any mismatch. Empty input is logged as the replayable `noop` command so its feedback notice round-trips exactly; the `AL1` format is unchanged and legacy snapshots replay identically.
- **`wants` (`game/Game.roc:2241-2242`):** Always returns `{"v":1,"subscribe":[],"requests":[]}` (no live capability subscriptions or requests are emitted by the guest; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Manifest (`app.toml`) & Verification

- **App metadata:** `id = "abyss-ledger"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "rpg", "dungeon-crawler"]`, `[program] kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/abyss-ledger"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/abyss-ledger-web.wasm"`.
- **Purity & permissions:** `app.toml` declares `purity = "pure"` and `permissions = ["graph", "graph.read"]`; note the code-level discrepancy that `game/Game.roc:2241-2242` unconditionally returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` with zero runtime `graph`/`graph.read` requests (pinned by the inline `expect` at `game/Game.roc:2557`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Targets, builds & checks:**
  - `program/main.roc` + `program/build.sh` (`roc-world`, binds `Game.program` at `game/Game.roc:150`, delegates to `pkgs/id/scripts/build-midway.sh`; rejects arguments with exit `2`)
  - `web/main.roc` + `web/build.sh` (`roc-web-wasm`, binds `Game.program` at `game/Game.roc:150`, delegates to `pkgs/id/scripts/build-midway.sh`; rejects arguments with exit `2`)
  - `stdio/main.roc` + `stdio/build.sh` (`roc-stdio`, uses `Game.stdio_program` at `game/Game.roc:152-166`, delegates to `pkgs/id/scripts/build-midway.sh`; rejects arguments with exit `2`)
  - `node pkgs/id/apps/abyss-ledger/test-web.mjs` (verifies web WASM panel round-trip, movement, ledger view, and snapshot/restore against `web/abyss-ledger-web.wasm`)
  - `roc test pkgs/id/apps/abyss-ledger/game/main.roc` runs the `20` inline `expect` checks in `game/Game.roc`, including playing a win (ward satisfied on floor 10, step on `>`, `next`) and a loss (poison ticks the last HP away, `next`) to completion.

```bash
python3 -I pkgs/id/scripts/roc_app_census.py --check --app abyss-ledger
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

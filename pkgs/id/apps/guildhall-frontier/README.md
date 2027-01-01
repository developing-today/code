# Guildhall Frontier

Online multiplayer Sandbox RPG showcase combining all three shared Roc libraries:

- **`id-rpg-core`**: `Health`, `Inventory`, `Npc`, `Quest`, `Combat`
- **`id-economy`**: `Currency`, `Trade`, `Auction`
- **`id-social`**: `Identity`, `Chat`, `Group`

## Highlights

- **Characters & Multi-Zone World**: Register handles/classes (`warrior`, `ranger`, `mage`, `rogue`, `cleric`, `artificer`) via `Identity` and travel across 5 zones (`town-square`, `market-exchange`, `arena`, `whispering-woods`, `citadel-gate`).
- **NPCs, Vendors & Quest DAG**: Talk to scheduled NPCs (`herald`, `quartermaster`, `broker`, `scout`, `warden`, `master`), buy gear with `Currency`-conserved gold transfers, and complete a prerequisite quest DAG (`frontier_welcome` -> `woods_patrol` / `market_license` -> `slay_colossus`).
- **Inventory & Equipment**: Manage weight/slot-bounded bags and equip/unequip across 6 slots (`weapon`, `armor`, `helm`, `ring`, `trinket`, `tool`).
- **Safe Two-Phase Atomic Escrow Trades**: `trade open`, `offer`, `lock`, `confirm`, `cancel`. Any offer mutation resets **both** locks and confirmations and bumps the revision (bait-and-switch defense); stale revision confirmations are rejected.
- **Multi-Currency Auction House**: Supports `GOLD`, `GEMS`, and `SHARDS` with listing/sale fee basis points, automatic outbid escrow refunds, instant buyout, expiry settlement, and tag search.
- **Boss Fights, 1v1 Duels & Team Battles**: Multi-phase **Ashen Colossus** raid boss with telegraphs and deterministic loot, staked 1v1 duels, and squad team battles.
- **Solo Play, Hint & Progression**: A lone adventurer is joined by the **Guild Vanguard** CPU companion, who strikes after each of their boss attacks, mends them each round, and fills out a solo team battle — so the full quest chain and boss are completable alone. The view always shows live **Score**, the current **Goal**, a **Danger** warning (telegraphs, low HP, late phases, party wipe), a **Hint** naming the next objective, the boss HP **and shield** (so a hit absorbed by the shield is visible, in the view, `boss status`, and the attack notice), and a `Buttons: [...]` row of complete commands for host default-controls. `hint` repeats the next objective in the notice; after a victory (or a party wipe) `next` revives/heals the party and spawns a harder next-tier Colossus (+90 HP, +6 attack, +1 defense per tier, and enrage one round earlier per tier down to round 7) instead of dead-ending; the respawn seed depends only on world seed + tier, so tick-spamming cannot reroll loot. Buttons are state-aware (quest-accept when a quest waits, potion only when hurt with one in bag, duel/claim buttons when live) and every label works verbatim. Aliases (`atk`, `go <zone>`, `q`, `i`, `s`, `heal`, `n`, …) and command/subcommand case are canonicalised before command-history recording, so snapshot replay is unchanged; extra/missing arguments and junk-suffixed aliases (`atk junk`, `restart junk`) are rejected with a notice and no state change. Farmable score is capped (boss damage 1000, duel wins 3×100, auction wins 4×25), so grade S requires defeating higher tiers. `restart` preserves setup but refuses while a duel/trade/auction escrow is live; only registered adventurers can `tick`/`ah settle`; guild/party chat by non-members is never broadcast to global and DM/zone/guild/party bodies do not echo into the shared view notice. Forged snapshots are clamped on restore (≤10000 entries, seats ≤999, commands ≤1000 chars); ordinary GF1 snapshots restore unchanged.
- **Guilds, Parties, Multi-Channel Chat & DMs**: Invite-only guilds/parties with role permissions and ready-check convergence, plus rate-limited global/trade/zone/guild/party chat and private DMs.
- **Lossless Save & Graph Telemetry**: `snapshot`/`restore` replay encodes seed and percent-escaped command history; `records` emits valid JSON with `app_result` (`result_kind: "match"`), `active_players`, `market_summary`, boss HP, and `graph` nodes/edges.

## Quick Command Reference

| Category           | Commands                                                                                                                                                                                                                                                                                    |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Character & World  | `register <handle> <class>`, `travel <zone>`, `status`, `who`, `tick [n]`, `reset`                                                                                                                                                                                                          |
| NPCs & Quests      | `talk <npc>`, `buy <item> [qty]`, `quest list`, `quest accept <id>`, `quest progress <id>`                                                                                                                                                                                                  |
| Inventory          | `inv`, `equip <item>`, `unequip <slot>`                                                                                                                                                                                                                                                     |
| Atomic Trade       | `trade open <peer>`, `trade offer <gold\|gems\|shards> <n>`, `trade offer item <id> [qty]`, `trade lock`, `trade unlock`, `trade confirm [rev]`, `trade cancel`, `trade status`                                                                                                             |
| Auction House      | `ah list <item> <start> <buyout> [currency] [duration]` (prices ≤1000000, duration ≤1000), `ah bid <id> <amt>`, `ah buyout <id>`, `ah settle [id]`, `ah search [tag]`, `ah cancel <id>`, `ah claim`                                                                                         |
| Combat             | `boss status`, `boss attack`, `boss reset`, `next` (harder tier after victory/wipe), `duel challenge <peer> [stake]`, `duel accept`, `duel attack`, `duel forfeit`, `duel cancel`, `duel status`, `team battle` (fallen adventurers cannot duel, team-battle, or self-revive with a potion) |
| Guidance & Aliases | `hint`, `help`; aliases canonicalised before history: `atk`/`attack`/`fight` = `boss attack`, `go <zone>` = `travel <zone>`, `q` = `quest list`, `i` = `inv`, `s`/`look` = `status`, `heal`/`potion` = `use health_potion`, `n` = `next`                                                    |
| Social             | `guild create <id> <name>`, `guild invite <handle>`, `guild join <id>`, `guild ready [on\|off]`, `party ...`, `say <channel> <msg>`, `dm <handle> <msg>`, `chat [channel]`                                                                                                                  |
| Records            | `records`                                                                                                                                                                                                                                                                                   |

## Host ABI & Platform Contracts

Declared in `app.toml` and `game/Game.roc`:

- **App metadata**: `id = "guildhall-frontier"`, `name = "Guildhall Frontier"`, `version = "0.1.0"`, `primary_genre = "mmorpg"`, `genres = ["mmorpg", "sandbox", "economy"]`
- **Program & web interface**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/guildhall-frontier"`), `wasm_bundle = "web/guildhall-frontier-web.wasm"`
- **Supported platforms (3)**: `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`)
- **Source & WANTS contract**: `purity = "impure"`, `permissions = ["players", "graph", "graph.read", "chat.say"]`; `game/Game.roc` (22 inline `expect` tests) defines `wants = |m|` at `game/Game.roc:2568-2574` returning `"{\"v\":1,\"subscribe\":[],\"requests\":[]}"` when `m.local_only` is true and `"{\"v\":1,\"subscribe\":[\"players\",\"chat\"],\"requests\":[]}"` otherwise, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (per `WANTS_PROTOCOL.md`, `"players"` parses as `Subscription::Players`, while `"chat"` parses as `Subscription::Unknown("chat")`; `"graph"`, `"graph.read"`, and `"chat.say"` are declared in `app.toml` but not currently requested in `wants`).
- **Host adapters**:
  - `program/main.roc` (`roc-world`): binds `Game.program` (`program/build.sh` delegates to `../../../scripts/build-midway.sh`)
  - `web/main.roc` (`roc-web-wasm`, bundle `web/guildhall-frontier-web.wasm`): binds `Game.program` (`web/build.sh` delegates to `../../../scripts/build-midway.sh`)
  - `stdio/main.roc` (`roc-stdio`): binds `Game.stdio_program` (`stdio/build.sh` delegates to `../../../scripts/build-midway.sh`)

## Verification

From the repository root (remote CI is the supported verification path; `game/Game.roc` defines 22 inline `expect` tests including solo quest-chain progression with the Vanguard companion, alias/arity canonicalisation with exact snapshot replay, score caps, escrow-safe restart, schedule-following NPC talk, and a continuous campaign played to a Tier 1 victory and then to a party wipe):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/guildhall-frontier/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/guildhall-frontier/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/guildhall-frontier/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/guildhall-frontier/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/guildhall-frontier/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/guildhall-frontier/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/guildhall-frontier/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app guildhall-frontier
```

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `register hero mage` as participant 1. GF1 saves retain this reserved seed so the command log replays offline, including after a restart.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/guildhall-frontier/app.toml`, `game/Game.roc` (3542 lines, 22 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `program/build.sh` / `web/build.sh` / `stdio/build.sh` (audited at `origin/main` `dcc9fa030bf2`):

| Manifest Key                  | Declared Value (`app.toml`)                          | Verified Source / Contract                                                                                                                                                                                                      | Status                 |
| ----------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `[app].id`                    | `"guildhall-frontier"`                               | `game/Game.roc:2591,2595` (`"app_id":"guildhall-frontier"` in `records`)                                                                                                                                                        | Match                  |
| `[app].name`                  | `"Guildhall Frontier"`                               | `README.md` title                                                                                                                                                                                                               | Match                  |
| `[app].version`               | `"0.1.0"`                                            | Initial release manifest version                                                                                                                                                                                                | Match                  |
| `[app].primary_genre`         | `"mmorpg"`                                           | Multi-zone multiplayer RPG showcase                                                                                                                                                                                             | Match                  |
| `[app].genres`                | `["mmorpg", "sandbox", "economy"]`                   | Sandbox RPG combining `id-rpg-core`, `id-economy`, and `id-social`                                                                                                                                                              | Match                  |
| `[program].kind`              | `"roc-world"`                                        | `program/main.roc:10` binds `Game.program` (`game/Game.roc:23-33`)                                                                                                                                                              | Match                  |
| `[program].source`            | `"program/"`                                         | `program/main.roc` and `program/build.sh` (`build-midway.sh`) present                                                                                                                                                           | Match                  |
| `[interfaces.web].mode`       | `"adapter"`                                          | `web/main.roc:10` binds `Game.program` to `roc-web-wasm`                                                                                                                                                                        | Match                  |
| `[interfaces.web].route`      | `"/guildhall-frontier"`                              | Canonical adapter route matching `app.id`                                                                                                                                                                                       | Match                  |
| `[platforms].supported`       | 3 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`Game.stdio_program` at `game/Game.roc:35-40`)                                                                                                                   | Match                  |
| `[platforms].default_surface` | `"text"`                                             | Text HUD, status view, and `Buttons: [...]` row                                                                                                                                                                                 | Match                  |
| `[platforms].line_mode`       | `true`                                               | Line-command RPG, trade, auction, combat, and social protocol                                                                                                                                                                   | Match                  |
| `[platforms].wasm_bundle`     | `"web/guildhall-frontier-web.wasm"`                  | `web/build.sh:9` invokes `pkgs/id/scripts/build-midway.sh`                                                                                                                                                                      | Match                  |
| `[platforms].purity`          | `"impure"`                                           | `wants` (`game/Game.roc:2568-2574`) subscribes to `["players", "chat"]` when not `local_only`                                                                                                                                   | Match                  |
| `[platforms].permissions`     | `["players", "graph", "graph.read", "chat.say"]`     | `wants` (`game/Game.roc:2573`) subscribes to `"chat"` (not in `permissions`, parsed as unknown token) and never requests `"graph"`, `"graph.read"`, or `"chat.say"` (`graph` is emitted passively in `records` at `L2594-2595`) | Discrepancy (see note) |

**Discrepancy note**: `game/Game.roc:2568-2574` subscribes to `["players", "chat"]` with empty `requests`, whereas `app.toml` declares `permissions = ["players", "graph", "graph.read", "chat.say"]`. `"chat"` is not a recognized subscription token in `WANTS_PROTOCOL.md`, and `"graph"`, `"graph.read"`, and `"chat.say"` are never requested at runtime. Tracked for maintainer reconciliation.

### Records JSON Schema & Persistence Anchors (`game/Game.roc:2576-2596`, `L2623`, `L2633`)

`records` (`game/Game.roc:2576-2596`) emits 16 top-level keys (`snapshot` at `L2623`, `restore` at `L2633`):

| Field                                                                              | Type                             | Source (`game/Game.roc`)                                                                                              |
| ---------------------------------------------------------------------------------- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `app_id`, `seed`, `tick`                                                           | string / number                  | `"guildhall-frontier"`, world seed, and simulation tick (`L2595`)                                                     |
| `active_players`                                                                   | object[]                         | Per-player `{ handle, class, zone, gold, xp, wins, boss_damage, trades, profile }` (`L2579-2582`)                     |
| `market_summary`                                                                   | object                           | `{ active_listings, settled_sales, fee_pool_gold, trades_executed, currency_conserved }` (`L2592`)                    |
| `boss_hp`, `boss_max_hp`, `boss_phase`, `boss_status`, `boss_defeats`, `boss_tier` | number / string                  | Ashen Colossus health, phase, status label, defeat count, and current tier (`boss_defeats + 1`, `L2595`)              |
| `grade`, `groups`, `chat_count`, `graph`                                           | string / array / number / object | Run grade, encoded guild/party list, chat log length, and `build_graph_json` nodes/edges (`L2593-2595`, `L2598-2610`) |
| `app_result`                                                                       | object                           | `{ app_id: "guildhall-frontier", result_kind: "match", players, score, outcome: "in_progress"                         | "victory" | "defeat", summary }` (`L2589-2591`) |

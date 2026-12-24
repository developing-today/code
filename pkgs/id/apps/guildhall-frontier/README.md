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
- **Guilds, Parties, Multi-Channel Chat & DMs**: Invite-only guilds/parties with role permissions and ready-check convergence, plus rate-limited global/trade/zone/guild/party chat and private DMs.
- **Lossless Save & Graph Telemetry**: `snapshot`/`restore` replay encodes seed and percent-escaped command history; `records` emits valid JSON with `app_result` (`result_kind: "match"`), `active_players`, `market_summary`, boss HP, and `graph` nodes/edges.

## Quick Command Reference

| Category          | Commands                                                                                                                                                                        |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Character & World | `register <handle> <class>`, `travel <zone>`, `status`, `who`, `tick [n]`, `reset`                                                                                              |
| NPCs & Quests     | `talk <npc>`, `buy <item> [qty]`, `quest list`, `quest accept <id>`, `quest progress <id>`                                                                                      |
| Inventory         | `inv`, `equip <item>`, `unequip <slot>`                                                                                                                                         |
| Atomic Trade      | `trade open <peer>`, `trade offer <gold\|gems\|shards> <n>`, `trade offer item <id> [qty]`, `trade lock`, `trade unlock`, `trade confirm [rev]`, `trade cancel`, `trade status` |
| Auction House     | `ah list <item> <start> <buyout> [currency] [duration]`, `ah bid <id> <amt>`, `ah buyout <id>`, `ah settle [id]`, `ah search [tag]`, `ah cancel <id>`                           |
| Combat            | `boss status`, `boss attack`, `boss reset`, `duel challenge <peer> [stake]`, `duel accept`, `duel attack`, `duel forfeit`, `team battle`                                        |
| Social            | `guild create <id> <name>`, `guild invite <handle>`, `guild join <id>`, `guild ready [on\|off]`, `party ...`, `say <channel> <msg>`, `dm <handle> <msg>`, `chat [channel]`      |
| Records           | `records`                                                                                                                                                                       |

## Platforms & Manifest

Declared in `app.toml` (web route `/guildhall-frontier`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/guildhall-frontier-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["players", "graph", "graph.read", "chat.say"]`
- **Entrypoints**: `program/main.roc`, `stdio/main.roc`, and `web/main.roc` (`web/build.sh` builds the WASM bundle)

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
python3 -I pkgs/id/scripts/roc_app_census.py --check --app guildhall-frontier
```

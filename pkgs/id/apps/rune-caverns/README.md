# Rune Caverns

A solo, turn-based dungeon crawl with two procedural floors. Find a key
on each floor, then use the stairs to descend or escape before your
lantern burns out. Escape quickly or take a detour for more treasure.

| Control | Action                                                     |
| ------- | ---------------------------------------------------------- |
| V       | Choose Easy, Normal or Hard before taking a turn           |
| WASD    | Walk, pick up an item or strike a neighboring foe          |
| X       | Wait for enemies to approach                               |
| Z       | Drink a tonic and recover up to six HP                     |
| F       | Spend a frost rune to stop enemies for the next five turns |
| reset   | Restart the same seed at Normal                            |

The hero **@** can cross water **~** for one HP. Walls **#** block
movement. Collect gold **$**, tonics **!**, frost runes **\*** and the
floor key **k**. The stairs **>** stay shut until you have the key. The
inventory carries over between floors except for the spent key. Strikes
leave you where you stand. Gremlins **g** take one strike and inflict one
damage. Ogres **O** take two strikes, inflict two damage and avoid water.

Easy gives 15 HP and foes chase within two steps every other turn. Normal
gives 12 HP and foes act within three steps every turn. Hard gives 9 HP
and foes pursue within six steps. The lantern lasts 120 turns total.
Blocked moves and unavailable items cost nothing.

Gold is worth 25 points. A gremlin earns 15, an ogre 30, and reaching
the second floor earns 100. Escape adds 200 plus three per remaining HP
and one per unused lantern turn. Each snapshot preserves the initial
seed, level and accepted input sequence so the guest can reproduce the
score, terrain, inventory and surviving enemies.

## Run history, death ghosts, progression, and ID-graph export

Integrates `pkgs/id/packages/id-roguelike` (`RunHistory`, `Progression`)
and `pkgs/id/packages/id-graph` (`Graph`) with `["graph", "graph.read"]`
permissions in `app.toml`.

| Command                            | Action                                                                                                                                                                  |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `retry`                            | Start a fresh run on the same seed while keeping ledger history, ghosts, shards, and unlocks                                                                            |
| `history`                          | Toggle the run history, death ghosts, meta-currency, heat, and unlocks panel                                                                                            |
| `graph`                            | Toggle ID-graph JSONL / operation export for attempts, floor ghosts, and profile                                                                                        |
| `heat <0-20>`                      | Select an unlocked ascension/heat level before taking a turn                                                                                                            |
| `unlock <class\|relic\|perk> <id>` | Spend shards on catalog unlocks (`relic iron-tonic` 20, `relic gold-compass` 35, `perk lantern-oil` 25, `perk frost-sigil` 30, `class spelunker` 40, `class warden` 60) |

`reset` continues to perform a full clean reset to `init(seed)`.
`records` preserves all existing fields (including `app_result`) and adds:

- `run_history`: `id.roguelike.ledger/v1` JSON ledger of all attempts.
- `run_stats`: `id.roguelike.stats/v1` aggregate stats (wins, losses, streaks, nemesis).
- `ghosts`: `id.roguelike.ghost/v1` markers for failed runs on the current floor.
- `progression`: `id.roguelike.profile/v1` shards, unlocks, and `max_ascension`.
- `heat`: `id.roguelike.heat/v1` active difficulty modifiers.
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`.

## Platforms & build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/rune-caverns-web.wasm"`,
`route = "/rune-caverns"`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]`
(`game/Game.roc` contains 26 `expect` tests).

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

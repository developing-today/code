# Flagship apps, game engines and roster quality

Source: [Current packaged app roster](../reference/app-roster.md), `pkgs/id/apps/*/app.toml`, `pkgs/id-explorer/src/packaged.json`, `pkgs/id-explorer/catalog.py`, and `pkgs/id-explorer/player/`.

This chapter summarizes the current state of the **379-app** `pkgs/id/apps/` roster, the playable game engines and visual surfaces added in Launchpad, and the completed graph-sync and shallow-app graduation work.

## Roster census and Store classification

Verification across `pkgs/id/apps/` (checked via `pkgs/id/scripts/app_roster.py --check`) records **379 valid `app.toml` manifests** (**377** `.roc` apps plus non-Roc `atlas-notes` and `meeting-planner`):

| Metric                       | Measured count | Notes                                                                                                                                  |
| ---------------------------- | -------------: | -------------------------------------------------------------------------------------------------------------------------------------- |
| Tracked `app.toml` manifests |            379 | 377 `.roc` apps plus `atlas-notes` and `meeting-planner`; synced with [Current packaged app roster](../reference/app-roster.md)        |
| Packaged Store entries       |            380 | Indexed in `pkgs/id-explorer/src/packaged.json` (all 379 `pkgs/id/apps/` entries plus tutorial `notes-wall`)                           |
| `.roc` apps `<250 LOC`       |              0 | Down from 40! Former `<250 LOC` prototypes `quiet-march` (860), `hex-tactics` (1,680), and `cart-runner` (801) are expanded & packaged |
| Reference fixtures           |              4 | `burrow` (2,248 LOC), `colony` (2,183 LOC), `cells` (1,787 LOC), `orbit` (1,732 LOC) under `"Examples & Fixtures"`                     |

To prevent example fixtures from eclipsing finished games and tools, the Store catalog separates `Examples & Fixtures` from playable `Games`, `Social`, `Notes & work` (including flagship `bookmarks`, `checklist`, `notebook`, `obsidian`), and `Tools`, verified continuously by `pkgs/id-explorer/test/store-categories.test.mjs` (`#29368`, Wave 26). Upgraded apps `aquarium-stocking` (1,786 LOC), `launchpad` (1,528 LOC), and `lounge` (2,183 LOC) have graduated to `Tools` / `Social`.

## Game engine and canvas upgrades (`pkgs/id-explorer/player/`)

To make flagship titles responsive, challenging, and tactile in both browser and Android WebView sessions, Launchpad includes client-side engine adapters driven through the real `WebWasmApp` ABI (`restore` / `update` / `snapshot` / `records`):

- **Multi-tier opponent AI (`player/club/board-engine.mjs`, `player/board-bot.mjs`)**: Sound iterative-deepening alpha-beta minimax engines power six strategy boards (`connect-four`, `reversi`, `mancala`, `checkers`, `chess`, `shogi`). Low presets (`"easy"`, `"tactical"`) preserve probe limits for Connect Four and Reversi while `"club"` and `"master"` tiers provide deeper ply search across all six titles, with Player 2 AI seating wired cleanly for Chess and Checkers.
- **Interactive 9×9 Shogi tabletop (`player/boards.mjs`, `player/boards.css`)**: Full 9×9 Japanese Chess board with Sente/Gote hand drop trays, interactive piece promotion prompts, and legal-move highlighting backed by the Roc guest state machine.
- **Sample-accurate rhythm engine (`player/club/rhythm.mjs`)**: HiDPI canvas visualization paired with lookahead scheduling on `AudioContext.currentTime` so tempo/rhythm cabinets stay lockstep with procedural click tracks.
- **Universal grid & ice-track canvas (`player/club/grid-canvas.mjs`)**: Dedicated HiDPI canvas renderer for `slipstream-sleds` plus a general rectangular ASCII/JSON grid extractor (guarded against matching normal 3+-letter English words on `"o"` markers) so tile-based worlds render crisply instead of falling back to plain preformatted text.

## Roster quality audit: completed milestones

Both major quality gaps identified during the initial 285-app audit are now **closed**:

| Track                                                                                                         | Previous baseline                                                                                         | Current status (`2026-12-26`)                                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Shallow `<250 LOC` apps ([#27711](https://github.com/developing-today/code/issues/27711) closed)**          | 40 `roc-world` apps under 250 `.roc` lines behaving like single-screen calculators or short demos         | **0 `<250 LOC` `.roc` apps** across 379 tracked manifests (`377` `.roc` apps; `380` packaged Store entries including `notes-wall`); all 23 representative apps from `#27711` and the 22 remaining `<260 LOC` apps from `#28323` expanded to full multi-hundred/thousand-LOC software; `store-categories.test.mjs` guards Store categorization (`#29368`, Wave 26)                                 |
| **Graph-isolated productivity apps ([#27712](https://github.com/developing-today/code/issues/27712) closed)** | `checklist`, `obsidian`, `notebook`, `bookmarks` declared empty permissions and lacked durable graph sync | All 4 declare `["graph", "graph.read"]` and emit canonical `id.<app>/v1:` triples (`2263860de3`); host/store sync completed via `pkgs/id/crates/id-store/src/app_graph_sync.rs` (`GraphIndex::commit_batch`, `GraphLiveSubBridge`, cross-app `JoinQuery`, `proptest`-verified reconciliation) and `pkgs/id-explorer/player/graph-sync.mjs` (`localStorage` + `BroadcastChannel` mirror, `#29363`) |

Track these milestones alongside [Project plans and execution status](index.md) and [Launchpad web, Android and audio architecture](launchpad-platform.md).

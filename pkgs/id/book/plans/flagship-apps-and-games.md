# Flagship apps, game engines and roster quality

Source: [Current packaged app roster](../reference/app-roster.md), `pkgs/id/apps/*/app.toml`, `pkgs/id-explorer/src/packaged.json`, `pkgs/id-explorer/catalog.py`, and `pkgs/id-explorer/player/`.

This chapter summarizes the current state of the **375-app** `pkgs/id/apps/` roster, the playable game engines and visual surfaces added in Launchpad, and the completed graph-sync and shallow-app graduation work.

## Roster census and Store classification

Verification across `pkgs/id/apps/` (checked via `pkgs/id/scripts/app_roster.py --check`) records **375 valid `app.toml` manifests** (**373** `.roc` apps plus non-Roc `atlas-notes` and `meeting-planner`):

| Metric                       | Measured count | Notes                                                                                                                                |
| ---------------------------- | -------------: | ------------------------------------------------------------------------------------------------------------------------------------ |
| Tracked `app.toml` manifests |            375 | 373 `.roc` apps plus `atlas-notes` and `meeting-planner`; synced with [Current packaged app roster](../reference/app-roster.md)      |
| Packaged Store entries       |            376 | Indexed in `pkgs/id-explorer/src/packaged.json` (all 375 `pkgs/id/apps/` entries plus tutorial `notes-wall`)                         |
| `.roc` apps `<250 LOC`       |              0 | Down from 40! Former `<250 LOC` prototypes `quiet-march` (364), `hex-tactics` (871), and `cart-runner` (669) are expanded & packaged |
| Reference fixtures           |              4 | `burrow` (1,304 LOC), `colony` (1,464 LOC), `cells` (1,181 LOC), `orbit` (702 LOC) under `"Examples & Fixtures"`                     |

To prevent example fixtures from eclipsing finished games and tools, the Store catalog separates `Examples & Fixtures` from playable `Games`, `Social`, `Notes & work` (including flagship `bookmarks`, `checklist`, `notebook`, `obsidian`), and `Tools`, verified continuously by `pkgs/id-explorer/test/store-categories.test.mjs` (`#29368`, Wave 26). Upgraded apps `aquarium-stocking` (1,097 LOC), `launchpad` (715 LOC), and `lounge` (847 LOC) have graduated to `Tools` / `Social`.

## Game engine and canvas upgrades (`pkgs/id-explorer/player/`)

To make flagship titles responsive, challenging, and tactile in both browser and Android WebView sessions, Launchpad includes client-side engine adapters driven through the real `WebWasmApp` ABI (`restore` / `update` / `snapshot` / `records`):

- **Multi-tier opponent AI (`player/club/board-engine.mjs`, `player/board-bot.mjs`)**: Sound iterative-deepening alpha-beta minimax engines power six strategy boards (`connect-four`, `reversi`, `mancala`, `checkers`, `chess`, `shogi`). Low presets (`"easy"`, `"tactical"`) preserve probe limits for Connect Four and Reversi while `"club"` and `"master"` tiers provide deeper ply search across all six titles, with Player 2 AI seating wired cleanly for Chess and Checkers.
- **Interactive 9×9 Shogi tabletop (`player/boards.mjs`, `player/boards.css`)**: Full 9×9 Japanese Chess board with Sente/Gote hand drop trays, interactive piece promotion prompts, and legal-move highlighting backed by the Roc guest state machine.
- **Sample-accurate rhythm engine (`player/club/rhythm.mjs`)**: HiDPI canvas visualization paired with lookahead scheduling on `AudioContext.currentTime` so tempo/rhythm cabinets stay lockstep with procedural click tracks.
- **Universal grid & ice-track canvas (`player/club/grid-canvas.mjs`)**: Dedicated HiDPI canvas renderer for `slipstream-sleds` plus a general rectangular ASCII/JSON grid extractor (guarded against matching normal 3+-letter English words on `"o"` markers) so tile-based worlds render crisply instead of falling back to plain preformatted text.

## Roster quality audit: completed milestones

Both major quality gaps identified during the initial 285-app audit are now **closed**:

| Track                                                                                                         | Previous baseline                                                                                         | Current status (`2026-12-23`)                                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Shallow `<250 LOC` apps ([#27711](https://github.com/developing-today/code/issues/27711) closed)**          | 40 `roc-world` apps under 250 `.roc` lines behaving like single-screen calculators or short demos         | **0 `<250 LOC` `.roc` apps** across 375 tracked manifests (`373` `.roc` apps; `376` packaged Store entries including `notes-wall`); all 23 representative apps from `#27711` and the 22 remaining `<260 LOC` apps from `#28323` expanded to full multi-hundred/thousand-LOC software; `store-categories.test.mjs` guards Store categorization (`#29368`, Wave 26)                                 |
| **Graph-isolated productivity apps ([#27712](https://github.com/developing-today/code/issues/27712) closed)** | `checklist`, `obsidian`, `notebook`, `bookmarks` declared empty permissions and lacked durable graph sync | All 4 declare `["graph", "graph.read"]` and emit canonical `id.<app>/v1:` triples (`2263860de3`); host/store sync completed via `pkgs/id/crates/id-store/src/app_graph_sync.rs` (`GraphIndex::commit_batch`, `GraphLiveSubBridge`, cross-app `JoinQuery`, `proptest`-verified reconciliation) and `pkgs/id-explorer/player/graph-sync.mjs` (`localStorage` + `BroadcastChannel` mirror, `#29363`) |

A line-of-code and capability census across all 338 apps tracks two ongoing classes of roster hardening:
Verification across `pkgs/id/apps/` (checked via `pkgs/id/scripts/app_roster.py --check`) records **338 valid `app.toml` manifests**:
A line-of-code and capability census from the 285-app baseline identified two concrete classes of incomplete apps tracked for follow-up hardening:
Verification across `pkgs/id/apps/` (checked via `pkgs/id/scripts/app_roster.py --check`) records **338 valid `app.toml` manifests** in [Current packaged app roster](../reference/app-roster.md):
This chapter summarizes the current state of the 338-app `pkgs/id/apps/` roster, the playable game engines and visual surfaces added in Launchpad, and the audited backlog for upgrading shallow utilities into durable, graph-backed software.
Track these milestones alongside [Project plans and execution status](index.md) and [Launchpad web, Android and audio architecture](launchpad-platform.md).
| Total `app.toml` manifests | 338 | Synced with [Current packaged app roster](../reference/app-roster.md) (`d444e9d0185853e2…`) |
| `roc-world`-declared manifests | 336 | Plus 2 non-Roc local services (`atlas-notes`, `meeting-planner`) with `none declared` |
| `roc-web-wasm`-declared manifests | 334 | Subset of the 336 `roc-world` manifests declaring `roc-web-wasm` |
| Web interface declarations (285-app census) | 283 | From the earlier 285-app Launchpad Store census (plus 3 CLI interfaces: `atlas-notes`, `meeting-planner`, `codenames`) |
| Impure vs pure programs (285-app census) | 70 / 213 | From the earlier 285-app census (plus 2 `(unset)` non-Roc services; 73 apps declared explicit `[platforms].permissions`) |
| Total `app.toml` manifests | 338 | Synced with [Current packaged app roster](../reference/app-roster.md) |
| `roc-world` programs | 336 | Plus 2 `local-service` apps (`atlas-notes`, `meeting-planner`) |
| `roc-web-wasm`-capable manifests | 334 | 337 packaged Store entries indexed in `pkgs/id-explorer/src/packaged.json` |
| Web interface declarations | 336 | Plus 3 CLI interfaces (`atlas-notes`, `codenames`, `meeting-planner`) |
| Impure vs pure programs | 78 / 258 | Plus 2 `(unset)` non-Roc services; 92 apps declare explicit `[platforms].permissions` |
| **Shallow `<250 LOC` apps (17 remaining)** | Down from 40 in the Wave 1 census, 17 `roc-world` apps remain under 250 total `.roc` lines and behave like single-screen calculators or short fixed-turn demos | Graduate priority utilities into multi-step persistent workflows (saved presets, exports, history) and deepen thin games with progressive levels, scoring/leaderboards, audio feedback, and replayability |
| **Productivity graph-sync depth** | Flagship productivity apps (`checklist` 1,756 LOC, `obsidian` 802 LOC, `notebook` 2,077 LOC, `bookmarks` 1,114 LOC) now declare `graph` and `graph.read` in `[platforms].permissions` (with `obsidian` also declaring `notes` and `layout.self`, and `notebook` declaring `exec.python`), while still exposing only `[interfaces.web]` | Deepen canonical export (`VTODO`/Markdown/links) and offline-first multi-device conflict resolution against `id-store` / `GraphLiveSubBridge` |

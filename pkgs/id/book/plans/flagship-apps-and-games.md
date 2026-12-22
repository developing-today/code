# Flagship apps, game engines and roster quality

Source: [Current packaged app roster](../reference/app-roster.md), `pkgs/id/apps/*/app.toml`, `pkgs/id-explorer/src/packaged.json`, `pkgs/id-explorer/catalog.py`, and `pkgs/id-explorer/player/`.

This chapter summarizes the current state of the 353-app `pkgs/id/apps/` roster, the playable game engines and visual surfaces added in Launchpad, and the audited backlog for upgrading shallow utilities into durable, graph-backed software.

## Roster census and Store classification

Verification across `pkgs/id/apps/` (checked via `pkgs/id/scripts/app_roster.py --check`) records **353 valid `app.toml` manifests**:

| Metric | Measured count | Notes |
| --- | ---: | --- |
| Total `app.toml` manifests | 353 | Synced with [Current packaged app roster](../reference/app-roster.md) |
| `roc-world` programs | 351 | Plus 2 `local-service` apps (`atlas-notes`, `meeting-planner`) |
| `roc-web-wasm`-capable manifests | 349 | 352 packaged Store entries indexed in `pkgs/id-explorer/src/packaged.json` |
| Web interface declarations | 351 | Plus 3 CLI interfaces (`atlas-notes`, `meeting-planner`, `codenames`) |
| Impure vs pure programs | 80 / 271 | Plus 2 `(unset)` non-Roc services; 100 apps declare explicit `[platforms].permissions` |

To prevent example fixtures from eclipsing finished games and tools, the Store catalog separates `Examples & Fixtures` from playable `Games` and utilities, and repairs applied in Wave 1 (`shogi`, `tunnel-digger`, `vector-tank`, plus 15 manifests) restored clean WASM bundling and interface declarations.

## Game engine and canvas upgrades (`pkgs/id-explorer/player/`)

To make flagship titles responsive, challenging, and tactile in both browser and Android WebView sessions, Launchpad includes client-side engine adapters driven through the real `WebWasmApp` ABI (`restore` / `update` / `snapshot` / `records`):

- **Multi-tier opponent AI (`player/club/board-engine.mjs`, `player/board-bot.mjs`)**: Sound iterative-deepening alpha-beta minimax engines power six strategy boards (`connect-four`, `reversi`, `mancala`, `checkers`, `chess`, `shogi`). Low presets (`"easy"`, `"tactical"`) preserve probe limits for Connect Four and Reversi while `"club"` and `"master"` tiers provide deeper ply search across all six titles, with Player 2 AI seating wired cleanly for Chess and Checkers.
- **Interactive 9×9 Shogi tabletop (`player/boards.mjs`, `player/boards.css`)**: Full 9×9 Japanese Chess board with Sente/Gote hand drop trays, interactive piece promotion prompts, and legal-move highlighting backed by the Roc guest state machine.
- **Sample-accurate rhythm engine (`player/club/rhythm.mjs`)**: HiDPI canvas visualization paired with lookahead scheduling on `AudioContext.currentTime` so tempo/rhythm cabinets stay lockstep with procedural click tracks.
- **Universal grid & ice-track canvas (`player/club/grid-canvas.mjs`)**: Dedicated HiDPI canvas renderer for `slipstream-sleds` plus a general rectangular ASCII/JSON grid extractor (guarded against matching normal 3+-letter English words on `"o"` markers) so tile-based worlds render crisply instead of falling back to plain preformatted text.

## Roster quality audit: closing the toy/stub gap

A line-of-code and capability census (originally taken across the 285-app baseline; roster now at 353 apps) identified two concrete classes of incomplete apps tracked for follow-up hardening:

| Gap category | Observed evidence in `pkgs/id/apps/` | Upgrade target |
| --- | --- | --- |
| **Shallow `<250 LOC` apps (40 apps)** | 40 `roc-world` apps are under 250 total `.roc` lines (for example `bill-split` 171 LOC, `laundry-symbols` 173 LOC, `savings-goal` 175 LOC, `coffee-brew-ratio` 177 LOC, `summit-dice` 210 LOC, `paper-comet` 228 LOC, `glimmer-otter` 246 LOC, `faultline` 247 LOC), behaving like single-screen calculators or short fixed-turn demos | Graduate priority utilities into multi-step persistent workflows (saved presets, exports, history) and deepen thin games with progressive levels, scoring/leaderboards, audio feedback, and replayability |
| **Graph-isolated productivity apps** | Flagship productivity apps (`checklist` 1,756 LOC, `obsidian` 802 LOC, `notebook` 2,077 LOC, `bookmarks` 1,114 LOC) now declare `graph` and `graph.read` in `[platforms].permissions` (with `notebook` also declaring `exec.python` and `obsidian` declaring `notes` and `layout.self`) and `[interfaces.web]`, but full cross-world graph sync remains in progress | Complete durable cross-world graph persistence, canonical export (`VTODO`/Markdown/links), and offline-first multi-device conflict resolution against `id-store` / `GraphLiveSubBridge` (`#27712`) |

Track these open workstreams alongside [Project plans and execution status](index.md) and [Launchpad web, Android and audio architecture](launchpad-platform.md).

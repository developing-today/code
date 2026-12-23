---
name: roc-app-factory
description: End-to-end workflow for auditing, upgrading, building, verifying, enriching, iconifying, snapshotting, and registering Roc games and utilities under pkgs/id/apps/ into ID Launchpad Store and Super Arcade/Warehouse.
---

# ROC App Factory

Use this skill when creating a new Roc game/utility under `pkgs/id/apps/<id>/`, upgrading shallow apps (`<260 LOC`), closing multi-platform adapter gaps, or refreshing ID Launchpad Store & Super Arcade/Warehouse metadata, icons, and screenshots.

## 1. Environment & Compiler Rules

- Pin the repo's exact Roc compiler (`nightly-2026-10-04-130536d`) and Zig (`0.16.0`) on `PATH` (for local remote VMs, typically `export PATH="/home/antigravity/.local/bin:$PATH"`).
- New-compiler Roc syntax invariants:
  - Lambdas use `|x| ...`, blocks `{ ... }`, conditionals `if c { ... } else { ... }`, booleans `Bool.True` / `Bool.False`, nominal modules `Mod := {}.{ ... }`, errors `Try(ok, err)`, pattern matching `match`, interpolation `${...}`.
  - Do **not** use legacy `\x ->`, `then`, `exposing`, or `when ... is`.
  - `List.reverse`, `U8.from_int`, and `U64.from_int` are absent; `targets` is a reserved keyword.
- Always run `roc test` on the package entrypoint (`game/main.roc` or `core/main.roc`), never standalone `Game.roc`/`App.roc` when package aliases are used.

## 2. Standard App Layout & Multi-Host Parity

Every Roc app under `pkgs/id/apps/<id>/` ships with:

- `app.toml` — declares `[app]` (`id`, `name`, `version`, `description`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/<id>"`), and `[platforms]` (`supported`, `default_surface`, `line_mode`, `wasm_bundle`, `purity`, `permissions`).
- `game/main.roc` + `game/Game.roc` (for games) OR `core/main.roc` + `core/App.roc` (for utilities/tools).
- `program/main.roc` (`roc-world`), `web/main.roc` + executable `web/build.sh` (`roc-web-wasm`), `stdio/main.roc` (`roc-stdio`).
- `README.md` documenting controls/commands, mechanics, legends, export schemas, and a verified seed-0 run.

## 3. Shared Zero-Dependency Pure Roc Libraries

Import from `pkgs/id/packages/` (verified zero-dependency via `roc_package_import_policy.py`):

- `id-rpg-core` (`Health`, `Inventory`, `Npc`, `Quest`, `Combat`) — health/lives, equipment slots, NPCs, DAG quests, multi-phase bosses, duels, team battles.
- `id-economy` (`Currency`, `Trade`, `Auction`) — multi-currency conservation, atomic two-phase escrow trades, auction houses with fees & outbid refunds.
- `id-social` (`Identity`, `Chat`, `Group`) — profiles/character creation, channels/DMs, parties/guilds/ready checks.
- `id-roguelike` (`RunHistory`, `Progression`) — attempt ledgers, death ghosts, meta-progression unlocks, ascension heat.
- `id-replay-overlay` (`Overlay`) — `id.replay-overlay/v1` multi-attempt frame timelines & death markers compatible with `pkgs/id-explorer/player/replay-overlay.mjs`.
- `id-utility-kit` (`Workspace`) — presets, bounded history ring buffer, A/B comparison slots, undo/redo, CSV/MD/JSON/ID-graph triple exporters.

## 4. Quality & Integration Bar

- **Games**: clear objective, strategic decisions, progressive stages/waves/floors, seeded determinism, persistent `best`/history across retries, canonical versioned `snapshot`/`restore` with tamper/malformed rejection, `records` JSON preserving `app_result`, `graph_records` when declaring `"graph"`/`"graph.read"`, and 25+ `expect` tests.
- **Utilities**: preserve all legacy commands and snapshot strings; wire `id-utility-kit` `Workspace` commands (`preset save/load/del`, `presets`, `history`, `pin a/b`, `compare`, `undo/redo`, `export csv/md/json/graph`).
- **Simultaneous Multi-Replay Overlay**: emit `id.replay-overlay/v1` JSON (`attemptId`, `playerId`, `label`, `seed`, `frames: [{tick,x,y,state}]`, `outcome: {kind:"cleared"} | {kind:"failed",tick,x,y,cause}`) so `pkgs/id-explorer/player/replay-overlay.mjs` renders all ghosts stacked with play/pause, speed, step, scrubber, and death markers.

## 5. Verification, Roster & Super Registration

Run these in order after adding or upgrading apps:

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
python3 -I pkgs/id/scripts/roc_app_census.py --check --workers 6 --app <id>
python3 -I pkgs/id/scripts/roc_app_census.py --write --workers 6
python3 -I pkgs/id/scripts/app_roster.py --write
python3 -I pkgs/id/scripts/sync_cabinet_registry.py --write
```

- **Super immutability rule**: `sync_cabinet_registry.py` strictly appends new IDs at the end of `pkgs/id-explorer/super/cabinet-registry.mjs`; never reorder or remove existing pinned indices.
- Update `pkgs/id-explorer/src/store.mjs` static manifest parity sets (`IMPURE_IDS`, `HAS_SEED_IDS`, `RESULT_KIND_BY_ID`, `LINE_MODE_FALSE_IDS`) and verify against `roc_kit_catalog.py`.

## 6. Metadata, Cabinet Icons, Store & Screenshots

```bash
python3 -I pkgs/id/scripts/enrich_app_metadata.py --write
python3 -I pkgs/id/scripts/generate_cabinet_icons.py --write
python3 -I pkgs/id-explorer/catalog.py --write
node pkgs/id-explorer/scripts/capture-app-screenshots.mjs
```

- Verify `--check` mode on `roc_app_census.py`, `app_roster.py`, `sync_cabinet_registry.py`, `enrich_app_metadata.py`, `generate_cabinet_icons.py`, and `catalog.py`.
- Zero inline `<style>` tags inside `pkgs/id-explorer/super/` or `player/`; register every newly staged asset in `pkgs/id-explorer/build-starter.sh` and `super/sw.mjs`.
- Visually inspect captured PNGs under `doc/roc-arcade-program/media/screenshots/` before committing.

## 7. Final Test Gate

```bash
python3 -B pkgs/id/scripts/roc_package_import_policy.py \
  --require-zero-dependency id-rpg-core \
  --require-zero-dependency id-economy \
  --require-zero-dependency id-social \
  --require-zero-dependency id-roguelike \
  --require-zero-dependency id-replay-overlay \
  --require-zero-dependency id-utility-kit
PYTHONPATH=pkgs/id/scripts python3 -m unittest pkgs/id/scripts/test_app_roster.py
python3 pkgs/id/scripts/test_roc_kit_catalog.py
# From pkgs/id-explorer:
node --test super/warehouse.test.mjs super/curation.test.mjs super/super.test.mjs test/super.test.mjs
node --test test/store-discovery.test.mjs test/seed-germination-catalog.test.mjs test/store-modes.test.mjs test/store.test.mjs test/replay-*.test.mjs
npm test
```

# ROC Arcade, Utilities, Shared Libraries & Launchpad Program — Requirements Ledger

**Branch:** `feat/roc-arcade-census-and-platform-upgrade`  
**Started:** 2026-12-19  
**Baseline:** `main` (`33723122`)

> **STT / voice-transcription reading register**
> - `"Building on exit, the existing game"` → read as *"Building on each of the existing games"* (verified no app named `exit` exists under `pkgs/id/apps/` or `pkgs/roc/`).
> - `"leader of legends"` → League of Legends.
> - `"heart.break"` → Else Heart.Break().
> - `"Rock apps"` → Roc apps.
> - `"Bring up."` → Bring up the quality bar across all existing and new apps.

## Requirements & Proof Conditions

| ID | Requirement | Target / Deliverable | Proof Condition |
| --- | --- | --- | --- |
| R1 | Review full inventory of ROC games, utilities, and tools; confirm each is functional | `pkgs/id/scripts/roc_app_census.py`, `doc/roc-arcade-program/CENSUS.{json,md}` | Automated census checks all 285+ `pkgs/id/apps/`, 37+ `pkgs/id/packages/`, and `pkgs/roc/applications/` with pinned `roc` |
| R2 | Fix bugs across existing apps & Launchpad UI | App/UI fixes on branch | `roc_app_census.py --check` reports 0 failures; relevant JS/Python/Roc tests pass; open UI issues audited |
| R3 | Find repeated patterns & build reusable pure-function abstractions | 6 zero-dependency Roc packages: `id-rpg-core`, `id-economy`, `id-social`, `id-roguelike`, `id-replay-overlay`, `id-utility-kit` | `roc test` passes on all 6 packages + consumer witnesses; `roc_package_import_policy.py --require-zero-dependency` passes |
| R4 | Increase compatibility layers across platforms | `web/`, `stdio/`, `program/` adapters closed for `eights`, `harbor-hex`, `basalt-borough`, and 10 games missing `stdio/` | Every Roc app passes `roc check` on declared targets; `app_roster.py --check` & `catalog.py --check` exit 0 |
| R5 | Upgrade existing games & utilities so each has objectives, strategy, polish, and real utility | 6 shallow `<250 LOC` games deepened; flagship shallow utilities upgraded via `id-utility-kit` | Each upgraded game/utility has tests, progression/presets/comparison/export, and clean UI |
| R6 | Scale features & integrate the ID graph | `graph`/`graph.read` wired into productivity flagships (`checklist`, `obsidian`, `notebook`, `bookmarks`) & game flagships (`rune-caverns`, `falling-sand-lab`, `sokoban`, `cave-copter`, `comet-rally`, plus new apps) | Manifests declare capabilities; `records`/`wants` emit graph-compatible records |
| R7 | Interactivity, multiplayer online experiences, complex mechanics & progression | `guildhall-frontier` (char creation, NPCs, quests, boss/duel/team combat, atomic escrow trades, auction house, chat/DMs, guilds/parties) | Full Roc simulation + consumer tests + WASM/UI wiring |
| R8 | Roguelikes tracking user history & attempts | `id-roguelike` + `abyss-ledger` + `rune-caverns` history integration | Persistent attempt ledger, death coordinates/causes, meta-progression, ghost markers |
| R9 | Simultaneous multi-replay overlay ("Super Meat Boy" style) with user-configurable play/pause/speed/scrub | `id-replay-overlay` + `pkgs/id-explorer/player/replay-overlay.mjs` + `replay.css` + `replay-viewer.mjs` tab + `echo-spire` game | Unit + PBT tests pass; multiple attempts/players render overlaid with failure markers & controls |
| R10 | Build missing flagship apps end-to-end | `echo-spire`, `abyss-ledger`, `guildhall-frontier`, `core-arena`, `street-brawler`, `horde-vanguard`, `deck-delver`, `sand-factory` | All 8 ship `app.toml`, `README.md`, `game/`, `program/`, `web/`, `stdio/`, `expect` tests, and canvas/UI hooks |
| R11 | Put the best apps in the Arcade Room; ensure 100% of apps exist in Arcade or Warehouse | `pkgs/id-explorer/super/curation.mjs` enhanced `rankFrontArcade` + coverage check | Tests verify best/richest apps fill 24 Arcade slots and all cataloged apps map to Arcade or Warehouse |
| R12 | Never move existing cabinet locations between runs; progressively spread outer cabinets further | `pkgs/id-explorer/super/cabinet-registry.json`, `sync_cabinet_registry.py`, `play.mjs`, `tube.mjs` `layoutForStation` | Immutability test confirms existing indices never shift; outer shells spread wider with zero overlaps |
| R13 | Multiple cabinets allowed, each walk-in/map knows at most ONE copy per title | `walkInDirectory` in `pkgs/id-explorer/super/tube.mjs` | Test confirms every walk-in map lists at most 1 copy per title while hidden duplicates exist physically |
| R14 | Random Cabinet / Surprise Me buttons | `tube.mjs` Freight Map, `super/main.mjs` HUD, `store/store.mjs` | Interactive buttons tested; `<form>.elements` indices preserved in `tube.mjs` |
| R15 | Rich metadata, tags, descriptions, mini arcade cabinet icons & real screenshots for every app | `app-metadata.json`, `packaged.json`, `store/cabinet-icons/*.svg`, `capture-app-screenshots.mjs` | `catalog.py --check` enforces complete metadata + SVG icons; Chrome screenshots verified non-blank |
| R16 | Deep research across retro/arcade/consoles, Aptoide/itch.io/Steam, launchers, and shared utility-libraries; file deduplicated GitHub issues | `doc/roc-arcade-program/research/01..04*.md`, `GAPS_AND_ISSUES.md`, GitHub Epic + archetype issues | All 4 dossiers written, audited, deduplicated against open issues; issues filed with queue-coverage notes |
| R17 | Create reusable skill & track all status externally | `.agents/skills/roc-app-factory/SKILL.md`, `doc/roc-arcade-program/STATUS.md` | Skill exists and documents complete workflow; `STATUS.md` updated after every wave |

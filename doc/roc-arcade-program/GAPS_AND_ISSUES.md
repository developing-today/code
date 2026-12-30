# ROC Arcade Program — Gaps, Research Dossiers & GitHub Issues Index

**Branch:** `feat/roc-arcade-wave12-shallow-upgrades-and-closure` (Waves 0–11 merged to `main`)  
**Date:** 2026-12-23  
**Verified Snapshot:** **370** `app.toml` manifests (**369** packaged Store entries / **367** Roc modules), **77** `id-*` pure Roc packages (**71/71** zero-dep classified), **312** full 8-platform apps, **0** playable Roc apps `<260 LOC`, **379** pinned Super cabinets, **384** app SVGs + **64** genre SVGs, **371** enriched apps (371 manifests verified), **32** apps declaring `graph`/`graph.read`, **10** apps declaring `players`.

## 1. Research Dossiers

| #   | Dossier                                                                                           | Scope                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | [`01-classic-arcade-consoles-retro.md`](research/01-classic-arcade-consoles-retro.md)             | Golden-age & 90s arcade, consoles/handhelds/fantasy consoles, 80s/90s text/BBS doors/MUDs/ASCII roguelikes, classic tabletop/logic, and multi-host BBS/telnet/SSH/Gopher/Gemini analysis                             |
| 2   | [`02-steam-itch-aptoide-genre-taxonomy.md`](research/02-steam-itch-aptoide-genre-taxonomy.md)     | 142 owner-cited Steam/itch.io/indie titles across 6 pillars, 10 Aptoide mobile categories, 2025–2026 market trends, and 12 original ID-Graph-native game blueprints                                                  |
| 3   | [`03-launchers-and-stores-benchmark.md`](research/03-launchers-and-stores-benchmark.md)           | 14-platform launcher/store benchmark against `store/`, `super/`, and `player/`, Top 12 UX wins, and `file:line` audit of `#28018`–`#28038`                                                                           |
| 4   | [`04-shared-libraries-and-utilities-gaps.md`](research/04-shared-libraries-and-utilities-gaps.md) | Inventory of all 43 baseline Roc packages (49,889 LOC; now **77** `id-*` packages), repeated patterns, Wave 2 kit extensions, missing UI/UX & engine libraries, and `<260 LOC` backlog (now **0** playable Roc apps) |

## 2. Program Epic & Child Issues (All Completed)

| Issue                                                           | Role             | Status / PRs                    | Summary                                                                                                                                                                              |
| --------------------------------------------------------------- | ---------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [#28315](https://github.com/developing-today/code/issues/28315) | **Program Epic** | Closed (Wave 12 PR)             | `[ROC Arcade Program] Epic: Multi-platform Roc Games, Shared Pure Libraries, Store/Super UX & ID-Graph-Native Expansion` (`#28655`, `#29015`, `#29332`, `#29344`, `#29355`, Wave 12) |
| [#28316](https://github.com/developing-today/code/issues/28316) | Child            | **Closed** (`#29015`, `#29344`) | Classic Arcade & Abstract Gaps (`chomper-maze`, `tetromino-well`, `riichi-mahjong`, `chain-blobs`, `stix-slice`, `cage-sudoku`)                                                      |
| [#28317](https://github.com/developing-today/code/issues/28317) | Child            | **Closed** (`#29015`, `#29332`) | 80s/90s BBS Door, Text Incremental & Interactive Fiction Suite (`star-sector-bbs`, `dragon-inn-door`, `ember-engine-idle`, `brass-lantern-if`)                                       |
| [#28318](https://github.com/developing-today/code/issues/28318) | Child            | **Closed** (`#29332`)           | Multi-Host Protocol Parity Sweep (**148** pure `line_mode = true` apps upgraded to all 8 hosts; **312** total 8-platform apps)                                                       |
| [#28319](https://github.com/developing-today/code/issues/28319) | Child            | **Closed** (`#29015`, `#29332`) | Modern Indie Strategy, Rule-Mutation & Forensic Deduction (`axiom-blocks`, `bastion-turn`, `archivists-conspiracy`, `lexicon-ledger`)                                                |
| [#28320](https://github.com/developing-today/code/issues/28320) | Child            | **Closed** (`#29344`)           | Aptoide / Mobile Casual Archetypes (`orb-merge`, `prism-match`, `daily-lexicon`, `arc-sling`)                                                                                        |
| [#28321](https://github.com/developing-today/code/issues/28321) | Child            | **Closed** (`#29355`)           | ID-Graph-Native & Online-Exclusive Multiplayer Games (`heirloom-bazaar`, `vaultbreak`, `bloodline-ascent`, `ghost-armada`, `diplomacy-at-dawn`)                                      |
| [#28322](https://github.com/developing-today/code/issues/28322) | Child            | **Closed** (`#29332`)           | Shared Pure-Roc UI/UX Widgets & Engine Kits (`id-ui-widgets`, `id-spatial`, `id-pathfinding`, `id-codec`, `id-audio-mml`, `id-sprites` zero-dep)                                     |
| [#28323](https://github.com/developing-today/code/issues/28323) | Child            | Closed (Wave 12 PR)             | Utility-as-Library Extractions & Remaining **22** `<260 LOC` Apps Upgraded (4 games + 18 utilities/tools/shells; **715–1,352 LOC** each)                                             |
| [#28324](https://github.com/developing-today/code/issues/28324) | Child            | **Closed** (`#28655`)           | Launchpad Store & Super Arcade UX Follow-Ups (deep links, overlay launchers, daily challenge, ID Graph collections)                                                                  |

## 3. Existing Open Issues Audited & Commented

These issues were left open (no premature automated close before merge/full acceptance check), with factual status comments posted:

- [#26170](https://github.com/developing-today/code/issues/26170) — `shikaku` already exists on `main` (passes census)
- [#26179](https://github.com/developing-today/code/issues/26179) — `binairo` already exists on `main` (passes census)
- [#28021](https://github.com/developing-today/code/issues/28021) — Dark iframe flash fixed in `023a66ae` (`store.css:522`); Google sign-in button clipping inside `#modal` remains
- [#26142](https://github.com/developing-today/code/issues/26142) — `reversi` `stdio/main.roc` added in Wave 1 (`023a66ae`)
- [#26161](https://github.com/developing-today/code/issues/26161) — `yacht` `stdio/main.roc` added in Wave 1 (`023a66ae`)
- [#26167](https://github.com/developing-today/code/issues/26167) (`go`), [#26139](https://github.com/developing-today/code/issues/26139) (`mancala`), [#26164](https://github.com/developing-today/code/issues/26164) (`farkle`), [#26169](https://github.com/developing-today/code/issues/26169) (`patience`), [#26172](https://github.com/developing-today/code/issues/26172) (`space-invaders`), [#26175](https://github.com/developing-today/code/issues/26175) (`connect-four`) — `stdio/main.roc` already exists on `main` (pass census)

## 4. Deduplicated Open Issues Intentionally Not Refiled

- **Classic arcade games:** `#26022` (Missile Command), `#26025` (Tempest Tunnel), `#26045` (Centipede Trail), `#26047` (Defender Scroll), `#26051` (Joust Flap), `#26057` (Berzerk Rooms), `#26109` (Cave Copter), `#26111` (Horde Survival), `#26118` (Bomber Arena)
- **Shared libraries / SDKs:** `#26099` (shared seeded RNG), `#26103` (hidden-information commitment), `#26157` (playing-card deck), `#21989` / `#23042` (`id-sim-sdk`), `#23012` (typed `id-graph` / `id-journal`)
- **Launchpad UI bugs:** `#28018`, `#28019`, `#28020`, `#28021`, `#28022`, `#28023`, `#28027`, `#28037`, `#28038`

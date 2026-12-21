# ROC Arcade Program — Gaps, Research Dossiers & GitHub Issues Index

**Branch:** `feat/roc-arcade-census-and-platform-upgrade`  
**Date:** 2026-12-19  
**Verified Snapshot:** **293/293** `pkgs/id/apps/` passing `roc_app_census.py --check` (**294** packaged Store entries incl. `notes-wall`), **43/43** pure Roc packages OK, **304** pinned Super cabinets, **294** bespoke mini arcade cabinet SVG icons, **18** apps declaring `graph`/`graph.read`, **9** apps declaring `players`.

## 1. Research Dossiers

| #   | Dossier                                                                                           | Scope                                                                                                                                                                                       |
| --- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | [`01-classic-arcade-consoles-retro.md`](research/01-classic-arcade-consoles-retro.md)             | Golden-age & 90s arcade, consoles/handhelds/fantasy consoles, 80s/90s text/BBS doors/MUDs/ASCII roguelikes, classic tabletop/logic, and multi-host BBS/telnet/SSH/Gopher/Gemini analysis    |
| 2   | [`02-steam-itch-aptoide-genre-taxonomy.md`](research/02-steam-itch-aptoide-genre-taxonomy.md)     | 142 owner-cited Steam/itch.io/indie titles across 6 pillars, 10 Aptoide mobile categories, 2025–2026 market trends, and 12 original ID-Graph-native game blueprints                         |
| 3   | [`03-launchers-and-stores-benchmark.md`](research/03-launchers-and-stores-benchmark.md)           | 14-platform launcher/store benchmark against `store/`, `super/`, and `player/`, Top 12 UX wins, and `file:line` audit of `#28018`–`#28038`                                                  |
| 4   | [`04-shared-libraries-and-utilities-gaps.md`](research/04-shared-libraries-and-utilities-gaps.md) | Inventory of all 43 Roc packages (49,889 LOC), repeated patterns, Wave 2 kit extensions, missing UI/UX & engine libraries, utility-as-library extractions, and remaining `<260 LOC` backlog |

## 2. Newly Filed Program Epic & Child Issues (Deduplicated)

> All newly filed issues include structured tags, mini arcade cabinet SVG motif descriptors, acceptance criteria, and queue-coverage notes (`repo-queue` CLI is unavailable on this remote VM per `doc/agents/one-queue-claiming-work.md`).

| Issue                                                           | Role             | Summary                                                                                                                                         |
| --------------------------------------------------------------- | ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| [#28315](https://github.com/developing-today/code/issues/28315) | **Program Epic** | `[ROC Arcade Program] Epic: Multi-platform Roc Games, Shared Pure Libraries, Store/Super UX & ID-Graph-Native Expansion`                        |
| [#28316](https://github.com/developing-today/code/issues/28316) | Child            | Classic Arcade & Abstract Gaps (`chomper-maze`, `tetromino-well`, `riichi-mahjong`, `chain-blobs`, `stix-slice`, `cage-sudoku`)                 |
| [#28317](https://github.com/developing-today/code/issues/28317) | Child            | 80s/90s BBS Door, Text Incremental & Interactive Fiction Suite (`star-sector-bbs`, `dragon-inn-door`, `ember-engine-idle`, `brass-lantern-if`)  |
| [#28318](https://github.com/developing-today/code/issues/28318) | Child            | Multi-Host Protocol Parity Sweep (BBS/telnet/SSH/Gopher/Gemini/HTML on pure turn-based/ASCII games: 12/145 -> 100+)                             |
| [#28319](https://github.com/developing-today/code/issues/28319) | Child            | Modern Indie Strategy, Rule-Mutation & Forensic Deduction (`axiom-blocks`, `bastion-turn`, `archivists-conspiracy`, `lexicon-ledger`)           |
| [#28320](https://github.com/developing-today/code/issues/28320) | Child            | Aptoide / Mobile Casual Archetypes (`orb-merge`, `prism-match`, `daily-lexicon`, `arc-sling`)                                                   |
| [#28321](https://github.com/developing-today/code/issues/28321) | Child            | ID-Graph-Native & Online-Exclusive Multiplayer Games (_Heirloom Bazaar_, _Vaultbreak_, _Bloodline Ascent_, _Ghost Armada_, _Diplomacy at Dawn_) |
| [#28322](https://github.com/developing-today/code/issues/28322) | Child            | Shared Pure-Roc UI/UX Widgets & Engine Kits (`id-ui-widgets`, `id-spatial`, `id-pathfinding`, `id-codec`, `id-audio-mml`)                       |
| [#28323](https://github.com/developing-today/code/issues/28323) | Child            | Utility-as-Library Extractions & Remaining 21 `<260 LOC` Apps Upgrade Pass (Waves 3C–3F)                                                        |
| [#28324](https://github.com/developing-today/code/issues/28324) | Child            | Launchpad Store & Super Arcade UX Follow-Ups (deep links, overlay launchers, daily challenge, ID Graph collections)                             |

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

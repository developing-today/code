# Wave 7 Research Dossier #4: Shared Libraries & Utilities Gaps

**Date:** 2026-12-19  
**Branch:** `feat/roc-arcade-census-and-platform-upgrade`  
**Scope:** All 43 Roc packages under `pkgs/id/packages/` (including the 6 Wave 2 zero-dependency kits), `pkgs/id/examples/roc-world/`, `pkgs/id/apps/` (285 in `CENSUS.json` baseline; 293 directories live on disk during Wave 4 generation), and `doc/roc-arcade-program/CENSUS.json`.

> **Snapshot note:** Baseline counts come from `doc/roc-arcade-program/CENSUS.json` (285 apps, 43 packages, 49,889 package LOC, `roc nightly-2026-10-04-130536d`). Live disk checks on 2026-12-19 additionally reflect Wave 3A (6 upgraded games), Wave 3B (6 upgraded utilities using `id-utility-kit`), and Wave 4 (8 new featured apps: `abyss-ledger`, `core-arena`, `deck-delver`, `echo-spire`, `guildhall-frontier`, `horde-vanguard`, `sand-factory`, `street-brawler`).
>
> **Final Reconciliation (post-Wave 3B/4/6):** All **20** Wave 3B `id-utility-kit` utility upgrades plus **9** ID Graph / roguelike / replay-trace apps are now committed (`2263860d`, 29/29 OK), and all **8** Wave 4 featured apps are committed (`4d1264a9`, 8/8 OK; **293/293** census OK, **294** packaged entries). Exactly **21** Roc apps remain `<260 LOC` in final `CENSUS.json` (down from 47 baseline; 4 games + 17 utilities/tools/shell apps).

---

## Executive Summary

1. **Strong foundation, fragmented reuse.** All **43/43** packages pass `roc_app_census.py`, totaling **49,889 LOC**. However, **18 of 21 `unclassified` packages actually have zero package imports** — they only lack a formal `zero-dependency` claim for `roc_package_import_policy.py`. Meanwhile, only `id-app-kit` (146 app refs) and `id-portions` (94 app refs) enjoy broad reuse; most specialized libraries have 0–14 app imports.
2. **Duplication exists inside both `apps/` AND `packages/`.**
   - `xorshift` / PRNG stepping is hand-rolled in **56 apps** (36 xorshift, 9 LCG, 11 other) and duplicated across **5 package files** (`id-live/Seed.roc`, `id-rng/Rng.roc`, `id-roguelike/Progression.roc`, `id-rpg-core/Combat.roc`, `id-sim-sdk/SimSnapshot.roc`).
   - JSON string escaping is duplicated in **12 package files** across 8 packages (`id-graph`, `id-layout`, `id-live`, `id-replay-overlay`, `id-roguelike`, `id-social`, `id-sprites`, `id-utility-kit`) — separate from `id-json/JsonText.roc` and `roc-world/RocJson.roc` (imported by **144 apps**).
   - Basis-point math (`mul_bps` / `checked_mul_bps`) is duplicated in **4 package files** across 3 Wave 2 kits.
   - ID-graph record line encoding is duplicated across `id-roguelike/RunHistory.roc` and `id-utility-kit/Workspace.roc` rather than centralized in `id-graph`.
3. **Biggest platform gaps.** Pure Roc currently covers headless domain state well (Wave 2 kits), but lacks:
   - **Semantic UI widget projectors** (chat/DM composer, character-creation card, vitality/resource bars, paper-doll/escrow trade screen, auction ticker/bid table, NPC dialogue/quest log, boss/turn-order battle panel) that compile cleanly over `Ui.roc` / `Panel.roc`.
   - **Higher-level spatial & procedural engines** (weighted A\*/Dijkstra/flow-fields, fog-of-war/shadowcasting, Perlin/value noise, wave-function collapse, RLE/delta snapshot codecs, pure MML chiptune event emitter).
   - **Utility-as-a-library extraction:** 12 high-value standalone utilities exist only as monolithic apps; extracting their pure cores lets games inject real calculators, odds engines, color palettes, circuit puzzles, and ledgers directly into gameplay.
4. **Shallow-app backlog.** Of the **49 apps `<260 LOC`** in `CENSUS.json` (2 local services + 47 Roc apps), **12 are already upgraded** (6 Wave 3A games + 6 Wave 3B utilities), leaving **35 Roc apps** (29 `<250 LOC` utility/core apps, 2 `250–259 LOC` utility apps, and 4 `250–259 LOC` games) ready for 4 focused upgrade waves.

---

## 1. Complete Inventory of All 43 Roc Packages (`pkgs/id/packages/`)

Data verified via `python3 -I pkgs/id/scripts/roc-kit.py packages --json` and `doc/roc-arcade-program/CENSUS.json`.

### 1.1 UI, Layout & Portable Core Platform (8 packages — 7,832 LOC)

| Package          |   LOC | Bundled | Policy (Actual Imports)              | Modules                                                                   | Notes                                                                          |
| ---------------- | ----: | ------- | ------------------------------------ | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `id-foundation`  |   350 | Yes     | `zero-dependency`                    | `Decimal`, `Ratio`, `Duration`, `Tokens`, `Summary`                       | Exact scaled numbers, duration formatting, summary stats                       |
| `id-interaction` |   586 | Yes     | `zero-dependency`                    | `Form`, `Validate`, `Focus`, `Selection`, `Page`                          | Headless form decoding, focus traversal, pagination                            |
| `id-runtime`     |   254 | Yes     | `zero-dependency`                    | `Request`, `Backoff`, `Debounce`, `Agenda`, `History`                     | Request lifecycle, timers, bounded text undo/redo                              |
| `id-scene`       | 1,418 | Yes     | `zero-dependency`                    | `Viewport`, `Camera`, `Grid`, `StepClock`, `Animation`                    | Includes unweighted cardinal BFS (`obstacle_route`)                            |
| `id-sync`        |   856 | Yes     | `zero-dependency`                    | `LogicalClock`, `Register`, `Cursor`, `Outbox`, `Reconcile`, `OrderedLog` | Offline/CRDT-lite reconciliation & ordered delivery                            |
| `id-live`        | 1,125 | Yes     | `zero-dependency`                    | `Controls`, `Frame`, `Sequence`, `Interpolate`, `Seed`, `TickLoop`        | Fixed-step loop, peer input ordering, xorshift64 `Seed`                        |
| `id-app-kit`     | 1,396 | Yes     | `unclassified` (`lib`, `foundation`) | `Commands`, `Panel`, `Settings`, `RunEnvelope`                            | Used by **146** app refs; wraps `roc-world` `Line`/`Ui`/`RocJson`              |
| `id-layout`      | 1,847 | No      | `zero-dependency`                    | `Layout`                                                                  | Recursive splits/grids/thirds; 14 app refs (`obsidian`, `notion`, `irc`, etc.) |

### 1.2 Math, Units, Time & Utility Primitives (7 packages — 7,773 LOC)

| Package                    |   LOC | Policy (Actual Imports)    | Modules                                                                                                                                                                                                        | Notes                                                                                                                  |
| -------------------------- | ----: | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `id-calculator`            |   653 | `unclassified` (0 imports) | `Arithmetic`, `Input`, `Presentation`, `Fields`, `TextEntry`                                                                                                                                                   | Decimal arithmetic & entry state machine                                                                               |
| `id-programmer-calculator` |   689 | `unclassified` (0 imports) | `Word32`, `Radix`, `WordExpr`                                                                                                                                                                                  | Bitwise/radix calculator core                                                                                          |
| `id-unit-converter`        |   836 | `unclassified` (0 imports) | `Conversion`, `ConversionText`                                                                                                                                                                                 | Dimensional unit conversion                                                                                            |
| `id-currency-quote`        |   261 | `unclassified` (0 imports) | `Quote`                                                                                                                                                                                                        | Exact rational FX rate quotes & best-capture comparison                                                                |
| `id-portions`              |    53 | `unclassified` (0 imports) | `Portions`                                                                                                                                                                                                     | Used by **94** app refs; tiny integer portion parser (`invalid`, `amount`) — lacks `tests/package.roc` and `README.md` |
| `id-calendar-recurrence`   | 4,788 | `unclassified` (0 imports) | `Recurrence`, `Daily`, `Yearly`, `Monthly`, `Weekly`, `Journal`, `Agenda`, `AgendaText`, `EditText`, `Anniversary`, `Icalendar`, `Merge`, `BatchMerge`, `Portable`, `ImportPreview`, `ImportAccept`, `DateSet` | Largest package in repo; iCalendar + recurrence engine                                                                 |
| `id-rng`                   |   493 | `unclassified` (0 imports) | `Rng`                                                                                                                                                                                                          | Shared xorshift64 + Park-Miller (`48271`) PRNG with bounded skip                                                       |

### 1.3 Parsers, Encodings, Crypto, Formats & Graph (8 packages — 5,486 LOC)

| Package          |   LOC | Policy (Actual Imports)    | Modules                                             | Notes                                                                             |
| ---------------- | ----: | -------------------------- | --------------------------------------------------- | --------------------------------------------------------------------------------- |
| `id-encoding`    |   315 | `zero-dependency`          | `Base16`, `Base32`, `Base58`, `Base64`, `Radix`     | Byte-to-text encodings                                                            |
| `id-hash`        | 1,046 | `zero-dependency`          | `Blake3`, `Bytes`, `Crc32`, `Md5`, `Sha1`, `Sha256` | Pure crypto/checksum suite                                                        |
| `id-json`        |   344 | `zero-dependency`          | `JsonText`                                          | RFC 8259 formatter, object member slicer, string unescaper (no escaping/builder!) |
| `id-semver`      |   689 | `zero-dependency`          | `Semver`, `VersionRange`                            | Exact SemVer 2.0 & single-range eval                                              |
| `id-feed-reader` |   623 | `zero-dependency`          | `App`                                               | RSS 2.0 & Atom parser                                                             |
| `id-journal`     |   459 | `unclassified` (0 imports) | `Journal`                                           | Append-only journal records                                                       |
| `id-graph`       | 1,065 | `unclassified` (`lib`)     | `Graph`, `RunGraph`                                 | Query descriptor decoder, reset-vs-removal semantics, run/leaderboard claims      |
| `id-pdf`         |   945 | `zero-dependency`          | `Pdf`                                               | Pure PDF 1.4 generator                                                            |

### 1.4 Sprites, Media & Codes (2 packages — 6,339 LOC)

| Package      |   LOC | Policy (Actual Imports)    | Modules              | Notes                                                                       |
| ------------ | ----: | -------------------------- | -------------------- | --------------------------------------------------------------------------- |
| `id-sprites` | 4,470 | `unclassified` (0 imports) | `Sprites`, `Gallery` | 24×24 animated sprites, skin swaps, auto-terrain; needs `ensure-gallery.sh` |
| `id-qr`      | 1,869 | `zero-dependency`          | `Qr`                 | ISO/IEC 18004 QR generator & matrix decoder                                 |

### 1.5 Wave 2 Domain & Workspace Libraries (6 packages — 10,511 LOC)

| Package             |   LOC | Policy            | Modules                                         | Live App Consumers                                                                                                          |
| ------------------- | ----: | ----------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `id-rpg-core`       | 3,173 | `zero-dependency` | `Health`, `Inventory`, `Npc`, `Quest`, `Combat` | 5 (`abyss-ledger`, `deck-delver`, `guildhall-frontier`, `horde-vanguard`, `street-brawler`)                                 |
| `id-economy`        | 2,239 | `zero-dependency` | `Currency`, `Trade`, `Auction`                  | 2 (`deck-delver`, `guildhall-frontier`)                                                                                     |
| `id-social`         | 2,016 | `zero-dependency` | `Identity`, `Chat`, `Group`                     | 1 (`guildhall-frontier`)                                                                                                    |
| `id-roguelike`      | 1,186 | `zero-dependency` | `RunHistory`, `Progression`                     | 6 (`abyss-ledger`, `core-arena`, `deck-delver`, `horde-vanguard`, `rune-caverns`, `street-brawler`)                         |
| `id-replay-overlay` | 1,020 | `zero-dependency` | `Overlay`                                       | 8 (`abyss-ledger`, `cave-copter`, `comet-rally`, `core-arena`, `echo-spire`, `horde-vanguard`, `sokoban`, `street-brawler`) |
| `id-utility-kit`    |   877 | `zero-dependency` | `Workspace`                                     | 7 (`bill-split`, `laundry-symbols`, `race-pace-splits`, `sale-price`, `sand-factory`, `shift-hours`, `sourdough-hydration`) |

### 1.6 Simulation & Multiplayer Engines (2 packages — 3,902 LOC)

| Package          |   LOC | Policy            | Modules                                                                                                                 | Notes                                                                |
| ---------------- | ----: | ----------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `id-sim-sdk`     | 3,744 | `zero-dependency` | `BitBoard`, `ComponentWorld`, `DenseGrid`, `Entities`, `Fixed`, `Kinematics`, `MotionBatch`, `SimSnapshot`, `SparseSet` | Q16.16 fixed-point, ECS, 8×8 bitboard reachability, FNV-1a snapshots |
| `id-hidden-view` |   158 | `zero-dependency` | `HiddenView`                                                                                                            | Private-hand redaction for seated/card games                         |

### 1.7 Game-Rule & Scorecard Packages (9 packages — 7,832 LOC)

| Package             |   LOC | Policy (Actual Imports)    | Modules                                                                                         | README? |
| ------------------- | ----: | -------------------------- | ----------------------------------------------------------------------------------------------- | ------- |
| `id-brick-breaker`  |   510 | `unclassified` (0 imports) | `Breaker`, `BreakerText`                                                                        | No      |
| `id-dice-scorecard` |   844 | `unclassified` (0 imports) | `Scorecard`, `Turns`, `TurnsText`                                                               | Yes     |
| `id-go9`            | 2,043 | `unclassified` (0 imports) | `Go9`, `GoText`, `Transcript`                                                                   | No      |
| `id-mastermind`     |   306 | `unclassified` (0 imports) | `Mastermind`                                                                                    | No      |
| `id-pig`            |   443 | `unclassified` (0 imports) | `Pig`, `PigText`                                                                                | No      |
| `id-pong`           |   490 | `unclassified` (0 imports) | `Pong`, `PongText`                                                                              | No      |
| `id-reversi`        |   930 | `unclassified` (0 imports) | `Reversi`, `ReversiText`                                                                        | No      |
| `id-snake`          |   676 | `unclassified` (0 imports) | `Snake`, `SnakeText`, `Transcript`                                                              | No      |
| `id-solitaire`      | 1,590 | `unclassified` (0 imports) | `Deal`, `Stock`, `Game`, `View`, `Checkpoint`, `Command`, `Session`, `Archive`, `Text`, `Hints` | Yes     |

### 1.8 Verification & Witness Tooling (1 package — 214 LOC)

| Package              | LOC | Policy                                | Modules   | Notes                                                                                   |
| -------------------- | --: | ------------------------------------- | --------- | --------------------------------------------------------------------------------------- |
| `id-starter-witness` | 214 | `unclassified` (imports starter pkgs) | `Witness` | Cross-package compile witness (`calc`, `bits`, `units`, `go`, `reversi`, `snake`, etc.) |

### 1.9 Package Hygiene Quick Wins

- **18 zero-import packages** should declare `zero-dependency` metadata so `roc_package_import_policy.py` covers 40/43 packages cleanly (only `id-app-kit`, `id-graph`, and `id-starter-witness` actually import sibling packages).
- **10 packages lack `README.md`** (`id-brick-breaker`, `id-currency-quote`, `id-go9`, `id-mastermind`, `id-pig`, `id-pong`, `id-portions`, `id-programmer-calculator`, `id-reversi`, `id-snake`).
- **2 packages lack `tests/package.roc`** (`id-portions` and `id-starter-witness` run `check:package.roc` only).

---

## 2. Repeated Patterns Across `pkgs/id/apps/` and `pkgs/id/packages/`

Regex/AST census scanned **289 app dirs (1,442 `.roc` files)** and all **43 package dirs**.

### 2.1 App-Level Duplication Matrix

| Pattern                                          |                                      Apps Matching | Representative Apps                                                                                                  | Existing Library?                                          | Root Gap                                                                                                                       |
| ------------------------------------------------ | -------------------------------------------------: | -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `roc-world/RocJson` direct imports               |                                            **144** | `ant-colony-sim`, `asteroids`, `battleship`, `checklist`, …                                                          | `roc-world/RocJson`, `id-json`                             | `id-json` only formats/slices; it has **no escaping/builder API**, so 4+ new apps and 12 package files hand-roll `escape_json` |
| Line-command parsing (`Line.*` / split-on-space) |                         **119** (77 import `Line`) | `abyss-ledger`, `aurora-reach`, `bookmarks`, `bridge`, …                                                             | `id-app-kit.Commands`                                      | No typed subcommand/flag/quote parser with auto-generated help text                                                            |
| Fixed-point / basis-point / clamp / `isqrt` math |                        **132** (12 define helpers) | `asteroids`, `orbit`, `pacifism`, `awg-wire-drop`, …                                                                 | `id-sim-sdk.Fixed` (Q16.16)                                | `id-sim-sdk` is heavy for utilities; no tiny `bps` / `clamp` / `lerp` / `isqrt` helper in `id-foundation`                      |
| ASCII grid rendering                             |          **89** (6 explicit `render_grid`/`board`) | `abyss-ledger`, `core-arena`, `fillomino`, `lantern-logic`, …                                                        | None (`roc-world/RocGrid` used by only 1 app: `territory`) | No box-drawing / cell-legend / viewport-clipped ASCII renderer                                                                 |
| Help / usage / tutorial text                     |        **74** (34 define `help_text`/`usage_text`) | `battleship`, `bridge`, `cal-personal`, `chess`, `cribbage`, …                                                       | `id-app-kit.Panel.with_help`                               | No structured multi-step tutorial / interactive command-hint drawer                                                            |
| Hand-rolled PRNGs                                |            **56** (36 xorshift, 9 LCG, 1 splitmix) | `asteroids`, `backgammon`, `falling-sand-lab`, `freecell`, `mastermind`, `tunnel-digger`, …                          | `id-rng`, `id-live.Seed`                                   | Duplicate constants & zero-seed policies; no noise/weighted-table/shuffle utilities                                            |
| Score / leaderboard / Elo formatting             |                        **53** (6 explicit helpers) | `abyss-ledger`, `checkers`, `chess`, `core-arena`, `holdem`, `paper-comet`                                           | `id-graph.RunGraph` (claims only)                          | No shared scoreboard ranker, delta formatter, or Elo/Glicko rating module                                                      |
| BFS / DFS / flood fill / shortest path           | **45** (14 define helpers, 5 mention A\*/Dijkstra) | `cells`, `delta-works`, `faultline`, `fillomino`, `go`, `graph-explorer`, `harbor-hex`, …                            | `id-scene.Grid.obstacle_route` (unweighted BFS only)       | No weighted Dijkstra/A\*, multi-source flow field, or 8-dir/hex pathfinding                                                    |
| Currency / minor-unit formatting                 |                                             **21** | `bill-split`, `compound-growth`, `ev-charging-planner`, `sale-price`, …                                              | `id-economy.Currency.format_minor`                         | Apps shouldn't import all of `id-economy` just to format `$12.34`; belongs in `id-foundation`                                  |
| Undo / redo stacks                               |                                **14** (5 explicit) | `calc-sci-rpn`, `faultline`, `peg-solitaire`, `sokoban`, `traffic-jam`                                               | `id-runtime.History` (`Str`), `id-utility-kit.Workspace`   | Neither offers generic `History(a)` delta/patch undo for boards & canvases                                                     |
| Date / time / calendar helpers                   |                                 **7** (6 explicit) | `cal-personal`, `cal-shared`, `cron-explain`, `date-business-days`, `epoch-time-convert`, `seed-germination-planner` | `id-calendar-recurrence` (4,788 LOC)                       | Overkill for simple `is_leap` / `days_in_month` / Unix epoch conversion; needs a tiny `id-foundation.CivilDate`                |
| CSV / Markdown exporters                         |                                     **3** explicit | `laundry-symbols`, `lending`, `markdown-table-pivot`                                                                 | `id-utility-kit.Workspace`                                 | Now solved for Wave 3B+ utilities; should also be extracted into standalone `id-format` or `id-csv`                            |
| RLE / grid snapshot compression                  |     **3** partial (`gemini-viewer`, `phpbb`, `qr`) | `falling-sand-lab`, `sprite-studio`, `nonogram-picross` (candidates)                                                 | None                                                       | No portable RLE / delta / varint codec for large boards & replay frames                                                        |

### 2.2 Internal Duplication Inside `pkgs/id/packages/` (Actionable Cleanup)

Because Wave 2 packages were intentionally built zero-dependency, several tiny primitives were copy-pasted across them:

- **`escape_json` / `quote_json` (12 files):** `id-graph/{Graph,RunGraph}.roc`, `id-layout/Layout.roc`, `id-live/TickLoop.roc`, `id-replay-overlay/Overlay.roc`, `id-roguelike/{Progression,RunHistory}.roc`, `id-social/{Chat,Group,Identity}.roc`, `id-sprites/Sprites.roc`, `id-utility-kit/Workspace.roc`. **Fix:** add `JsonText.escape`, `JsonText.quote`, and minimal `JsonBuilder` to `id-json`, and either share via a tiny zero-dep vendor rule or allow core libs to import `id-json`.
- **`xorshift64` (5 files):** `id-live/Seed.roc`, `id-rng/Rng.roc`, `id-roguelike/Progression.roc`, `id-rpg-core/Combat.roc`, `id-sim-sdk/SimSnapshot.roc`. **Fix:** unify on `id-rng` (and add weighted choice, Fisher-Yates shuffle, and stream splitting) while verifying constant compatibility with Craps/Farkle/Yacht fixtures.
- **`mul_bps` / `checked_mul_bps` (4 files):** `id-economy/{Auction,Currency}.roc`, `id-roguelike/Progression.roc`, `id-rpg-core/Npc.roc`. **Fix:** move checked basis-point math + `clamp_u64`/`clamp_i64` into `id-foundation`.
- **ID-graph triple line encoding (2 files):** `id-roguelike/RunHistory.roc` and `id-utility-kit/Workspace.roc` implement percent-encoded `subject\tpredicate\tjson` independently of `id-graph`. **Fix:** standardize a pure `GraphLine` encoder in `id-graph`.

---

## 3. Assessment of the 6 Wave 2 Zero-Dependency Libraries

### 3.1 Strengths & Recommended API Extensions

| Package                             | What It Covers Well                                                                                                                                                                                                                                                      | High-Value API Extensions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id-rpg-core`** (3,173 LOC)       | Saturating `Health` pools + status effects + i-frames; weight/capacity `Inventory` with atomic equip rollback & durability; `Npc` schedules/dispositions/vendor; DAG-validated `Quest` journal (`fails_if_completed`); `Combat` (boss phases, 1v1 duels, team battles)   | **1.** Branching **dialogue tree** graph (node conditions, skill checks, state mutations, cycle check mirroring `Quest`).<br>**2.** **Procedural loot tables** (weighted pools, pity counters, rarity tiers, affix rolls, level scaling).<br>**3.** **Faction reputation matrix** (multi-faction spillover/rivalry deltas, guild-wide ranks, decay).<br>**4.** **Elemental/resistance & status-combo matrix** (e.g. Wet + Shock, Burn + Oil).<br>**5.** **Crafting/recipe graph** wired to `Inventory` atomic consume-and-produce.                                                                                                            |
| **`id-economy`** (2,239 LOC)        | `U64` minor-unit `Currency` with supply conservation & ledger replay; anti-bait-and-switch two-phase `Trade` escrow (`offer_changed` resets both locks/confirms + bumps `revision`); timed `Auction` with buyout, outbid refunds, fee bps, deterministic search          | **1.** **Trade-escrow signing/receipt hash** (canonical digest of `{revision, offers, participants}` via FNV-1a/SHA-256 commitment so hosts verify unchanged execution).<br>**2.** **Dutch/sealed-bid/reserve auctions** + continuous **order-book** (bid/ask price-time priority) for market sims.<br>**3.** **Multi-currency FX bridge** reusing `id-currency-quote` rational rates.<br>**4.** **Recurring tax, escrow timeout, & anti-wash-trade checks** (fee sink accounting + velocity caps).<br>**5.** **Semantic UI projector** (`AuctionView` / `TradeReceipt` tables).                                                              |
| **`id-social`** (2,016 LOC)         | Handle normalization & point-buy `Identity`; multi-channel `Chat` (`Global`/`Room`/`Guild`/`Party`/`Trade`/`Dm`) with threads, sliding-window rate limits, mute/block, unread cursors; `Group` (parties/lobbies/guilds, role hierarchy, ready checks, privacy)           | **1.** **Matchmaking Elo / Glicko-2** ratings + balanced team/party drafting + queue windows.<br>**2.** **Friends/blocking graph & presence status** (`Online`/`Away`/`InMatch`/`Dnd`) shared across rooms.<br>**3.** **Moderation toolkit** (report queue, escalating temp-ban/slow-mode rules, profanity/link-filter hook).<br>**4.** **Notifications / mentions inbox** (`@handle`, invite expiry, guild announcements).<br>**5.** **Canonical invite-code / join-token formatter** (bound-checked expiration).                                                                                                                            |
| **`id-roguelike`** (1,186 LOC)      | Persistent `RunHistory` ledger with nemesis/streak/win-rate stats, floor ghosts, graph-line export; `Progression` with meta-currency unlocks, ascension/heat `0..=20` curves, xorshift64 4–7 room floor generator                                                        | **1.** **Relic / synergy modifier stack** (ordered hook pipeline: `OnHit`, `OnKill`, `OnRoomEnter`, `OnLowHp`).<br>**2.** **Branching Slay-the-Spire-style node map DAG** (combat/elite/shop/rest/event/boss lanes with reachability guarantees).<br>**3.** **Seeded daily/weekly challenge headers** + leaderboard comparison buckets.<br>**4.** **Biomes / enemy-encounter budgeter** (CR/threat-point spending per floor).<br>**5.** **Persistent death-heatmap aggregation** (tile-level danger density across runs).                                                                                                                     |
| **`id-replay-overlay`** (1,020 LOC) | Multi-attempt timeline (`Overlay`), stable sorting & cap eviction, filtering (`All`/`LastN`/`WinnersOnly`/`FailuresOnly`/`ByPlayer`), overflow-safe linear interpolation, failure markers, fixed-point `speed_x100` (`25..1600`) controller, `id.replay-overlay/v1` JSON | **1.** **Binary & delta frame compression** (varint/zigzag `(Δtick, Δx, Δy)` + RLE idle spans + keyframe index every N ticks — cuts JSON payload 5–20× for 64 ghosts × 3,600 ticks).<br>**2.** **Event/segment markers** (checkpoints, splits, hits, pickups, boss phase transitions) — not just terminal deaths.<br>**3.** **Spatial camera bounding & heat-trail binning** for minimap/overview rendering.<br>**4.** **Input-stream replay mode** (seed + compact button-edge log referencing `id-live.Controls`) with periodic desync checksums.<br>**5.** **Ghost diff / split comparison** (`Δtick` ahead/behind PB at each checkpoint). |
| **`id-utility-kit`** (877 LOC)      | Named presets, bounded history ring buffer with monotonic `seq`, isolated comparison slots A & B, bounded undo/redo, RFC 4180 CSV + Markdown + `id.utility-workspace/v1` JSON + percent-encoded ID-graph triple exporters                                                | **1.** **Parameterized preset templates & tags/categories** (search/filter presets when libraries exceed 20 items).<br>**2.** **Structured field-level A/B diff table** (delta & % change per named metric between slots A and B).<br>**3.** **Batch table/CSV import** (currently export-only!) with row validation errors.<br>**4.** **Schema migration hook** (`version` + pure upgrader fn) so browser saves survive utility upgrades.<br>**5.** **Chart/sparkline series descriptor export** (pure `{labels, series}` JSON for host SVG/canvas plotters).                                                                                |

### 3.2 Priority Existing Apps to Migrate Next

| Target Library          | Existing Apps to Migrate                                                                                                                                             | Why                                                                                                                                   |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| **`id-rpg-core`**       | `loomdeep` (1,883 LOC), `emberhold` (416), `cistern-keep` (347), `tidal-abbey` (310), `burrow` (437), `burrow-bell` (292)                                            | Consolidate ad-hoc HP/inventory/encounter logic into tested invariants, durability, quests & boss phases                              |
| **`id-economy`**        | `harbor-auction` (401), `twin-banco` (314), `lending` (579), `window-tax` (569), `coral-casino` (407)                                                                | Eliminate hand-rolled integer/fee bugs; gain conservation checks, escrow trades & deterministic auction search                        |
| **`id-social`**         | `irc` (639), `lounge` (238), `phpbb` (689), `twitter` (550), `instagram` (513), `contacts` (911)                                                                     | Share handle validation, channel/DM threading, rate limits, mute/block, roles & ready checks                                          |
| **`id-roguelike`**      | `emberhold`, `cistern-keep`, `tidal-abbey`, `burrow`, `moon-wheel`, `ice-crown`, `crown-crossing`                                                                    | Add persistent attempt ledger, top nemesis, death ghosts, heat 0–20, and ID-graph lines (joining `rune-caverns`)                      |
| **`id-replay-overlay`** | `pinball-table`, `marble-roll`, `slipstream-sleds`, `lantern-karts`, `citadel-race`, `honey-run`, `gravity-slalom`, `ribbon-rush`                                    | High-value ghost race/PB overlay candidates with clear time-trial & crash semantics (joining `cave-copter`, `comet-rally`, `sokoban`) |
| **`id-utility-kit`**    | All 29 shallow utilities in Section 6 + `calc-units-fx`, `loan-debt-amortizer`, `mortgage-refinance`, `color-contrast-palette`, `pool-chemistry`, `ohms-led-divider` | Instant presets, history ring buffer, A/B compare, undo/redo, CSV/MD/JSON/graph export                                                |

---

## 4. Missing Reusable Pure-Roc UI/UX & Engine Libraries

Proposed packages follow the repository's pure-core doctrine: **zero host I/O**, emit structured state + `id-app-kit` / `Ui.roc` semantic descriptors (or compact JSON consumed by `pkgs/id-explorer/player/`).

### 4.1 Pure-Roc UI/UX Widget Projectors (new `id-ui-widgets` or domain sub-modules)

| Proposed Widget / Module                             | Inputs & Pure State                                                                                        | Semantic Output                                                                                                                                    | Primary Consumers                                                                                   |
| ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| **Chat / DM Composer Widget**                        | `id-social.Chat` state, draft text, reply target, rate-limit countdown, mention autocomplete list          | Message list with grouped timestamps, unread divider, thread pill, disabled-while-cooldown composer                                                | `guildhall-frontier`, `irc`, `lounge`, `phpbb`, multiplayer lobbies                                 |
| **User Profile / Char-Creation Card**                | `id-social.Identity` archetype, remaining point-buy budget, cosmetic slots, unlocked titles/badges         | Validation alerts, stat delta bars, preview summary, lock-in confirmation action                                                                   | `guildhall-frontier`, `abyss-ledger`, `contacts`, profile sheets                                    |
| **Health / Lives / Stamina / Oxygen Bar Widget**     | `id-rpg-core.Health` (or simple `{cur, max, shield, temp, breath}`) + active status pills + tick durations | Accessible segmented meter descriptor (`label`, `pct_bps`, `danger_band`, `flash_delta`, status chips)                                             | All action/RPG/roguelike/survival games (`echo-spire`, `abyss-ledger`, `cave-copter`, `rain-diver`) |
| **Inventory / Equip Paper-Doll & Safe-Trade Screen** | `id-rpg-core.Inventory` + `id-economy.Trade` session + `revision` hash                                     | Grid bag slots, equip slot map, weight/durability warnings, side-by-side offer diff with red "CHANGED — re-confirm" banner on `revision` bump      | `guildhall-frontier`, `deck-delver`, `abyss-ledger`, `loomdeep`                                     |
| **Auction-House Ticker & Bid Table**                 | `id-economy.Auction` query/results + `Currency.Bank` balance + current time tick                           | Sortable columns, buyout vs bid spread, expiry countdown badge, outbid-refund status indicator, recent sale sparkline                              | `guildhall-frontier`, `harbor-auction`, `twin-banco`, `deck-delver`                                 |
| **NPC Dialogue / Quest-Log Widget**                  | `id-rpg-core.Npc` + `Quest` DAG + active flags/reputation                                                  | Speaker portrait key (`id-sprites`), gated choice pills (enabled/locked reason), tracked objective progress bars, mutually-exclusive fail warnings | `guildhall-frontier`, `abyss-ledger`, `loomdeep`, story games                                       |
| **Boss-Bar / Turn-Order / Team-Battle Panel**        | `id-rpg-core.Combat` boss phase, telegraphed intent, speed-ordered turn queue, squad HP/statuses           | Multi-phase notch bar, enrage timer chip, incoming AoE/target telegraph icons, initiative strip                                                    | `guildhall-frontier`, `abyss-ledger`, `horde-vanguard`, `deck-delver`, `core-arena`                 |

### 4.2 Pure-Roc Spatial, Procedural, Compression & Audio Engines

| Proposed Package                        | Core Capabilities                                                                                                                                                                                                                                                                                   | Replaces / Complements                                                                                            |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **`id-spatial`** (or extend `id-scene`) | Camera shake/deadzone/zoom/parallax, multi-layer tilemaps, **fog-of-war / recursive shadowcasting FOV**, line-of-sight rays (Bresenham), explored-vs-visible bitmask, minimap downsampler                                                                                                           | Extends `id-scene` (`Camera` is 37 lines today; zero FOV/LOS exists across 289 apps)                              |
| **`id-pathfinding`**                    | Terrain-weighted **A\*** (binary heap), **Dijkstra** single-source cost map, **BFS** multi-source **flow fields** (for swarms/TD), jump-point search option, 4-dir / 8-dir / hex / portal edges, node-budget cap                                                                                    | Extends `id-scene.Grid.obstacle_route` (currently unweighted 4-dir BFS with linear obstacle list)                 |
| **`id-procgen`**                        | Unified PRNG hub (xorshift64, PCG32, SplitMix64, Park-Miller) + **2D/3D value/Simplex/Worley noise**, fBm octaves, **Wave Function Collapse (WFC)** with adjacency rules & deterministic backtracking, Poisson-disc sampling, BSP/cellular dungeon gen, autotile 4-bit/8-bit bitmasking             | Consolidates 5 duplicate package PRNGs & 56 hand-rolled app PRNGs                                                 |
| **`id-codec`** (RLE / Delta / Varint)   | Pure byte/cell **RLE codec**, **zigzag varint**, **delta frame encoder/decoder**, bit-packed boolean/tile grids, canonical snapshot envelope with FNV-1a/CRC32 integrity check                                                                                                                      | Feeds `id-replay-overlay` compression, `falling-sand-lab`, `nonogram-picross`, `sprite-studio`, cloud save limits |
| **`id-audio-mml`**                      | Pure **MML (Music Macro Language)** parser & chiptune **event emitter** (`NoteOn`/`NoteOff`/`Sweep`/`Noise`/`Arpeggio` keyed by tick), loop markers, SFX presets (`coin`, `hurt`, `jump`, `click`, `boss_horn`), deterministic JSON timeline consumed by `pkgs/id-explorer/player/audio-bridge.mjs` | Bridges pure Roc cores to `audio-bridge.mjs` without host audio imports                                           |

---

## 5. Standalone Utilities That Should Also Exist as Pure-Function Libraries (Injected into Games)

A signature opportunity of this monorepo is **diegetic utility reuse** — turning real-world utility apps into importable pure Roc packages so games contain authentic, inspectable calculators, puzzles, and tools instead of fake flavor math (inspired by _Else Heart.Break()_ / _Hacknet_ / _Shenzhen I/O_).

| Utility Domain                          | Existing App(s) in `pkgs/id/apps/`                                                                                                                                       | Proposed Library                                                                        | In-Game Injection Use Cases                                                                                                                                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Probability / Dice / Loot Odds**      | `craps`, `farkle`, `yacht`, `vault-dice`, `poker-dice`, `liars-dice`, `summit-dice`                                                                                      | `id-odds`                                                                               | Exact discrete PMF/CDF, `NdM+K` roll odds, drop-chance ("N runs to 90%"), critical-hit EV tooltips, bluff probabilities                                                                                   |
| **Unit Conversion**                     | `calc-units-fx` (1,089 LOC), `shoe-size-convert`, `tyre-size-compare`, `awg-wire-drop`                                                                                   | Expand `id-unit-converter`                                                              | Distance/mass/fuel/thermal/pressure/wire-gauge conversions in space/salvage/factory/engineering sims (`sand-factory`, `sky-courier`, `drift-salvage`)                                                     |
| **Recipe / Crafting Ratio Scaler**      | `recipe-scaler`, `coffee-brew-ratio`, `sourdough-hydration`, `compost-ratio`                                                                                             | `id-ratio-recipe`                                                                       | Batch crafting scalers, limiting-reagent solver, bakery/alchemy/smelting ratios, fermentation/compost balance (`cloud-cobbler`, `glass-orchard`, `sand-factory`)                                          |
| **Color Palette & Contrast Checker**    | `color-contrast-palette` (563 LOC)                                                                                                                                       | `id-color`                                                                              | sRGB/HSL/OKLCH conversion, WCAG AA/AAA contrast ratio, colorblind-safe palette generation, dynamic theme validation (`sprite-studio`, accessibility mode across all games)                                |
| **Regex / Glob / Text Diff**            | `regex-glob-test` (1,084 LOC), `markdown-table-pivot` (828), `text-counter` (196)                                                                                        | `id-text-tools`                                                                         | Myers line/word diff (save/replay/note diffs), safe bounded glob/regex matcher (chat filters, quest command puzzles, log inspection)                                                                      |
| **Cron / Schedule Planner**             | `cron-explain` (801 LOC), `date-business-days` (489), `epoch-time-convert` (501)                                                                                         | Extract `id-schedule` (thin facade over `id-calendar-recurrence`)                       | In-game shop restocks, crop growth/season timers, raid reset calendars, idle-game offline tick simulation                                                                                                 |
| **Circuit / Ohm / Logic Calculator**    | `ohms-led-divider` (761 LOC), `resistor-code` (421), `capacitor-code` (277), `pwm-frequency` (474), `serial-baud-timing` (318)                                           | `id-circuits`                                                                           | Real Ohm's law/voltage-divider/RC/PWM/boolean-gate solver powering hardware hacking puzzles, power grids, and robot wiring (`delta-works`, `volt-vault`, `crank-castle`)                                  |
| **Graph Visualizer / Layout**           | `graph-explorer` (1,834 LOC), `mind-map` (583)                                                                                                                           | `id-graph-layout`                                                                       | Pure Sugiyama/layered DAG + force-directed layout coordinates, cycle detection, topological sort — renders quest DAGs, skill trees, crafting trees, and ID-graph neighborhoods                            |
| **Pixel / Sprite / SVG Editor Core**    | `sprite-studio` (629 LOC), `sketch` (655), `whiteboard` (905)                                                                                                            | Extract `id-canvas-core`                                                                | Flood fill, Bresenham line/circle, layer stack, palette indexing, SVG/PNG path export, generic undo/redo — embeddable emblem/banner/map editor inside guild/town apps                                     |
| **Markdown / Note Outliner**            | `notebook` (1,965 LOC), `obsidian` (712), `notion` (650), `checklist` (1,471), `sticky-didit` (588)                                                                      | `id-markdown`                                                                           | AST parser, wikilink/backlink extractor, task-checkbox toggle, outline tree, table pivot — powers in-game codex, lore journals, patch notes, guild wikis                                                  |
| **Budget / Mortgage / Ledger Engine**   | `bill-split` (738 LOC), `loan-debt-amortizer` (691), `mortgage-refinance` (351), `compound-growth` (341), `lending` (579)                                                | `id-finance`                                                                            | Amortization schedules, compound APY/APR, bill splitting with fair penny rounding, double-entry ledger balance checks — powers loans/guilds/taxes (`twin-banco`, `lending`, `window-tax`, `abyss-ledger`) |
| **Checksum / Encoding / JWT Inspector** | `hash-checksum` (344 LOC), `base-encoding-inspect` (404), `jwt-inspect` (550), `url-codec` (295), `uuid-ulid-inspect` (597), `chmod-bitmask` (308), `semver-range` (284) | Compose existing `id-hash` + `id-encoding` + `id-json` + `id-semver` + new `id-jwt-url` | Save-file tamper checks, shareable base32/base58 seed/deck codes, terminal/cyber hacking puzzles, permission-bitmask doors                                                                                |

---

## 6. Remaining Shallow (`<260 LOC`) Apps & Proposed Upgrade Waves

Cross-checking all **49 apps `<260 LOC`** in `doc/roc-arcade-program/CENSUS.json` against live disk LOC (2026-12-19):

### 6.1 Already Completed or Excluded (14 of 49)

| Status                                          | Count | Apps (Census LOC → Live LOC)                                                                                                                                        |
| ----------------------------------------------- | ----: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Local services (non-Roc)                        |     2 | `atlas-notes` (0), `meeting-planner` (0)                                                                                                                            |
| Wave 3A games (done)                            |     6 | `pig-picnic` (201→1,072), `summit-dice` (210→959), `paper-comet` (228→941), `glimmer-otter` (246→1,148), `faultline` (247→979), `bulls-and-cows` (248→1,147)        |
| Wave 3B utilities using `id-utility-kit` (done) |     6 | `bill-split` (171→738), `laundry-symbols` (173→525), `sale-price` (183→523), `sourdough-hydration` (199→604), `shift-hours` (204→528), `race-pace-splits` (257→636) |

### 6.2 Remaining 35 Shallow Roc Apps — Proposed Upgrade Waves

Every utility upgrade adopts **`id-utility-kit`** (`Workspace`: presets, history ring buffer, A/B comparison slots, undo/redo, CSV/MD/JSON/graph export) and reaches **≥500 LOC** with `expect` property tests and real domain depth (multi-mode inputs, warnings, sensitivity tables, standards references).

#### Wave 3C — Personal Finance, Shopping & Time (8 apps)

| App                   | Census LOC | Live LOC | Upgrade Target & Library Synergy                                                                                 |
| --------------------- | ---------: | -------: | ---------------------------------------------------------------------------------------------------------------- |
| `savings-goal`        |        175 |      175 | Contribution schedules, inflation/APR bands, milestone dates (`id-utility-kit`, `id-finance`)                    |
| `unit-price`          |        181 |      181 | Multi-pack normalization, bulk-tier crossover, unit-conversion matrix (`id-utility-kit`, `id-unit-converter`)    |
| `rent-affordability`  |        192 |      192 | 30%/50-30-20 rules, tax/utility bundles, roommate split (`id-utility-kit`, `id-finance`)                         |
| `trip-cost`           |        203 |      203 | Multi-leg fuel/EV/toll/lodging split, per-person ledger (`id-utility-kit`, `id-finance`)                         |
| `drive-time`          |        215 |      215 | Multi-stop legs, rest breaks, speed/traffic range, ETA window (`id-utility-kit`, `id-foundation.Duration`)       |
| `reading-pace`        |        210 |      210 | Book/series queue, daily/weekly streak projection, finish-date range (`id-utility-kit`)                          |
| `focus-blocks`        |        212 |      212 | Pomodoro/ultradian presets, break ratio tuning, daily capacity plan (`id-utility-kit`, `id-foundation.Duration`) |
| `ev-charging-planner` |        220 |      220 | Tapered charging curve (10–80–100%), TOU electricity tiers, cost/mile (`id-utility-kit`)                         |

#### Wave 3D — Home, Garden, Workshop & DIY Geometry (11 apps)

| App                  | Census LOC | Live LOC | Upgrade Target & Library Synergy                                                                 |
| -------------------- | ---------: | -------: | ------------------------------------------------------------------------------------------------ |
| `solar-tilt-planner` |        183 |      183 | Latitude/season sweep, monthly tilt table, shade/derate loss (`id-utility-kit`)                  |
| `frame-mitre-calc`   |        185 |      185 | Polygon angles, bevel/compound cuts, kerf & rabbet waste (`id-utility-kit`)                      |
| `paint-plan`         |        188 |      188 | Multi-room openings, coats/primer, finish coverage & can-size optimizer (`id-utility-kit`)       |
| `stair-stringer`     |        196 |      196 | IRC code checks (riser/tread/headroom), total run/rise solver, cut list (`id-utility-kit`)       |
| `floor-pack`         |        199 |      199 | Diagonal/herringbone waste %, staggered seam check, box optimizer (`id-utility-kit`)             |
| `tile-grout-calc`    |        205 |      205 | Tile pattern waste, notched-trowel mortar & grout volume, spacer count (`id-utility-kit`)        |
| `fence-post-calc`    |        249 |      249 | Sloped runs, gate bays, corner bracing, concrete bag count (`id-utility-kit`)                    |
| `pool-chemistry`     |        182 |      182 | LSI saturation index, chlorine/pH/TA/CYA dosing order & safety caps (`id-utility-kit`)           |
| `compost-ratio`      |        213 |      213 | Multi-input C:N blend solver, moisture target, pile volume (`id-utility-kit`, `id-ratio-recipe`) |
| `rain-harvest-calc`  |        217 |      217 | Roof catchment, first-flush diversion, monthly rainfall tank sizing (`id-utility-kit`)           |
| `power-cost`         |        196 |      196 | Multi-appliance load inventory, tiered kWh/TOU tariff, annual CO₂ (`id-utility-kit`)             |

#### Wave 3E — Kitchen, Reference, Tech & Everyday Tools (12 apps)

| App                 | Census LOC | Live LOC | Upgrade Target & Library Synergy                                                                                       |
| ------------------- | ---------: | -------: | ---------------------------------------------------------------------------------------------------------------------- |
| `coffee-brew-ratio` |        177 |      177 | Pour-over/espresso/French-press bloom & pour schedules, bypass water (`id-utility-kit`, `id-ratio-recipe`)             |
| `recipe-scaler`     |        233 |      233 | Multi-ingredient list, pan-area scaling, limiting-reagent mode (`id-utility-kit`, `id-ratio-recipe`)                   |
| `pet-feeding-calc`  |        227 |      227 | RER/MER life-stage formulas, mixed wet/dry split, transition schedule (`id-utility-kit`)                               |
| `tyre-size-compare` |        187 |      187 | Speedometer error, clearance deltas, sidewall/rev-per-mile table (`id-utility-kit`, `id-unit-converter`)               |
| `shoe-size-convert` |        240 |      240 | US/UK/EU/CM/JP/Mondopoint, width letters, half-size fit tolerance (`id-utility-kit`, `id-unit-converter`)              |
| `screen-dpi-aspect` |        228 |      228 | PPI, viewing distance acuity, integer scale factors, bezel area (`id-utility-kit`)                                     |
| `print-fit`         |        214 |      214 | Bleed/safe margins, imposition grids, DPI warnings, paper-stock ratios (`id-utility-kit`)                              |
| `text-counter`      |        196 |      196 | Unicode grapheme/word/sentence/read-time stats, keyword density, SMS/tweet limits (`id-utility-kit`, `id-text-tools`)  |
| `case-slug-convert` |        255 |      255 | Batch multi-line transforms, transliteration, collision check, reserved-word flags (`id-utility-kit`, `id-text-tools`) |
| `ups-runtime`       |        256 |      256 | Peukert discharge curve, PF/efficiency derate, runtime vs load sweep (`id-utility-kit`, `id-circuits`)                 |
| `launchpad`         |        197 |      197 | Upgrade into full command palette/workspace bookmark & quick-launch hub (`id-utility-kit`, `id-graph`)                 |
| `lounge`            |        238 |      238 | Migrate to **`id-social`** (`Identity`, `Chat`, `Group`) for rooms, DMs, rate limits, mute/block, and ready checks     |

#### Wave 3F — Remaining 4 Shallow Games (`250–259 LOC`) (4 apps)

| App             | Census LOC | Live LOC | Upgrade Target & Library Synergy                                                                         |
| --------------- | ---------: | -------: | -------------------------------------------------------------------------------------------------------- |
| `crank-castle`  |        253 |      253 | Multi-floor mechanical puzzles, par/star goals, move undo, `id-replay-overlay` ghosts                    |
| `lantern-boxes` |        253 |      253 | Level pack progression, beam/mirror combos, hint solver, `id-graph` mastery records                      |
| `shutter-nine`  |        254 |      254 | Daily seeded puzzles, optimal-move par, undo/redo, streak stats                                          |
| `fleet-five`    |        258 |      258 | Difficulty-tiered AI (`id-rng`), salvo/special-ability modes, rematch stats, `id-hidden-view` projection |

---

## 7. Prioritized Action Sequence

1. **Deduplicate core primitives first (low risk, high leverage):** add `escape`/`quote`/builder to `id-json`, `mul_bps`/`clamp`/`CivilDate` to `id-foundation`, `GraphLine` to `id-graph`, and mark all 18 zero-import `unclassified` packages as `zero-dependency` in `roc_package_import_policy.py`.
2. **Ship 3 highest-ROI new engine/codec libraries:** `id-procgen` (unifies 56 app + 5 package PRNGs + adds noise/WFC), `id-pathfinding` (A\*/Dijkstra/flow fields beyond `id-scene.Grid`'s unweighted BFS), and `id-codec` (RLE/varint/delta compression for `id-replay-overlay` and large board snapshots).
3. **Ship pure-Roc semantic UI projectors (`id-ui-widgets`):** start with vitality/resource bars, chat/DM composer, character-creation card, safe-trade confirmation screen (highlighting `revision` bumps), auction bid table, NPC dialogue/quest log, and boss/turn-order panel — wired to `guildhall-frontier`, `abyss-ledger`, `irc`, and `lounge`.
4. **Ship `id-audio-mml` & `id-spatial` FOV/shadowcasting** to elevate tactile game feel across arcade and roguelike featured games.
5. **Execute utility upgrade waves 3C–3F** (35 remaining `<260 LOC` apps), extracting `id-odds`, `id-ratio-recipe`, `id-color`, `id-circuits`, `id-finance`, and `id-markdown` as pure reusable packages injected back into featured games.
6. **Close package hygiene gaps:** add `README.md` to the 10 undocumented packages and add `tests/package.roc` to `id-portions`.

# Cross-System Generalization Review & Complete Ledger (2026-12-31)

- **Generator**: `python3 -I pkgs/id/scripts/generate_generalization_ledger.py --write`
- **Verify**: `python3 -I pkgs/id/scripts/generate_generalization_ledger.py --check`
- **Methodology**: 100% mechanical inspection of repository files (deterministic output; zero hardcoded counts or statuses).

## 1. Generalization Summary & Priority Follow-ups

### Exact Inventory Totals

| Domain | On-Disk Count | Key Findings |
|---|---:|---|
| **App directories (`pkgs/id/apps/*`)** | **387** | 385 `roc-world` + 2 `local-service`; 58 `primary_genre = "arcade"` |
| **VM console adapters (`pkgs/id-explorer/platforms/adapters/*.mjs`)** | **22** | save-envelope: 22/22, vendored `vm-watch`: 10/22, replay hooks: 3/22, canonical `board_id`: 0/22 |
| **Fantasy-console TOML specs (`pkgs/id/platforms/fantasy-console/*.toml`)** | **24** | 23 `cartridge-machine` + 1 `profile` (`minimal-profile.toml`); Note: 24 TOML files exist on disk (not 25); `gbc.toml` shares `gb.mjs` adapter |
| **CHIP-8 cartridges (`pkgs/id/apps/chip8/cartridges/manifest.json`)** | **76** | vendored `vm-watch`: 5/76 (+0 fixture), `quirks`: 69/76, `keyMap`: 25/76, `deepLink`: 76/76 |
| **`core-arena` (`pkgs/id/apps/core-arena`)** | **1** | present=YES, subdirs=game, program, stdio, web, VM=True, replay=True |

### 8-Axis App Signal Summary (`pkgs/id/apps/*`)

| # | Generalization Axis | Mechanical Signal | Count / Total | Coverage |
|---:|---|---|---:|---:|
| 1 | App type & primary genre | `arcade` primary genre (`roc-world` / `local-service`) | 58 / 387 | 15.0% |
| 2 | Endless vs hard win-cap | `endless`=6, `wave`=266, `phase: "won"`=174, `max_wave`/`max_level`=8 | 272 / 387 | 70.3% |
| 3 | Difficulty / aspect-scale cohort | `difficulty`=113, `aspect_ratio`/`board_variant`=0 | 113 / 387 | 29.2% |
| 4 | Optional `wants` / `OptionalCap` | active `wants`=68, stub `wants`=317, `OptionalCap`=0 | 0 / 387 | 0.0% |
| 5 | Semantic table caps | `sortable`/`resizable`/`filterable`/`searchable`/`default-sort`/`data-table-caps` | 0 / 387 | 0.0% |
| 6 | Raw JS purity signal | pure=382, `<script` sanitizer/test literal=5, `<raw kind="js">`=0 | 387 / 387 | 100.0% |
| 7 | Media tiers | `cabinet-icons/*.svg`=387, `screenshots/*.png`=0, `demoGif`/`demoMp4`/`demoFrames`=0 | 387 / 387 SVG | 0.0% PNG/demo |
| 8 | Multi-platform parity | full 6/6 (`stdio`/`ssh`/`gemini`/`gopher`/`world`/`web-wasm`) | 324 / 387 | 83.7% |

### Priority Follow-ups (Ranked by Blast Radius)

| Priority | Shared Abstraction | Blast Radius | Concrete Gap |
|---:|---|---:|---|
| P0 | **Automated Screenshot + Demo Frame Capture Pipeline** | **387 apps** | All 387 apps have SVG cabinet icons, but 387 lack `screenshots/*.png` and 387 lack `demoGif`/`demoMp4`/`demoFrames`. |
| P1 | **`OptionalCap` Guard Adoption (`id-app-primitives/OptionalCap.roc`)** | **387 apps** | `OptionalCap` helper exists in `pkgs/id/packages/id-app-primitives/OptionalCap.roc`, with 0 apps adopting it directly so far (68 already declare active `wants`). |
| P2 | **Semantic Table Capability Declaration (`data-table-caps`)** | **387 apps** | 0 Roc apps currently emit declarative table caps (`sortable`/`resizable`/`filterable`/`searchable`/`default-sort`). Adopting in calculator/productivity/board tables unlocks progressive upgrade/downgrade automatically. |
| P3 | **Canonical `board_id` (`system:<id>:cart:<slug>`) Across VMs** | **22 adapters / 76 CHIP-8 carts** | Generic `boardId` exists in `save-envelope.mjs` and `vm-watch.mjs`, but 0/22 adapters emit canonical `system:<id>:cart:<slug>`. |
| P4 | **Difficulty & Aspect-Scale Cohort Leaderboards** | **274 apps** | 113 apps reference `difficulty` and 0 reference `aspect_ratio`/`board_variant`; standardize shared cohort key helper for games. |
| P5 | **Vendored `vm-watch` Descriptors & CHIP-8 `keyMap`** | **71 CHIP-8 carts / 12 adapters** | 5/76 CHIP-8 cartridges have vendored `ram-watch` descriptors (+0 fixture); 51 lack `keyMap` metadata. |
| P6 | **Multi-Platform `app.toml` Parity (`ssh`/`gemini`/`gopher`/`html`/`telnet`)** | **63 apps** | 63 apps are missing one or more of the 6 target platforms in `app.toml`. |
| P7 | **Arcade Endless Escalation vs Hard Win-Cap** | **35 arcade apps** | Audit arcade games with hard win-cap (`phase: "won"` / `max_wave` / `max_level`) and no `endless_mode` signal to keep arcade loops escalating. |
| P8 | **Raw JS Purity Baseline** | **0 raw `<raw kind="js">` apps** | 0 apps embed `<raw kind="js">`. The 5 `<script` hits are XSS sanitizer test/doc literals (not executable raw JS). |

## 2. Complete App Ledger (`pkgs/id/apps/*` — 387 Apps)

| App ID | Type | Genre | Mode | Cohort | Wants / Guard | Table Caps | JS Purity | Media | Platforms |
|---|---|---|---|---|---|---|---|---|---|
| `abyss-ledger` | `roc-world` | `roguelike` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `akari-lightup` | `roc-world` | `puzzle` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `anagram-arena` | `roc-world` | `word` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ant-colony-sim` | `roc-world` | `simulation` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `aquarium-stocking` | `roc-world` | `calculator` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `arc-sling` | `roc-world` | `arcade` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `archivists-conspiracy` | `roc-world` | `deduction` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `artillery-wind` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `asteroids` | `roc-world` | `arcade` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `atc-sequencing` | `roc-world` | `simulation` | `endless` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `atlas-notes` | `local-service` | `productivity` | `none` | `none` | `none` | `none` | `pure` | `svg` | `0/6` |
| `aurora-reach` | `roc-world` | `arcade` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `awg-wire-drop` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `axiom-blocks` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `backgammon` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `basalt-borough` | `roc-world` | `roguelike` | `endless` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `base-encoding-inspect` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bastion-turn` | `roc-world` | `tactics` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `battery-pack-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `battleship` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bellhop-peak` | `roc-world` | `roguelike` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `berzerk-rooms` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `bill-split` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `binairo` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bloodline-ascent` | `roc-world` | `roguelike` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `body-metrics-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `boids-flock` | `roc-world` | `simulation` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bomber-arena` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `bookmarks` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `brass-darts` | `roc-world` | `dice` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `brass-lantern-if` | `roc-world` | `interactive-fiction` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bricks` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `bridge` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bridge-builder` | `roc-world` | `simulation` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `btu-sizing` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `bubble-keep` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `bulls-and-cows` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `burrow` | `roc-world` | `roguelike` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `burrow-bell` | `roc-world` | `roguelike` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `cage-sudoku` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cairn` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cal-personal` | `roc-world` | `productivity` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cal-shared` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `calc-basic` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `calc-graph` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `calc-prog` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `calc-sci-rpn` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `calc-units-fx` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `canasta` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `canopy-courier` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `capacitor-code` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cart-runner` | `roc-world` | `arcade` | `none` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `case-slug-convert` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cave-copter` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `cells` | `roc-world` | `simulation` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `centipede-trail` | `roc-world` | `arcade` | `won+cap` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `chain-blobs` | `roc-world` | `arcade` | `endless` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `checkers` | `roc-world` | `board` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `checklist` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `chess` | `roc-world` | `board` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `chip8` | `roc-world` | `simulation` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `chmod-bitmask` | `roc-world` | `productivity` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `chomper-maze` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `chord-scale-finder` | `roc-world` | `music` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cistern-keep` | `roc-world` | `strategy` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `citadel-race` | `roc-world` | `board` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cloud-cobbler` | `roc-world` | `platformer` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `codenames` | `roc-world` | `word` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `coffee-brew-ratio` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `colony` | `roc-world` | `simulation` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `color-contrast-palette` | `roc-world` | `dev-tool` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `comet-rally` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `compass-flip` | `roc-world` | `puzzle` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `compost-ratio` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `compound-growth` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `concrete-gravel-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `connect-four` | `roc-world` | `board` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `contacts` | `roc-world` | `social` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `copper-current` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `coral-casino` | `roc-world` | `dice` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `core-arena` | `roc-world` | `programming` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `core-graph` | `roc-world` | `productivity` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `crank-castle` | `roc-world` | `platformer` | `won+cap` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `craps` | `roc-world` | `dice` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `crest-tricks` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cribbage` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cron-explain` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `crown-crossing` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cryptogram` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `cube-drills` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `daily-lexicon` | `roc-world` | `word` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `data-schema-format` | `roc-world` | `dev-tool` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `date-business-days` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `deck-delver` | `roc-world` | `deckbuilder` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `decks` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `default-view` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `defender-scroll` | `roc-world` | `arcade` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `delta-works` | `roc-world` | `puzzle` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `dice-notation-lab` | `roc-world` | `dice` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `diff-patch-view` | `roc-world` | `dev-tool` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `diplomacy-at-dawn` | `roc-world` | `strategy` | `won+cap` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `dipole-antenna` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `dockyard-dash` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `docs-viewer` | `roc-world` | `productivity` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `domino-docks` | `roc-world` | `board` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `domino-topple` | `roc-world` | `board` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `dragon-inn-door` | `roc-world` | `bbs-door` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `drift-salvage` | `roc-world` | `roguelike` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `drive-time` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `echo-bats` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `echo-spire` | `roc-world` | `precision-platformer` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `eight-queens` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `eights` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `elevator-dispatch` | `roc-world` | `simulation` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ember-engine-idle` | `roc-world` | `incremental` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ember-quest` | `roc-world` | `adventure` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `emberhold` | `roc-world` | `roguelike` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `env-config-audit` | `roc-world` | `dev-tool` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `epidemic-grid` | `roc-world` | `simulation` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `epoch-time-convert` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `euchre-table` | `roc-world` | `card` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ev-charging-planner` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `falling-sand-lab` | `roc-world` | `simulation` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `farkle` | `roc-world` | `dice` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `faultline` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `fence-post-calc` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `fifteen-puzzle` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `file-drop-share` | `roc-world` | `social` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `file-explorer` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `fillomino` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `fish-tank-sim` | `roc-world` | `simulation` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `fleet-five` | `roc-world` | `dice` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `floor-pack` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `focus-blocks` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `forums` | `roc-world` | `social` | `won` | `none` | `wants:active` | `none` | `script-literal` | `svg` | `6/6 (+html,telnet)` |
| `frame-mitre-calc` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `freecell` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `futoshiki` | `roc-world` | `puzzle` | `cap` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `galley-rush` | `roc-world` | `arcade` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gauntlet-crawl` | `roc-world` | `roguelike` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `gear-pulley-ratio` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gemini-viewer` | `roc-world` | `productivity` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ghost-armada` | `roc-world` | `tactics` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gilded-draw` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gin-rummy` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `girder-climb` | `roc-world` | `arcade` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `glass-orchard` | `roc-world` | `board` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `glimmer-otter` | `roc-world` | `adventure` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `go` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gopher-viewer` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `grade-gpa-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `graph-explorer` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gravity-flip` | `roc-world` | `platformer` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `gravity-slalom` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `guildhall-frontier` | `roc-world` | `mmorpg` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `hanabi` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `harbor-auction` | `roc-world` | `card` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `harbor-hex` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hash-checksum` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hashi-bridges` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hearts` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `heirloom-bazaar` | `roc-world` | `economy` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hex-minesweeper` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hex-pulse` | `roc-world` | `arcade` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hex-tactics` | `roc-world` | `tactics` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hitori` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `hnefatafl` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `holdem` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `honey-run` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `horde-survival` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `horde-vanguard` | `roc-world` | `bullet-heaven` | `endless` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `html-viewer` | `roc-world` | `productivity` | `none` | `none` | `wants:stub` | `none` | `script-literal` | `svg` | `6/6 (+html,telnet)` |
| `http-request-craft` | `roc-world` | `dev-tool` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `http-status-ref` | `roc-world` | `productivity` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ice-crown` | `roc-world` | `board` | `none` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `image-viewer` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `script-literal` | `svg` | `6/6 (+html,telnet)` |
| `irc` | `roc-world` | `social` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `issue-board` | `roc-world` | `social` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `joust-flap` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `jwt-inspect` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `kakuro` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `kenken` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `killer-sudoku` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `knight-tour` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `koi-koi` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `kuromasu` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lantern-boxes` | `roc-world` | `board` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lantern-karts` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `lantern-lanes` | `roc-world` | `arcade` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lantern-logic` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `launchpad` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `laundry-symbols` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `layout` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lemming-rescue` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `lending` | `roc-world` | `utility` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `letter-lattice` | `roc-world` | `word` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lexicon-ledger` | `roc-world` | `puzzle` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `liars-dice` | `roc-world` | `dice` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `light-trails` | `roc-world` | `arcade` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `lights-out` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `loan-debt-amortizer` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `log-trace-slicer` | `roc-world` | `dev-tool` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `loom-loop` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `loomdeep` | `roc-world` | `roguelike` | `none` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `lora-link-budget` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lounge` | `roc-world` | `social` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lumber-boardfoot` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `lunar-lander` | `roc-world` | `arcade` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mahjong-solitaire` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mancala` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `marble-roll` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `markdown-table-pivot` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mastermind` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `masyu` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `maze-race` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `media-viewer` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `meeting-planner` | `local-service` | `calculator` | `none` | `none` | `none` | `none` | `pure` | `svg` | `0/6` |
| `metronome-tap-tempo` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mexican-train` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `microblog` | `roc-world` | `social` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mind-map` | `roc-world` | `productivity` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `minesweeper` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mini-crossword` | `roc-world` | `puzzle` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mirror-lasers` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mirror-market` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mirror-vault` | `roc-world` | `puzzle` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `missile-command` | `roc-world` | `arcade` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `moon-wheel` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `morris-mill` | `roc-world` | `board` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `mortgage-refinance` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `moving-load-estimator` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `night-ferryman` | `roc-world` | `arcade` | `wave` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `nonogram-picross` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `notebook` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `nurikabe` | `roc-world` | `puzzle` | `won+cap` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `oh-hell` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ohms-led-divider` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `orb-merge` | `roc-world` | `casual` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `orbit` | `roc-world` | `arcade` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `orbit-arcade` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `orbit-sweep` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `orchard-eights` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pacifism` | `roc-world` | `arcade` | `endless` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `paddle-ball` | `roc-world` | `arcade` | `wave` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `paint-plan` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pair-paths` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pairs-parlor` | `roc-world` | `card` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `paper-comet` | `roc-world` | `arcade` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `paper-size-ref` | `roc-world` | `calculator` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `particle-playground` | `roc-world` | `simulation` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `password-entropy` | `roc-world` | `dev-tool` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `paste-vault` | `roc-world` | `productivity` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `patience` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `paycheck-estimator` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pebble-sow` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `peg-solitaire` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pentomino-tiling` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pet-feeding-calc` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `photo-feed` | `roc-world` | `social` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pig-picnic` | `roc-world` | `dice` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pinball-table` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `pinochle` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pinwheel-pier` | `roc-world` | `arcade` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `pipe-puzzle` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `poker-dice` | `roc-world` | `dice` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `poll` | `roc-world` | `social` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pool-chemistry` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `power-cost` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `print-fit` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `prism-match` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `prism-quay` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pwm-frequency` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `pyramid-sun` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `qotd` | `roc-world` | `social` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `qr` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `quarry-four` | `roc-world` | `board` | `none` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `quiet-march` | `roc-world` | `strategy` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `race-pace-splits` | `roc-world` | `calculator` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `rain-diver` | `roc-world` | `arcade` | `wave` | `diff` | `wants:active` | `none` | `script-literal` | `svg` | `3/6` |
| `rain-harvest-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `reading-pace` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `recipe-scaler` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `recommendations` | `roc-world` | `productivity` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `reef-rush` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `regex-glob-test` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `rent-affordability` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `resistor-code` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `reversi` | `roc-world` | `board` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `rhythm-lanes` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `ribbon-rush` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `script-literal` | `svg` | `3/6` |
| `riichi-mahjong` | `roc-world` | `board` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `river-crossing` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `rogue-fov-dungeon` | `roc-world` | `roguelike` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `roof-pitch-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `rummy-500` | `roc-world` | `card` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `rune-caverns` | `roc-world` | `roguelike` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sale-price` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sand-factory` | `roc-world` | `falling-sand` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `savings-goal` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `screen-dpi-aspect` | `roc-world` | `dev-tool` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `seed-germination-planner` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `semver-range` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `serial-baud-timing` | `roc-world` | `productivity` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `set-daily` | `roc-world` | `puzzle` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sheets` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `shift-hours` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `shikaku` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `shoe-size-convert` | `roc-world` | `calculator` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `shogi` | `roc-world` | `board` | `cap` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `shutter-nine` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `signal-circuit` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `skat` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sketch` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sky-courier` | `roc-world` | `economy` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `skyscrapers-puzzle` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `slipstream-sleds` | `roc-world` | `arcade` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `slitherlink` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `snake-arena` | `roc-world` | `arcade` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `snippet-share` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sokoban` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `solar-tilt-planner` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sonar-hunt` | `roc-world` | `arcade` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `sourdough-hydration` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `space-invaders` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `spades` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `spider-solitaire` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sprite-studio` | `roc-world` | `productivity` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `ssh-viewer` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `stair-stringer` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `star-sector-bbs` | `roc-world` | `bbs-door` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `star-swarm` | `roc-world` | `arcade` | `won+cap` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sticky-didit` | `roc-world` | `productivity` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `stitch-row-counter` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `stix-slice` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `street-brawler` | `roc-world` | `beat-em-up` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `study` | `roc-world` | `productivity` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `stunt-bike-trials` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `subnet-cidr` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sudoku` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `summit-bluff` | `roc-world` | `card` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `summit-dice` | `roc-world` | `dice` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `sundial-sprint` | `roc-world` | `arcade` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `switchback` | `roc-world` | `puzzle` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `tangram` | `roc-world` | `puzzle` | `cap` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `telnet-viewer` | `roc-world` | `productivity` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tempest-tunnel` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tents-and-trees` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `territory` | `roc-world` | `board` | `wave` | `diff` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tetromino-well` | `roc-world` | `arcade` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `text-counter` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tic-tac-toe` | `roc-world` | `board` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tidal-abbey` | `roc-world` | `adventure` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tide-lines` | `roc-world` | `board` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `tide-merge` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tile-grout-calc` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `timers` | `roc-world` | `productivity` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tower-defense-grid` | `roc-world` | `strategy` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `traffic-flow-sim` | `roc-world` | `simulation` | `none` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `traffic-jam` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `trio-drop` | `roc-world` | `puzzle` | `won` | `diff` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `trip-cost` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `tunnel-digger` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `twelve-bridges` | `roc-world` | `board` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `twin-banco` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `twinstick-arena` | `roc-world` | `arcade` | `endless` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `tyre-size-compare` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `unit-price` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `ups-runtime` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `url-codec` | `roc-world` | `calculator` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `uuid-ulid-inspect` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `vault` | `roc-world` | `productivity` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `vault-dice` | `roc-world` | `dice` | `wave` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `vaultbreak` | `roc-world` | `stealth-puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `vector-tank` | `roc-world` | `arcade` | `won` | `none` | `wants:active` | `none` | `pure` | `svg` | `3/6` |
| `velvet-twenty-one` | `roc-world` | `card` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `volt-vault` | `roc-world` | `arcade` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `3/6` |
| `wallpaper-rolls` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `well-plunge` | `roc-world` | `roguelike` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `whiteboard` | `roc-world` | `productivity` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `wildfire-spread` | `roc-world` | `simulation` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `window-tax` | `roc-world` | `puzzle` | `won` | `diff` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `wireguard-planner` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `wireworld-lab` | `roc-world` | `simulation` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `word-search` | `roc-world` | `puzzle` | `won` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `workspace-pages` | `roc-world` | `productivity` | `wave` | `none` | `wants:active` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `yacht` | `roc-world` | `dice` | `none` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |
| `yarn-yardage-scaler` | `roc-world` | `calculator` | `wave` | `none` | `wants:stub` | `none` | `pure` | `svg` | `6/6 (+html,telnet)` |

## 3. VM Console Adapters Ledger (`pkgs/id-explorer/platforms/adapters/*.mjs` — 22 Adapters)

| Adapter | Save Envelope | `vm-watch` (Detail) | Replay | `board_id` (Detail) | Caps Spec | Controls |
|---|---|---|---|---|---|---|
| `chip8` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `dos` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `gb` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `gba` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `genesis` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `glulx` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `liko12` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `lowres-nx` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `makecode-arcade` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `microw8` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (generic-field) | `applicable-implemented` | `applicable-implemented` |
| `n64` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `nes` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `pico8` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-implemented` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `psx` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `pyxel` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `snes` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `tic80` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-implemented` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `uxn` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (generic-field) | `applicable-implemented` | `applicable-implemented` |
| `vircon32` | `applicable-implemented` | `applicable-queued` (fixture) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `wasm4` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-implemented` | `applicable-queued` (generic-field) | `applicable-implemented` | `applicable-implemented` |
| `zmachine` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |
| `zzt` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (missing) | `applicable-implemented` | `applicable-implemented` |

## 4. Fantasy-Console TOML Specs Ledger (`pkgs/id/platforms/fantasy-console/*.toml` — 24 Specs)

> Note: Exactly 24 `.toml` files exist on disk under `pkgs/id/platforms/fantasy-console/` (23 `cartridge-machine` specs including `gbc.toml`, which shares the `gb.mjs` adapter, plus 1 `profile` spec `minimal-profile.toml`).

| Spec | Kind | `roc_app_platform` | Adapter | Save/Storage | `vm-watch` | Replay | `board_id` | Caps | Controls |
|---|---|---|---|---|---|---|---|---|---|
| `chip8` | `cartridge-machine` | `False` | `chip8` | `applicable-queued` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `dos` | `cartridge-machine` | `False` | `dos` | `applicable-queued` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `gb` | `cartridge-machine` | `False` | `gb` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `gba` | `cartridge-machine` | `False` | `gba` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `gbc` | `cartridge-machine` | `False` | `gb (shared)` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `genesis` | `cartridge-machine` | `False` | `genesis` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `glulx` | `cartridge-machine` | `False` | `glulx` | `applicable-queued` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `liko12` | `cartridge-machine` | `False` | `liko12` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `lowres-nx` | `cartridge-machine` | `False` | `lowres-nx` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `makecode-arcade` | `cartridge-machine` | `False` | `makecode-arcade` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `microw8` | `cartridge-machine` | `False` | `microw8` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `minimal-profile` | `profile` | `n/a` | `none` | `n/a` | `n/a` | `n/a` | `n/a` | `applicable-implemented` | `n/a` |
| `n64` | `cartridge-machine` | `False` | `n64` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `nes` | `cartridge-machine` | `False` | `nes` | `applicable-implemented` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `pico8` | `cartridge-machine` | `False` | `pico8` | `applicable-implemented` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `psx` | `cartridge-machine` | `False` | `psx` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `pyxel` | `cartridge-machine` | `False` | `pyxel` | `applicable-implemented` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `snes` | `cartridge-machine` | `False` | `snes` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `tic80` | `cartridge-machine` | `False` | `tic80` | `applicable-implemented` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `uxn` | `cartridge-machine` | `False` | `uxn` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `vircon32` | `cartridge-machine` | `False` | `vircon32` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `wasm4` | `cartridge-machine` | `False` | `wasm4` | `applicable-implemented` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `zmachine` | `cartridge-machine` | `False` | `zmachine` | `applicable-queued` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |
| `zzt` | `cartridge-machine` | `False` | `zzt` | `applicable-queued` | `applicable-implemented` | `applicable-queued` | `applicable-queued` | `applicable-implemented` | `applicable-implemented` |

## 5. `core-arena` Programmable VM Audit

| Field | Observed Value |
|---|---|
| Path | `pkgs/id/apps/core-arena` |
| Subdirectories | `game, program, stdio, web` |
| README present | `yes` |
| Kind / Genre | `roc-world` / `programming` |
| Platforms | `6/6 (+html,telnet)` (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`) |
| VM / Replay signals in `.roc` | `vm=True`, `replay=True` |
| `wants` / `OptionalCap` | `wants:stub` |
| Media tiers | `svg` |
| Save envelope (`id.vm-save/v1`) | `applicable-queued` (uses Roc world snapshot rather than VM adapter save-envelope) |
| `vm-watch` | `n/a` (Roc-native programmable bot VM; exposes battle state directly) |
| Canonical `board_id` | `applicable-queued` |

## 6. CHIP-8 Cartridges Ledger (`pkgs/id/apps/chip8/cartridges/manifest.json` — 76 Cartridges)

| Cartridge ID | Profile | SPDX | Save Envelope | `vm-watch` (Note) | Replay | `board_id` (Target) | Caps (`quirks`) | Controls (`keyMap`) | Deep Link |
|---|---|---|---|---|---|---|---|---|---|
| `chip8/1dcell` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:1dcell`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/8ceattourny-d1` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:8ceattourny-d1`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/8ceattourny-d2` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:8ceattourny-d2`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/8ceattourny-d3` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:8ceattourny-d3`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/badkaijuju` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:badkaijuju`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/caveexplorer` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:caveexplorer`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/chipquarium` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:chipquarium`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/chipwar` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:chipwar`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/danm8ku` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:danm8ku`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/dinorun` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:dinorun`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/down8` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:down8`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/flightrunner` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:flightrunner`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/fuse` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:fuse`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/ghostescape` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:ghostescape`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/glitchghost` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:glitchghost`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/horseworldonline` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:horseworldonline`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/knumberknower` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:knumberknower`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/masquer8` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:masquer8`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/mato8` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:mato8`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/mini-lights-out` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:mini-lights-out`) | `applicable-queued` | `applicable-implemented` | `yes` |
| `chip8/octoachip8story` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octoachip8story`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam10title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam10title`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/octojam1title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam1title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam2title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam2title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam3title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam3title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam4title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam4title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam5title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam5title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam6title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam6title`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/octojam7title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam7title`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/octojam8title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam8title`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/octojam9title` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octojam9title`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/octorancher` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:octorancher`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/pumpkindressup` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:pumpkindressup`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/rps` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:rps`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/slipperyslope` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-implemented` (vendored) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:slipperyslope`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `chip8/snek` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:snek`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/tank` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:tank`) | `applicable-queued` | `applicable-queued` | `yes` |
| `chip8/tick` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:tick`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/tombstontipp` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:tombstontipp`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `chip8/wdl` | `chip8` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:chip8:cart:wdl`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/applejak` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:applejak`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/blackrainbow` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:blackrainbow`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/bulb` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:bulb`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/chipcross` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:chipcross`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/dodge` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:dodge`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/dvn8` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:dvn8`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/eaty` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:eaty`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/gradsim` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:gradsim`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/horseyjump` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:horseyjump`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/knight` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:knight`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/mondrian` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:mondrian`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/mrworm` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:mrworm`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/octogon` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:octogon`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/octovore` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:octovore`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/snake` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:snake`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `superchip/squad` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:squad`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `superchip/supersquare` | `superchip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:superchip:cart:supersquare`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/aneveningtodiefor` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:aneveningtodiefor`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/businessiscontagious` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:businessiscontagious`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/chickenscratch` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:chickenscratch`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/civiliz8n` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:civiliz8n`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/expedition` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:expedition`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/flutterby` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:flutterby`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/garlicscape` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:garlicscape`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/keshawasbiird` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:keshawasbiird`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/keshawasbird` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:keshawasbird`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/keshawasniiinja` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:keshawasniiinja`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/octoma` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:octoma`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/octopartymix` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:octopartymix`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/ordinaryidlegarden` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:ordinaryidlegarden`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/redoctober` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:redoctober`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/sk8` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:sk8`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/skyward` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:skyward`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/superneatboy` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:superneatboy`) | `applicable-implemented` | `applicable-implemented` | `yes` |
| `xochip/superoctotrackxo` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:superoctotrackxo`) | `applicable-implemented` | `applicable-queued` | `yes` |
| `xochip/trucksimul8or` | `xochip` | `CC0-1.0` | `applicable-implemented` | `applicable-queued` (none) | `applicable-queued` | `applicable-queued` (`system:xochip:cart:trucksimul8or`) | `applicable-implemented` | `applicable-queued` | `yes` |

# Holistic Platform Integration Matrix (2026-12-31)

- **Generated (UTC)**: `2026-12-31T12:35:22Z`
- **Generator**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --out doc/holistic-platform-matrix-2026-12-31.md`
- **Source of truth**: Live repository scan (`pkgs/id/apps/`, `pkgs/id/packages/`, `pkgs/id-explorer/player/`, `check-static-caps.py --json`), verified M5 `roc_app_audit_ledger.md` baseline + M10 uncached `roc test --no-cache` passes, and M6–M11 handoffs.

## 1. Executive Summary & Live Verified Metrics

| Metric | Live Value | Notes |
|---|---:|---|
| **Total app directories (`pkgs/id/apps/`)** | **382** | 217 games + 163 utilities + 2 non-Roc `local-service` |
| **Roc apps passing `roc test` (M5 + M10 uncached)** | **380 / 380** | 0 fail, 0 timeout, 0 unrecorded (all 6 M5 failures/timeouts passed M10 `--no-cache`: 1,407 tests) |
| **Registered capabilities (`id-caps`)** | **103** | `101` host (`PRODUCTION_CATALOG_ENTRIES`) + `2` client (`CLIENT_CATALOG_ENTRIES`) |
| **Unregistered static capabilities** | **0** | `check-static-caps.py --json` exit `0` (`22` explicitly allowlisted) |
| **Touch adapter: `tools.mjs`** | **164** | All 163/163 utilities have tailored `touch:tools` screens (+ non-app entry: `notes-wall`) |
| **Touch adapter: `arcade.mjs`** | **38** | Promoted 5 `commands.mjs`-only games in M10 (`bubble-keep`, `burrow`, `cloud-cobbler`, `orbit`, `chip8`) |
| **Touch adapter: `puzzles.mjs`** | **32** | Promoted 3 `commands.mjs`-only games in M10 (`basalt-borough`, `colony`, `sokoban`) |
| **Touch adapter: `tables.mjs`** | **19** | Card, board, and table game touch screens |
| **Touch adapter: `semantic-fallback.mjs`** | **2** | Only `mini-crossword, sky-courier` (both already have game touch screens) |
| **`commands.mjs` referenced IDs** | **13** | `basalt-borough, bubble-keep, burrow, cells, chip8, chomper-maze, cloud-cobbler, colony, mind-map, orbit, sketch, sokoban, tunnel-digger` |
| **Games with hand-built `touch/*.mjs` screen** | **89 / 217** | Remaining without hand-built `touch/*.mjs`: **128** (128 `none`, 0 `commands`-only) |
| **Utilities with hand-built `touch/*.mjs` screen** | **163 / 163** | Remaining without hand-built `touch/*.mjs`: **0** |
| **Hold / continuous-stick enabled (`hold.mjs`)** | **89** | Includes `toggle:x` for `cave-copter` |
| **Apps with non-empty `wants` subs/caps in Roc** | **70** | Extracted from `core/*.roc` / `game/*.roc` JSON literals (incl. inline `expect` fixtures) |
| **Apps importing shared `pkgs/id/packages/*`** | **301** | Extracted from `main.roc` package paths |
| **Total pure-Roc packages (`pkgs/id/packages/`)** | **86** | Includes **8/8** new M8/M9 shared app libraries |
| **`id-sprites/Gallery.roc` present** | **YES** | `819782` bytes (refreshed by `ensure-gallery.sh` / `run_roc_tests_preflight.sh`) |
| **Non-Roc bridge (`non-roc-bridge.mjs`)** | **YES** | Covers `atlas-notes` (34 CLI cmds) and `meeting-planner` (8 CLI cmds) |
| **VM & Cartridge GitHub issues filed** | **4** | `#35852`, `#35853`, `#35854`, `#35855` (all `OPEN`, zero raw cartridge edits) |

## 2. Capabilities, Turn-Loop Dispatch, Dynamic Caps (§7) & Static-Cap Check

- **Catalog totals (`pkgs/id/crates/id-caps/src/world_caps/catalog.rs`)**: `101` host (`PRODUCTION_CATALOG_ENTRIES`: `88` runtime = `76` Request + `11` Subscription + `1` Event; `13` `PlatformModule`; `36` Included + `65` Excluded) + `2` client (`CLIENT_CATALOG_ENTRIES`) = **`103` total**.
- **11 newly registered providers (indices `90..=100`, all `DefaultCeiling::Excluded`, `PurityLevel::L4GraphContained`)**:
  - 5 `Request`: `graph.get`, `graph.query`, `hints.suggest`, `activity.recent`, `search.atlas` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`).
  - 6 `Subscription`: `boards`, `feed`, `issues`, `media`, `notes` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`) and `chat` (`RequiredScope::ChatRead`, `CLASS_CHAT_READ`).
- **Live `WorldActor::execute` dispatch & `GraphIndexAtlasBackend` (`pkgs/id/crates/id-worlds/src/world/actor/execution/requests.rs`, `world_native/graph_services.rs`)**:
  - Matches `"graph.query" | "hints.suggest" | "activity.recent" | "search.atlas"` and routes through `dispatch_host_graph_request` when `WorldActor.graph_services: Option<Arc<OwnedGraphHostServices>>` is mounted (`Some`); returns `Err(CapError::unknown())` when `None`.
  - `GraphIndexAtlasBackend` implements `AtlasSearchBackend` over `id-store::GraphIndex`, filtering by optional `unit` and caller `GraphReadPolicy`. `WorldHandle::attach_graph_services` supports dynamic runtime attachment/detachment.
  - `graph.get` dispatches via `world_native::graph_dispatch`.
  - Verified: `cargo test -p id-worlds --lib -- graph_services graph_dispatch world::actor::graph_services_dispatch_tests` → `12 passed; 0 failed`; `id-caps` catalog/static-caps contracts → `3 passed; 0 failed`.
- **Dynamic capabilities (`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` §7)**:
  - Uncataloged/dynamic provider names fail closed across `purity.rs`, `factory_discreetness.rs`, and `composition_purity.rs`.
  - Structured delegation uses `CreationCap`, `AgentDelegation`, `TaskDelegation`, `WorldScopes::allows_effect`, and `grant_on_use`.
- **Static-cap registration check (`pkgs/id/scripts/check-static-caps.py`)**:
  - Live dual-root run (`pkgs/id` + `pkgs/id-explorer`): `python3 -I pkgs/id/scripts/check-static-caps.py --json` → exit **`0`**, `103` registered, `22` allowlisted, `0` unregistered.
  - Supports repeatable `--root PATH` and `--catalog-root PATH`; exit contract: `0` clean, `1` unregistered caps with `file:line` + (a) existing-cap coverage / (b) registration steps / (c) security/scope/bounds/test guidance, `2` usage error (strict `#3352` CLI parsing).
  - Enforced in Rust via `pkgs/id/crates/id-caps/tests/static_caps_registered_contract.rs`.

## 3. Universal `Cmd` Uber Terminal, Transport, Auto-Hints, Mini Previews & Content Transposition (`@ref` Daily SHA)

| Subsystem | Primary Files | Live Presence | Key Behavior |
|---|---|---|---|
| **Quake-Style `Cmd` Uber Terminal** | `player/default-controls.mjs`, `player/player.mjs`, `player/player.css` | `YES` | Persistent `#uber-cmd-toggle` (`Cmd`) button mounted globally outside `if (deck)`; 7 tabs (`commands`, `apps`, `chat`, `forums`, `activity`, `graph`, `settings`); `isTerminalHotkey(event)`. Expanded `UBER_NAV_ITEMS` includes `qotd`, `microblog`, `photo-feed`, `bookmarks`, `checklist`, `contacts`, `cal-personal`, `timers`, `notebook`, `sticky-didit`, `default-view`, `paste-vault`, `core-graph`. |
| **Browser↔Host Graph & Atlas Transport** | `pkgs/id-explorer/src/graph.mjs`, `player/graph-client.mjs`, `player/graph-sync.mjs` | `YES` | `GET /try/graph/api?op=hints\|query\|activity\|atlas`; `op=atlas` proxies through `atlasSearchResponse` when authenticated + door configured, falls back to `env.GRAPH` directory index, or degrades honestly to `available: false`. `APP_GRAPH_PREFIXES` covers all 26 Tier 1–3 apps + 8 read-only legacy aliases. |
| **Context-Specific Auto-Hints** | `player/auto-hints.mjs`, `vault.mjs`, `notebook.mjs`, `graph-explorer.mjs`, `touch/tool-form.mjs`, `player.mjs` | `YES` | Triggers on `[[` (`wikilink`) and `@ref(` (`atref`); merges local records + async `graph-client.mjs` suggestions; guards minimal DOM mocks without `appendChild`. |
| **Mini Link Previews** | `player/link-preview.mjs`, `player/graph-explorer.css`, `player/player.mjs` | `YES` | Hover/focus/click `.id-link-preview` popover wired into `vault`, `notebook`, and `renderSurface()` document/knowledge/social surfaces containing `[[...]]` or `@ref(...)`, with `Open` / `Pin Snapshot` / `Inspect in Graph` actions. |
| **Content Transposition (`@ref` Daily SHA)** | `pkgs/id/packages/id-transclude/Transclude.roc`, `player/transclude.mjs` | `YES` | Parses `@ref(target="...", k="v")`, `[[target]]`, `![[target]]` with cycle/depth guards. Two-mode editing: `Template` (re-instantiates with new day digest on reopen) vs `Pinned` (freezes resolved `target_sha` + args). Both Roc (`Blake3.hash_str`) and JS (`graph/blake3.mjs` `blake3Hex`) now use identical BLAKE3-256 digests. |

## 4. Two-Tier Public/Private Shared App Libraries (Conformance-Ready)

Apps never import each other horizontally (`../../apps/`); all shared logic lives under `pkgs/id/packages/` with zero host FFI. All 8 new packages now include `README.md` + `tests/package.roc` + `tests/Consumer.roc` conformance fixtures and are wired into `pkgs/id/scripts/roc-test.sh` and `test_roc_package_modules.py`.

| Package | Tier | Present on Disk | Conformance Fixture | Verified Tests (`--no-cache`) | Role |
|---|---|---|---|---:|---|
| `id-app-primitives` | Common internal helper | YES | YES | 31 | `canonical_app_id`, `canonical_uri`, `parse_uri`, `hash_seed`, `normalize_slug`, `extract_refs` |
| `id-transclude` | Common internal helper | YES | YES | 52 | Parses `@ref(...)` / `[[...]]` / `![[...]]`, BLAKE3 canonical manifest `instantiation_sha`, `Template`/`Pinned` modes, cycle checks |
| `id-qotd-api` | Public domain API | YES | YES | 33 | `daily_index`, `to_uri`, `make_ref`, `to_transclude_ref`, `to_hint` |
| `id-vault-api` | Public domain API | YES | YES | 33 | `note_uri`, `wikilink`, `embed_link`, `parse_note_ref` (accepts `id.obsidian/v1:note:...`), `to_hint` |
| `id-issue-board-api` | Public domain API | YES | YES | 33 | `Status`, `issue_uri`, `board_uri`, `parse_issue_ref` (accepts `id.jira/v1:issue:...`), `to_hint` |
| `id-workspace-pages-api` | Public domain API | YES | YES | 33 | `page_uri`, `block_uri`, `tree_uri`, `parse_page_ref` (accepts `id.notion/v1:page:...`), `to_hint` |
| `id-social-api` | Public domain API | YES | YES | 34 | Unified `Forums`/`Microblog`/`Irc`/`PhotoFeed` contract with legacy alias parsing (`phpbb`, `twitter`, `instagram`) |
| `id-productivity-api` | Public domain API | YES | YES | 34 | Unified `Contacts`/`Bookmarks`/`Checklist`/`Timers`/`CalPersonal` contract |

## 5. Non-Roc App Integration

Both `local-service` apps are integrated into the universal bridge (`pkgs/id-explorer/player/non-roc-bridge.mjs`) and listed in `UBER_NAV_ITEMS` (`pkgs/id-explorer/player/default-controls.mjs`):

- **`atlas-notes`** (`Atlas Notes`): `34` CLI commands in `app.toml`, HTTP route `/atlas-notes`, bridge status `non-roc-bridge`.
- **`meeting-planner`** (`Meeting Planner`): `8` CLI commands in `app.toml`, HTTP route `/meeting-planner`, bridge status `non-roc-bridge`.
  - `atlas-notes`: `ATLAS_NOTES_CLI_COMMANDS` (34 commands), `ATLAS_NOTES_BRIDGE` (`graph`/`hints`/`cite`/`resolve`).
  - `meeting-planner`: `MEETING_PLANNER_CLI_COMMANDS` (8 commands), `MEETING_PLANNER_BRIDGE` (`json-date-selection/v1` envelope helpers).

## 6. VM & Cartridge Integration GitHub Issues

Filed on `developing-today/code` with zero raw cartridge edits:

| Issue | URL | Labels | Title |
|---:|---|---|---|
| **#35852** | https://github.com/developing-today/code/issues/35852 | `kind/feature`, `rust` | `feat(id-worlds): run or verify startup ABI/dialect/codec version checks for native x64musl workers` |
| **#35853** | https://github.com/developing-today/code/issues/35853 | `kind/feature`, `enhancement` | `feat(chip8): host-side cartridge metadata & overlay envelope for immutable hash-verified ROMs` |
| **#35854** | https://github.com/developing-today/code/issues/35854 | `kind/feature`, `rust` | `feat(id-worlds): optional host-side capability/transclusion extension opcode beyond OP_GRAPH_RESULT` |
| **#35855** | https://github.com/developing-today/code/issues/35855 | `kind/feature`, `rust` | `feat(id-caps): opt-in strict unknown-key diagnostics and warning mode for parse_wants` |

## 7. Honest Remaining Gaps & Carry-Over Notes

1. **Games without hand-built `touch/*.mjs` screens (128 / 217)**: Most of these games already have dedicated visual renderers (`club/gallery.mjs`, `club/grid-canvas.mjs`, `club/classics.mjs`, `club/rhythm.mjs`, `scene-canvas.mjs`); the 3 games without any visual renderer (`echo-bats`, `mirror-market`, `poker-dice`) plus `cells` now have hand-built `touch/*.mjs` screens. All 163/163 utilities have tailored `touch:tools` screens.
2. **`realtime_games_missing_pause` baseline (`15 / 60`)**: `roc_app_ux_conformance.py --check --json` exits `0` (`ok: true`, zero regressions): `realtime_games_missing_legend` is **0**, `non_games_missing_help` is **0**, and `non_games_missing_reset` is **0**; 15 older baseline real-time games remain queued for pause/resume handlers.
3. **`roc_package_conformance.py record` requires clean checkout**: Per `CONFORMANCE.md:45`, recording signed conformance receipts for the 8 new pure-Roc packages (all now equipped with `tests/{package,Consumer}.roc` and passing `roc test --no-cache`) must run on a clean committed checkout.
4. **`repo-queue` unavailable in container**: Issues `#35852`–`#35855` include explicit `## Queue Note` sections requesting enqueue into `repo-health-code-pilot` on the next triage pass.
5. **Android Gradle unit tests rate-limited**: `CatalogTest` and `LaunchGraphTest` updates were blocked by HTTP `429 Too Many Requests` from Maven Central / Gradle Plugin Portal when resolving AGP 8.7.3 in this container.
6. **`pkgs/id-explorer/node_modules` absent in container**: 129 Node test files that statically import npm packages (`esbuild`, `@noble/hashes`, `@simplewebauthn/server`, `miniflare`, etc.) cannot execute until `npm install` is run; all directly runnable non-npm suites pass.

## 8. Complete 1-by-1 App Verification Matrix (382 Apps)

Columns: `#` · `ID` · `Type` · `roc test` · `Tests` · `Surface` · `Plats` · `Adapter` · `Hold` · `Line` · `Wants / Caps` · `Pkg Imports` · `Platform Wiring`

_Note: `Wants / Caps` scans raw JSON cap/subscribe literals across `core/*.roc` and `game/*.roc`, so inline `expect` test fixtures (e.g., `bellhop-peak`'s negative test `"nope"`) appear alongside live `wants` declarations._

| # | ID | Type | `roc test` | Tests | Surface | Plats | Adapter | Hold | Line | Wants / Caps | Pkg Imports | Platform Wiring |
|---:|---|---|---|---:|---|---:|---|---|---|---|---|---|
| 1 | `abyss-ledger` | game | PASS | 83 | text | 8 | none | tap | true | empty | id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 2 | `akari-lightup` | game | PASS | 120 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 3 | `anagram-arena` | game | PASS | 189 | text | 8 | touch:tables | tap | true | empty | id-rng | cmd |
| 4 | `ant-colony-sim` | game | PASS | 208 | text | 3 | touch:arcade | tap | false+uber | cap:time.tick | id-rng | cmd |
| 5 | `aquarium-stocking` | util | PASS | 409 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 6 | `arc-sling` | game | PASS | 233 | text | 8 | touch:arcade | tap | true | empty | id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 7 | `archivists-conspiracy` | game | PASS | 186 | text | 8 | touch:tables | tap | true | empty | id-archivists-conspiracy, id-json | cmd |
| 8 | `artillery-wind` | game | PASS | 134 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 9 | `asteroids` | game | PASS | 373 | screen | 8 | none | tap | true | cap:time.tick | id-graph, id-rng, id-sim-sdk | cmd |
| 10 | `atc-sequencing` | game | PASS | 172 | text | 8 | touch:arcade | tap | true | cap:time.tick | - | cmd |
| 11 | `atlas-notes` | local-svc | NON_ROC | - | - | 0 | non-roc-bridge | n/a | n/a | local-svc | - | cmd, graph-exp, bridge |
| 12 | `aurora-reach` | util | PASS | 208 | semantic | 8 | touch:tools | tap | true | empty | id-portions | cmd, hints(form) |
| 13 | `awg-wire-drop` | util | PASS | 310 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 14 | `axiom-blocks` | game | PASS | 205 | text | 8 | touch:puzzles | tap | true | empty | id-axiom-rules, id-json, id-replay-overlay | cmd |
| 15 | `backgammon` | game | PASS | 244 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 16 | `basalt-borough` | game | PASS | 310 | text | 8 | touch:puzzles, commands | tap | true | empty | id-graph, id-sim-sdk | cmd |
| 17 | `base-encoding-inspect` | util | PASS | 522 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-encoding | cmd, hints(form) |
| 18 | `bastion-turn` | game | PASS | 137 | text | 8 | touch:arcade | tap | true | empty | id-bastion-turn, id-roguelike | cmd |
| 19 | `battery-pack-calc` | util | PASS | 504 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 20 | `battleship` | util | PASS | 346 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-hash, id-rng | cmd, hints(form) |
| 21 | `bellhop-peak` | game | PASS | 95 | text | 3 | none | hold:ad | true | cap:nope,time.tick | - | cmd |
| 22 | `berzerk-rooms` | game | PASS | 277 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 23 | `bill-split` | util | PASS | 411 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 24 | `binairo` | game | PASS | 118 | text | 8 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 25 | `bloodline-ascent` | game | PASS | 229 | text | 8 | touch:arcade | tap | true | empty | id-json, id-midway-kit, id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 26 | `body-metrics-calc` | util | PASS | 377 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 27 | `boids-flock` | game | PASS | 132 | text | 8 | touch:puzzles | tap | true | cap:time.tick | id-rng | cmd |
| 28 | `bomber-arena` | game | PASS | 295 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 29 | `bookmarks` | util | PASS | 182 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-productivity-api | cmd, graph-exp, hints(form) |
| 30 | `brass-darts` | game | PASS | 159 | text | 8 | none | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 31 | `brass-lantern-if` | game | PASS | 119 | text | 8 | touch:tables | tap | true | empty | id-brass-lantern | cmd |
| 32 | `bricks` | game | PASS | 213 | text | 3 | none | tap | false+uber | cap:nope,time.tick | id-rng | cmd |
| 33 | `bridge` | util | PASS | 271 | text | 8 | touch:tools | tap | true | empty | id-cards, id-hash, id-rng | cmd, hints(form) |
| 34 | `bridge-builder` | game | PASS | 295 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 35 | `btu-sizing` | util | PASS | 334 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 36 | `bubble-keep` | game | PASS | 189 | screen | 3 | touch:arcade, commands | hold:custom | false+uber | empty | id-rng | cmd |
| 37 | `bulls-and-cows` | game | PASS | 129 | text | 8 | touch:tables | tap | true | empty | - | cmd |
| 38 | `burrow` | game | PASS | 295 | screen | 8 | touch:arcade, commands | hold:custom | true | empty | id-graph, id-sim-sdk | cmd |
| 39 | `burrow-bell` | game | PASS | 338 | text | 3 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 40 | `cage-sudoku` | game | PASS | 111 | text | 8 | touch:puzzles | tap | true | empty | id-cage-sudoku, id-midway-kit | cmd |
| 41 | `cairn` | game | PASS | 120 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 42 | `cal-personal` | util | PASS | 326 | semantic | 8 | touch:tools | tap | true | cap:result,schedule,schedule.at,schedule.cancel,time.now | id-app-primitives, id-productivity-api | cmd, graph-exp, hints(form) |
| 43 | `cal-shared` | util | PASS | 217 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-sync, id-transclude | cmd, hints(form) |
| 44 | `calc-basic` | util | PASS | 206 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 45 | `calc-graph` | util | PASS | 216 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 46 | `calc-prog` | util | PASS | 192 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 47 | `calc-sci-rpn` | util | PASS | 257 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 48 | `calc-units-fx` | util | PASS | 256 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 49 | `canasta` | game | PASS | 100 | text | 8 | touch:tables | tap | true | empty | id-midway-kit, id-rng | cmd |
| 50 | `canopy-courier` | game | PASS | 160 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit | cmd |
| 51 | `capacitor-code` | util | PASS | 287 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 52 | `cart-runner` | game | PASS | 244 | text | 8 | none | tap | true | cap:time.tick | id-graph, id-midway-kit, id-rng | cmd |
| 53 | `case-slug-convert` | util | PASS (M10) | 427 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-text-tools, id-utility-kit | cmd, hints(form) |
| 54 | `cave-copter` | game | PASS | 343 | text | 3 | none | toggle:x | true | cap:time.tick | id-graph, id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 55 | `cells` | game | PASS | 331 | screen | 8 | touch:puzzles, commands | tap | true | empty | id-graph, id-live, id-sim-sdk | cmd |
| 56 | `centipede-trail` | game | PASS | 326 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 57 | `chain-blobs` | game | PASS | 229 | text | 8 | touch:arcade | tap | true | empty | id-json, id-replay-overlay, id-rng | cmd |
| 58 | `checkers` | game | PASS | 380 | screen | 8 | none | tap | true | sub:players; cap:players,time.tick | - | cmd |
| 59 | `checklist` | util | PASS | 288 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives, id-calendar-recurrence, id-productivity-api, id-sync | cmd, graph-exp, hints(form) |
| 60 | `chess` | game | PASS | 397 | screen | 8 | none | tap | true | sub:players; cap:players,time.tick | - | cmd |
| 61 | `chip8` | game | PASS | 238 | screen | 8 | touch:arcade, commands | tap | true | empty | id-rng | cmd |
| 62 | `chmod-bitmask` | util | PASS | 337 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-utility-kit | cmd, hints(form) |
| 63 | `chomper-maze` | game | PASS | 202 | text | 8 | touch:arcade, commands | hold:wasd | true | empty | id-chomper-maze, id-replay-overlay | cmd |
| 64 | `chord-scale-finder` | util | PASS | 378 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 65 | `cistern-keep` | game | PASS | 116 | text | 8 | none | hold:wasd | true | cap:time.tick | - | cmd |
| 66 | `citadel-race` | game | PASS | 81 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 67 | `cloud-cobbler` | game | PASS | 212 | screen | 8 | touch:arcade, commands | tap | true | empty | - | cmd |
| 68 | `codenames` | util | PASS | 217 | text | 8 | touch:tools | tap | true | empty | id-hash, id-rng | cmd, hints(form) |
| 69 | `coffee-brew-ratio` | util | PASS | 393 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 70 | `colony` | game | PASS | 276 | screen | 8 | touch:puzzles, commands | hold:custom | true | empty | id-graph, id-sim-sdk | cmd |
| 71 | `color-contrast-palette` | util | PASS | 465 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 72 | `comet-rally` | game | PASS | 346 | text | 3 | none | hold:ad | true | cap:time.tick | id-graph, id-json, id-midway-kit, id-replay-overlay | cmd |
| 73 | `compass-flip` | game | PASS | 77 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 74 | `compost-ratio` | util | PASS | 408 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-ratio-recipe, id-utility-kit | cmd, hints(form) |
| 75 | `compound-growth` | util | PASS | 456 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 76 | `concrete-gravel-calc` | util | PASS | 356 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 77 | `connect-four` | game | PASS | 300 | text | 8 | none | tap | true | empty | id-graph, id-sim-sdk | cmd |
| 78 | `contacts` | util | PASS | 174 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-productivity-api | cmd, graph-exp, hints(form) |
| 79 | `copper-current` | game | PASS | 199 | screen | 8 | touch:arcade | tap | true | empty | - | cmd |
| 80 | `coral-casino` | game | PASS (M10) | 121 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 81 | `core-arena` | game | PASS | 152 | text | 8 | touch:arcade | tap | true | empty | id-foundation, id-replay-overlay, id-roguelike | cmd |
| 82 | `core-graph` | util | PASS | 374 | semantic | 8 | touch:tools | tap | true | cap:result | id-app-kit, id-app-primitives, id-graph, id-transclude | cmd, graph-exp, hints(form) |
| 83 | `crank-castle` | game | PASS | 172 | text | 3 | none | hold:adjl | true | cap:time.tick | - | cmd |
| 84 | `craps` | game | PASS | 186 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 85 | `crest-tricks` | game | PASS | 32 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 86 | `cribbage` | util | PASS | 312 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-hash, id-rng | cmd, hints(form) |
| 87 | `cron-explain` | util | PASS | 387 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph | cmd, hints(form) |
| 88 | `crown-crossing` | game | PASS | 115 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 89 | `cryptogram` | game | PASS | 183 | text | 8 | touch:tables | tap | true | empty | id-rng | cmd |
| 90 | `cube-drills` | game | PASS | 181 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 91 | `daily-lexicon` | game | PASS | 223 | text | 8 | touch:tables | tap | true | empty | id-daily-lexicon, id-json, id-replay-overlay | cmd |
| 92 | `data-schema-format` | util | PASS | 388 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 93 | `date-business-days` | util | PASS | 472 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 94 | `deck-delver` | game | PASS | 130 | text | 8 | touch:tables | tap | true | empty | id-economy, id-roguelike, id-rpg-core | cmd |
| 95 | `decks` | util | PASS | 205 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, graph-exp, hints(form) |
| 96 | `default-view` | util | PASS | 254 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout, id-qotd-api | cmd, graph-exp, hints(form) |
| 97 | `defender-scroll` | game | PASS | 201 | text | 3 | none | hold:wasd | false+uber | cap:time.tick | id-graph, id-live, id-sim-sdk | cmd |
| 98 | `delta-works` | game | PASS | 104 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 99 | `dice-notation-lab` | util | PASS | 473 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 100 | `diff-patch-view` | util | PASS | 437 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 101 | `diplomacy-at-dawn` | game | PASS | 214 | text | 8 | touch:tables | tap | true | empty | id-economy, id-json, id-midway-kit, id-social | cmd |
| 102 | `dipole-antenna` | util | PASS | 256 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 103 | `dockyard-dash` | game | PASS | 212 | text | 3 | none | hold:adjl | true | cap:time.tick | - | cmd |
| 104 | `docs-viewer` | util | PASS | 220 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-pdf | cmd, hints(form) |
| 105 | `domino-docks` | game | PASS | 80 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 106 | `domino-topple` | game | PASS | 262 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 107 | `dragon-inn-door` | game | PASS | 218 | text | 8 | touch:tables | tap | true | empty | id-dragon-inn, id-economy, id-json, id-midway-kit, id-rpg-core | cmd |
| 108 | `drift-salvage` | game | PASS | 170 | text | 3 | touch:arcade | tap | true | cap:bogus,time.tick | - | cmd |
| 109 | `drive-time` | util | PASS | 419 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 110 | `echo-bats` | game | PASS | 164 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit | cmd |
| 111 | `echo-spire` | game | PASS | 118 | text | 8 | touch:arcade | tap | true | empty | id-replay-overlay | cmd |
| 112 | `eight-queens` | game | PASS | 32 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 113 | `eights` | game | PASS | 318 | text | 8 | touch:tables | tap | true | empty | id-hash, id-rng | cmd |
| 114 | `elevator-dispatch` | game | PASS | 139 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 115 | `ember-engine-idle` | game | PASS | 200 | text | 8 | touch:tables | tap | true | empty | id-economy, id-ember-engine, id-json | cmd |
| 116 | `ember-quest` | game | PASS | 327 | screen | 3 | none | tap | false+uber | cap:time.tick | id-rng | cmd |
| 117 | `emberhold` | game | PASS | 199 | text | 8 | none | hold:wasd | true | cap:time.tick | - | cmd |
| 118 | `env-config-audit` | util | PASS | 286 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 119 | `epidemic-grid` | game | PASS | 41 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 120 | `epoch-time-convert` | util | PASS | 490 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 121 | `euchre-table` | game | PASS | 98 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 122 | `ev-charging-planner` | util | PASS | 347 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-circuits, id-portions, id-utility-kit | cmd, hints(form) |
| 123 | `falling-sand-lab` | game | PASS | 227 | text | 3 | touch:puzzles | tap | true | cap:time.tick | id-graph | cmd |
| 124 | `farkle` | game | PASS | 211 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 125 | `faultline` | game | PASS | 150 | text | 8 | none | tap | true | empty | - | cmd |
| 126 | `fence-post-calc` | util | PASS | 350 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 127 | `fifteen-puzzle` | util | PASS | 218 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 128 | `file-drop-share` | util | PASS | 334 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-qr | cmd, hints(form) |
| 129 | `file-explorer` | util | PASS | 257 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout | cmd, hints(form) |
| 130 | `fillomino` | game | PASS | 192 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 131 | `fish-tank-sim` | game | PASS | 215 | text | 3 | none | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 132 | `fleet-five` | game | PASS | 121 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 133 | `floor-pack` | util | PASS | 424 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 134 | `focus-blocks` | util | PASS | 396 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 135 | `forums` | util | PASS | 344 | semantic | 8 | touch:tools | tap | true | sub:boards; cap:players | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, graph-exp, hints(form) |
| 136 | `frame-mitre-calc` | util | PASS | 342 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 137 | `freecell` | util | PASS | 234 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 138 | `futoshiki` | util | PASS | 216 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 139 | `galley-rush` | game | PASS | 167 | text | 8 | touch:arcade | tap | true | empty | - | cmd |
| 140 | `gauntlet-crawl` | game | PASS | 215 | text | 3 | touch:arcade | tap | true | empty | id-midway-kit, id-rng | cmd |
| 141 | `gear-pulley-ratio` | util | PASS | 363 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 142 | `gemini-viewer` | util | PASS | 209 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 143 | `ghost-armada` | game | PASS | 228 | text | 8 | touch:arcade | tap | true | empty | id-json, id-midway-kit, id-replay-overlay, id-spatial | cmd |
| 144 | `gilded-draw` | game | PASS | 112 | text | 8 | none | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 145 | `gin-rummy` | util | PASS | 236 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 146 | `girder-climb` | game | PASS | 207 | text | 3 | none | tap | true | cap:time.tick | id-rng | cmd |
| 147 | `glass-orchard` | game | PASS | 110 | text | 3 | none | hold:wasd | true | sub:players; cap:players | - | cmd |
| 148 | `glimmer-otter` | game | PASS | 120 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 149 | `go` | game | PASS | 181 | text | 8 | none | tap | true | empty | - | cmd |
| 150 | `gopher-viewer` | util | PASS | 216 | semantic | 8 | touch:tools | tap | true | cap:net,net.connect,net.send,result | - | cmd, hints(form) |
| 151 | `grade-gpa-calc` | util | PASS | 379 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-portions, id-utility-kit | cmd, hints(form) |
| 152 | `graph-explorer` | util | PASS | 209 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints |
| 153 | `gravity-slalom` | game | PASS | 183 | text | 3 | touch:puzzles | tap | true | cap:time.tick | - | cmd |
| 154 | `guildhall-frontier` | game | PASS | 194 | text | 3 | touch:tables | tap | true | sub:chat,players; cap:players | id-economy, id-rpg-core, id-social | cmd, graph-exp |
| 155 | `hanabi` | util | PASS | 254 | semantic | 8 | touch:tools | tap | true | empty | id-rng | cmd, hints(form) |
| 156 | `harbor-auction` | game | PASS | 122 | text | 8 | none | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 157 | `harbor-hex` | game | PASS | 29 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 158 | `hash-checksum` | util | PASS | 473 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 159 | `hashi-bridges` | game | PASS | 121 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 160 | `hearts` | util | PASS | 304 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-hash, id-rng | cmd, hints(form) |
| 161 | `heirloom-bazaar` | game | PASS | 226 | text | 8 | touch:tables | tap | true | empty | id-economy, id-json, id-midway-kit, id-rpg-core, id-social | cmd |
| 162 | `hex-minesweeper` | game | PASS | 194 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 163 | `hex-tactics` | game | PASS | 279 | text | 8 | touch:puzzles | tap | true | empty | id-graph, id-midway-kit, id-rng | cmd |
| 164 | `hitori` | game | PASS | 192 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 165 | `hnefatafl` | game | PASS | 118 | screen | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 166 | `holdem` | util | PASS | 307 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-hash, id-rng | cmd, hints(form) |
| 167 | `honey-run` | game | PASS | 190 | text | 3 | none | hold:wasd | true | cap:time.tick | id-midway-kit | cmd |
| 168 | `horde-survival` | game | PASS | 134 | text | 3 | touch:arcade | tap | true | empty | id-midway-kit, id-rng | cmd |
| 169 | `horde-vanguard` | game | PASS | 145 | text | 8 | touch:arcade | tap | true | empty | id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 170 | `html-viewer` | util | PASS | 206 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 171 | `http-request-craft` | util | PASS | 293 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 172 | `http-status-ref` | util | PASS | 359 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 173 | `ice-crown` | game | PASS | 79 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 174 | `image-viewer` | util | PASS | 206 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 175 | `irc` | util | PASS | 253 | semantic | 8 | touch:tools | tap | true | sub:chat.history,players; cap:players | id-app-primitives, id-layout, id-social-api, id-transclude | cmd, graph-exp, hints(form) |
| 176 | `issue-board` | util | PASS | 190 | semantic | 8 | touch:tools | tap | true | sub:issues; cap:activity.recent,graph.query,hints.suggest,issues,search.atlas | id-app-primitives, id-issue-board-api, id-layout, id-transclude, id-ui-widgets | cmd, graph-exp, hints(form) |
| 177 | `joust-flap` | game | PASS | 209 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit, id-rng | cmd |
| 178 | `jwt-inspect` | util | PASS | 553 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-encoding, id-graph, id-json | cmd, hints(form) |
| 179 | `kakuro` | util | PASS | 234 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-rng | cmd, hints(form) |
| 180 | `kenken` | game | PASS | 115 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 181 | `killer-sudoku` | game | PASS | 201 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 182 | `knight-tour` | game | PASS | 38 | text | 8 | none | tap | true | empty | - | cmd |
| 183 | `koi-koi` | util | PASS | 242 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 184 | `kuromasu` | game | PASS (M10) | 117 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 185 | `lantern-boxes` | game | PASS | 119 | text | 8 | none | tap | true | empty | - | cmd |
| 186 | `lantern-karts` | game | PASS | 182 | text | 3 | none | hold:adjl | true | cap:time.tick | id-midway-kit | cmd |
| 187 | `lantern-lanes` | game | PASS | 76 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 188 | `lantern-logic` | game | PASS | 136 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 189 | `launchpad` | util | PASS | 162 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-utility-kit | cmd, hints(form) |
| 190 | `laundry-symbols` | util | PASS | 358 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 191 | `layout` | util | PASS | 249 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout | cmd, hints(form) |
| 192 | `lemming-rescue` | game | PASS | 206 | text | 3 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 193 | `lending` | util | PASS | 136 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 194 | `letter-lattice` | game | PASS | 126 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 195 | `lexicon-ledger` | game | PASS | 117 | text | 8 | touch:tables | tap | true | empty | id-lexicon-ledger | cmd |
| 196 | `liars-dice` | util | PASS | 295 | semantic | 8 | touch:tools | tap | true | empty | id-hash | cmd, hints(form) |
| 197 | `light-trails` | game | PASS | 209 | text | 3 | none | hold:custom | false+uber | cap:time.tick | - | cmd |
| 198 | `lights-out` | game | PASS | 187 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 199 | `loan-debt-amortizer` | util | PASS | 345 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 200 | `log-trace-slicer` | util | PASS | 294 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 201 | `loom-loop` | game | PASS | 176 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 202 | `loomdeep` | game | PASS | 102 | text | 3 | none | tap | true | sub:players; cap:players | - | cmd |
| 203 | `lora-link-budget` | util | PASS | 298 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 204 | `lounge` | util | PASS | 159 | text | 8 | touch:tools | tap | true | cap:players,result,time.tick | id-app-primitives, id-utility-kit | cmd, graph-exp, hints(form) |
| 205 | `lumber-boardfoot` | util | PASS | 351 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 206 | `lunar-lander` | game | PASS | 213 | text | 8 | none | hold:ad | true | cap:time.tick | id-graph, id-live, id-sim-sdk | cmd |
| 207 | `mahjong-solitaire` | game | PASS | 181 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 208 | `mancala` | game | PASS | 240 | text | 8 | none | tap | true | empty | - | cmd |
| 209 | `marble-roll` | game | PASS | 210 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 210 | `markdown-table-pivot` | util | PASS | 328 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 211 | `mastermind` | util | PASS | 224 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 212 | `masyu` | util | PASS | 230 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-rng | cmd, hints(form) |
| 213 | `maze-race` | game | PASS | 220 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 214 | `media-viewer` | util | PASS | 210 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 215 | `meeting-planner` | local-svc | NON_ROC | - | - | 0 | non-roc-bridge | n/a | n/a | local-svc | - | cmd, graph-exp, bridge |
| 216 | `metronome-tap-tempo` | util | PASS | 404 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 217 | `mexican-train` | util | PASS | 242 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-rng | cmd, hints(form) |
| 218 | `microblog` | util | PASS | 337 | semantic | 8 | touch:tools | tap | true | sub:feed; cap:players | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, graph-exp, hints(form) |
| 219 | `mind-map` | util | PASS | 217 | semantic | 8 | touch:tools, commands | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 220 | `minesweeper` | game | PASS | 121 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 221 | `mini-crossword` | game | PASS | 350 | semantic | 8 | touch:puzzles, semantic-fallback | tap | true | empty | id-app-kit, id-graph, id-sim-sdk | cmd |
| 222 | `mirror-lasers` | game | PASS | 115 | text | 8 | none | tap | true | empty | id-scene, id-sim-sdk | cmd |
| 223 | `mirror-market` | game | PASS | 222 | text | 8 | touch:puzzles | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 224 | `missile-command` | game | PASS | 136 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit, id-rng | cmd |
| 225 | `moon-wheel` | game | PASS | 123 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 226 | `morris-mill` | game | PASS | 263 | text | 8 | none | hold:wasd | true | empty | id-graph, id-midway-kit, id-rng | cmd |
| 227 | `mortgage-refinance` | util | PASS | 396 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 228 | `moving-load-estimator` | util | PASS | 350 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 229 | `night-ferryman` | game | PASS | 187 | text | 3 | none | hold:wasd | true | cap:time.tick | id-midway-kit | cmd |
| 230 | `nonogram-picross` | game | PASS | 202 | text | 8 | none | tap | true | empty | - | cmd |
| 231 | `notebook` | util | PASS | 204 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives, id-transclude | cmd, graph-exp, hints, preview |
| 232 | `nurikabe` | game | PASS | 130 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 233 | `oh-hell` | util | PASS | 297 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-hash, id-rng | cmd, hints(form) |
| 234 | `ohms-led-divider` | util | PASS | 264 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 235 | `orb-merge` | game | PASS | 214 | text | 8 | touch:arcade | tap | true | empty | id-orb-merge, id-replay-overlay | cmd |
| 236 | `orbit` | game | PASS | 225 | screen | 8 | touch:arcade, commands | hold:custom | true | empty | - | cmd |
| 237 | `orbit-arcade` | game | PASS | 222 | text | 3 | none | hold:ws | true | cap:time.tick | id-midway-kit, id-rng | cmd |
| 238 | `orbit-sweep` | game | PASS | 325 | text | 3 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 239 | `orchard-eights` | game | PASS | 123 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 240 | `pacifism` | game | PASS (M10) | 358 | screen | 8 | none | tap | false+uber | cap:pacifism.start,steer,time.tick | id-rng, id-sprites | cmd |
| 241 | `paddle-ball` | game | PASS | 196 | text | 3 | none | tap | false+uber | cap:time.tick | id-rng | cmd |
| 242 | `paint-plan` | util | PASS | 406 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 243 | `pair-paths` | game | PASS | 196 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 244 | `pairs-parlor` | game | PASS | 31 | text | 8 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 245 | `paper-comet` | game | PASS | 233 | text | 3 | none | tap | true | cap:time.tick | - | cmd |
| 246 | `paper-size-ref` | util | PASS | 370 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 247 | `particle-playground` | game | PASS | 233 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 248 | `password-entropy` | util | PASS | 311 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-rng | cmd, hints(form) |
| 249 | `paste-vault` | util | PASS | 251 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-graph, id-hash, id-transclude | cmd, graph-exp, hints(form) |
| 250 | `patience` | game | PASS | 190 | text | 8 | none | tap | true | empty | id-cards, id-rng | cmd |
| 251 | `paycheck-estimator` | util | PASS | 460 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 252 | `pebble-sow` | game | PASS | 126 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 253 | `peg-solitaire` | game | PASS | 190 | text | 8 | none | tap | true | empty | - | cmd |
| 254 | `pentomino-tiling` | util | PASS | 236 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-rng | cmd, hints(form) |
| 255 | `pet-feeding-calc` | util | PASS | 412 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 256 | `photo-feed` | util | PASS | 341 | semantic | 8 | touch:tools | tap | true | sub:media; cap:players | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, graph-exp, hints(form) |
| 257 | `pig-picnic` | game | PASS | 99 | text | 8 | none | tap | true | empty | id-midway-kit | cmd |
| 258 | `pinball-table` | game | PASS | 180 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit | cmd |
| 259 | `pinochle` | util | PASS | 236 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 260 | `pinwheel-pier` | game | PASS | 187 | text | 3 | none | hold:ad | true | cap:time.tick | id-midway-kit | cmd |
| 261 | `pipe-puzzle` | game | PASS | 304 | text | 3 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 262 | `poker-dice` | game | PASS | 119 | text | 8 | touch:tables | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 263 | `poll` | util | PASS | 242 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 264 | `pool-chemistry` | util | PASS | 427 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 265 | `power-cost` | util | PASS | 354 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 266 | `print-fit` | util | PASS | 336 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 267 | `prism-match` | game | PASS | 129 | text | 8 | none | tap | true | empty | id-prism-match | cmd |
| 268 | `prism-quay` | game | PASS | 149 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 269 | `pwm-frequency` | util | PASS | 312 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 270 | `pyramid-sun` | game | PASS | 27 | text | 8 | none | hold:ad | true | empty | - | cmd |
| 271 | `qotd` | util | PASS | 213 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-qotd-api, id-ui-widgets | cmd, graph-exp, hints(form) |
| 272 | `qr` | util | PASS | 219 | semantic | 8 | touch:tools | tap | true | empty | id-qr | cmd, hints(form) |
| 273 | `quarry-four` | game | PASS | 75 | text | 8 | touch:puzzles | hold:ad | true | empty | - | cmd |
| 274 | `quiet-march` | game | PASS | 85 | screen | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 275 | `race-pace-splits` | util | PASS | 362 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-utility-kit | cmd, hints(form) |
| 276 | `rain-diver` | game | PASS | 178 | text | 3 | none | hold:ad | true | cap:time.tick | - | cmd |
| 277 | `rain-harvest-calc` | util | PASS | 335 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 278 | `reading-pace` | util | PASS | 331 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 279 | `recipe-scaler` | util | PASS | 409 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 280 | `recommendations` | util | PASS | 201 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 281 | `reef-rush` | game | PASS | 133 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 282 | `regex-glob-test` | util | PASS | 375 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph | cmd, hints(form) |
| 283 | `rent-affordability` | util | PASS | 421 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 284 | `resistor-code` | util | PASS | 485 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 285 | `reversi` | game | PASS | 181 | text | 8 | none | tap | true | empty | - | cmd |
| 286 | `rhythm-lanes` | game | PASS | 269 | text | 3 | none | tap | false+uber | cap:time.tick | id-rng | cmd |
| 287 | `ribbon-rush` | game | PASS | 217 | text | 3 | none | hold:wasd | true | cap:time.tick | id-midway-kit | cmd |
| 288 | `riichi-mahjong` | game | PASS | 271 | text | 8 | touch:tables | tap | true | empty | id-hash, id-json, id-midway-kit, id-rng | cmd |
| 289 | `river-crossing` | game | PASS | 314 | text | 3 | touch:puzzles | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 290 | `rogue-fov-dungeon` | game | PASS | 205 | text | 8 | none | hold:wasd | true | empty | id-graph, id-live, id-sim-sdk | cmd |
| 291 | `roof-pitch-calc` | util | PASS | 336 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 292 | `rummy-500` | util | PASS | 233 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 293 | `rune-caverns` | game | PASS | 269 | text | 8 | none | hold:wasd | true | empty | id-graph, id-json, id-midway-kit, id-roguelike | cmd |
| 294 | `sale-price` | util | PASS | 353 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 295 | `sand-factory` | game | PASS | 139 | text | 8 | touch:arcade | tap | true | empty | id-utility-kit | cmd |
| 296 | `savings-goal` | util | PASS | 417 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 297 | `screen-dpi-aspect` | util | PASS | 532 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-foundation, id-portions, id-utility-kit | cmd, hints(form) |
| 298 | `seed-germination-planner` | util | PASS | 500 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-calendar-recurrence | cmd, hints(form) |
| 299 | `semver-range` | util | PASS | 474 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-json, id-semver | cmd, hints(form) |
| 300 | `serial-baud-timing` | util | PASS | 430 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 301 | `set-daily` | util | PASS | 213 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 302 | `sheets` | util | PASS | 204 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives | cmd, graph-exp, hints(form) |
| 303 | `shift-hours` | util | PASS | 408 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 304 | `shikaku` | game | PASS | 178 | text | 8 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 305 | `shoe-size-convert` | util | PASS | 345 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 306 | `shogi` | game | PASS | 175 | text | 8 | none | tap | true | empty | - | cmd |
| 307 | `shutter-nine` | game | PASS | 115 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 308 | `skat` | util | PASS | 252 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 309 | `sketch` | util | PASS | 203 | semantic | 8 | touch:tools, commands | tap | true | empty | - | cmd, hints(form) |
| 310 | `sky-courier` | game | PASS | 156 | semantic | 8 | touch:arcade, semantic-fallback | tap | true | empty | - | cmd |
| 311 | `skyscrapers-puzzle` | game | PASS | 127 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 312 | `slipstream-sleds` | game | PASS | 164 | text | 8 | none | tap | true | empty | - | cmd |
| 313 | `slitherlink` | game | PASS | 205 | text | 8 | touch:puzzles | tap | true | empty | - | cmd |
| 314 | `snake-arena` | game | PASS | 152 | text | 8 | none | hold:wasd | true | cap:time.tick | id-graph, id-live, id-sim-sdk | cmd |
| 315 | `snippet-share` | util | PASS | 308 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-hash, id-transclude | cmd, hints(form) |
| 316 | `sokoban` | game | PASS | 263 | text | 8 | touch:puzzles, commands | hold:udlr | true | empty | id-graph, id-midway-kit, id-replay-overlay | cmd |
| 317 | `solar-tilt-planner` | util | PASS | 332 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 318 | `sonar-hunt` | game | PASS | 233 | text | 3 | none | hold:wasd | true | sub:players; cap:players | id-graph, id-hidden-view, id-live, id-sim-sdk | cmd |
| 319 | `sourdough-hydration` | util | PASS | 418 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 320 | `space-invaders` | game | PASS | 307 | screen | 8 | none | tap | false+uber | cap:time.tick | - | cmd |
| 321 | `spades` | util | PASS | 300 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-hash, id-rng | cmd, hints(form) |
| 322 | `spider-solitaire` | util | PASS | 231 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-cards, id-rng | cmd, hints(form) |
| 323 | `sprite-studio` | util | PASS (M10) | 191 | screen | 3 | touch:tools | tap | true | empty | id-sprites | cmd, hints(form) |
| 324 | `ssh-viewer` | util | PASS | 205 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 325 | `stair-stringer` | util | PASS | 347 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 326 | `star-sector-bbs` | game | PASS | 278 | text | 8 | touch:tables | tap | true | empty | id-economy, id-json, id-social, id-star-sector | cmd |
| 327 | `star-swarm` | game | PASS | 310 | screen | 8 | none | tap | false+uber | cap:time.tick | - | cmd |
| 328 | `sticky-didit` | util | PASS | 351 | semantic | 8 | touch:tools | tap | true | sub:notes; cap:notes | id-app-kit, id-app-primitives, id-transclude | cmd, graph-exp, hints(form) |
| 329 | `stitch-row-counter` | util | PASS | 456 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 330 | `stix-slice` | game | PASS | 242 | text | 8 | touch:arcade | tap | true | empty | id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 331 | `street-brawler` | game | PASS | 148 | text | 8 | touch:arcade | tap | true | empty | id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 332 | `study` | util | PASS | 208 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, graph-exp, hints(form) |
| 333 | `stunt-bike-trials` | game | PASS | 120 | text | 8 | touch:arcade | tap | true | cap:time.tick | id-midway-kit, id-rng | cmd |
| 334 | `subnet-cidr` | util | PASS | 367 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph, id-hash | cmd, hints(form) |
| 335 | `sudoku` | game | PASS (M10) | 193 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 336 | `summit-bluff` | game | PASS | 131 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 337 | `summit-dice` | game | PASS | 112 | text | 8 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 338 | `sundial-sprint` | game | PASS | 160 | text | 3 | touch:arcade | tap | true | cap:time.tick | id-midway-kit | cmd |
| 339 | `switchback` | game | PASS | 156 | text | 3 | none | hold:ad | true | cap:time.tick | - | cmd |
| 340 | `tangram` | game | PASS | 111 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 341 | `telnet-viewer` | util | PASS | 215 | semantic | 8 | touch:tools | tap | true | empty | - | cmd, hints(form) |
| 342 | `tempest-tunnel` | game | PASS | 192 | text | 8 | none | hold:ad | true | empty | id-graph, id-live, id-sim-sdk | cmd |
| 343 | `tents-and-trees` | game | PASS | 174 | text | 8 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 344 | `territory` | game | PASS | 375 | screen | 8 | none | hold:hjkl | true | sub:players; cap:players | id-graph, id-sim-sdk | cmd |
| 345 | `tetromino-well` | game | PASS | 207 | text | 8 | touch:arcade | tap | true | empty | id-replay-overlay, id-tetromino | cmd |
| 346 | `text-counter` | util | PASS | 285 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-utility-kit | cmd, hints(form) |
| 347 | `tic-tac-toe` | game | PASS | 183 | text | 8 | none | tap | true | empty | - | cmd |
| 348 | `tidal-abbey` | game | PASS | 38 | text | 8 | none | hold:wasd | true | empty | - | cmd |
| 349 | `tide-lines` | game | PASS | 123 | text | 3 | none | hold:wasd | true | sub:players; cap:players | - | cmd |
| 350 | `tide-merge` | game | PASS | 80 | text | 8 | none | hold:wasd | true | empty | id-midway-kit | cmd |
| 351 | `tile-grout-calc` | util | PASS | 403 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 352 | `timers` | util | PASS | 242 | semantic | 8 | touch:tools | tap | true | cap:result,schedule,schedule.at,schedule.cancel,time.now | id-app-primitives, id-productivity-api | cmd, graph-exp, hints(form) |
| 353 | `tower-defense-grid` | game | PASS | 287 | text | 3 | none | hold:wasd | true | cap:time.tick | id-midway-kit, id-rng | cmd |
| 354 | `traffic-flow-sim` | game | PASS | 186 | text | 3 | touch:puzzles | tap | true | cap:time.tick | - | cmd |
| 355 | `traffic-jam` | game | PASS | 186 | text | 8 | none | tap | true | empty | - | cmd |
| 356 | `trio-drop` | game | PASS | 396 | text | 3 | none | tap | false+uber | cap:other,time.tick | id-app-kit, id-rng | cmd |
| 357 | `trip-cost` | util | PASS | 343 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 358 | `tunnel-digger` | game | PASS | 181 | text | 3 | touch:arcade, commands | hold:wasd | true | cap:bogus,time.tick | - | cmd |
| 359 | `twelve-bridges` | game | PASS | 123 | text | 8 | touch:puzzles | tap | true | empty | id-midway-kit, id-rng | cmd |
| 360 | `twin-banco` | game | PASS | 109 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 361 | `twinstick-arena` | game | PASS | 210 | text | 3 | touch:arcade | tap | false+uber | cap:time.tick | id-rng | cmd |
| 362 | `tyre-size-compare` | util | PASS | 346 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 363 | `unit-price` | util | PASS | 422 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions, id-utility-kit | cmd, hints(form) |
| 364 | `ups-runtime` | util | PASS | 350 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-circuits, id-portions, id-utility-kit | cmd, hints(form) |
| 365 | `url-codec` | util | PASS | 328 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-graph | cmd, hints(form) |
| 366 | `uuid-ulid-inspect` | util | PASS | 333 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 367 | `vault` | util | PASS | 267 | semantic | 8 | touch:tools | tap | hidden+uber | sub:notes; cap:activity.recent,graph.query,hints.suggest,players,search.atlas | id-app-primitives, id-layout, id-qotd-api, id-transclude, id-ui-widgets, id-vault-api | cmd, graph-exp, hints, preview, transclude |
| 368 | `vault-dice` | game | PASS | 199 | text | 8 | none | hold:ad | true | empty | id-midway-kit, id-rng | cmd |
| 369 | `vaultbreak` | game | PASS | 324 | text | 8 | touch:arcade | tap | true | empty | id-json, id-midway-kit, id-pathfinding, id-replay-overlay, id-spatial | cmd |
| 370 | `vector-tank` | game | PASS | 183 | text | 3 | touch:arcade | tap | true | cap:bogus,time.tick | - | cmd |
| 371 | `velvet-twenty-one` | game | PASS | 188 | text | 8 | none | tap | true | empty | id-midway-kit, id-rng | cmd |
| 372 | `volt-vault` | game | PASS | 359 | text | 3 | none | hold:ad | true | empty | id-midway-kit | cmd |
| 373 | `wallpaper-rolls` | util | PASS | 411 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |
| 374 | `whiteboard` | util | PASS | 213 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 375 | `wildfire-spread` | game | PASS | 139 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 376 | `window-tax` | game | PASS | 146 | text | 8 | none | hold:wasd | true | empty | id-midway-kit, id-rng | cmd |
| 377 | `wireguard-planner` | util | PASS | 300 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit | cmd, hints(form) |
| 378 | `wireworld-lab` | game | PASS | 135 | text | 8 | touch:puzzles | tap | true | empty | id-rng | cmd |
| 379 | `word-search` | game | PASS | 171 | text | 8 | touch:tables | tap | true | empty | - | cmd |
| 380 | `workspace-pages` | util | PASS | 389 | semantic | 8 | touch:tools | tap | true | sub:notes; cap:activity.recent,graph.query,hints.suggest,players,search.atlas | id-app-kit, id-app-primitives, id-layout, id-transclude, id-ui-widgets, id-workspace-pages-api | cmd, graph-exp, hints(form) |
| 381 | `yacht` | game | PASS | 231 | text | 8 | none | tap | true | empty | id-rng | cmd |
| 382 | `yarn-yardage-scaler` | util | PASS | 358 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-portions | cmd, hints(form) |

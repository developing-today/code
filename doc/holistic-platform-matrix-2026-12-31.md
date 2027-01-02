# Holistic Platform Integration Matrix (2026-12-31)

- **Generator**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --write`
- **Verify**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --check`
- **Source of truth**: 100% deterministic mechanical scan of tracked repository files (`pkgs/id/apps/`, `pkgs/id/packages/`, `pkgs/id/crates/id-caps/src/world_caps/{catalog,client}.rs`, `pkgs/id-explorer/{player,src,store}/`, `check-static-caps.py --json`, `roc_app_ux_conformance.py --check --json`).

## 1. Executive Summary & Live Verified Metrics

| Metric | Live Value | Notes |
|---|---:|---|
| **Total app directories (`pkgs/id/apps/`)** | **393** | 228 games + 163 utilities + 2 non-Roc `local-service` (+ `notes-wall` tutorial = **394** cataloged apps in `app-metadata.json`) |
| **Roc apps with inline `expect` suites** | **391 / 391** | **19,384** tracked `expect` assertions across `core/*.roc` & `game/*.roc` |
| **UX conformance (`roc_app_ux_conformance.py`)** | **exit `0`** | `ok: true` — `0/60` missing pause, `0` missing legend, `0` missing help, `0` missing reset |
| **Registered capabilities (`id-caps`)** | **112** | `110` host (`PRODUCTION_CATALOG_ENTRIES`) + `2` client (`CLIENT_CATALOG_ENTRIES`) |
| **Unregistered static capabilities** | **0** | `check-static-caps.py --json` exit `0` (`22` explicitly allowlisted) |
| **Live-captured store media (`app-metadata.json`)** | **394 / 394** | `394` PNG, `394` GIF, `394` `+faststart` H.264 MP4, `394`/`394`/`394` `{32,64,128}` tiers |
| **Touch adapter: `tools.mjs`** | **164** | All 163/163 utilities have tailored `touch:tools` screens (+ non-app entry: `notes-wall`) |
| **Touch adapter: `arcade.mjs`** | **43** | Hand-built arcade touch screens |
| **Touch adapter: `puzzles.mjs`** | **33** | Hand-built puzzle touch screens |
| **Touch adapter: `tables.mjs`** | **24** | Card, board, and table game touch screens |
| **Touch adapter: `semantic-fallback.mjs`** | **2** | `mini-crossword, sky-courier` |
| **`commands.mjs` referenced IDs** | **18** | `basalt-borough, bubble-keep, burrow, cells, chip8, chomper-maze, cloud-cobbler, colony, gravity-flip, hex-pulse, mind-map, mirror-vault, orbit, signal-circuit, sketch, sokoban, tunnel-digger, well-plunge` |
| **Games with hand-built `touch/*.mjs` screen** | **99 / 228** | Remaining without hand-built `touch/*.mjs`: **129** (129 `none`, 0 `commands`-only) |
| **Utilities with hand-built `touch/*.mjs` screen** | **163 / 163** | Remaining without hand-built `touch/*.mjs`: **0** |
| **Hold / continuous-stick enabled (`hold.mjs`)** | **100** | Includes `toggle:x` for `cave-copter` |
| **Apps with non-empty `wants` subs/caps in Roc** | **89** | Extracted from `core/*.roc` / `game/*.roc` JSON literals |
| **Apps importing shared `pkgs/id/packages/*`** | **385** | Extracted from `main.roc` package paths |
| **Total pure-Roc packages (`pkgs/id/packages/`)** | **86** | Includes **8/8** shared app libraries (`id-app-primitives`, `id-transclude`, 6 `id-*-api`) |
| **`id-sprites/Gallery.roc` present** | **YES** | `819782` bytes (refreshed by `ensure-gallery.sh` / `run_roc_tests_preflight.sh`) |
| **Non-Roc bridge (`non-roc-bridge.mjs`)** | **YES** | Covers `atlas-notes` (34 CLI cmds) and `meeting-planner` (8 CLI cmds) |
| **CHIP-8 verified cartridges (`manifest.json`)** | **76** | Verified via `import_chip8_archive.py --verify`; 0 raw ROM edits |
| **VM & Cartridge GitHub issues filed & enqueued** | **4** | `#35852`–`#35855` (`OPEN`, live-enqueued in `repo-queue` as `task_id=29749`–`29752`) |

## 2. Capabilities, Turn-Loop Dispatch, Dynamic Caps (§7) & Static-Cap Check

- **Catalog totals (`pkgs/id/crates/id-caps/src/world_caps/{catalog,client}.rs`)**: `110` host (`PRODUCTION_CATALOG_ENTRIES`: `97` runtime = `85` Request + `11` Subscription + `1` Event; `13` `PlatformModule`; `37` Included + `73` Excluded) + `2` client (`CLIENT_CATALOG_ENTRIES`) = **`112` total**.
- **Graph, Hints, Activity, Atlas & Terminal Providers**:
  - Graph/search `Request`: `graph.get`, `graph.query`, `hints.suggest`, `activity.recent`, `search.atlas` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`).
  - Graph/social `Subscription`: `boards`, `feed`, `issues`, `media`, `notes` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`) and `chat` (`RequiredScope::ChatRead`, `CLASS_CHAT_READ`).
  - Terminal `Request`: `terminal.sandboxed` and `terminal.direct` (consent-gated via `world_caps.rs` / `requests.rs`, classified in `purity.rs`, and enforced by `wants_protocol_*` contracts).
- **Live `WorldActor::execute` dispatch & `GraphIndexAtlasBackend` (`pkgs/id/crates/id-worlds/src/world/actor/execution/requests.rs`, `world_native/graph_services.rs`, `world_hub.rs`)**:
  - Routes `"graph.query" | "hints.suggest" | "activity.recent" | "search.atlas"` through `dispatch_host_graph_request` when `WorldActor.graph_services` is mounted; `WorldHub` mounts `OwnedGraphHostServices` with `GraphIndexAtlasBackend` over `id-store::GraphIndex` via `OnceCell`.
  - `graph.get` dispatches via `world_native::graph_dispatch`.
- **Dynamic capabilities (`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` §7)**:
  - Uncataloged/dynamic provider names fail closed across `purity.rs`, `factory_discreetness.rs`, and `composition_purity.rs`.
  - Structured delegation uses `CreationCap`, `AgentDelegation`, `TaskDelegation`, `WorldScopes::allows_effect`, and `grant_on_use`.
- **Static-cap registration check (`pkgs/id/scripts/check-static-caps.py`)**:
  - Live dual-root run (`pkgs/id` + `pkgs/id-explorer`): `python3 -I pkgs/id/scripts/check-static-caps.py --json` → exit **`0`**, `112` registered, `22` allowlisted, `0` unregistered.
  - Supports repeatable `--root PATH` and `--catalog-root PATH`; exit contract: `0` clean, `1` unregistered caps with `file:line` + coverage/registration/security guidance, `2` usage error (strict `#3352` CLI parsing).
  - Enforced in Rust via `pkgs/id/crates/id-caps/tests/static_caps_registered_contract.rs`.

## 3. Universal `Cmd` Uber Terminal, Transport, Auto-Hints, Mini Previews & Content Transposition (`@ref` Daily SHA)

| Subsystem | Primary Files | Live Presence | Key Behavior |
|---|---|---|---|
| **Quake-Style `Cmd` Uber Terminal** | `player/default-controls.mjs`, `player/player.mjs`, `player/player.css`, `super/main.mjs` | `YES` | Persistent `#uber-cmd-toggle` (`Cmd`) button mounted globally in Player and in-Super; tabs cover commands, apps, chat/DM, forums, notifications, activity, graph, and settings; `isTerminalHotkey(event)`. |
| **Browser↔Host Graph & Atlas Transport** | `pkgs/id-explorer/src/graph.mjs`, `player/graph-client.mjs`, `player/graph-sync.mjs` | `YES` | `GET /try/graph/api?op=hints\|query\|activity\|atlas`; `op=atlas` proxies through `atlasSearchResponse` when authenticated + door configured, falls back to `env.GRAPH` directory index, or degrades honestly to `available: false`. |
| **Context-Specific Auto-Hints** | `player/auto-hints.mjs`, `vault.mjs`, `notebook.mjs`, `graph-explorer.mjs`, `touch/tool-form.mjs`, `player.mjs` | `YES` | Triggers on `[[` (`wikilink`) and `@ref(` (`atref`); merges local records + async `graph-client.mjs` suggestions; guards minimal DOM mocks without `appendChild`. |
| **Mini Link Previews** | `player/link-preview.mjs`, `player/graph-explorer.css`, `player/player.mjs` | `YES` | Hover/focus/click `.id-link-preview` popover wired into `vault`, `notebook`, and `renderSurface()` document/knowledge/social surfaces containing `[[...]]` or `@ref(...)`, with `Open` / `Pin Snapshot` / `Inspect in Graph` actions. |
| **Content Transposition (`@ref` Daily SHA)** | `pkgs/id/packages/id-transclude/Transclude.roc`, `player/transclude.mjs` | `YES` | Parses `@ref(target="...", k="v")`, `[[target]]`, `![[target]]` with cycle/depth guards. Two-mode editing: `Template` (re-instantiates with new day digest on reopen) vs `Pinned` (freezes resolved `target_sha` + args). Both Roc (`Blake3.hash_str`) and JS (`graph/blake3.mjs` `blake3Hex`) use identical BLAKE3-256 digests. |

## 4. Two-Tier Public/Private Shared App Libraries (Conformance-Ready)

Apps never import each other horizontally (`../../apps/`); all shared logic lives under `pkgs/id/packages/` with zero host FFI. All 8 shared app libraries include `README.md` + `tests/package.roc` + `tests/Consumer.roc` conformance fixtures and are wired into `pkgs/id/scripts/roc-test.sh` and `test_roc_package_modules.py`.

| Package | Tier | Present on Disk | Conformance Fixture | Tracked `expect`s | Role |
|---|---|---|---|---:|---|
| `id-app-primitives` | Common internal helper | YES | YES | 33 | `canonical_app_id`, `canonical_uri`, `parse_uri`, `hash_seed`, `normalize_slug`, `extract_refs`, `OptionalCap`, `Cohort` |
| `id-transclude` | Common internal helper | YES | YES | 25 | Parses `@ref(...)` / `[[...]]` / `![[...]]`, BLAKE3 canonical manifest `instantiation_sha`, `Template`/`Pinned` modes, cycle checks |
| `id-qotd-api` | Public domain API | YES | YES | 8 | `daily_index`, `to_uri`, `make_ref`, `to_transclude_ref`, `to_hint` |
| `id-vault-api` | Public domain API | YES | YES | 7 | `note_uri`, `wikilink`, `embed_link`, `parse_note_ref` (accepts `id.obsidian/v1:note:...`), `to_hint` |
| `id-issue-board-api` | Public domain API | YES | YES | 6 | `Status`, `issue_uri`, `board_uri`, `parse_issue_ref` (accepts `id.jira/v1:issue:...`), `to_hint` |
| `id-workspace-pages-api` | Public domain API | YES | YES | 6 | `page_uri`, `block_uri`, `tree_uri`, `parse_page_ref` (accepts `id.notion/v1:page:...`), `to_hint` |
| `id-social-api` | Public domain API | YES | YES | 8 | Unified `Forums`/`Microblog`/`Irc`/`PhotoFeed` contract with legacy alias parsing (`phpbb`, `twitter`, `instagram`) |
| `id-productivity-api` | Public domain API | YES | YES | 7 | Unified `Contacts`/`Bookmarks`/`Checklist`/`Timers`/`CalPersonal` contract |

## 5. Non-Roc App Integration

Both `local-service` apps are integrated into the universal bridge (`pkgs/id-explorer/player/non-roc-bridge.mjs`) and listed in `UBER_NAV_ITEMS` (`pkgs/id-explorer/player/default-controls.mjs`):

- **`atlas-notes`** (`Atlas Notes`): `34` CLI commands in `app.toml`, HTTP route `/atlas-notes`, bridge status `non-roc-bridge`.
- **`meeting-planner`** (`Meeting Planner`): `8` CLI commands in `app.toml`, HTTP route `/meeting-planner`, bridge status `non-roc-bridge`.
  - `atlas-notes`: `ATLAS_NOTES_CLI_COMMANDS` (34 commands), `ATLAS_NOTES_BRIDGE` (`graph`/`hints`/`cite`/`resolve`).
  - `meeting-planner`: `MEETING_PLANNER_CLI_COMMANDS` (8 commands), `MEETING_PLANNER_BRIDGE` (`json-date-selection/v1` envelope helpers).

## 6. VM & Cartridge Integration GitHub Issues

Filed on `developing-today/code` with zero raw cartridge edits and live-enqueued in `repo-queue` (`task_id=29749`–`29752`):

| Issue | URL | Labels | Queue Task | Title |
|---:|---|---|---:|---|
| **#35852** | https://github.com/developing-today/code/issues/35852 | `kind/feature`, `rust` | `29749` | `feat(id-worlds): run or verify startup ABI/dialect/codec version checks for native x64musl workers` |
| **#35853** | https://github.com/developing-today/code/issues/35853 | `kind/feature`, `enhancement` | `29750` | `feat(chip8): host-side cartridge metadata & overlay envelope for immutable hash-verified ROMs` |
| **#35854** | https://github.com/developing-today/code/issues/35854 | `kind/feature`, `rust` | `29751` | `feat(id-worlds): optional host-side capability/transclusion extension opcode beyond OP_GRAPH_RESULT` |
| **#35855** | https://github.com/developing-today/code/issues/35855 | `kind/feature`, `rust` | `29752` | `feat(id-caps): opt-in strict unknown-key diagnostics and warning mode for parse_wants` |

## 7. Post-Phase-6 Live Verification & Honest Platform Notes

1. **Games without hand-built `touch/*.mjs` screens (129 / 228)**: Most of these games use dedicated visual renderers (`club/gallery.mjs`, `club/grid-canvas.mjs`, `club/classics.mjs`, `club/rhythm.mjs`, `scene-canvas.mjs`) plus universal `default-controls.mjs` / hold-stick support; all 163/163 utilities have tailored `touch:tools` screens.
2. **UX conformance (`roc_app_ux_conformance.py --check --json` exit `0`)**: `ok: true` — `realtime_games_missing_pause` is **0 / 60** (all 15 legacy baseline games upgraded in Phase 4), `realtime_games_missing_legend` is **0**, `non_games_missing_help` is **0**, and `non_games_missing_reset` is **0**.
3. **Live-captured media & progressive tiers**: `394/394` cataloged apps (`391` `pkgs/id/apps/*` Roc + `2` `local-service` + `notes-wall`) have live-captured PNG screenshots, `394` animated GIFs, `394` `+faststart` H.264 MP4s, and `394`/`394`/`394` `{32, 64, 128}` progressive cabinet tiers.
4. **VM & CHIP-8 archive verification**: `pkgs/id/apps/chip8/scripts/import_chip8_archive.py --verify` passes **76/76** approved cartridges with zero raw ROM edits; `#35852`–`#35855` are open and live-enqueued in `repo-queue` (`task_id=29749`–`29752`).
5. **Android Gradle & `id-maven-mirror`**: The live `id-maven-mirror` Cloudflare Worker + R2 backup (`b25d6e67-4ec0-435d-824c-4ed2065b036b`) serves AGP/Kotlin/Gradle artifacts without Maven Central HTTP 429 rate-limits, unblocking Android `:launchpad:testDebugUnitTest` execution.
6. **Shared Roc package conformance receipts**: All 8 shared pure-Roc packages include `tests/{package,Consumer}.roc` and pass `roc test`; `roc_package_conformance.py record` runs on a clean committed checkout per `CONFORMANCE.md`.
7. **Container environment notes**: `pkgs/id-explorer/node_modules` is installed for full Node test execution; `id-native-shell` remains gated on host `wayland-client.pc` headers on headless Linux containers.

## 8. Complete 1-by-1 App Verification Matrix (393 Apps)

Columns: `#` · `ID` · `Type` · `Test Surface` · `Expects` · `Surface` · `Plats` · `Adapter` · `Hold` · `Line` · `Wants / Caps` · `Pkg Imports` · `Platform Wiring`

_Note: `Wants / Caps` scans raw JSON cap/subscribe literals across `core/*.roc` and `game/*.roc`, so inline `expect` test fixtures (e.g., `bellhop-peak`'s negative test `"nope"`) appear alongside live `wants` declarations._

| # | ID | Type | Test Surface | Expects | Surface | Plats | Adapter | Hold | Line | Wants / Caps | Pkg Imports | Platform Wiring |
|---:|---|---|---|---:|---|---:|---|---|---|---|---|---|
| 1 | `abyss-ledger` | game | ROC_EXPECTS | 22 | text | 8 | none | tap | true | empty | id-app-primitives, id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 2 | `akari-lightup` | game | ROC_EXPECTS | 28 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 3 | `anagram-arena` | game | ROC_EXPECTS | 37 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-rng | cmd |
| 4 | `ant-colony-sim` | game | ROC_EXPECTS | 60 | text | 8 | touch:arcade | tap | false+uber | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 5 | `apex-chrono` | game | ROC_EXPECTS | 7 | text | 8 | none | tap | true | empty | - | cmd |
| 6 | `aquarium-stocking` | util | ROC_EXPECTS | 35 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 7 | `arc-sling` | game | ROC_EXPECTS | 59 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 8 | `archivists-conspiracy` | game | ROC_EXPECTS | 40 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-archivists-conspiracy, id-json | cmd |
| 9 | `artillery-wind` | game | ROC_EXPECTS | 34 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 10 | `asteroids` | game | ROC_EXPECTS | 32 | screen | 8 | none | tap | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-rng, id-sim-sdk | cmd |
| 11 | `atc-sequencing` | game | ROC_EXPECTS | 36 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 12 | `atlas-notes` | local-svc | NON_ROC | - | - | 0 | non-roc-bridge | n/a | n/a | local-svc | - | cmd, bridge |
| 13 | `aurora-reach` | util | ROC_EXPECTS | 45 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-portions | cmd, hints(form) |
| 14 | `awg-wire-drop` | util | ROC_EXPECTS | 50 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 15 | `axiom-blocks` | game | ROC_EXPECTS | 39 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-axiom-rules, id-json, id-replay-overlay | cmd |
| 16 | `backgammon` | game | ROC_EXPECTS | 95 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-rng | cmd |
| 17 | `basalt-borough` | game | ROC_EXPECTS | 115 | text | 8 | touch:puzzles, commands | hold:wasd | true | empty | id-app-primitives, id-graph, id-sim-sdk | cmd |
| 18 | `base-encoding-inspect` | util | ROC_EXPECTS | 51 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-encoding | cmd, hints(form) |
| 19 | `bastion-turn` | game | ROC_EXPECTS | 53 | text | 8 | touch:arcade | hold:wasd | true | empty | id-app-primitives, id-bastion-turn, id-roguelike | cmd |
| 20 | `battery-pack-calc` | util | ROC_EXPECTS | 244 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 21 | `battleship` | util | ROC_EXPECTS | 79 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-hash, id-hidden-view, id-rng | cmd, hints(form) |
| 22 | `beat-cascade` | game | ROC_EXPECTS | 5 | text | 8 | none | tap | true | empty | - | cmd |
| 23 | `bellhop-peak` | game | ROC_EXPECTS | 29 | text | 8 | none | hold:ad | true | cap:nope,subscription,time.tick | id-app-primitives | cmd |
| 24 | `berzerk-rooms` | game | ROC_EXPECTS | 29 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 25 | `bill-split` | util | ROC_EXPECTS | 42 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 26 | `binairo` | game | ROC_EXPECTS | 35 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit | cmd |
| 27 | `bloodline-ascent` | game | ROC_EXPECTS | 59 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-json, id-midway-kit, id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 28 | `body-metrics-calc` | util | ROC_EXPECTS | 73 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 29 | `boids-flock` | game | ROC_EXPECTS | 43 | text | 8 | touch:puzzles | tap | true | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 30 | `bomber-arena` | game | ROC_EXPECTS | 48 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 31 | `bookmarks` | util | ROC_EXPECTS | 60 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-productivity-api | cmd, hints(form) |
| 32 | `brass-darts` | game | ROC_EXPECTS | 82 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 33 | `brass-lantern-if` | game | ROC_EXPECTS | 54 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-brass-lantern | cmd |
| 34 | `bricks` | game | ROC_EXPECTS | 70 | text | 8 | none | tap | false+uber | cap:nope,subscription,time.tick | id-app-primitives, id-rng | cmd |
| 35 | `bridge` | util | ROC_EXPECTS | 31 | text | 8 | touch:tools | tap | true | empty | id-app-primitives, id-cards, id-hash, id-hidden-view, id-rng | cmd, hints(form) |
| 36 | `bridge-builder` | game | ROC_EXPECTS | 46 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 37 | `btu-sizing` | util | ROC_EXPECTS | 30 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 38 | `bubble-keep` | game | ROC_EXPECTS | 51 | screen | 8 | touch:arcade, commands | hold:custom | false+uber | cap:subscription | id-app-primitives, id-rng | cmd |
| 39 | `bulls-and-cows` | game | ROC_EXPECTS | 62 | text | 8 | touch:tables | tap | true | empty | id-app-primitives | cmd |
| 40 | `burrow` | game | ROC_EXPECTS | 110 | screen | 8 | touch:arcade, commands | hold:custom | true | empty | id-app-primitives, id-graph, id-sim-sdk | cmd |
| 41 | `burrow-bell` | game | ROC_EXPECTS | 104 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 42 | `cage-sudoku` | game | ROC_EXPECTS | 48 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-cage-sudoku, id-midway-kit | cmd |
| 43 | `cairn` | game | ROC_EXPECTS | 53 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 44 | `cal-personal` | util | ROC_EXPECTS | 145 | semantic | 8 | touch:tools | tap | true | cap:result,schedule,schedule.at,schedule.cancel,time.now | id-app-primitives, id-calendar-recurrence, id-productivity-api | cmd, hints(form) |
| 45 | `cal-shared` | util | ROC_EXPECTS | 49 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-calendar-recurrence, id-sync, id-transclude | cmd, hints(form) |
| 46 | `calc-basic` | util | ROC_EXPECTS | 103 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 47 | `calc-graph` | util | ROC_EXPECTS | 93 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 48 | `calc-prog` | util | ROC_EXPECTS | 69 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 49 | `calc-sci-rpn` | util | ROC_EXPECTS | 134 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 50 | `calc-units-fx` | util | ROC_EXPECTS | 128 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 51 | `canasta` | game | ROC_EXPECTS | 16 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 52 | `canopy-courier` | game | ROC_EXPECTS | 31 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 53 | `capacitor-code` | util | ROC_EXPECTS | 27 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 54 | `cart-runner` | game | ROC_EXPECTS | 22 | text | 8 | none | tap | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-midway-kit, id-rng | cmd |
| 55 | `case-slug-convert` | util | ROC_EXPECTS | 73 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-text-tools, id-utility-kit | cmd, hints(form) |
| 56 | `cave-copter` | game | ROC_EXPECTS | 34 | text | 8 | none | toggle:x | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 57 | `cells` | game | ROC_EXPECTS | 54 | screen | 8 | touch:puzzles, commands | tap | true | empty | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 58 | `centipede-trail` | game | ROC_EXPECTS | 41 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 59 | `chain-blobs` | game | ROC_EXPECTS | 55 | text | 8 | touch:arcade | hold:wasd | true | empty | id-app-primitives, id-json, id-replay-overlay, id-rng | cmd |
| 60 | `checkers` | game | ROC_EXPECTS | 115 | screen | 8 | none | hold:wasd | true | sub:players; cap:players,subscription,time.tick | id-app-primitives | cmd |
| 61 | `checklist` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives, id-calendar-recurrence, id-productivity-api, id-sync | cmd, hints(form) |
| 62 | `chess` | game | ROC_EXPECTS | 133 | screen | 8 | none | hold:wasd | true | sub:players; cap:players,subscription,time.tick | id-app-primitives | cmd |
| 63 | `chip8` | game | ROC_EXPECTS | 31 | screen | 8 | touch:arcade, commands | tap | true | empty | id-rng | cmd |
| 64 | `chmod-bitmask` | util | ROC_EXPECTS | 30 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-utility-kit | cmd, hints(form) |
| 65 | `chomper-maze` | game | ROC_EXPECTS | 47 | text | 8 | touch:arcade, commands | hold:wasd | true | empty | id-app-primitives, id-chomper-maze, id-replay-overlay | cmd |
| 66 | `chord-scale-finder` | util | ROC_EXPECTS | 118 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 67 | `cistern-keep` | game | ROC_EXPECTS | 48 | text | 8 | none | hold:wasd | true | cap:time.tick | id-app-primitives | cmd |
| 68 | `citadel-duel` | game | ROC_EXPECTS | 6 | text | 8 | none | tap | true | empty | - | cmd |
| 69 | `citadel-race` | game | ROC_EXPECTS | 17 | text | 8 | none | hold:ad | true | empty | id-app-primitives | cmd |
| 70 | `cloud-cobbler` | game | ROC_EXPECTS | 80 | screen | 8 | touch:arcade, commands | tap | true | empty | id-app-primitives | cmd |
| 71 | `codenames` | util | ROC_EXPECTS | 34 | text | 8 | touch:tools | tap | true | empty | id-app-primitives, id-cards, id-hash, id-hidden-view, id-rng | cmd, hints(form) |
| 72 | `coffee-brew-ratio` | util | ROC_EXPECTS | 24 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 73 | `colony` | game | ROC_EXPECTS | 86 | screen | 8 | touch:puzzles, commands | hold:custom | true | empty | id-app-primitives, id-graph, id-sim-sdk | cmd |
| 74 | `color-contrast-palette` | util | ROC_EXPECTS | 140 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 75 | `combo-forge` | game | ROC_EXPECTS | 6 | text | 8 | none | tap | true | empty | - | cmd |
| 76 | `comet-rally` | game | ROC_EXPECTS | 55 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-json, id-midway-kit, id-replay-overlay | cmd |
| 77 | `compass-flip` | game | ROC_EXPECTS | 13 | text | 8 | none | hold:ad | true | empty | id-app-primitives | cmd |
| 78 | `compost-ratio` | util | ROC_EXPECTS | 21 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-ratio-recipe, id-utility-kit | cmd, hints(form) |
| 79 | `compound-growth` | util | ROC_EXPECTS | 87 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 80 | `concrete-gravel-calc` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 81 | `connect-four` | game | ROC_EXPECTS | 105 | text | 8 | none | tap | true | empty | id-app-primitives, id-graph, id-sim-sdk | cmd |
| 82 | `contacts` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-productivity-api | cmd, hints(form) |
| 83 | `copper-current` | game | ROC_EXPECTS | 68 | screen | 8 | touch:arcade | tap | true | empty | id-app-primitives | cmd |
| 84 | `coral-casino` | game | ROC_EXPECTS | 45 | text | 8 | none | tap | true | empty | id-app-primitives, id-cards, id-midway-kit, id-rng | cmd |
| 85 | `core-arena` | game | ROC_EXPECTS | 62 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-foundation, id-replay-overlay, id-roguelike | cmd |
| 86 | `core-graph` | util | ROC_EXPECTS | 24 | semantic | 8 | touch:tools | tap | true | cap:result | id-app-kit, id-app-primitives, id-graph, id-transclude | cmd, hints(form) |
| 87 | `crank-castle` | game | ROC_EXPECTS | 101 | text | 8 | none | hold:adjl | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 88 | `craps` | game | ROC_EXPECTS | 42 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 89 | `crest-tricks` | game | ROC_EXPECTS | 54 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-cards, id-midway-kit | cmd |
| 90 | `cribbage` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hash, id-rng | cmd, hints(form) |
| 91 | `cron-explain` | util | ROC_EXPECTS | 51 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph | cmd, hints(form) |
| 92 | `crown-crossing` | game | ROC_EXPECTS | 52 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 93 | `cryptogram` | game | ROC_EXPECTS | 38 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-rng | cmd |
| 94 | `cube-drills` | game | ROC_EXPECTS | 37 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 95 | `daily-lexicon` | game | ROC_EXPECTS | 59 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-daily-lexicon, id-json, id-replay-overlay | cmd |
| 96 | `data-schema-format` | util | ROC_EXPECTS | 81 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 97 | `date-business-days` | util | ROC_EXPECTS | 147 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 98 | `deck-delver` | game | ROC_EXPECTS | 77 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-economy, id-roguelike, id-rpg-core | cmd |
| 99 | `decks` | util | ROC_EXPECTS | 19 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 100 | `default-view` | util | ROC_EXPECTS | 16 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout, id-qotd-api | cmd, hints(form) |
| 101 | `defender-scroll` | game | ROC_EXPECTS | 34 | text | 8 | none | hold:wasd | false+uber | cap:subscription,time.tick | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 102 | `delta-works` | game | ROC_EXPECTS | 37 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 103 | `dice-notation-lab` | util | ROC_EXPECTS | 139 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 104 | `diff-patch-view` | util | ROC_EXPECTS | 65 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 105 | `diplomacy-at-dawn` | game | ROC_EXPECTS | 54 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-economy, id-json, id-midway-kit, id-social | cmd |
| 106 | `dipole-antenna` | util | ROC_EXPECTS | 64 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 107 | `dockyard-dash` | game | ROC_EXPECTS | 85 | text | 8 | none | hold:adjl | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 108 | `docs-viewer` | util | ROC_EXPECTS | 17 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-pdf | cmd, hints(form) |
| 109 | `domino-docks` | game | ROC_EXPECTS | 16 | text | 8 | none | hold:ad | true | empty | id-app-primitives | cmd |
| 110 | `domino-topple` | game | ROC_EXPECTS | 74 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 111 | `dragon-inn-door` | game | ROC_EXPECTS | 58 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-dragon-inn, id-economy, id-json, id-midway-kit, id-rpg-core | cmd |
| 112 | `drift-salvage` | game | ROC_EXPECTS | 40 | text | 8 | touch:arcade | tap | true | cap:bogus,subscription,time.tick | id-app-primitives | cmd |
| 113 | `drive-time` | util | ROC_EXPECTS | 50 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 114 | `echo-bats` | game | ROC_EXPECTS | 35 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 115 | `echo-spire` | game | ROC_EXPECTS | 37 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 116 | `eight-queens` | game | ROC_EXPECTS | 49 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 117 | `eights` | game | ROC_EXPECTS | 107 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-hash, id-hidden-view, id-rng | cmd |
| 118 | `elevator-dispatch` | game | ROC_EXPECTS | 37 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 119 | `ember-engine-idle` | game | ROC_EXPECTS | 53 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-economy, id-ember-engine, id-json | cmd |
| 120 | `ember-quest` | game | ROC_EXPECTS | 50 | screen | 8 | none | tap | false+uber | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 121 | `emberhold` | game | ROC_EXPECTS | 67 | text | 8 | none | hold:wasd | true | cap:time.tick | id-app-primitives | cmd |
| 122 | `env-config-audit` | util | ROC_EXPECTS | 49 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 123 | `epidemic-grid` | game | ROC_EXPECTS | 38 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 124 | `epoch-time-convert` | util | ROC_EXPECTS | 165 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 125 | `euchre-table` | game | ROC_EXPECTS | 36 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-cards, id-midway-kit | cmd |
| 126 | `ev-charging-planner` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-circuits, id-portions, id-utility-kit | cmd, hints(form) |
| 127 | `falling-sand-lab` | game | ROC_EXPECTS | 42 | text | 8 | touch:puzzles | tap | true | cap:subscription,time.tick | id-app-primitives, id-graph | cmd |
| 128 | `farkle` | game | ROC_EXPECTS | 67 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-rng | cmd |
| 129 | `faultline` | game | ROC_EXPECTS | 87 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 130 | `fence-post-calc` | util | ROC_EXPECTS | 46 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 131 | `fifteen-puzzle` | util | ROC_EXPECTS | 28 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 132 | `file-drop-share` | util | ROC_EXPECTS | 44 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-qr | cmd, hints(form) |
| 133 | `file-explorer` | util | ROC_EXPECTS | 20 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout | cmd, hints(form) |
| 134 | `fillomino` | game | ROC_EXPECTS | 48 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 135 | `fish-tank-sim` | game | ROC_EXPECTS | 27 | text | 8 | none | hold:ad | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 136 | `fleet-five` | game | ROC_EXPECTS | 53 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit | cmd |
| 137 | `floor-pack` | util | ROC_EXPECTS | 55 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 138 | `focus-blocks` | util | ROC_EXPECTS | 23 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 139 | `forums` | util | ROC_EXPECTS | 23 | semantic | 8 | touch:tools | tap | true | sub:boards; cap:players,subscription | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, hints(form) |
| 140 | `frame-mitre-calc` | util | ROC_EXPECTS | 38 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 141 | `freecell` | util | ROC_EXPECTS | 29 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 142 | `futoshiki` | util | ROC_EXPECTS | 24 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 143 | `galley-rush` | game | ROC_EXPECTS | 36 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives | cmd |
| 144 | `gauntlet-crawl` | game | ROC_EXPECTS | 48 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 145 | `gear-pulley-ratio` | util | ROC_EXPECTS | 59 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 146 | `gemini-viewer` | util | ROC_EXPECTS | 22 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 147 | `ghost-armada` | game | ROC_EXPECTS | 50 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-json, id-midway-kit, id-replay-overlay, id-spatial | cmd |
| 148 | `gilded-draw` | game | ROC_EXPECTS | 36 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 149 | `gin-rummy` | util | ROC_EXPECTS | 31 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 150 | `girder-climb` | game | ROC_EXPECTS | 56 | text | 8 | none | tap | true | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 151 | `glass-orchard` | game | ROC_EXPECTS | 44 | text | 8 | none | hold:wasd | true | sub:players; cap:players,subscription | id-app-primitives | cmd |
| 152 | `glimmer-otter` | game | ROC_EXPECTS | 117 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 153 | `go` | game | ROC_EXPECTS | 49 | text | 8 | touch:tables | tap | true | empty | id-app-primitives | cmd |
| 154 | `gopher-viewer` | util | ROC_EXPECTS | 29 | semantic | 8 | touch:tools | tap | true | cap:net,net.connect,net.send,result | id-app-primitives | cmd, hints(form) |
| 155 | `grade-gpa-calc` | util | ROC_EXPECTS | 28 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-portions, id-utility-kit | cmd, hints(form) |
| 156 | `graph-explorer` | util | ROC_EXPECTS | 18 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints |
| 157 | `gravity-flip` | game | ROC_EXPECTS | 31 | text | 8 | touch:arcade, commands | hold:ad | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 158 | `gravity-slalom` | game | ROC_EXPECTS | 42 | text | 8 | touch:puzzles | tap | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 159 | `guildhall-frontier` | game | ROC_EXPECTS | 25 | text | 8 | touch:tables | tap | true | sub:chat,players; cap:players,subscription | id-app-primitives, id-economy, id-rpg-core, id-social | cmd |
| 160 | `hanabi` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-hidden-view, id-rng | cmd, hints(form) |
| 161 | `harbor-auction` | game | ROC_EXPECTS | 42 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-cards, id-midway-kit, id-rng | cmd |
| 162 | `harbor-hex` | game | ROC_EXPECTS | 56 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 163 | `hash-checksum` | util | ROC_EXPECTS | 45 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 164 | `hashi-bridges` | game | ROC_EXPECTS | 29 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 165 | `hearts` | util | ROC_EXPECTS | 36 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hash, id-hidden-view, id-rng | cmd, hints(form) |
| 166 | `heirloom-bazaar` | game | ROC_EXPECTS | 42 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-economy, id-json, id-midway-kit, id-rpg-core, id-social | cmd |
| 167 | `hex-minesweeper` | game | ROC_EXPECTS | 32 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 168 | `hex-pulse` | game | ROC_EXPECTS | 30 | text | 8 | touch:arcade, commands | hold:wasd | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 169 | `hex-tactics` | game | ROC_EXPECTS | 50 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-graph, id-midway-kit, id-rng | cmd |
| 170 | `hitori` | game | ROC_EXPECTS | 35 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 171 | `hnefatafl` | game | ROC_EXPECTS | 47 | screen | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 172 | `holdem` | util | ROC_EXPECTS | 33 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hash, id-rng | cmd, hints(form) |
| 173 | `honey-run` | game | ROC_EXPECTS | 55 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 174 | `horde-survival` | game | ROC_EXPECTS | 31 | text | 8 | touch:arcade | tap | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 175 | `horde-vanguard` | game | ROC_EXPECTS | 55 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 176 | `html-viewer` | util | ROC_EXPECTS | 18 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 177 | `http-request-craft` | util | ROC_EXPECTS | 56 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 178 | `http-status-ref` | util | ROC_EXPECTS | 99 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 179 | `hyperfold-maze` | game | ROC_EXPECTS | 6 | text | 8 | none | tap | true | empty | - | cmd |
| 180 | `ice-crown` | game | ROC_EXPECTS | 15 | text | 8 | none | hold:ad | true | empty | id-app-primitives | cmd |
| 181 | `image-viewer` | util | ROC_EXPECTS | 18 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 182 | `irc` | util | ROC_EXPECTS | 16 | semantic | 8 | touch:tools | tap | true | sub:chat.history,players; cap:players,subscription | id-app-primitives, id-layout, id-social-api, id-transclude | cmd, hints(form) |
| 183 | `issue-board` | util | ROC_EXPECTS | 20 | semantic | 8 | touch:tools | tap | true | sub:issues; cap:activity.recent,graph.query,hints.suggest,issues,result,search.atlas,subscription | id-app-primitives, id-issue-board-api, id-layout, id-transclude, id-ui-widgets, id-vault-api, id-workspace-pages-api | cmd, hints(form) |
| 184 | `joust-flap` | game | ROC_EXPECTS | 42 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 185 | `jwt-inspect` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-encoding, id-graph, id-json | cmd, hints(form) |
| 186 | `kakuro` | util | ROC_EXPECTS | 29 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-rng | cmd, hints(form) |
| 187 | `kenken` | game | ROC_EXPECTS | 23 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 188 | `killer-sudoku` | game | ROC_EXPECTS | 38 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 189 | `knight-tour` | game | ROC_EXPECTS | 50 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 190 | `koi-koi` | util | ROC_EXPECTS | 37 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 191 | `kuromasu` | game | ROC_EXPECTS | 25 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 192 | `lantern-boxes` | game | ROC_EXPECTS | 51 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 193 | `lantern-karts` | game | ROC_EXPECTS | 49 | text | 8 | none | hold:adjl | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 194 | `lantern-lanes` | game | ROC_EXPECTS | 13 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit | cmd |
| 195 | `lantern-logic` | game | ROC_EXPECTS | 35 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 196 | `launchpad` | util | ROC_EXPECTS | 40 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-utility-kit | cmd, hints(form) |
| 197 | `laundry-symbols` | util | ROC_EXPECTS | 54 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 198 | `layout` | util | ROC_EXPECTS | 11 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-layout | cmd, hints(form) |
| 199 | `lemming-rescue` | game | ROC_EXPECTS | 51 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 200 | `lending` | util | ROC_EXPECTS | 14 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 201 | `letter-lattice` | game | ROC_EXPECTS | 31 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 202 | `lexicon-ledger` | game | ROC_EXPECTS | 54 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-lexicon-ledger | cmd |
| 203 | `liars-dice` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-hash, id-hidden-view | cmd, hints(form) |
| 204 | `light-trails` | game | ROC_EXPECTS | 77 | text | 8 | none | hold:custom | false+uber | cap:subscription,time.tick | id-app-primitives | cmd |
| 205 | `lights-out` | game | ROC_EXPECTS | 30 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 206 | `loan-debt-amortizer` | util | ROC_EXPECTS | 85 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 207 | `log-trace-slicer` | util | ROC_EXPECTS | 57 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 208 | `loom-loop` | game | ROC_EXPECTS | 43 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 209 | `loomdeep` | game | ROC_EXPECTS | 30 | text | 8 | none | tap | true | sub:players; cap:players,subscription | id-app-primitives | cmd |
| 210 | `lora-link-budget` | util | ROC_EXPECTS | 34 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 211 | `lounge` | util | ROC_EXPECTS | 41 | text | 8 | touch:tools | tap | true | cap:players,result,subscription,time.tick | id-app-primitives, id-utility-kit | cmd, hints(form) |
| 212 | `lumber-boardfoot` | util | ROC_EXPECTS | 47 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 213 | `lunar-lander` | game | ROC_EXPECTS | 25 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 214 | `mahjong-solitaire` | game | ROC_EXPECTS | 24 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 215 | `mancala` | game | ROC_EXPECTS | 108 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 216 | `marble-roll` | game | ROC_EXPECTS | 28 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 217 | `markdown-table-pivot` | util | ROC_EXPECTS | 68 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 218 | `mastermind` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 219 | `masyu` | util | ROC_EXPECTS | 25 | semantic | 8 | touch:tools, touch:puzzles | tap | true | empty | id-app-kit, id-app-primitives, id-rng | cmd, hints(form) |
| 220 | `maze-race` | game | ROC_EXPECTS | 37 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 221 | `media-viewer` | util | ROC_EXPECTS | 22 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 222 | `meeting-planner` | local-svc | NON_ROC | - | - | 0 | non-roc-bridge | n/a | n/a | local-svc | - | cmd, bridge |
| 223 | `metronome-tap-tempo` | util | ROC_EXPECTS | 91 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 224 | `mexican-train` | util | ROC_EXPECTS | 37 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-rng | cmd, hints(form) |
| 225 | `microblog` | util | ROC_EXPECTS | 16 | semantic | 8 | touch:tools | tap | true | sub:feed; cap:players,subscription | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, hints(form) |
| 226 | `mind-map` | util | ROC_EXPECTS | 26 | semantic | 8 | touch:tools, commands | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 227 | `minesweeper` | game | ROC_EXPECTS | 40 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 228 | `mini-crossword` | game | ROC_EXPECTS | 62 | semantic | 8 | touch:puzzles, semantic-fallback | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-sim-sdk | cmd |
| 229 | `mirror-lasers` | game | ROC_EXPECTS | 24 | text | 8 | none | tap | true | empty | id-app-primitives, id-scene, id-sim-sdk | cmd |
| 230 | `mirror-market` | game | ROC_EXPECTS | 61 | text | 8 | touch:puzzles | hold:ad | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 231 | `mirror-vault` | game | ROC_EXPECTS | 34 | text | 8 | touch:arcade, commands | hold:wasd | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 232 | `missile-command` | game | ROC_EXPECTS | 33 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 233 | `moon-wheel` | game | ROC_EXPECTS | 47 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 234 | `morris-mill` | game | ROC_EXPECTS | 34 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-graph, id-midway-kit, id-rng | cmd |
| 235 | `mortgage-refinance` | util | ROC_EXPECTS | 136 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 236 | `moving-load-estimator` | util | ROC_EXPECTS | 90 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 237 | `night-ferryman` | game | ROC_EXPECTS | 48 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 238 | `nonogram-picross` | game | ROC_EXPECTS | 57 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 239 | `notebook` | util | ROC_EXPECTS | 18 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives, id-transclude | cmd, hints, preview |
| 240 | `nurikabe` | game | ROC_EXPECTS | 38 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 241 | `oh-hell` | util | ROC_EXPECTS | 28 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hash, id-rng | cmd, hints(form) |
| 242 | `ohms-led-divider` | util | ROC_EXPECTS | 72 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 243 | `orb-merge` | game | ROC_EXPECTS | 57 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-orb-merge, id-replay-overlay | cmd |
| 244 | `orbit` | game | ROC_EXPECTS | 98 | screen | 8 | touch:arcade, commands | hold:custom | true | empty | id-app-primitives | cmd |
| 245 | `orbit-arcade` | game | ROC_EXPECTS | 39 | text | 8 | none | hold:ws | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 246 | `orbit-sweep` | game | ROC_EXPECTS | 95 | text | 8 | none | hold:ad | true | cap:subscription | id-app-primitives, id-midway-kit | cmd |
| 247 | `orchard-eights` | game | ROC_EXPECTS | 56 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-cards, id-midway-kit | cmd |
| 248 | `pacifism` | game | ROC_EXPECTS | 22 | screen | 8 | none | tap | false+uber | cap:pacifism.start,steer,subscription,time.tick | id-app-primitives, id-rng, id-sprites | cmd |
| 249 | `paddle-ball` | game | ROC_EXPECTS | 52 | text | 8 | none | tap | false+uber | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 250 | `paint-plan` | util | ROC_EXPECTS | 37 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 251 | `pair-paths` | game | ROC_EXPECTS | 39 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 252 | `pairs-parlor` | game | ROC_EXPECTS | 59 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-cards, id-midway-kit | cmd |
| 253 | `paper-comet` | game | ROC_EXPECTS | 143 | text | 8 | none | tap | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 254 | `paper-size-ref` | util | ROC_EXPECTS | 66 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 255 | `particle-playground` | game | ROC_EXPECTS | 44 | text | 8 | none | hold:wasd | true | cap:subscription | id-app-primitives, id-midway-kit, id-rng | cmd |
| 256 | `password-entropy` | util | ROC_EXPECTS | 38 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-rng | cmd, hints(form) |
| 257 | `paste-vault` | util | ROC_EXPECTS | 51 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-graph, id-hash, id-transclude | cmd, hints(form) |
| 258 | `patience` | game | ROC_EXPECTS | 41 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-cards, id-rng | cmd |
| 259 | `paycheck-estimator` | util | ROC_EXPECTS | 91 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 260 | `pebble-sow` | game | ROC_EXPECTS | 63 | text | 8 | none | hold:ad | true | empty | id-app-primitives | cmd |
| 261 | `peg-solitaire` | game | ROC_EXPECTS | 46 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 262 | `pentomino-tiling` | util | ROC_EXPECTS | 31 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-rng | cmd, hints(form) |
| 263 | `pet-feeding-calc` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 264 | `photo-feed` | util | ROC_EXPECTS | 20 | semantic | 8 | touch:tools | tap | true | sub:media; cap:players,subscription | id-app-kit, id-app-primitives, id-social-api, id-transclude | cmd, hints(form) |
| 265 | `pig-picnic` | game | ROC_EXPECTS | 36 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit | cmd |
| 266 | `pinball-table` | game | ROC_EXPECTS | 39 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 267 | `pinochle` | util | ROC_EXPECTS | 26 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 268 | `pinwheel-pier` | game | ROC_EXPECTS | 56 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 269 | `pipe-puzzle` | game | ROC_EXPECTS | 48 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 270 | `poker-dice` | game | ROC_EXPECTS | 42 | text | 8 | touch:tables | hold:ad | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 271 | `poll` | util | ROC_EXPECTS | 55 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 272 | `pool-chemistry` | util | ROC_EXPECTS | 58 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 273 | `power-cost` | util | ROC_EXPECTS | 50 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 274 | `print-fit` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 275 | `prism-match` | game | ROC_EXPECTS | 66 | text | 8 | none | tap | true | empty | id-app-primitives, id-prism-match | cmd |
| 276 | `prism-quay` | game | ROC_EXPECTS | 82 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 277 | `pwm-frequency` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 278 | `pyramid-sun` | game | ROC_EXPECTS | 58 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-cards | cmd |
| 279 | `qotd` | util | ROC_EXPECTS | 26 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-qotd-api, id-ui-widgets | cmd, hints(form) |
| 280 | `qr` | util | ROC_EXPECTS | 12 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-qr | cmd, hints(form) |
| 281 | `quarry-four` | game | ROC_EXPECTS | 11 | text | 8 | touch:puzzles | hold:ad | true | empty | id-app-primitives | cmd |
| 282 | `quiet-march` | game | ROC_EXPECTS | 22 | screen | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 283 | `race-pace-splits` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-utility-kit | cmd, hints(form) |
| 284 | `rain-diver` | game | ROC_EXPECTS | 47 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 285 | `rain-harvest-calc` | util | ROC_EXPECTS | 31 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 286 | `reading-pace` | util | ROC_EXPECTS | 27 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 287 | `recipe-scaler` | util | ROC_EXPECTS | 35 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 288 | `recommendations` | util | ROC_EXPECTS | 15 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 289 | `reef-rush` | game | ROC_EXPECTS | 38 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 290 | `regex-glob-test` | util | ROC_EXPECTS | 99 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph | cmd, hints(form) |
| 291 | `rent-affordability` | util | ROC_EXPECTS | 47 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 292 | `resistor-code` | util | ROC_EXPECTS | 160 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 293 | `reversi` | game | ROC_EXPECTS | 49 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 294 | `rhythm-lanes` | game | ROC_EXPECTS | 118 | text | 8 | none | tap | false+uber | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 295 | `ribbon-rush` | game | ROC_EXPECTS | 61 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 296 | `riichi-mahjong` | game | ROC_EXPECTS | 50 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-hash, id-json, id-midway-kit, id-rng | cmd |
| 297 | `river-crossing` | game | ROC_EXPECTS | 67 | text | 8 | touch:puzzles | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 298 | `rogue-fov-dungeon` | game | ROC_EXPECTS | 49 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 299 | `roof-pitch-calc` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 300 | `rummy-500` | util | ROC_EXPECTS | 28 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 301 | `rune-caverns` | game | ROC_EXPECTS | 64 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-graph, id-json, id-midway-kit, id-roguelike | cmd |
| 302 | `sale-price` | util | ROC_EXPECTS | 49 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 303 | `sand-factory` | game | ROC_EXPECTS | 69 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-utility-kit | cmd |
| 304 | `savings-goal` | util | ROC_EXPECTS | 48 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 305 | `screen-dpi-aspect` | util | ROC_EXPECTS | 52 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-foundation, id-portions, id-utility-kit | cmd, hints(form) |
| 306 | `seed-germination-planner` | util | ROC_EXPECTS | 206 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-calendar-recurrence | cmd, hints(form) |
| 307 | `semver-range` | util | ROC_EXPECTS | 30 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-json, id-semver | cmd, hints(form) |
| 308 | `serial-baud-timing` | util | ROC_EXPECTS | 61 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 309 | `set-daily` | util | ROC_EXPECTS | 23 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 310 | `sheets` | util | ROC_EXPECTS | 17 | semantic | 8 | touch:tools | tap | hidden+uber | empty | id-app-primitives | cmd, hints(form) |
| 311 | `shift-hours` | util | ROC_EXPECTS | 39 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 312 | `shikaku` | game | ROC_EXPECTS | 25 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit | cmd |
| 313 | `shoe-size-convert` | util | ROC_EXPECTS | 41 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 314 | `shogi` | game | ROC_EXPECTS | 32 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 315 | `shutter-nine` | game | ROC_EXPECTS | 52 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit | cmd |
| 316 | `signal-circuit` | game | ROC_EXPECTS | 31 | text | 8 | touch:arcade, commands | hold:wasd | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 317 | `skat` | util | ROC_EXPECTS | 47 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-rng | cmd, hints(form) |
| 318 | `sketch` | util | ROC_EXPECTS | 20 | semantic | 8 | touch:tools, commands | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 319 | `sky-courier` | game | ROC_EXPECTS | 33 | semantic | 8 | touch:arcade, semantic-fallback | tap | true | empty | id-app-primitives | cmd |
| 320 | `skyscrapers-puzzle` | game | ROC_EXPECTS | 35 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 321 | `slipstream-sleds` | game | ROC_EXPECTS | 102 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 322 | `slitherlink` | game | ROC_EXPECTS | 56 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives | cmd |
| 323 | `snake-arena` | game | ROC_EXPECTS | 34 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 324 | `snippet-share` | util | ROC_EXPECTS | 50 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-hash, id-transclude | cmd, hints(form) |
| 325 | `sokoban` | game | ROC_EXPECTS | 58 | text | 8 | touch:puzzles, commands | hold:udlr | true | empty | id-app-primitives, id-graph, id-midway-kit, id-replay-overlay | cmd |
| 326 | `solar-tilt-planner` | util | ROC_EXPECTS | 28 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 327 | `sonar-hunt` | game | ROC_EXPECTS | 53 | text | 8 | none | hold:wasd | true | sub:players; cap:players,subscription | id-app-primitives, id-graph, id-hidden-view, id-live, id-sim-sdk | cmd |
| 328 | `sourdough-hydration` | util | ROC_EXPECTS | 49 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 329 | `space-invaders` | game | ROC_EXPECTS | 69 | screen | 8 | none | tap | false+uber | cap:subscription,time.tick | id-app-primitives | cmd |
| 330 | `spades` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hash, id-hidden-view, id-rng | cmd, hints(form) |
| 331 | `spider-solitaire` | util | ROC_EXPECTS | 22 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-cards, id-hidden-view, id-rng | cmd, hints(form) |
| 332 | `sprite-studio` | util | ROC_EXPECTS | 16 | screen | 8 | touch:tools | tap | true | cap:subscription | id-app-primitives, id-sprites | cmd, hints(form) |
| 333 | `ssh-viewer` | util | ROC_EXPECTS | 17 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 334 | `stair-stringer` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 335 | `star-sector-bbs` | game | ROC_EXPECTS | 46 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-economy, id-json, id-social, id-star-sector | cmd |
| 336 | `star-swarm` | game | ROC_EXPECTS | 68 | screen | 8 | none | tap | false+uber | cap:subscription,time.tick | id-app-primitives | cmd |
| 337 | `starfall-barrage` | game | ROC_EXPECTS | 7 | text | 8 | none | tap | true | empty | - | cmd |
| 338 | `sticky-didit` | util | ROC_EXPECTS | 26 | semantic | 8 | touch:tools | tap | true | sub:notes; cap:notes,subscription | id-app-kit, id-app-primitives, id-transclude | cmd, hints(form) |
| 339 | `stitch-row-counter` | util | ROC_EXPECTS | 152 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 340 | `stix-slice` | game | ROC_EXPECTS | 62 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-json, id-midway-kit, id-replay-overlay, id-rng | cmd |
| 341 | `street-brawler` | game | ROC_EXPECTS | 55 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-replay-overlay, id-roguelike, id-rpg-core | cmd |
| 342 | `study` | util | ROC_EXPECTS | 17 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 343 | `stunt-bike-trials` | game | ROC_EXPECTS | 42 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 344 | `subnet-cidr` | util | ROC_EXPECTS | 56 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph, id-hash | cmd, hints(form) |
| 345 | `sudoku` | game | ROC_EXPECTS | 35 | text | 8 | none | tap | true | empty | id-app-primitives, id-rng | cmd |
| 346 | `summit-bluff` | game | ROC_EXPECTS | 54 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 347 | `summit-dice` | game | ROC_EXPECTS | 44 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit | cmd |
| 348 | `sundial-sprint` | game | ROC_EXPECTS | 31 | text | 8 | touch:arcade | tap | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit | cmd |
| 349 | `switchback` | game | ROC_EXPECTS | 26 | text | 8 | none | hold:ad | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 350 | `tangram` | game | ROC_EXPECTS | 27 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 351 | `telnet-viewer` | util | ROC_EXPECTS | 22 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives | cmd, hints(form) |
| 352 | `tempest-tunnel` | game | ROC_EXPECTS | 46 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-graph, id-live, id-sim-sdk | cmd |
| 353 | `tents-and-trees` | game | ROC_EXPECTS | 26 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit | cmd |
| 354 | `territory` | game | ROC_EXPECTS | 53 | screen | 8 | none | hold:hjkl | true | sub:players; cap:players,subscription | id-app-primitives, id-graph, id-sim-sdk | cmd |
| 355 | `tetromino-well` | game | ROC_EXPECTS | 54 | text | 8 | touch:arcade | hold:ad | true | empty | id-app-primitives, id-replay-overlay, id-tetromino | cmd |
| 356 | `text-counter` | util | ROC_EXPECTS | 25 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-utility-kit | cmd, hints(form) |
| 357 | `tic-tac-toe` | game | ROC_EXPECTS | 50 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 358 | `tidal-abbey` | game | ROC_EXPECTS | 55 | text | 8 | none | hold:wasd | true | empty | id-app-primitives | cmd |
| 359 | `tide-lines` | game | ROC_EXPECTS | 57 | text | 8 | none | hold:wasd | true | sub:players; cap:players,subscription | id-app-primitives | cmd |
| 360 | `tide-merge` | game | ROC_EXPECTS | 16 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit | cmd |
| 361 | `tile-grout-calc` | util | ROC_EXPECTS | 34 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 362 | `timers` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | true | cap:result,schedule,schedule.at,schedule.cancel,time.now | id-app-primitives, id-productivity-api | cmd, hints(form) |
| 363 | `tower-defense-grid` | game | ROC_EXPECTS | 34 | text | 8 | none | hold:wasd | true | cap:subscription,time.tick | id-app-primitives, id-midway-kit, id-rng | cmd |
| 364 | `traffic-flow-sim` | game | ROC_EXPECTS | 43 | text | 8 | touch:puzzles | tap | true | cap:subscription,time.tick | id-app-primitives | cmd |
| 365 | `traffic-jam` | game | ROC_EXPECTS | 42 | text | 8 | none | tap | true | empty | id-app-primitives | cmd |
| 366 | `trio-drop` | game | ROC_EXPECTS | 81 | text | 8 | none | tap | false+uber | cap:other,subscription,time.tick | id-app-kit, id-app-primitives, id-rng | cmd |
| 367 | `trip-cost` | util | ROC_EXPECTS | 39 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 368 | `tunnel-digger` | game | ROC_EXPECTS | 41 | text | 8 | touch:arcade, commands | hold:wasd | true | cap:bogus,subscription,time.tick | id-app-primitives | cmd |
| 369 | `twelve-bridges` | game | ROC_EXPECTS | 43 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 370 | `twin-banco` | game | ROC_EXPECTS | 33 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 371 | `twinstick-arena` | game | ROC_EXPECTS | 62 | text | 8 | touch:arcade | tap | false+uber | cap:subscription,time.tick | id-app-primitives, id-rng | cmd |
| 372 | `tyre-size-compare` | util | ROC_EXPECTS | 43 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 373 | `unit-price` | util | ROC_EXPECTS | 53 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions, id-utility-kit | cmd, hints(form) |
| 374 | `ups-runtime` | util | ROC_EXPECTS | 46 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-circuits, id-portions, id-utility-kit | cmd, hints(form) |
| 375 | `url-codec` | util | ROC_EXPECTS | 57 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-graph | cmd, hints(form) |
| 376 | `uuid-ulid-inspect` | util | ROC_EXPECTS | 73 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 377 | `vault` | util | ROC_EXPECTS | 32 | semantic | 8 | touch:tools | tap | hidden+uber | sub:notes; cap:activity.recent,graph.query,hints.suggest,players,search.atlas,subscription | id-app-primitives, id-issue-board-api, id-layout, id-qotd-api, id-transclude, id-ui-widgets, id-vault-api, id-workspace-pages-api | cmd, hints, preview, transclude |
| 378 | `vault-dice` | game | ROC_EXPECTS | 45 | text | 8 | none | hold:ad | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 379 | `vaultbreak` | game | ROC_EXPECTS | 55 | text | 8 | touch:arcade | tap | true | empty | id-app-primitives, id-json, id-midway-kit, id-pathfinding, id-replay-overlay, id-spatial | cmd |
| 380 | `vector-tank` | game | ROC_EXPECTS | 41 | text | 8 | touch:arcade | tap | true | cap:bogus,subscription,time.tick | id-app-primitives | cmd |
| 381 | `velvet-twenty-one` | game | ROC_EXPECTS | 35 | text | 8 | none | tap | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 382 | `volt-vault` | game | ROC_EXPECTS | 123 | text | 8 | none | hold:ad | true | cap:subscription | id-app-primitives, id-midway-kit | cmd |
| 383 | `wallpaper-rolls` | util | ROC_EXPECTS | 42 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |
| 384 | `well-plunge` | game | ROC_EXPECTS | 29 | text | 8 | touch:arcade, commands | hold:ad | true | empty | id-app-primitives, id-replay-overlay | cmd |
| 385 | `whiteboard` | util | ROC_EXPECTS | 27 | semantic | 8 | touch:tools | tap | true | empty | id-app-primitives, id-transclude | cmd, hints(form) |
| 386 | `wildfire-spread` | game | ROC_EXPECTS | 42 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 387 | `window-tax` | game | ROC_EXPECTS | 50 | text | 8 | none | hold:wasd | true | empty | id-app-primitives, id-midway-kit, id-rng | cmd |
| 388 | `wireguard-planner` | util | ROC_EXPECTS | 40 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives | cmd, hints(form) |
| 389 | `wireworld-lab` | game | ROC_EXPECTS | 47 | text | 8 | touch:puzzles | tap | true | empty | id-app-primitives, id-rng | cmd |
| 390 | `word-search` | game | ROC_EXPECTS | 31 | text | 8 | touch:tables | tap | true | empty | id-app-primitives | cmd |
| 391 | `workspace-pages` | util | ROC_EXPECTS | 19 | semantic | 8 | touch:tools | tap | true | sub:notes; cap:activity.recent,graph.query,hints.suggest,players,search.atlas,subscription | id-app-kit, id-app-primitives, id-issue-board-api, id-layout, id-transclude, id-ui-widgets, id-vault-api, id-workspace-pages-api | cmd, hints(form) |
| 392 | `yacht` | game | ROC_EXPECTS | 88 | text | 8 | touch:tables | tap | true | empty | id-app-primitives, id-dice-scorecard, id-rng | cmd |
| 393 | `yarn-yardage-scaler` | util | ROC_EXPECTS | 54 | semantic | 8 | touch:tools | tap | true | empty | id-app-kit, id-app-primitives, id-portions | cmd, hints(form) |

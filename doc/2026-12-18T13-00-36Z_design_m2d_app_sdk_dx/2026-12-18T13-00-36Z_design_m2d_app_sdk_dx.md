# M2d App SDK, Five-Host Matrix, and Unified Launchpad Discovery

**Verified when:**

1. `python3 -B pkgs/id/scripts/test_roc_package_import_policy.py` and `python3 -I pkgs/id/scripts/roc_package_import_policy.py --require-zero-dependency id-sim-sdk` pass with `id-sim-sdk` classified `zero-dependency` (`dependencies: []`).
2. `python3 -I pkgs/id/scripts/roc-kit.py matrix --verify --json` evaluates all 286 checked-in `app.toml` manifests across `web`, `world`, `stdio`, `native`, and `android` with zero errors (`eights`/`harbor-hex` `world`-only, `basalt-borough` web+android, `atlas-notes`/`meeting-planner` service, `pool-chemistry` eligible/non-pool).
3. `python3 -B pkgs/id/scripts/test_roc_kit_catalog.py`, `test_roc_kit.py` offline scaffold/`app.toml`/`#3352`/`-I`/`--dry-run` tests, `test_roc_package_conformance.py`, `test_roc_abi_check.py`, `test_roc_wasm_budget.py`, `test_roc_wasm_budget_report.py`, and `test_roc_wasm_provenance.py` all pass.
4. `node --test pkgs/id/packages/id-sprites/web/*.test.mjs` and `npm test` in `pkgs/id-explorer` (including `test/store-discovery.test.mjs`, `test/store.test.mjs`, `test/store-modes.test.mjs`, `test/catalog-projection.test.mjs`, `test/seed-germination-catalog.test.mjs`, `test/live-*.test.mjs`) pass cleanly. (In this local sandbox, `pkgs/id-explorer/node_modules` is absent, so the built-in Node test suites run directly with `node --test`.)
5. On Fleet Linux x86-64 with pinned Roc (`nightly-2026-10-04-130536d`), `bash pkgs/id/scripts/roc-test.sh` compiles and passes every `.roc` package consumer test (`id-live`, `id-scene`, `id-sim-sdk`, `id-app-kit`, `id-graph`, `id-sprites`) and generated starter/live template tests. (The local remote sandbox does not have the `roc` compiler binary installed, so `.roc` compilation and `expect` execution are verified only up to static catalog/policy extraction locally and require Fleet `roc-test`.)

## Summary

This design and implementation slice removes repetitive host-wiring boilerplate for new Roc apps while closing the discovery and compatibility gaps across all five ID host targets (`web`, `world`, `stdio`, `native`, `android`).

## Architecture & Key Changes

### 1. Zero-Dependency Classification (`id-sim-sdk`)

- `pkgs/id/packages/id-sim-sdk/package.roc` now carries the documented `zero-dependency` header and zero external imports (`{}`), including the new pure `SimSnapshot` module (`fnv1a64`, `checksum_u64s`, `checksum_fixed`, `mix_seed`, `encode_envelope`, `decode_envelope`, `verify_envelope`).
- `pkgs/id/scripts/roc_package_import_policy.py` and `pkgs/id/scripts/roc-test.sh` enforce `--require-zero-dependency id-sim-sdk` and strict `#3352` CLI checks (`allow_abbrev=False`, non-empty `--require-zero-dependency`).

### 2. Minimal-Boilerplate SDK Modules (`id-live`, `id-scene`, `id-app-kit`, `id-graph`, `id-sprites`)

- **`id-live`**: `Seed` (`from_u64`, `next_u64`, `bounded`, `split`, `encode_json`, `decode_json`) and `TickLoop` (`start`, `pause`, `resume`, `step_play`, `step_next_tick`, `restart`, `apply_settings`, `mark_offline`, `end`, `encode_state_json`, `encode_event_json`). `step_next_tick` strictly requires `Paused`, preserves `Paused`, and latches `next_tick_assisted = Bool.True`.
- **`id-scene`**: `StepClock` gains pause-aware `ClockState`, `create`, `pause`, `resume`, `step_next_tick`, `advance_play`, `encode_json`, and total `decode_json` while keeping all existing `advance` / `observe` APIs intact.
- **`id-app-kit`**: `Commands.parse_host_control` handles plain-text and JSON host commands; `Settings` validates declarative schemas, computes normalized `compute_cohort` keys excluding cosmetic fields, and encodes deltas; `RunEnvelope` emits `id.run/v1` records, `app_result` (excluding `pool`/`super-backroom-pool` as `pool_has_no_score` without touching `pool-chemistry`), `wants`, total `id.snapshot/v1` codecs, and `starter_records`.
- **`id-graph`**: `RunGraph` emits `Graph.plan` JSON proposals for `id.run/v1` headers, frame batches, and `id.leaderboard/v1` claims, failing closed on excluded pool IDs, assisted runs, and invalid provenance.
- **`id-sprites`**: `Sprites` adds `ThemePack`, `resolve_slot`, `label_for`, and `encode_slot_manifest`; `web/codec.mjs` and `web/binding.mjs` add `checkSlotCompatible`, `slotCompatibility`, and `resolveThemeManifest`.

### 3. `#3352` CLI, `app.toml` Scaffolding, and 5-Host Compatibility Matrix

- `pkgs/id/scripts/roc-kit.py` and sibling scripts (`roc_package_conformance.py`, `roc_abi_check.py`, `roc_wasm_budget.py`, `roc_wasm_budget_report.py`, `roc_wasm_provenance.py`, `roc_package_import_policy.py`) enforce strict `allow_abbrev=False` parsing, `python3 -I` self-contained `sys.path` setup, non-empty path/slug checks, and `#3352` header contracts.
- `roc-kit.py new` emits compliant `app.toml` manifests matching `crates/id-cli/src/app_manifest.rs` (`world_only` when `--target program`, `[interfaces.web]` + `wasm_bundle` for `web`/`all`, `[interfaces.cli]` for `stdio`/`core`, `[platforms.transport]` for `--template live`) and supports `--dry-run` on `new`, `bundle`, and `build`.
- `roc-kit.py matrix` (`roc_kit_catalog.host_compatibility_matrix`) evaluates `app.toml` and `book/reference/app-receipts.toml` across `web`, `world`, `stdio`, `native`, and `android`, strictly separating `evidence_basis = "manifest-declaration"` from `receipt_status` (`historical-receipt` vs `unverified`).
- `pkgs/id/examples/roc-kit-live` integrates `Seed`, `TickLoop`, `pause`/`resume`/`next_tick`, `settings mode=standard|endurance`, and `d2` snapshots into `core/App.roc` and the browser UI (`#seed`, `#variant`, `#step`, `#run-meta`) while keeping offline `live_page()` and `room_archive()` bindings untouched.

### 4. Unified Launchpad Discovery (`pkgs/id-explorer/src/store.mjs`)

- Added pure Cloudflare Worker ESM helpers (`HOST_TARGETS`, `EXCLUDED_LEADERBOARD_IDS`, `WORLD_ONLY_APPS`, `POOL_FIXTURES`, `isLeaderboardExcluded`, `isWorldOnlyManifest`, `hostCompatibility`, `discoverApp`, `discoverManifest`, `discoverCatalog`) and `GET /try/store/api?discovery=1` (`&host=...`) without altering `GET /try/store/api` default `listings`, `packaged.json`, `catalog.py`, `bundled.mjs`, or `store.mjs`.
- `manifest()` explicitly refuses untrusted publisher attempts to claim leaderboard eligibility on `"pool"` or `"super-backroom-pool"` while stripping untrusted discovery fields.

---

## 2026-12-18T13:28:00Z Update: Remediation of Audit and Challenge Findings

- **`pkgs/id-explorer/src/store.mjs` & `pkgs/id/scripts/roc_kit_catalog.py`**:
  - Replaced hardcoded/inaccurate `SCORE_RESULT_IDS`, `APP_RESULT_IDS`, `NON_STDIO_IDS`, `WEB_ONLY_IDS`, and `CLI_COMMAND_MAP` guesses with `src/packaged.json` metadata plus exact `.roc` / `app.toml`-verified maps (`RESULT_KIND_BY_ID`, `HAS_SEED_IDS`, `HAS_SETTINGS_IDS`, `HAS_PAUSE_NEXT_TICK_IDS`, `LINE_MODE_FALSE_IDS`), achieving 0 mismatches across all 286 checked-in `app.toml` manifests (`ant-colony-sim`/`burrow`/`cells`/`chip8`/`colony`/`cloud-cobbler` -> `"completion"`, `territory` -> `"match"`, `default-view`/`phpbb` -> `hasAppResult: false`, `meeting-planner` -> `["plan","calendar","draft","serve"]`, `atlas-notes`/`meeting-planner` `hasSnapshotRestore: false`, `everyday` 14 tools -> `surface: "semantic"`, pure-JS/DO Launchpad apps `super`/`garden`/`flight`/`crew-calls`/`signal-loom`/`table-workshop`/`peers`/`graph` -> `programKind: "web-app"` with `world: unsupported` & `native: unsupported`).
  - Closed UUID-based pool exclusion bypass in `discoverApp` and `manifest()` by checking `isLeaderboardExcluded(entry.id) || isLeaderboardExcluded(entry.name)` and refusing `leaderboardSupport.{eligible:true, supported:true, excluded:false}`.
  - Aligned `discoverManifest()`, `isWorldOnlyManifest()`, and `roc_kit_catalog.py` validation strictly with `crates/id-cli/src/app_manifest.rs` (kebab-case `app.id` + prototype-name guard, closed `platforms.supported` set without duplicates and `<= 32`, non-empty `interfaces.cli.commands` list, non-empty relative `wasm_bundle`, valid `[interfaces.web]`).
- **`pkgs/id/examples/roc-kit-live/` (`web/live.mjs`, `core/App.roc`), `id-app-kit`, `id-sprites`**:
  - Fixed `live.mjs`: `authority.elapsed += 1;` (25 Hz ticks instead of 1000 ms leaps), cleared `paused = false` on `finished` in `nextTick()` and `#again`, added `unrecordedPause` latch + `pauseBlocked` gating `#audit-save` after `pause()`/`resume()`/`blur()`, and enabled paused solo input sampling in `liveControls`.
  - Fixed `App.roc`: refused `apply_variant_setting` once `tick > 0 || round > 1 || finished(m)`, preserved clean eligibility for pre-start Endurance setup, guarded `view` countdown (`if m.tick >= cur_limit { 0 } else ...`) against `U64` underflow, replaced the `999999` seed sentinel with `parse_u64` (`< 65536` unified across JSON and text `restart`), bound `"ranked"` to `${eligible_s}`, and preserved `next_tick_assisted` in `restart_round`'s `Ended` fallback.
  - Fixed `RunEnvelope.roc` (`has_result_kind` gate), `Commands.roc` (stripped `"cmd"` from flat JSON `settings` and rejected bad JSON `restart` seeds), and `id-sprites/web/binding.mjs` (rejected Array values in `item_names`/`slot_overrides`).
- **`#3352` CLI strictness, `--target core`, and genuine MBT/PBT suites**:
  - Closed empty-arg / raw-path holes across `roc-kit.py` (`list ""`, `new sneaky/.`, `--target core` -> `kind = "roc-core"` + `core/` layout honesty), `roc_wasm_provenance.py`, `roc_package_conformance.py`, `roc_wasm_budget.py`, and `roc_wasm_budget_report.py`.
  - Replaced shallow example tests with seeded MBT/PBT drivers across `test/store-discovery.test.mjs` (1,000-step stateful MBT + 1,000-trial PBT + live 286-manifest cross-oracle), `id-live/tests/Consumer.roc` (120-step `Seed` PBT + 120-step `TickLoop` MBT), `id-app-kit/tests/Consumer.roc`, `id-scene/tests/Consumer.roc` (120-step `StepClock` MBT), `id-sim-sdk/tests/SimSnapshotConsumer.roc`, `id-graph/tests/Consumer.roc`, and `id-sprites/web/binding.test.mjs` (250-trial PBT).

## 2026-12-18T23:36:55Z Update: Iteration 2 -> 3 Remediation Fixes

- **`pkgs/id-explorer/src/store.mjs` & `test/store-discovery.test.mjs` (`purity` & parity truth)**:
  - Replaced blind `"pure"` defaults with exact checked-in `app.toml` `[platforms].purity` maps (`IMPURE_IDS` 70 apps, `UNSET_PURITY_IDS` `atlas-notes`/`meeting-planner` -> `null`, 214 `"pure"`), set `driftline` to `"impure"`, aligned world-only `hosts.web.route` (`null`) and `hosts.web.declarationSource` (`"omits:roc-web-wasm"`), and asserted `purity`, `hosts.world.purity`, `hosts.web.route`, and `hosts[h].declarationSource` across all 286 manifests.
  - Enforced strict `isPlainObject` and manifest validation parity across `store.mjs` and `roc_kit_catalog.py` (`permissions` list/type/dedup/NUL/newline, `interfaces.input` table & string-list checks, `app.purity`/`platforms.purity` in `("pure","impure")`, `platforms.line_mode` boolean, `platforms.default_surface`, `cli.commands` length/NUL/newline, `web.route` NUL, reserved prototype IDs & 128-char `app.id`, and rejecting JSON `null` for absent-only fields).
- **`pkgs/id/packages/id-sim-sdk/tests/SimSnapshotConsumer.roc`**: replaced checked `(r1 + r2) % 1000000` with `U64.plus_wrap(r1, r2) % 1000000` in the 120-iteration PBT loop (fixing 64/120 `U64` overflows).
- **`pkgs/id/packages/id-sprites/web/{codec,binding}.mjs` & `binding.test.mjs`**: enforced `isPlainObject` guards (rejecting `null` and boxed `String`), `Object.hasOwn(palettes, ...)`, reserved prototype-name rejection in `validName`, dense pixel array validation (rejecting sparse holes), and `Object.defineProperty` on `resolved`/`skipped` so `"__proto__"` never pollutes prototypes or drops error messages.
- **`#3352` CLI strictness**: `roc-kit.py` now rejects backslashes on POSIX in `new_destination` and trailing `.`/`..` segments in `bundle_destination`; `roc_wasm_provenance.py` requires strict ASCII digits (`[1-9][0-9]{0,9}`) for `--wasm-memory` before invoking `roc`.
- **Minor cleanups**: `live.mjs` computes `seedBlocked`/`variantBlocked` before the `seq !== tick` `pauseBlocked` fallback (fixing the unpaused pre-start Endurance `#audit-limit` message), `id-live/tests/Consumer.roc` checks `initial_seed` in the MBT oracle and renames the stale linear `# Oracle (MBT):` comment, `id-scene/tests/Consumer.roc` drops the redundant `Err(_)` arm after `Err(Paused)`, and `test_roc_package_import_policy.py` aligns its regression comment.
- **`host:native` receipt honesty**: verified retained (`0` native receipts / `"unverified"` across all 286 manifests; `59` `host:roc-world` receipt apps).

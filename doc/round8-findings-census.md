# Round 8 Findings Census & Status

**Status:** All Round 8 waves merged to `main` — Wave 1 (`64f3854797`), Wave 2 (`0eca537868`, [PR #36061](https://github.com/developing-today/code/pull/36061)), and Wave 3 / M6 (`ecf1b87520`, [PR #37053](https://github.com/developing-today/code/pull/37053)). Whole-project forensic audit: **`CLEAN`** on `ecf1b875200201634f9edb5a2119df03f7ae18d2`.

> This document records the complete 19-finding matrix (P0–P2), Pass 1 census (A1–E6), exact verified test counts, whole-project forensic audit result, and live CI/production verification after completing all Round 8 implementation, verification, and Tier 5 adversarial hardening waves.

---

## Merged PRs on `main`

### Wave 1 (`64f3854797`)

- **M1** ([PR #36020](https://github.com/developing-today/code/pull/36020)): `missile-command` deploy fix, `compileService`, Atlas `PM_SEARCH_DOOR_SVC`, CI deploy provenance persistence, pure-ESM Wasm 1.0 interpreter (`wasm4`/`microw8`), `>1 MiB` R2 sync & provenance, warehouse contested zones / history / exact incremental engine.
- **M2** ([PR #36004](https://github.com/developing-today/code/pull/36004)): All 7 upgraded retro console Zig cores (`n64`, `psx`, `snes`, `genesis`, `dos`, `gba`, `nes`) — 186/186 tests, 7/7 reproducible Zig WASM builds.
- **M3** ([PR #36017](https://github.com/developing-today/code/pull/36017)): 25/25 `kind: "vm"` vendoring & pinned URLs, low-count VMs expanded to >=16 cartridges, 242/242 Roc games `app_result`, 6 Wave 15 games, 1,413-entry `#28437` crosswalk, 148-entry `HARDWARE_TARGETS.md`, 100% commit-pinned `licenseUrl` foundations.
- **E2E** ([PR #36006](https://github.com/developing-today/code/pull/36006)): 100-test / 1,032+-assertion opaque-box Round 8 E2E suite (`pkgs/id-explorer/test/r8-e2e/`).

### Wave 2 (`0eca537868`)

- **M4 + M5** ([PR #36061](https://github.com/developing-today/code/pull/36061), merged at `0eca537868`):
  - **M4 (`r8/m4-ramwatch-verifier-bench`)**: RAM-watch expansion (60 -> 672), 25/25 VM benchmarks (`retro-baseline*.json`), `VM_CORE_SHA256_MAP` pinning, binary `PUT /try/runs/:runId/rom` (16 MiB), ROM blob retirement on delete/evict, universal `verified_roc` via `roc-score-extractor.mjs`, commit-pinned `licenseUrl` parity.
  - **M5 (`r8/m5-ui-notices-league-option3`)**: League Option 3 (`defaultIncludeSelfReported`), `/try/system/` auto-submit/Elo/splits/telemetry/switch notices, `/try/super/` & `/try/store/` UI updates (`licenseUrl` in Super splash, Elo/splits/submit UI, `cartridge-machine` handling), plus new unit tests (`cabinet.test.mjs`, `system.test.mjs`, `store-leaderboard.test.mjs`).

### Wave 3 — M6 (`ecf1b87520`)

- **M6 Tier 5 Adversarial Hardening** ([PR #37053](https://github.com/developing-today/code/pull/37053), `r8/m6-tier5-hardening`, merged at `ecf1b87520`): Fixed 4 genuine blocking findings + 3 non-blocking/Phase-1 items:
  1. Bulk memory (`memory.copy` / `memory.fill` / `memory.init`) & `memory.grow` proportional fuel metering (`pkgs/id-explorer/platforms/wasm-interpreter.mjs`).
  2. MicroW8 shared per-frame fuel across `upd()` + 735× `snd()` (`pkgs/id-explorer/platforms/adapters/microw8.mjs`).
  3. `i64` segment offset `WasmParseError` (`pkgs/id-explorer/platforms/wasm-interpreter.mjs`).
  4. `league.mjs:officialProof` fail-closed `isManifestRocReceipt` (`pkgs/id-explorer/src/league.mjs`).
  5. `system.mjs:selectReplayRomUploadStrategy` for published non-vendored cartridges (`pkgs/id-explorer/system/system.mjs`).
  6. `shell-and-public.test.mjs` regression fix (`pkgs/id-explorer/test/shell-and-public.test.mjs`).
  7. `app-metadata.json` / `packaged.json` / `run-support.json` / `vendored-cartridges.json` / `sudoku.svg` catalog sync.

---

## Exact Verified Test Counts (on `main` `ecf1b87520` / `0eca537868`)

- `pkgs/id-explorer/test/r8-e2e/*.test.mjs`: **100/100 PASS** (4 suites, 1,032+ assertions, 0 fail, 0 skip).
- `pkgs/id-explorer/platforms/test/vm-benchmark.test.mjs` (`--test-concurrency=1`): **25/25 PASS**; `bench-vms.mjs --compare --json`: exit 0 (`count: 25, all_ok: true`).
- Other `pkgs/id-explorer/platforms/test/*.test.mjs`: **665/667 PASS** (0 fail, 2 env-gated `chip8-stdio` skips).
- `pkgs/id-explorer/super/*.test.mjs` + `pkgs/id-explorer/system/*.test.mjs`: **736/736 PASS** (0 fail, 0 skip).
- Core unit tests (`wasm-interpreter`, `vm-score-verifier`, `roc-score-extractor`, `shell-and-public`): **61/61 PASS** (0 fail, 0 skip).
- Prior `pkgs/id-explorer/test/*.test.mjs` (490 files): **3,197 pass, 17 env-gated skips** (the only R8 regression `shell-and-public.test.mjs` was fixed in PR #37053; 3 non-R8 env/timing notes: `mail-worker.test.mjs` missing `@cloudflare/config`, `offline-machines.test.mjs` missing Playwright shell, `payment-fuzz.test.mjs` wall-clock p99 jitter).
- Python checks (all exit 0):
  - `vendor_sync.py --check`: `231/231 mirrored`, `1465 cartridges`.
  - `check_licenses.py --check`: `22 notices valid`.
  - `check_declarations.py`: `23 declarations`.
  - `reconcile_roc_arcade_catalog.py --check --json`: `ok: true`, `393 apps`, `25 VMs`, `1,438 vendored cartridges`, `1,413 crosswalk entries`, `148 hardware targets`.
  - `test_app_genres_and_icons.py`: **19/19 PASS** (all `pkgs/id/scripts/test_*.py` 479+ pass; only unrelated `test_roc_kit_catalog.py` stale `packages/packages_inventory.json` noted).

---

## Whole-Project Forensic Audit

- **Result:** **`CLEAN`** on `ecf1b875200201634f9edb5a2119df03f7ae18d2` (`19fb77cc32..ecf1b87520`, full repo scope with no sub-scope paths).
- **Findings:** 0 integrity violations, 23/23 `VM_CORE_SHA256_MAP` exact SHA-256 match, 0 skips/stubs/weakened assertions.

---

## Live CI & Production Verification

- **`id-explorer-deploy.yml`**: Run `53259249686` (`3394db6db86be430e73f95139d969f085605e74a`) passed all 8 `browser-modules` shards, `apps`, and `publish: release and verify the public Launchpad`; queued run `53262520102` (`9a4aa63a5bb2`) carries PR #37053 (`ecf1b87520`).
- **`vendor-sync.yml`**: Run `53034663353` `success`; `vendor_lock.json` `231/231` mirrored (`26` `kind: "vm"` covering 25/25 VMs + `multi`, `205` `kind: "cartridge"`).
- **Live production (`https://id-launchpad.developing-today.workers.dev`)**:
  - `GET /version` -> HTTP 200 `3394db6db86be430e73f95139d969f085605e74a`
  - `GET /try/store/api/semantic?q=tetris` -> HTTP 200 (20 real Workers AI `@cf/baai/bge-small-en-v1.5` results)
  - `GET /try/store/api/atlas?q=tetris` -> HTTP 401 fail-closed for anonymous callers; `PM_SEARCH_DOOR_SVC` bound in `wrangler.launchpad.jsonc`, `ATLAS_DOOR_TOKEN` (`secret_text`, vaulted as `id-launchpad.atlas-door-token`, SHA-256 `7cda267954699f25ec8bed69232aa47d23134bc3a8f815d21adc1cd15cc09baa`) provisioned live on `id-launchpad`, and `pm-search-door` `CALLER_TOKEN_SHA256` updated with `id-launchpad-server` (`routes: ["launchpad:search"]`) while preserving `pm-search-android` (`routes: ["pm:search"]`, HTTP 200 verified); `pm-search-door /health` returns HTTP 200 (`callerTable: true`).
  - `GET /try/provenance/deploy` -> HTTP 200 `ok: true, persisted: true, commitSha: "3394db6db86be430e73f95139d969f085605e74a"`

---

## Full Findings Status Matrix (All 19 Findings)

| #   | Priority | Finding                                                                                             | Code Status                              | Validation Status                        | Details                                                                                                                                                                                                                                                                                                                                                                          |
| --- | -------- | --------------------------------------------------------------------------------------------------- | ---------------------------------------- | ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | P0       | Round 7 (`dc21ccebc8`) not live in prod (`browser-modules` + SBOM >16 MiB)                          | **DONE** (PR #36020)                     | **FULLY VALIDATED (live CI + prod)**     | `missile-command/game/Game.roc:486` fixed; `id-explorer-deploy.yml` run `53259249686` (`3394db6db86be430e73f95139d969f085605e74a`) passed all 8 `browser-modules` shards, `apps`, and `publish`; live `GET /version` returns HTTP 200 `3394db6db86be430e73f95139d969f085605e74a`; queued run `53262520102` carries PR #37053 (`ecf1b87520`).                                   |
| 2   | P0       | `compileService` not wired in production (`src/public.ts:943-948`)                                  | **DONE** (PR #36020 + Audit-1 Remediation) | **FULLY VALIDATED (unit + E2E + audit)** | `compile-service.mjs`, Ed25519 source-plan admission, `.wat` compiler, and fail-closed `COMPILE_SERVICE_SVC` guards passed M1 Verify Wave 3, R8 E2E (100/100), and forensic audit (`CLEAN`). Audit-1 remediation provisioned `COMPILE_BUILDER_PUBLIC_KEY` (`812635eaeb51f1eb155ff7fafe027e786cd5863c9ff26abc681f904c89bb963c`, derived from Fleet Secrets Door `roc.provenance-ed25519-public-pem`) in `pkgs/id-explorer/wrangler.launchpad.jsonc` `vars`, synced automatic rotation via `.github/workflows/id-explorer-deploy.yml` (`apps` output `compile-builder-pubkey` -> `publish` `--var`), and added live-config integration + fail-closed tests in `source-compile.test.mjs` (15/15 PASS) and `tier1-infra-warehouse.test.mjs` (18/18 PASS). |
| 3   | P0       | Atlas search fails closed (`503`) in prod (`wrangler.launchpad.jsonc:55-60`)                        | **DONE** (PR #36020 + Audit-1 Remediation) | **FULLY VALIDATED (live prod)**          | `PM_SEARCH_DOOR_SVC` bound in `wrangler.launchpad.jsonc`; Audit-1 remediation provisioned live `ATLAS_DOOR_TOKEN` (`secret_text`, vaulted in Fleet Secrets Door as `id-launchpad.atlas-door-token`, SHA-256 `7cda267954699f25ec8bed69232aa47d23134bc3a8f815d21adc1cd15cc09baa`) on `id-launchpad` and added the `id-launchpad-server` (`routes: ["launchpad:search"]`) row to `pm-search-door` `CALLER_TOKEN_SHA256` while preserving `pm-search-android` (`routes: ["pm:search"]`, verified HTTP 200 on `/search`; `launchpad:search`-only token refused HTTP 401 on public `/search`). Live `pm-search-door /health` returns HTTP 200 (`callerTable: true`), `GET /try/store/api/semantic?q=tetris` returns HTTP 200, and `GET /try/store/api/atlas?q=tetris` returns HTTP 401 fail-closed for anonymous callers. |
| 4   | P0       | CI deploy provenance never persisted to live D1/R2 (`id-explorer-deploy.yml:663-705`)               | **DONE** (PR #36020)                     | **FULLY VALIDATED (live prod)**          | `/try/provenance/deploy` & `id-explorer-deploy.yml` wiring verified live: `GET /try/provenance/deploy` returns HTTP 200 `ok: true, persisted: true, commitSha: "3394db6db86be430e73f95139d969f085605e74a"`.                                                                                                                                                                      |
| 5   | P0       | `wasm4` & `microw8` replays cannot verify in prod `workerd`                                         | **DONE** (PR #36020 + PR #37053)         | **FULLY VALIDATED (unit + E2E + T5)**    | Pure-ESM Wasm 1.0 interpreter hardened in PR #37053 with bulk memory & `memory.grow` proportional fuel, MicroW8 shared per-frame fuel across `upd()` + 735× `snd()`, and `i64` segment offset `WasmParseError`; core unit tests 61/61 PASS, R8 E2E 100/100 PASS.                                                                                                                    |
| 6   | P1       | `>1 MiB` R2 `PUT` uploads bypass SuperWorld live sync & drop `extraProvenance`                      | **DONE** (PR #36020)                     | **FULLY VALIDATED (unit + E2E + audit)** | Fixed & verified in M1 Verify Wave 3, R8 E2E (100/100), and whole-project forensic audit (`CLEAN`).                                                                                                                                                                                                                                                                              |
| 7   | P1       | Retro console Zig cores are homebrew subsets (`n64`, `psx`, `snes`, `genesis`, `dos`, `gba`, `nes`) | **DONE** (PR #36004 + PR #36061)         | **FULLY VALIDATED (unit + E2E + audit)** | M2 merged 7 upgraded cores (186/186 tests, 7/7 reproducible builds); M4 merged adapter/registry sync & 23/23 exact `VM_CORE_SHA256_MAP` pinning (PR #36061); `platforms/test` 665/667 PASS (2 env-gated skips), R8 E2E 100/100 PASS, forensic audit `CLEAN`.                                                                                                                     |
| 8   | P1       | RAM-watch Option 1 covers only 62/1,393 (4.45%) vendored; manual submit; 4 MiB cap                  | **DONE** (PR #36061 + PR #37053)         | **FULLY VALIDATED (unit + E2E + T5)**    | Expanded 60 -> 672 (`642/1,438` exact SHA-256 + 8 `autoMatchSystem` patterns), binary `PUT /try/runs/:runId/rom` (16 MiB), auto-submit in `/try/system/`; PR #37053 added `system.mjs:selectReplayRomUploadStrategy` for published non-vendored cartridges. `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS.                                                                  |
| 9   | P1       | Native `verified_roc` Option 4 validators cover only 6 Roc apps                                     | **DONE** (PR #36017 + PR #36061 + #37053) | **FULLY VALIDATED (unit + E2E + T5)**    | M3 merged 242/242 Roc games `app_result` (#36017); M4 merged universal `roc-score-extractor.mjs` (#36061); PR #37053 hardened `league.mjs:officialProof` with fail-closed `isManifestRocReceipt`. Core unit tests 61/61 PASS, R8 E2E 100/100 PASS.                                                                                                                               |
| 10  | P1       | Multi-metric / Elo / splits UI gaps (`system/`, `super/cabinet.mjs`, `store/store.mjs`)             | **DONE** (PR #36061)                     | **FULLY VALIDATED (unit + E2E + audit)** | Merged in PR #36061 with `cabinet.test.mjs`, `system.test.mjs`, `store-leaderboard.test.mjs`; `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS, forensic audit `CLEAN`.                                                                                                                                                                                                      |
| 11  | P1       | Option 3 fallback default-unhide exception & `enableTelemetry: false` hardcoded                     | **DONE** (PR #36061)                     | **FULLY VALIDATED (unit + E2E + audit)** | `league.mjs` `defaultIncludeSelfReported` + `system.mjs` `enableTelemetry` preservation & per-`systemId` overrides merged in PR #36061; `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS.                                                                                                                                                                                    |
| 12  | P1       | VM repo vendoring incomplete (5/25 `kind: "vm"`) & unpinned `system-registry.mjs` URLs              | **DONE** (PR #36017 + PR #36061)         | **FULLY VALIDATED (CI + checks)**        | 25/25 `kind: "vm"` pinned in `vendor_sources.json` & `system-registry.mjs`; `vendor-sync.yml` run `53034663353` `success`; `vendor_sync.py --check` exit 0 (`231/231` mirrored: `26` `kind: "vm"` covering 25/25 VMs + `multi`, `205` `kind: "cartridge"`, `1465 cartridges`).                                                                                                     |
| 13  | P1       | First-load notice `licenseUrl` empty & no re-fire on in-page cartridge switch                       | **DONE** (PR #36017 + PR #36061)         | **FULLY VALIDATED (unit + E2E + checks)** | M3 foundation (394/394 `licenseUrl`, #36017) + M4 store seeds + M5 Super splash `licenseUrl` & switch re-fire (#36061); `check_licenses.py --check` (`22 notices valid`), `check_declarations.py` (`23 declarations`), `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS.                                                                                                    |
| 14  | P1       | Catalog & `#28437` Roc Arcade backlog (~827+ entries, 3 low-count VMs, stale docs)                  | **DONE** (PR #36017 + Audit-1 Remediation) | **FULLY VALIDATED (M3 + M6 + Audit-1)**  | M3 (#36017) expanded low-count VMs to `glulx:21`, `microw8:32`, `zzt:16` (all 25 VMs >=16), added 6 Wave 15 games, created 1,413-entry `#28437` crosswalk (`doc/roc-arcade-program/catalog-crosswalk.json`) & 148-entry `doc/roc-arcade-program/platforms/HARDWARE_TARGETS.md`, closed `#28451` & `#28438`, posted 14 reconciliation comments, and synced `CENSUS.json`/`INDEX.md`/`STATUS.md`. Exact verified `catalog-crosswalk.json` disposition (`reconcile_roc_arcade_catalog.py --check --json` exit 0, `ok: true`, zero loss across `1,413/1,413` entries): `22 implemented`, `2 vm-supported` (`pico8`, `tic80`), `148 platform-target` (`#28451` closed, documented in `HARDWARE_TARGETS.md`), `199 taxonomy tags` (`38 tag-present` + `161 tag-mapped`, `#28438` closed), `15 alias-of` duplicates, `1,016 reference-ip` (commercial/trademarked/copyrighted third-party IP permanently excluded from cloning under our commercial-safe permissive license policy in `check_licenses.py`), and `11 planned-original` non-trademarked original roadmap concepts tracked on `#28437` (`#28445`, `#28446`, `#28452`, `#28455`). |
| 15  | P2       | No explicit "contested zones" model/overlay in Warehouse                                            | **DONE** (PR #36020)                     | **FULLY VALIDATED (unit + E2E + audit)** | `computeContestedZones` implemented & verified (M1 5/5 GREEN, `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS).                                                                                                                                                                                                                                                             |
| 16  | P2       | `super_cabinet_history` asymmetry                                                                   | **DONE** (PR #36020)                     | **FULLY VALIDATED (unit + E2E + audit)** | Bidirectional sync fixed & verified (M1 5/5 GREEN, `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS).                                                                                                                                                                                                                                                                        |
| 17  | P2       | Warehouse simulator fast-path divergence (`placeNextCabinetFast`)                                   | **DONE** (PR #36020)                     | **FULLY VALIDATED (unit + E2E + audit)** | Deleted `placeNextCabinetFast`, replaced with exact O(1) incremental engine (248/248 tests PASS, `super` + `system` 736/736 PASS, R8 E2E 100/100 PASS).                                                                                                                                                                                                                          |
| 18  | P2       | Benchmark coverage (`bench-vms.mjs` 16/25 VMs)                                                      | **DONE** (PR #36061)                     | **FULLY VALIDATED (bench + unit)**       | All 9 retro baselines added (`retro-baseline*.json`); `vm-benchmark.test.mjs --test-concurrency=1` **25/25 PASS**; `bench-vms.mjs --compare --json` exit 0 (`count: 25, all_ok: true`).                                                                                                                                                                                          |
| 19  | P2       | Metadata/doc drift (`muted-metadata`, `cartridge-machine` filter, stale docs)                       | **DONE** (PR #36017 + PR #36061 + #37053) | **FULLY VALIDATED (checks + unit + E2E)** | M3 (#36017) synced `THIRD_PARTY_NOTICES.md`/`CENSUS.json`/`INDEX.md`/`STATUS.md`; M5 (#36061) fixed `cartridge-machine` in `super/play.mjs`; M6 (#37053) synced `app-metadata.json`, `packaged.json`, `run-support.json`, `vendored-cartridges.json`, `sudoku.svg`, and `shell-and-public.test.mjs`; `test_app_genres_and_icons.py` 19/19 PASS.                                      |

---

## Pass 1 Census Summary (Items A1–E6)

- **Complete, Merged & Verified on `main` (all Pass-1 items A1–E6)**:
  - **Wave 1 (`64f3854797`, PRs #36020, #36004, #36017, #36006)**: A1, A2, A3, A4, A5 (+ Audit-1 live `ATLAS_DOOR_TOKEN` & `pm-search-door` provisioning), B1, B4, B5, B6, C1, C3 (foundation), C4, C5, C6, C7, D1, D2, D3, D4, D5 (+ Audit-1 live `COMPILE_BUILDER_PUBLIC_KEY` provisioning), D6, E6 (PR #36017 + Audit-1 census reconciliation: `1,413/1,413` zero-loss `#28437` crosswalk disposition matching Finding #14).
  - **Wave 2 (`0eca537868`, PR #36061)**: B2, B3, C2, C3 (store seeds + UI), E1, E2, E3, E4, E5.
  - **Wave 3 / M6 (`ecf1b87520`, PR #37053)**: Tier 5 adversarial hardening across Wasm interpreter, MicroW8, `league.mjs`, `system.mjs`, `shell-and-public.test.mjs`, and catalog/icon metadata.

---

## Remaining

1. Run the final user-requested **two consecutive independent audit sessions** over the transcript logs and codebase (dispatched next by the Project Orchestrator).

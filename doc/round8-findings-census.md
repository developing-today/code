# Round 8 Findings Census & Status

**Status:** Wave 1 merged to `main` (`64f3854797`); Wave 2 (M4 + M5) pushed in Draft PR [#36061](https://github.com/developing-today/code/pull/36061) (`r8/wave2-wip-m4-m5`).

> This document records the complete 19-finding matrix (P0–P2) and Pass 1 census (A1–E6) from the full conversation audit, showing what is done vs. not done and what is fully vs. partially validated after the Round 8 teamwork run stopped on an individual LLM quota limit during **Verification Wave 3** for M4 and M5.

---

## Merged to `main` — Round 8 Wave 1 (`64f3854797`)

- **M1** ([PR #36020](https://github.com/developing-today/code/pull/36020)): `missile-command` deploy fix, `compileService`, Atlas `PM_SEARCH_DOOR_SVC`, CI deploy provenance persistence, pure-ESM Wasm 1.0 interpreter (`wasm4`/`microw8`), `>1 MiB` R2 sync & provenance, warehouse contested zones / history / exact incremental engine.
- **M2** ([PR #36004](https://github.com/developing-today/code/pull/36004)): All 7 upgraded retro console Zig cores (`n64`, `psx`, `snes`, `genesis`, `dos`, `gba`, `nes`) — 186/186 tests, 7/7 reproducible Zig WASM builds.
- **M3** ([PR #36017](https://github.com/developing-today/code/pull/36017)): 25/25 `kind: "vm"` vendoring & pinned URLs, low-count VMs expanded to >=16 cartridges, 242/242 Roc games `app_result`, 6 Wave 15 games, 1,413-entry `#28437` crosswalk, 148-entry `HARDWARE_TARGETS.md`, 100% commit-pinned `licenseUrl` foundations.
- **E2E** ([PR #36006](https://github.com/developing-today/code/pull/36006)): 100-test / 1,029-assertion opaque-box Round 8 E2E suite (`pkgs/id-explorer/test/r8-e2e/`).

## Included in Draft PR #36061 — Round 8 Wave 2 (63 files)

- **M4 — `r8/m4-ramwatch-verifier-bench` (`586f3b800f`, 48 files)**: RAM-watch expansion (60 -> 672), 25/25 VM benchmarks (`retro-baseline*.json`), `VM_CORE_SHA256_MAP` pinning, binary `PUT /try/runs/:runId/rom` (16 MiB), ROM blob retirement on delete/evict, universal `verified_roc` via `roc-score-extractor.mjs`, commit-pinned `licenseUrl` parity.
- **M5 — `r8/m5-ui-notices-league-option3` (`5af5c9a826`, 15 files)**: League Option 3 (`defaultIncludeSelfReported`), `/try/system/` auto-submit/Elo/splits/telemetry/switch notices, `/try/super/` & `/try/store/` UI updates (`licenseUrl` in Super splash, Elo/splits/submit UI, `cartridge-machine` handling), plus new unit tests (`cabinet.test.mjs`, `system.test.mjs`, `store-leaderboard.test.mjs`).

---

## Full Findings Status Matrix (All 19 Findings)

| # | Priority | Finding | Code Status | Validation Status | Details |
|---|----------|---------|-------------|-------------------|---------|
| 1 | P0 | Round 7 (`dc21ccebc8`) not live in prod (`browser-modules` + SBOM >16 MiB) | **DONE** (PR #36020) | **PARTIALLY VALIDATED** | `missile-command/game/Game.roc:486` fixed (Roc tests 136/136 & 515/515 PASS); SBOM fix already on `origin/main`. **Post-merge live `id-explorer-deploy.yml` not yet confirmed green.** |
| 2 | P0 | `compileService` not wired in production (`src/public.ts:943-948`) | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | `compile-service.mjs`, Ed25519 source-plan admission, `.wat` compiler, fail-closed `COMPILE_SERVICE_SVC` guards passed M1 Verify Wave 3 (5/5 GREEN). |
| 3 | P0 | Atlas search fails closed (`503`) in prod (`wrangler.launchpad.jsonc:55-60`) | **DONE** (PR #36020) | **PARTIALLY VALIDATED** | `PM_SEARCH_DOOR_SVC` wired in M1. **Live Atlas backend token/secret provisioning (`ATLAS_DOOR_TOKEN`) not yet verified end-to-end in prod.** |
| 4 | P0 | CI deploy provenance never persisted to live D1/R2 (`id-explorer-deploy.yml:663-705`) | **DONE** (PR #36020) | **PARTIALLY VALIDATED** | `/try/provenance/deploy` & `id-explorer-deploy.yml` wiring passed M1 Verify Wave 3 (5/5 GREEN). **Live post-deploy ingestion not yet verified.** |
| 5 | P0 | `wasm4` & `microw8` replays cannot verify in prod `workerd` | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | Pure-ESM Wasm 1.0 interpreter with cumulative table/memory/locals bounds & bit-identical SHA-256 parity passed M1 Verify Wave 3 (5/5 GREEN). |
| 6 | P1 | `>1 MiB` R2 `PUT` uploads bypass SuperWorld live sync & drop `extraProvenance` | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | Fixed & verified in M1 Verify Wave 3 (5/5 GREEN). |
| 7 | P1 | Retro console Zig cores are homebrew subsets (`n64`, `psx`, `snes`, `genesis`, `dos`, `gba`, `nes`) | **DONE** (PR #36004 + M4) | **PARTIALLY VALIDATED** | M2 merged 7 upgraded cores (186/186 tests, 7/7 reproducible builds, 5/5 Verify Wave 2 GREEN). M4 adapter/registry sync is in Draft PR #36061 (**M4 Verify Wave 3 interrupted**). |
| 8 | P1 | RAM-watch Option 1 covers only 62/1,393 (4.45%) vendored; manual submit; 4 MiB cap | **DONE (WIP in M4+M5)** | **PARTIALLY VALIDATED** | Expanded 60 -> 672 (`642/1,438` exact SHA-256 + 8 `autoMatchSystem` patterns), binary `PUT /try/runs/:runId/rom` (16 MiB), auto-submit in `/try/system/`. **M4 & M5 Verify Wave 3 interrupted by quota.** |
| 9 | P1 | Native `verified_roc` Option 4 validators cover only 6 Roc apps | **DONE (WIP in M4)** | **PARTIALLY VALIDATED** | M3 merged 242/242 Roc games `app_result` (#36017). M4 adds universal `roc-score-extractor.mjs` (**M4 Verify Wave 3 interrupted**). |
| 10 | P1 | Multi-metric / Elo / splits UI gaps (`system/`, `super/cabinet.mjs`, `store/store.mjs`) | **DONE (WIP in M5)** | **PARTIALLY VALIDATED** | Implemented in M5 with `cabinet.test.mjs`, `system.test.mjs`, `store-leaderboard.test.mjs`. Went 4/5 on Verify Wave 2; **Verify Wave 3 interrupted**. |
| 11 | P1 | Option 3 fallback default-unhide exception & `enableTelemetry: false` hardcoded | **DONE (WIP in M5)** | **PARTIALLY VALIDATED** | `league.mjs` `defaultIncludeSelfReported` + `system.mjs` `enableTelemetry` preservation & per-`systemId` overrides (77/77 unit + 8/8 E2E PASS). **Verify Wave 3 interrupted**. |
| 12 | P1 | VM repo vendoring incomplete (5/25 `kind: "vm"`) & unpinned `system-registry.mjs` URLs | **DONE** (PR #36017) | **FULLY VALIDATED (code/Wave 3)** | 25/25 `kind: "vm"` pinned in `vendor_sources.json` & `system-registry.mjs` (M3 5/5 GREEN). **Check `vendor-sync.yml` run `53034663353` completion for live mirrors.** |
| 13 | P1 | First-load notice `licenseUrl` empty & no re-fire on in-page cartridge switch | **DONE (WIP in M4+M5)** | **PARTIALLY VALIDATED** | M3 merged foundation (394/394 `licenseUrl`, #36017). M4 adds 424/424 store seeds; M5 passes `licenseUrl` to Super & re-fires on switch. **M4 & M5 Verify Wave 3 interrupted.** |
| 14 | P1 | Catalog & `#28437` Roc Arcade backlog (~827+ entries, 3 low-count VMs, stale docs) | **DONE (partial backlog scope)** | **FULLY VALIDATED (M3 Wave 3)** | M3 (#36017) expanded low-count VMs to `glulx:21`, `microw8:32`, `zzt:16` (all 25 VMs >=16), added 6 Wave 15 games, created 1,413-entry `#28437` crosswalk & 148-entry `HARDWARE_TARGETS.md`, closed `#28451` & `#28438`, posted 14 reconciliation comments, updated `CENSUS.json`/`INDEX.md`/`STATUS.md`. *(Full ~827-game `#28437` backlog remains a multi-session program.)* |
| 15 | P2 | No explicit "contested zones" model/overlay in Warehouse | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | `computeContestedZones` implemented & verified (M1 5/5 GREEN). |
| 16 | P2 | `super_cabinet_history` asymmetry | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | Bidirectional sync fixed & verified (M1 5/5 GREEN). |
| 17 | P2 | Warehouse simulator fast-path divergence (`placeNextCabinetFast`) | **DONE** (PR #36020) | **FULLY VALIDATED (unit/Wave 3)** | Deleted `placeNextCabinetFast`, replaced with exact O(1) incremental engine (248/248 tests PASS, M1 5/5 GREEN). |
| 18 | P2 | Benchmark coverage (`bench-vms.mjs` 16/25 VMs) | **DONE (WIP in M4)** | **PARTIALLY VALIDATED** | All 9 retro baselines added (`retro-baseline*.json`), 25/25 passing `<16.67ms` (656/656 `platforms/test`). **M4 Verify Wave 3 interrupted.** |
| 19 | P2 | Metadata/doc drift (`muted-metadata`, `cartridge-machine` filter, stale docs) | **DONE** (PR #36017 + M5) | **PARTIALLY VALIDATED** | M3 (#36017) synced `THIRD_PARTY_NOTICES.md`/`CENSUS.json`/`INDEX.md`/`STATUS.md`; M5 fixed `cartridge-machine` in `super/play.mjs` (**M5 Verify Wave 3 interrupted**). |

---

## Pass 1 Census Summary (Items A1–E6)

- **Complete & Merged**: A1, A2, A3, B1, B5, C1, C4, C5, C6, C7, D3, D4 — plus Wave 1 merges for A4, A5, B4, B6, C3, D1, D2, D5, D6.
- **In Draft PR #36061 (Wave 2 — needs Verify Wave 3)**: B2, B3, C2, E1, E2, E3, E4, E5 (plus M4/M5 portions of C3, E6).

---

## Remaining / Not Yet Done

1. Finish **Verification Wave 3** for M4 (`586f3b800f`) and M5 (`5af5c9a826`).
2. Run **Wave 3 (M6)**: full `pkgs/id-explorer/test/r8-e2e/` suite (100 tests / 1,029 assertions from #36006), Tier 5 adversarial hardening, and whole-project audit.
3. Confirm live CI & deployments on `main`: `id-explorer-deploy.yml` (Run `53034634509` + new push after merging Wave 2), `vendor-sync.yml` (Run `53034663353`), live `/try/store/api/semantic`, live `/try/store/api/atlas` (`ATLAS_DOOR_TOKEN`), and live D1/R2 deploy provenance ingestion.
4. Run **two consecutive independent audit sessions** reviewing every item and transcript log, as requested.

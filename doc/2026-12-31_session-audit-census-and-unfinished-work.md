# Session Audit Census & Unfinished Work (2026-12-25 to 2026-12-31)

**Audited against:** `origin/main` = `71d3fb0a2f475415068e7c7c2718758ae4726c95` (local `HEAD` = `bc28955800`)  
**Audit timestamp:** 2026-12-31T18:50Z

> **Headline Finding:** Although three separate Victory Audits (`victory_auditor_m8`, `victory_auditor_1`, `victory_auditor_r2`) signed off on milestone slices at their respective checkpoints, live verification against `origin/main` (`71d3fb0a2f`) reveals **significant unfinished items, masked failures, and active `main` CI regressions** across every phase—including an unimplemented user requirement (CI pre-installed container), a silently timing-out nightly warmup cache (`id-e2e-nightly.yml` timed out at 35m in **both** `52954747917` and `52990147037` with `upload-artifact` skipped), zero cartridge-machine wiring on Android/Native/TUI/Offline surfaces, a broken `vm-bench.yml` gate, and 6 failing workflows on `main` (4 broken by concurrent Roc nightly upgrade `f6de4edbf2` that were missed because R2 ran a 2-check scoped dispatch).

---

## Pass 1 — Complete Census of Every Request, Detail, Feature & Aspect

All **17 prior user requests** map into **5 chronological phases** and **53 distinct trackable items**:

### Phase I — Epic #31813, Issue #32083 & `/teamwork` through M8 (Requests 1–9)
- **Req 1**: Complete [Epic #31813](https://github.com/developing-today/code/issues/31813) (*Virtual Machines, Cartridges, Performance & Observability*; 19 original + 2 added = 21 child issues) via `/teamwork`, merging into `main` as things complete:
  - **1.1** Shared WASM-first architecture & minimal profile (`#31691`): shared VM adapter contract, host-ABI validation, snapshot/restore, deterministic stepping, `pkgs/id/platforms/fantasy-console/minimal-profile.toml`.
  - **1.2** CHIP-8 cartridge console (`#31678`): browse without replacing active cart, insert, eject, pause/resume, single-step, timer tick, reset.
  - **1.3** Super-CHIP & XO-CHIP extensions (`#31680`): pure-Roc `pkgs/id/apps/chip8/game/Game.roc` + Zig WASM core + snapshot profile isolation.
  - **1.4** CHIP-8 CC0-1.0 cartridge bulk import & provenance (`#31684`): curated ROMs, license/trademark screening, smoke harness.
  - **1.5** Per-system & per-game cabinets for all 15 additional VM/console issues (`#31695`–`#31719` + 5 bonus systems `dos`, `snes`, `genesis`, `psx`, `n64`).
  - **1.6** Licensing, clean-room provenance & attribution notices (`notices/*.json`, `THIRD_PARTY_NOTICES.md`, UI notice panels, first-load notice, bundling notices across every distribution surface).
  - **1.7** Cross-platform compatibility across all 5 ID surfaces: Launchpad Web/CDN, Android APK/WebView, Desktop Native (`id-native-shell`), TUI/Remote (`id-tui-shell`), Offline bundles/Preservation/Portable/Midway.
  - **1.8** Performance budgets, diagnostics, observability & release gates (`#31724`, `#31893`, `#32784`):
    - **1.8a** Benchmark harness, schema, regression gate (`--strict-budgets`), and `.github/workflows/vm-bench.yml` CI (x86_64 + ARM64).
    - **1.8b** Multi-target baselines (x86_64 Node, native Wasmtime vs Wasmi, Pulley, physical Android mid/low-end, physical ARM64 desktop, browser/native presenters).
    - **1.8c** Incumbent Roc apps benchmarked & instrumented with live diagnostics alongside cartridge machines.
    - **1.8d** Hosted phases (Worker / DO / D1 / queue / network) instrumentation & telemetry.
    - **1.8e** CPU / power / thermal trend telemetry.
  - **1.9** Live production deployment E2E (`live_deployment_e2e.mjs` against `https://id-launchpad.developing-today.workers.dev`).
  - **1.10** Epic/issue tracking hygiene (closing child issues, checking off Epic checkboxes, updating triage labels, merging PRs into `main`).
- **Req 2**: [Issue #32083](https://github.com/developing-today/code/issues/32083) — *"Either reword so they aren't platforms ... or make it so some significant subset of roc apps literally run on the virtual machines directly"*:
  - **2.1** Declaration schema & fail-closed `#21467` promotion gate (`pkgs/id/platforms/fantasy-console/check_declarations.py`).
  - **2.2** Complete UI, store, catalog, route, title, TOML, and documentation terminology alignment (`cartridge-machine` vs `roc-app-platform`).
  - **2.3** General-app compatibility matrix (measured Roc-app conformance if claiming platform status).
- **Reqs 3–9**: `/teamwork continue` / `Continue` through Milestone M8 (`14a7dd71d`).

### Phase II — Fix or Remove Monolithic `nix flake check` (Request 10)
- **10.1** Fix or remove bare monolithic `nix flake check` (PR `#34328`).
- **10.2** Guarantee 100% check coverage (47 PR checks + 8 heavy nightly checks with drift guards).
- **10.3** Preserve repo CI policies & contracts (`id-smoke-check.test.sh`, `check-ci-policy-agreement.sh`, `release-gate.sh`).

### Phase III — Fix All Failures, Speed Up Every Check, Maximize Caching, Pre-Matrix Warmup & Container Pre-installation (Requests 11–12)
- **11.1** Fix all failures & ensure all checks pass (`id-check.yml`, `id-e2e-nightly.yml`).
- **11.2** Make tests as fast as possible within every check (`lint-and-static` batching, `roc-test.sh` parallelization, `idWebNoCheck` unification, `test-shard-0..3` rebalancing, `integrationTestRunner`, `playwright-e2e-test.nix` internal parallelism).
- **11.3** Ensure everything is cached as much as possible.
- **11.4** Evaluate & implement pre-matrix build cache warmup (`id-e2e-nightly.yml` + `id-check.yml`).
- **11.5** *"ensure container has as many pre installed as it can"* — pre-baked CI container with Nix, Rust, Bun, Playwright, `ripgrep`, `mold`, etc.

### Phase IV — Further Speedups, Prevent Duplication, Crane & Artifact-Backed Local Nix Cache (Requests 13–16)
- **13.1** Prevent duplication across builds/tests (PR `#35279`, PR `#35296`).
- **14.1 / 15.1** Share Crane `checkCargoArtifacts` across matrix jobs & fix remaining main lints (PR `#35296`).
- **16.1** Complete & merge artifact-backed `file://` local Nix binary cache (PR `#35781`).

### Phase V — Repo-Wide Performance, Fixes & Path-Based Test Filtering (Request 17)
- **17.1–17.13** Milestones M1–M5d (PRs `#35814`, `#35808`, `#35810`, `#35835`, `#35848`, `#35880`, `#35931`, `#35975`): code/Roc fixes, Crane `cargoVendorDir`, `mold`, drop unneeded web/Roc defaults, nightly warmup speedup, workflow path-filtering & idle-skip gates, `id-changed-checks.py`, formatting sweep, workspace-wide `cargo-check`/`clippy-lint` fixes, and live CI verification.

### Cross-Cutting Repo Policy & Hygiene Aspects
- **X.1** Fleet schedule registry updates (`doc/fleet-schedule-registry.md`) per `AGENTS.md`.
- **X.2** Workspace / git worktree / branch / untracked artifact cleanup.

---

## Pass 2 — Detailed Item-by-Item Validation Matrix

Status legend: **COMPLETE** | **PARTIAL** | **REGRESSED ON MAIN** | **BROKEN / MASKED** | **NOT DONE / DEFERRED** | **BLOCKED (HANDS-ONLY)**

| ID | Item | Status | Ground-Truth Evidence on `origin/main` (`71d3fb0a2f`) & Live CI |
| :--- | :--- | :--- | :--- |
| **1.1** | Shared WASM-first architecture & minimal profile (`#31691`) | **COMPLETE** | Shared adapter contract, `minimal-profile.toml`, host-ABI validators, and deterministic snapshot/restore verified across all 22 adapters (`pkgs/id-explorer/platforms/adapters/`). |
| **1.2** | CHIP-8 console (`#31678`): browse/insert/eject/pause/step/timer/reset | **COMPLETE** | Implemented in `pkgs/id/apps/chip8/game/Game.roc:83` and `pkgs/id-explorer/platforms/chip8-console.mjs:190-571`. |
| **1.3** | Super-CHIP & XO-CHIP (`#31680`) | **COMPLETE** | Implemented in `Game.roc:6-244` (2,903 LOC) + `chip8_core.zig` (1,278 LOC), `v_ver: 3` profile-isolated snapshots, verified by `smoke_chip8_roms.py`. |
| **1.4** | CHIP-8 CC0 cartridge import (`#31684`) | **PARTIAL** | All **76** CC0-1.0 `.ch8` ROMs (`40` chip8, `17` superchip, `19` xochip) checked in and smoke-tested (`manifest.json`), with 12 held / 16 excluded. **Minor gap:** `pkgs/id/apps/chip8/README.md` is stale. |
| **1.5** | 15+ system cabinets (`#31695`–`#31719` + 5 extra) | **PARTIAL (SUBSETS ONLY)** | All 22 adapters (25 system IDs, 23 `.toml` declarations) exist and work on synthetic fixtures; `#31708` (`lowres-nx`) license audit resolved cleanly. **Caveats:** (a) **0 of 22** are full ported upstream engines (`vircon32` is not binary-compatible with `.v32`; `makecode-arcade` rejects TS/UF2/PNG; `pico8` rejects `.p8.png`/`#include`; `tic80` rejects `CODE_ZIP`/non-Lua; `pyxel` isn't CPython); (b) **none** of the 1,393 remote entries in `vendored-cartridges.json` are executed against adapters in CI; (c) 9 console `.toml` files (`gb`, `gbc`, `gba`, `nes`, `dos`, `snes`, `genesis`, `psx`, `n64`) still say "audio omitted" despite active PCM audio. |
| **1.6** | Licensing & `THIRD_PARTY_NOTICES.md` | **PARTIAL** | Complete on Launchpad Web (`22` `notices/*.json` + 846-line `THIRD_PARTY_NOTICES.md`). **Broken/missing elsewhere:** omitted from Android APK (`OfflineAssets.java:21-28` degrades to stripped fallback with `licenseText: null` & broken `THIRD_PARTY_NOTICES.md` link), Native Shell, TUI Shell, `offline-recovery-v1`, `portable.mjs`, `offline-shell-build.mjs`, and `midway-release.mjs`. |
| **1.7** | Cross-platform compatibility (5 surfaces) | **PARTIAL (1/5 SURFACES)** | **Web/CDN: YES (25/25).** **Android APK: NO** (`0` adapters/fixtures/`system/*` in APK; `/try/system/` missing from `HostedLinks.java:28-30` and `CatalogRouting.java:55-74`). **Desktop Native (`id-native-shell`): NO (0/25).** **TUI (`id-tui-shell`): NO (0/25).** **Offline/Preservation/Portable/Midway: NO (0/25).** |
| **1.8a** | VM benchmark harness & `vm-bench.yml` | **REGRESSED ON MAIN** | Passed at M8 (`52141406181`), **now FAILING on BOTH x86_64 and ARM64** in scheduled run `52989401716` (`2026-12-31T15:19Z`): `zmachine` adapter fails with `missing_core_wasm`, and `host-bridge.test.mjs` test 11/3 (`chip8-stdio`) `# SKIP`s in CI. |
| **1.8b** | Multi-target baselines (`#31893` / `#32784`) | **BLOCKED (HANDS-ONLY) + PARTIAL** | 20 x86_64 devbox entries in `baselines.json` + 3 stdio files (`NO-BASELINE`). **Missing:** 3 `physical-pending` targets (`android-webview-midrange`, `android-webview-lowend`, `desktop-arm64`) have `measured: null` on `#32784`; no committed CI ARM64 baseline JSON; `gbc`, `dos`, `snes`, `genesis`, `psx`, `n64`, `wasmtime-interp` (Pulley), and all real browser/Android/native presenters are unmeasured. |
| **1.8c** | Incumbent Roc apps benchmarks & live diagnostics | **NOT DONE** | `doc/2026-12-27_vm-baselines-31893.md:86-87` records *"Representative Roc workloads on Web/Android/native presenters: not measured."* In `player.mjs:2838-2869,4368-4383`, `#vm-diagnostics-mount` only renders a static null placeholder for all Roc apps and only updates inside `if (id === "chip8")`. |
| **1.8d** | Hosted Worker / DO / D1 / queue / network phase telemetry | **NOT DONE** | 100% of `baselines.json`, `evidence/31893/*`, `player.mjs:2865`, and `system.mjs:2044` hardcode `remotePhases: { state: "unknown", workerMs: null, doMs: null, d1Ms: null, queueMs: null, networkMs: null }`. |
| **1.8e** | CPU / power / thermal trend telemetry | **NOT DONE** | `timings.cpuWallRatio` is `null` in 100% of entries; **zero** CPU%, battery/power, or thermal-throttling fields or collectors exist. |
| **1.9** | Live production E2E (`live_deployment_e2e.mjs`) | **NOT DONE** | `#32521` closed `2026-12-28T15:26Z` and live `/version` is `91c18098...`, yet live production E2E was **never run** or logged on `#32784`—and production deploys are now broken *again* by `missile-command` in `id-explorer-deploy.yml` run `52998529769`. |
| **1.10** | Epic `#31813` issue hygiene | **PARTIAL** | Epic `#31813` and all 21 child issues are `CLOSED/COMPLETED`, **but 20/21 checkboxes in Epic `#31813`'s body remain `- [ ]`** and all 21 closed issues still carry `status/needs-triage`. |
| **2.1** | `#32083` declaration gate & `#21467` conformance check | **COMPLETE** | `check_declarations.py` rejects `kind = "platform"`, requires `roc_app_platform: bool` + `[compatibility]`, and enforces strict majority before promotion. |
| **2.2** | `#32083` terminology rewording everywhere | **PARTIAL** | Completed in store shelves, console headers, `system-registry.mjs`, Super Arcade curation. **Lingering drift:** folder `pkgs/id/platforms/fantasy-console/`, route `/try/platforms/*`, `pkgs/id-explorer/platforms/index.html:9`, `minimal-profile.toml:21-23`, 4 TOML `display_name`s, and 4 historical `pkgs/id/book/research/` files. |
| **2.3** | `#32083` measured Roc-app compatibility matrix | **NOT DONE** | 0/23 cartridge machines carry `[conformance]` or a measured Roc-app compatibility matrix. |
| **10.1–10.3** | Remove monolithic `nix flake check` (PR `#34328`) | **COMPLETE** | 0 executable bare `nix flake check` calls remain; 100% check coverage preserved; all 10 CI contract scripts pass. |
| **11.1** | Fix all failures & ensure all checks pass (Phase III) | **REGRESSED ON MAIN** | Currently **RED on `main`** (see 17.13). |
| **11.2a–c** | Batching, `roc-test.sh` parallelization, `idWebNoCheck` | **COMPLETE** | Merged in PRs `#34370`, `#34371`, `#35279`. |
| **11.2d** | Rebalance `test-shard-0..3` | **PARTIAL** | `test-shard-sandbox.sh:114-120` still deals round-robin `i % count` plus `--bins` & `--doc` on shard 0 (~8.4m skew). |
| **11.2e** | Optimize `integrationTestRunner` in `flake.nix` | **NOT DONE** | `pkgs/id/flake.nix:378` still uses raw `pkgs.stdenv.mkDerivation` + `cargoSetupHook` (no Crane artifacts, no `mold`). |
| **11.2f** | Parallelize `playwright-e2e-test.nix` internal server suites | **NOT DONE** | Still runs `primary` and `secondary` server suites serially (~23.5m) inside each VM. |
| **11.3** | Cache everything as much as possible | **PARTIAL** | `id-check.yml:557` cache key omits `pkgs/id/web/src/**` and `pkgs/id/examples/roc-world/**`; `id-e2e-nightly` cache upload is broken; uncached `pip install jsonschema==4.25.1`, `apt-get install ripgrep`, `npm install playwright-core@1.63.0`. |
| **11.4** | Pre-matrix build cache warmup | **PARTIAL (1 WORKS, 1 BROKEN)** | `id-check.yml` `warmup-cargo-deps` works (`1m34s` hit); `id-e2e-nightly.yml` `warmup` is **broken / timing out**. |
| **11.5** | Pre-installed CI container | **NOT DONE / DEFERRED** | Never implemented. All non-KVM jobs still run on bare `ubuntu-24.04` VMs. |
| **13.1** | Prevent duplication (PRs `#35279`, `#35296`) | **PARTIAL** | `mcpx.yml:343` & `490` still run `bun test plugin/core/` twice; `id-check.yml:663` downloads 1.8 GB `id-check-cargo-nix-cache` for `test-rust-examples` (`useSharedCargoArtifacts = false`). |
| **14.1–16.1** | Shared Crane `checkCargoArtifacts` & local `file://` Nix cache | **COMPLETE (in `id-check.yml`)** | Proved `-36.3%` total / `-41.0%` matrix runner-minutes in `52954709970` vs `52918833434`. |
| **17.1–17.2** | M1 fixes & M2 Crane `cargoVendorDir` | **COMPLETE** | Merged cleanly; F4 (`roc-test`) later regressed by `f6de4edbf2`. |
| **17.3** | M2 trim artifact, remove MNC, `max-parallel: 23` | **PARTIAL** | MNC remains in `id-check.yml` `lint-and-static:506` & `world-snapshot-arm64:375`; stale header comments at lines 12, 20. |
| **17.4** | M2 enable `lld`/`mold` fast linker (F8) | **PARTIAL** | Wired into `pkgs/id/flake.nix:130`, **NOT** wired into the 5 raw Cargo jobs in `id-check.yml`. |
| **17.5** | M2 drop unneeded `buildWebAssets`/`compileRocWorldHost` (F9) | **PARTIAL** | `cargo-check`, `clippy-lint`, `test-crate-integration` retain `buildWebAssets = true` due to `id-web/src/assets.rs:26` `#[folder = "../../web/dist"]`. |
| **17.6** | M2 speed up `id-e2e-nightly.yml` warmup (F10) | **BROKEN / MASKED** | Timed out at 35m12s in **both** `52954747917` and `52990147037` (masked by `continue-on-error: true`); `upload-artifact` skipped. |
| **17.7–17.11** | M3 workflow optimizations & idle-skip gates | **PARTIAL / REGRESSED** | `mcpx.yml` `basic: test` not split; `container-images.yml` `build` not batched & still uses MNC; `nix-ci.yml` has no idle-skip gate; `id-explorer-deploy.yml` (`52998529769`), `fleet-smoke.yml` (`52989326423`), `scripts-test.yml` (`52988930229`), `pm-stack-tests.yml` (`52989335262`), `id-roc-game.yml` (`52988977548`) are **FAILING on `main`**. |
| **17.12** | M4 path-based filtering (`id-changed-checks.py`) | **COMPLETE** | Fail-closed classifier + tests wired into `id-check.yml` and `id-e2e-nightly.yml`. |
| **17.13** | M5–M5d formatting, workspace lints & live green CI | **REGRESSED ON MAIN + INCOMPLETE VERIFICATION** | R2 only verified a **2-check scoped dispatch** (`53008268866`). Latest full scheduled run `53001833920` had **5 failures** (`test-unit`, `roc-examples`, `roc-test`, `lint-and-static`, `clippy-lint`); all 3 `f6de4edbf2` regressions remain on `origin/main`. |
| **X.1** | `doc/fleet-schedule-registry.md` updates | **NOT DONE (RULE VIOLATION)** | All 7 modified scheduled workflows have stale rows dated `2026-12-24`–`2026-12-27`. |
| **X.2** | Workspace & git hygiene | **NOT DONE** | 29 orphaned git worktrees, 50+ unpruned local branches, untracked root files (`PROJECT.md`, `TEST_INFRA.md`, `TEST_READY.md`, `.agents/teamwork/`), local `main` 1,059 commits behind `origin/main`. |

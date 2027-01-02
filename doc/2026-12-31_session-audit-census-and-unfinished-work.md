# Session Audit Census & Unfinished Work (2026-12-25 to 2026-12-31)

> **Current status** — See the [living tracker #36101](https://github.com/developing-today/code/issues/36101) and the dated recheck below. The two original passes are preserved as historical findings. In both passes, the console controls belong to #31684 and the CC0 import to #31678.

**Audited against:** `origin/main` = `71d3fb0a2f475415068e7c7c2718758ae4726c95` (local `HEAD` = `bc28955800`)  
**Audit timestamp:** 2026-12-31T18:50Z

> **Headline Finding:** Although three separate Victory Audits (`victory_auditor_m8`, `victory_auditor_1`, `victory_auditor_r2`) signed off on milestone slices at their respective checkpoints, live verification against `origin/main` (`71d3fb0a2f`) reveals **significant unfinished items, masked failures, and active `main` CI regressions** across every phase—including an unimplemented user requirement (CI pre-installed container), a silently timing-out nightly warmup cache (`id-e2e-nightly.yml` timed out at 35m in **both** `52954747917` and `52990147037` with `upload-artifact` skipped), zero cartridge-machine wiring on Android/Native/TUI/Offline surfaces, a broken `vm-bench.yml` gate, and 6 failing workflows on `main` (4 broken by concurrent Roc nightly upgrade `f6de4edbf2` that were missed because R2 ran a 2-check scoped dispatch).

---

## Pass 1 — Complete Census of Every Request, Detail, Feature & Aspect

All **17 prior user requests** map into **5 chronological phases** and **53 distinct trackable items**:

### Phase I — Epic #31813, Issue #32083 & `/teamwork` through M8 (Requests 1–9)

- **Req 1**: Complete [Epic #31813](https://github.com/developing-today/code/issues/31813) (_Virtual Machines, Cartridges, Performance & Observability_; 19 original + 2 added = 21 child issues) via `/teamwork`, merging into `main` as things complete:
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
- **Req 2**: [Issue #32083](https://github.com/developing-today/code/issues/32083) — _"Either reword so they aren't platforms ... or make it so some significant subset of roc apps literally run on the virtual machines directly"_:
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
- **11.5** _"ensure container has as many pre installed as it can"_ — pre-baked CI container with Nix, Rust, Bun, Playwright, `ripgrep`, `mold`, etc.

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

<!-- prettier-ignore -->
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

---

## Performance handoff · 2026-12-31

[Original census](https://github.com/developing-today/code/blob/afef21dbdfa80d1b2f0bd093fde3af1ed7f76de0/doc/2026-12-31_session-audit-census-and-unfinished-work.md) in #36062. The [current census](https://github.com/developing-today/code/blob/docs/session-audit-census-2026-12-31/doc/2026-12-31_session-audit-census-and-unfinished-work.md) and [#36101](https://github.com/developing-today/code/issues/36101) share a matrix.

**Round 4 · 2027-01-01 UTC** began at [33d3f731](https://github.com/developing-today/code/commit/33d3f7310726a670e9e6d48ef95ca79717a34d14) with 47 numbered requirements and 182 added findings. All 17 requests remain in scope. The original 53 count is unresolved. A merged change still requires full CI, live proof where applicable and independent review. Final all-pass audits **0/2**.

66 Round 4 PRs merged including five through parents. Public 10bb09da verified live 32/32. #36546 read-only inventory [run 53132878859]. Full [run 53131715159] has all 23 matrix checks enabled. Nightly [run 53124505795] warmup passed. #32784 requires devices.

327-row review before X.281 found 21 with unconfirmed merges, 20 lacking PRs, 40 without a direct run, zero broken references. 201 runs, 130 green, 52 failed including controls, 8 cancelled, 11 active.

<!-- prettier-ignore -->
|ID|Scope|Status|Finishing PR|Evidence or outstanding check|
|---|---|---|---|---|
|1.1|Shared contract, ABI, deterministic snapshots and minimal profile|proof ready|#36216, #36300, #36463, #36489|Main [run 53127277452] job 164515640383 155/155, cases 102–109 ABI and isolation, 145–155 restore, fuel and unbounded override. X.263.|
|1.2|CHIP-8 controls, browse and timers|proof ready|#36214, #36225, #36229, #36324, #36309|[run 53127277452] 155/155 including browse, ejection, paused checkpoints, timer-only tick, reset and ROM isolation.|
|1.3|Super-CHIP and XO-CHIP across Roc, Zig and snapshots|proof ready|#36214, #36225, #36229, #36324, #36309|[run 53127277452] 93–109 real stdio and Wasm, XO profiles, timers, memory boundaries, invalid save rollback and audio.|
|1.4|76 CC0 carts, exclusions, provenance, smoke and README|proof ready|#36150, #36155, #36164, #36226|[Fleet][proof-1] passed 18 importer tests and verification of 104 entries and 76 admitted, plus README formatting.|
|1.5|All system/game cabinets, fidelity, vendored tests and audio|in progress|#36153, #36160, #36164, #36186, #36203, #36219, #36220, #36225, #36227, #36229, #36232, #36236, #36237|[run 53127277452] job 164515640410 482/1438 first frames. Required 94 passed. Zero on seven systems incl. X.265. First frame cannot establish playability.|
|1.6|Notices and attribution, first use and every artifact|in progress|#36154, #36155, #36160, #36181, #36188, #36191, #36193, #36213, #36249|[Live](https://github.com/dezren39/fleet/actions/runs/53099972671/job/164430585549) license bytes passed. [TUI](https://github.com/developing-today-forks/fleet/actions/runs/53098886646) 25/25 and ledger cmp. Verify all surfaces and packages.|
|1.7|25 machine IDs and five surfaces|in progress|#36154, #36158, #36167, #36170, #36181, #36188, #36191, #36193, #36198, #36199, #36201, #36230, #36233, #36243|[run 53082421149] both APKs, 219 assets and 25 offline Chromium routes. Live 25/25. Native and TUI merged, X.158 and X.189. Android device and package verification pending.|
|1.8a|Strict VM gate, both architectures and bridge|audited|#36102, #36108|[run 53127277452] main 90cc609f all 3 green, 155 ABI and bridge checks, ARM and x86 strict gates and full inventory. x86 coverage X.262.|
|1.8b|Runtimes, presenters, all profiles, physical targets|BLOCKED|#36133, #36184, #36200, #36204, #36496, #36508, #36512|[run 53127277452] hosted ARM/x86. #32784 still needs midrange and low-end Android and a physical ARM64 desktop. Follow pkgs/id/benchmarks/vm/device/README.md. No emulator or cloud substitution.|
|1.8c|Ordinary Roc performance and diagnostics|in progress|#36161, #36195|[run 53082392814] captured 625 Chromium frames. [Real guest parity](https://github.com/dezren39/fleet/actions/runs/53097757527) 7/7, [390×844 Chromium](https://github.com/dezren39/fleet/actions/runs/53097885404) 7/7 using catalog-matched modules on 7b5e7f83. Signed-in staging pending.|
|1.8d|Hosted timing split|in progress|#36172, #36174, #36246, #36282|[run 53121282415] 10bb09da serves queue-probe/v1. [run 53131761594] inventory pending. One synthetic event only after both bindings verified.|
|1.8e|Resource trends|in progress|#36146, #36200|[run 53077854892] both CI archives verified. Two reviewers confirmed CPU samples on both architectures. No battery or thermal sensor on either host. Need physical and native samples.|
|1.9|Deploy and live E2E|proof ready|#36126, #36132, #36134, #36136, #36141, #36144, #36149, #36176, #36185, #36213, #36218, #36221, #36270|[run 53121282415] 164522290411 archived 392 apps and D1. Public 10bb09da, 62ef17bf 100%. [Chromium](https://github.com/dezren39/fleet/actions/runs/53131795057/job/164529792272) 32/32 identical SHA before and after. New changes pending.|
|1.10|Epic checklist, child links and stale triage|audited|#36241|Epic and all 21 children are closed as completed. Verified 21 checked boxes, no remaining triage label, no parent displaced. Other rows govern technical acceptance.|
|2.1|Declaration and promotion guard|proof ready|#36153|[Browser](https://github.com/developing-today-forks/fleet/actions/runs/53117514160/job/164485083355) passed 21 declaration and three Chromium tests. Catalog suite tracked in X.203.|
|2.2|Names, catalogs, title, docs and compatible routes|proof ready|#36170, #36171, #36177|[Live][proof-3] 10bb09da machine notices, Super and store. Source and legacy terminology review remains open.|
|2.3|Measured general Roc compatibility|proof ready|#36159, #36180|All 22 jobs green in [run 53082392814]. 98 + 98 + 98 + 97 Roc hosts passed. Job 164397638710 recorded 0 accepted for every machine, 9,775 measured rejections. No inference of guest compatibility.|
|10.1|Remove bare flake check|in progress|#34328, #36109|[run 53084238826] tested the guard. [run 53090070858] job 164399345560 selected named checks. Verify aggregate and fallback on final main.|
|10.2|Full inventory and drift checks|audited|#36109|[run 53084238826] job 164380810238 tested the live flake and negative cases. Check actual execution separately under 17.13.|
|10.3|CI policy, smoke and release contracts|proof ready|—|[run 53116404951] lint and [run 53115517533] main job 164478771416 all ten smoke cases passed.|
|11.1|All checks including nightly|in progress|—|[run 53114715193] on older 83305a49 failed batch lint. [run 53115241673] main warmup. Full ID candidate [run 53116810773].|
|11.2a|Static batching|in progress|#34370|[run 53090070858] job 164401088105 batched 18 checks and reported individual results. Red steps remain under X.53, X.99 and X.142.|
|11.2b|Roc test parallelism|proof ready|#34371, #36332|[run 53116810773] 164506484806 completed 204 Roc targets with four jobs. Check current main.|
|11.2c|Shared web build|in progress|#35279|Main flake.nix uses idWebNoCheck at six sites. [run 53088240966] ran all eight heavy jobs. Firefox still red.|
|11.2d|Rust shard balance|in progress|#36117, #36335, #36349|[run 53114180740] lanes 0/2/3 reported 2180/2181/2180 selectors and 2363/2393/2613 s with failures. X.217/218/221. Not green.|
|11.2e|Integration runner reuse|in progress|#36125, #36338|[run 53124505795] producer 164511741122 published 1,191 verified paths, immutable artifact 18397542195, 1,394,003,974 B. Verify both consumers.|
|11.2f|Playwright server parallelism|proof ready|#36107, #36319, #36321|[run 53096145095] all eight heavy checks, 26/26 child exits each for Chromium and Firefox including signed pairs. Verified code blobs and logs independently. Merged. Main [run 53114225916]. Offline gap X.186.|
|11.3|Cache keys and remaining installs|in progress|#36104, #36114, #36136, #36144|[run 53116810773] 164492833109 saved v4 hash including web and roc-world inputs, 164484436779 saved pip and npm. [run 53124505795] verified upload. Check exact hit and remaining installs.|
|11.4|Both warmups|in progress|#36104, #36114|Main [run 53115241673] verified artifact 18391769817, 270515348 bytes. Jobs 164487853022/044/054 consumed it and passed. ID check pending.|
|11.5|Preinstalled CI image|proof ready|#36139, #36187, #36238|Main image [run 53087644146] sha256 19a8a970 with two attestations. Exact consumer job 164399655336 [run 53090070858] passed 7/7 + 1/1 with network disabled. Verify complete main run.|
|13.1|Duplicate tests and artifact transfers|proof ready|#36114, #36140, #36157|[run 53116810773] 164506484684 and 164506484806 skipped transfer. 21 other matrix jobs downloaded. [run 53091816154] 164405241806 Go unit and E2E sampling. X.275 new lint failure.|
|14.1|Shared Crane artifacts|proof ready|#35296|[run 53090070858] producer 164401088088 and consumer 164408632779 used identical g87kb1kp artifact. Check other downstream jobs.|
|15.1|Remaining main lints|in progress|#35296, #36118–#36121, #36318, #36320, #36325|[run 53090070858] lint and clippy still failed. See X.53, X.99, X.141 and X.162.|
|16.1|Artifact-backed file cache|proof ready|#35781|[run 53090070858] job 164401088088 uploaded artifact 18382757380. 164408632779 copied g87kb1kp from file:// and decompressed that exact derivation.|
|17.1|M1 code and Roc fixes|in progress|#36014, #36103|[run 53090070858] 164408632859 all six comparisons and rejection. [run 53116810773] 164506484757 green. Confirm on latest main.|
|17.2|Crane vendor directory|proof ready|#35808, #36125|#35808 and #36125 use vendorCargoDeps in checks and integration. [run 53088240966] and [run 53090070858] imported the shared artifacts.|
|17.3|Trim artifacts, MNC, matrix fanout|proof ready|#36114, #36156, #36189, #36192|[run 53116810773] 23 checks, 21 downloads, two skips. 164492833109 uploaded 1,796,763,841 B. No magic cache action in either ID workflow. Verify on current main.|
|17.4|Fast linker in raw Cargo jobs|in progress|#36114|[run 53090070858] jobs 164399655355, 164399655295, 164399655358, 164399655347 and 164399655314 passed with LLD 23.1.1 probes and target-specific flags. Confirm main.|
|17.5|Avoid unneeded web assets and Roc host|in progress|#36125|[run 53090070858] job 164408632779 crate integration passed without the web bundle. [run 53088240966] real VM bundle test passed. Need cargo-check and clippy on main.|
|17.6|Nightly warmup and cache upload|proof ready|#36104, #36189, #36231, #36239|[run 53124505795] 164511741179 cold 1,198 paths, 270,525,693 B verified, artifact 18398476321. Eight selected. Check consumers.|
|17.7|M3 MCPX split|audited|#36138, #36140, #36157|[run 53079099068] tested disjoint unit and E2E lists plus both race jobs. Skips tracked at X.108 and X.109.|
|17.8|M3 container build batching and cache|audited|#36135|[run 53077020984] confirmed build. Main [run 53078275629] passed both jobs including GHCR upload and provenance / SBOM attestations.|
|17.9|M3 Nix idle gate|audited|#36143|[run 53077913226] full manual run green. Idle decision tested. Scheduled confirmation pending.|
|17.10|M3 deploy, Fleet and scripts|in progress|#36105 (npm)|Scripts [run 53075446890] green on both Python versions. Deploy [run 53034634509] and Fleet [run 53038680501] remain failed.|
|17.11|M3 PM stack and Roc game|in progress|#36014, #36112, #36148, #36173, #36520|[run 53075927155] 21 jobs. [run 53116666933] 4/4 incl 4,860 aggregator tests. X.259 standalone check.|
|17.12|Path filter fallback and coverage|in progress|#36114, #36215, #36224, #36261|[Combined ID][proof-10] check classifier, matrix guards, cache and pinned web dependency imports.|
|17.13|Formatting, lints and full-suite green|in progress|#36103, #36106, #36109, #36114, #36117–#36121, #36215, #36217, #36224, #36332, #36348, #36351|[run 53123929149] and [run 53126462043] failed X.267 before #36533. [run 53131715159] unfiltered integration includes #36335 #36345 #36533 #36538–#36540. Require fresh unfiltered main.|
|X.1|Schedule registry accuracy|audited|#36111, #36179|#36111 plus #36179. Compared the 15 changed rows to current workflow definitions and proposed PRs, and verified both timers. Repeat at integration.|
|X.2|Original workspace hygiene|in progress|—|2027-01-01 · 9 coordinator and 3 reviewer merged trees retired. 125 active at 10:47Z. Automatic approval rejected removal of perf4-vm-hosts and its local branch over shared-worktree risk. Both retained.|
|X.3|Census count and ID reconciliation|in progress|—|2026-12-31 · 49 explicit leaf IDs vs 53 stated. #31684 owns controls, #31678 owns import. See issue titles.|
|X.4|dispatch-health-probe.yml|audited|#36173 (probe)|[run 53094513864] HTTP 200 on health and expected 401 without credentials. [run 53109357938] actual client dispatch, #35388 closed.|
|X.5|auto-format.yml|proof ready|#36162, #36334|[run 53119280058] job 164490632485 followed two main movements, pushed 356 root and 9 ID files as 3d50351b9def, recorded variable. X.213.|
|X.6|agents.yml|audited|#36173 (probe)|[run 53109357938] main 4a555142 job 164459596448 receipt for task 29679, session started and tracking #36418.|
|X.7|sanitizers-nightly.yml|audited|#36145|Main [run 53079758533] on d253fc73. Two independent log counts for jobs 164366453359 and 164366453663 confirmed 905 passed per sanitizer, zero skipped and the unlink regression covered.|
|X.8|id-launchpad-android-tests.yml|audited|#36122|[run 53080249484] job 164368057650 green, 91 Gradle tasks.|
|X.9|idp-provider-tests.yml|audited|#36145|2026-12-31 · account fixture failed on [run 52990963431]. 905 passed, 0 ignored on [run 53077876475]. Sanitizers still tracked separately.|
|X.10|pm-console-android-offline.yml|audited|#36122|[run 53076400587] PM Android passed with the installed Gradle version.|
|X.11|opencode-config-guard.yml|audited|#36137|2026-12-31 · [run 52989506954] checked stale SDK. [run 53076995332] passed lock and CLI tests.|
|X.12|research-workflow.yml|proof ready|#36110, #36131|Main [run 53091228349] jobs 164403004721 and 164403004896 on Python 3.14 and 3.12 ran 154 + 9 each with OK, no skips. Prettier cache saved and restored.|
|X.13|atlas-search-pr.yml|audited|#36165|[run 53082434203] job 164375123205 green. One ignored model test disclosed separately.|
|X.14|daily-codebase-ideation.yml|in progress|—|[run 52977668642] job 164028852461 four attempts HTTP 530/1033. PM health 200 10:12Z and [run 53115450010] succeeded. Need own scheduled pass.|
|X.15|fleet-static-release.yml|audited|#36175|[run 53084607528] job 164381973697 published [fleet-static-386e80e](https://github.com/developing-today/code/releases/tag/fleet-static-386e80e). Independent verification of SBOM, download and attestations 89664402 and 89664418.|
|X.16|github-backup-hosted-freshness.yml|proof ready|—|[run 53115654523] artifact 18392430877 all fresh. Rehost rechecked in [run 53116757740].|
|X.17|daily-flake-sync.yml|in progress|—|[run 52968387665] job 163998053420 four attempts HTTP 530/1033. Same service recovered under X.62. Need own scheduled pass.|
|X.18|Epic native sub-issues|audited|#36241|GitHub [native links](https://api.github.com/repos/developing-today/code/issues/31813/sub_issues?per_page=100), roadmap, and body agree exactly in count, ID and order. Confirmed by independent reads and UI reload.|
|X.19|Text presenter documentation|proof ready|#36113|Merged. Reviewed all five local targets paths, guides and the shared host scripts. [run 53090070858] job 164401088105 passed Prettier.|
|X.20|Nightly cache throttling|proof ready|#36104|[run 53085394010] job 164384960510 published the cache. Job 164399592534 imported ii9il78m from file://. Proxy removed, main timing still needed.|
|X.21|Roc game cache initialization|audited|#36156|[run 53078579351]. Compared 164354250961 with 164368050020. Four ZIP digests and 12 shard logs checked.|
|X.22|Guildhall Frontier omitted|audited|#36112|2026-12-31 · [run 53075927155] passed all 21 jobs. Guildhall built. Four world and web/world shards report 391/391, zero missing. Separate standalone web omission is X.45.|
|X.23|Nix stages only roc-world|proof ready|#36106|[run 53090070858] job 164408632859 completed six host comparisons and validated five demos in Nix. Need final main run.|
|X.24|PR inventory header drift|audited|#36109|2026-12-31 · id-pr-checks.txt cites seven heavy checks and outdated crash partitions.|
|X.25|Main suite coverage asymmetry|in progress|#36114|2026-12-31 · manual omitted ARM64 snapshot, schedule omitted four manual jobs.|
|X.26|ID warmup and heavy list checks|in progress|#36109, #36114|#36109 guard passed. Shared cache verification remains with #36114.|
|X.27|MCPX macOS stress|audited|#36138, #36140|[run 53079099068] both stress jobs green. Race, shuffle and repeat on the original seed.|
|X.28|Fleet Rust checks|audited|#36175|Main [run 53082117745] passed. 3,858 passes, 6 ignored and 2 filtered in Rust summaries. Check published release separately.|
|X.29|GitHub backup tests and hosted publisher|proof ready|#36003, #36190, #36194|[run 53094702830] job 164413984596 mirror publish, Drive bundles, rehost packs and live clones passed. Check four legs separately.|
|X.30|Missing Prettier in research checks|audited|#36131|2026-12-31 · [run 53075781449] skipped renderer test. [run 53076969185] reran all 154 + 9 on each of 3.12 and 3.14, zero skips.|
|X.31|CHIP-8 stdio frame misses|proof ready|#36536|[Fleet](https://github.com/dezren39/fleet/actions/runs/53131610628/job/164529213632) 9/9 and 2 controls. Paired five 600-frame runs, identical digests, zero misses. 2170 to 1 allocations per 120 frames. [run 53132357607] pending.|
|X.32|Hosted VM comparability|in progress|#36133, #36210, #36281, #36350, #36364, #36496, #36508, #36512|200 refs. [run 53127277452] next main run. Keep control mismatches separate from regressions.|
|X.33|Node tier evidence|in progress|—|#36200 and #36228 describe the WebView and ARM64 capture. Keep device records open on #32784.|
|X.34|Staged browser coverage|proof ready|#36141|All 40 staged checks ran in [run 53089154641]. Main release path pending.|
|X.35|Midway cache invalidation|audited|#36144|The five key tests in [run 53090663515] passed, including changed host inputs.|
|X.36|OpenCode alternative lock drift|proof ready|#36208|[run 53083199599] and [Fleet][proof-1] passed 5 CLI checks, including real plugin startup, and a frozen Bun 1.5.0 install.|
|X.37|Kotlin Gradle minimum|audited|#36122|[run 53080249484] passed with Gradle 8.14.5.|
|X.38|Kotlin DSL migration|audited|#36122|2026-12-31 · [run 53078231032] successfully configured both Gradle modules after the JVM 17 migration. See X.48.|
|X.39|Store API genre drift|audited|#36149|Merged both previously missing genres after parity passed on [run 53090663515]. Recheck actual deployment on main.|
|X.40|CHIP-8 profile smoke coverage|audited|#36150|2026-12-31 · [run 53078217067] artifacts 18376877868 and 18376973265 verified by digest. Both report 40/17/19 plus 3 fixtures, no halts.|
|X.41|Machine declaration parity|proof ready|#36153, #36534|#36534 [Fleet][proof-26] audited overlapping fields and explicit exemptions. X.268. Runtime fidelity remains 1.5.|
|X.42|Deferred adapter checks|audited|#36160|2026-12-31 · eight IDs bypass strict license and metadata parity.|
|X.43|Plugin suite ownership|audited|#36157|[run 53079099068] job 164368535603 checked all ten actual live Go probes. Standalone six files ran 75 tests.|
|X.44|CHIP-8 notice reproducibility|audited|#36155|2026-12-31 · [run 53078544405] passed 17 importer tests before X.54. Both native jobs in [run 53079705925] verified all 76 entries.|
|X.45|Web catalog selection|audited|#36159|All 391 web/main.roc apps required a build and passed in [run 53082392814]. Atlas Notes and Meeting Planner have direct HTML hosts and are covered separately.|
|X.46|CHIP-8 notice license mismatch|audited|#36160|2026-12-31 · registry references MIT Octo while shipped collection points to CC0 chip8Archive.|
|X.47|Bundled toolchain documentation|audited|#36187|Corrected ci-image.nix workflow reference. Publication [run 53087644146] and consumption [run 53090070858] independently checked.|
|X.48|Android catalog test drift|audited|#36122|[run 53080249484] tested current word game and cached utility entries.|
|X.49|CHIP-8 ecosystem E2E and routing|audited|#36164|2026-12-31 · tiers 1/3/5 hardcoded base counts and crossed cartridge profiles.|
|X.50|Slow player timers|proof ready|#36161|2026-12-31 · independent #36161 review found >40 ms ticks had no FPS sample. Add 20 Hz coverage and disclose measurement endpoints.|
|X.51|Fleet UTC rollover|audited|#36175|[run 53079745962], job 164366412092 passed the UTC test at 03:14 UTC on January 1.|
|X.52|Android APK positive fixture|audited|#36154, #36167|[run 53080249484] verified 33 + 17 Python checks and both packaged inventories.|
|X.53|Remaining formatter failures|in progress|#36103, #36117, #36178, #36217, #36266, #36272, #36320, #36325|[Fleet][proof-29] Prettier completed and Biome checked 749 files. New Rust drift X.166.|
|X.54|Expanded registry contradictions|audited|#36153, #36160|2026-12-31 · [run 53079163445] caught GBA, SNES and NES mismatch. [run 53079705925] passed all 40 contract tests including all 25 descriptors and TOML values.|
|X.55|MCPX poll defaults|audited|#36138|The unit leg and both stress jobs passed on [run 53079099068].|
|X.56|Production queue availability|in progress|#36172, #36277, #36282|[run 53131761594] 164529660577 rejected provider name. #36546 [run 53132878859] read-only, probe pending.|
|X.57|Public browser regression suite|proof ready|#36176|#36176 [run 53117744304] 91 staged, 32 browser, 16 journeys. Pending publish.|
|X.58|Guest profile selection in metering|proof ready|#36161|2026-12-31 · independent review caught profile vs cart_profile. Test profile switch and eject in [run 53079705925].|
|X.59|Deployment rejects current Roc ABI|audited|#36185|[run 53085861082] passed the tested stack layouts, fixed-vector forms and all 392 assembled modules. No production claim.|
|X.60|Offline Midway packaging|proof ready|#36193, #36198, #36201, #36205, #36218|Staged builds and notices verified in [run 53089154641]. Check the same artifacts in the main release.|
|X.61|Nightly consumer cache proxy|proof ready|#36189|All seven eligible consumers received the exact archive on [run 53085394010]. No proxy in the final workflow. Confirm main performance.|
|X.62|PM watcher dispatch|audited|#36173 (probe)|[run 53115450010] job 164478974948 filed #36452 via pm-dispatch for 53106153776. Success independently verified.|
|X.63|Fleet smoke cache|in progress|#36202|[run 53115456974] job 164478584873 runner shutdown 143 after 62 min. X.230.|
|X.64|Backup schedule drift|audited|#36179|Drive and four backup legs documented. Publisher failures remain under X.29.|
|X.65|APK test Java level|audited|#36158|[run 53080249484] passed both APK builds under JDK 17.|
|X.66|Catalog matrix completeness|proof ready|#36180, #36347|[5/5 tests](https://github.com/developing-today-forks/fleet/actions/runs/53097031519), [complete synthetic matrix and 7 rejection cases](https://github.com/dezren39/fleet/actions/runs/53097480012) and previous actual [run 53082392814]. Await fresh main result.|
|X.67|Atlas SQLite fixture type|audited|#36165|i64 conversion and store fixture passed on [run 53082434203].|
|X.68|PM console stale branch test|audited|#36148, #36173|Sibling #36028 [run 53079725999] failed. Main [run 53116666933] job 164483537760 passed tunnel watchdog and project reconciliation.|
|X.69|Archive branch transfer exceeds single mirror push|audited|#36190|[run 53082105632] passed all 39 files including complete archive sequences. Check live mirror and freshness under X.29 and X.16.|
|X.70|Physical instructions do not run a WebView or use valid validator flags|audited|#36200|[run 53082421149] compiled the opt-in device probe and ran its offline canvas. See #32784 for the three physical measurements still required.|
|X.71|Paper Comet manifest table formatting|audited|#36178|[run 53081439483] log for 164382372736 shows Prettier pass with corrected Paper Comet table.|
|X.72|ID smoke retained per-path third-party cache|proof ready|#36192|All ten groups on [run 53081421141] passed. Awaiting #36114 linker prerequisite.|
|X.73|Missing standalone LLD on both VM images|audited|#36184|LLD 23.1.5 compiler probes and both native builds passed [run 53085478475].|
|X.74|Bad first-party fixture URLs and oversize Vircon32 asset|audited|#36186, #36203|[run 53088560192] job 164394558909 verified all 94 required. 477/1438 frame successes. Eight zero-positive systems and remaining fidelity under 1.5.|
|X.75|Cartridge host CLI and save-envelope drift|audited|#36181|[run 53089154641] job 164396420331 passed 158/158 including all 25 fixture notices and restored pixels with the restricted shell host. Main now includes the three parser modules.|
|X.76|Atlas shard ranking expectation|audited|#36165|[run 53082434203] separately checked tier interleave and reciprocal rank fusion.|
|X.77|Roc matrix conflated machine and profile IDs|proof ready|#36180|[run 53082392814] job 164397638710 generated 25 machine rows including the two separate profiles of the shared CHIP-8 core.|
|X.78|Hidden error after Fleet smoke path collection, stale policy|in progress|#36202|[run 53115456974] tests failure propagation and full variant smoke with #36202.|
|X.79|Crash gate Unicode test in C locale|audited|#36209|[run 53090070858] job 164399345560 exercised the exact crash fixture, both complete %q fields and both nonzero exits.|
|X.80|Physical and hosted baseline collisions|audited|#36200, #36210|[run 53083185148] checked multiple CPU models, ambiguous matches and unknown hosts, [run 53082421149] checked distinct WebView keys.|
|X.81|CHIP-8 controls and cartridge profile isolation|proof ready|#36214, #36225, #36229, #36309, #36324|[run 53097350981] pinned ROM, preview, independent tick and reset. Parent merges and live proof pending.|
|X.82|WASM-4 bounded execution|audited|#36216|[run 53121235322] 164496749748 tests 154, 155 verified start/update, prior state, smaller cap and default enforcement. X.129 still separate.|
|X.83|Input to next animation callback over target|in progress|#36200|2026-12-31 · [run 53082421149] recorded p95 16.9 ms and 278 of 600 intervals over 16.7 ms. Mean passed the existing strict gate. First observation only, NO-BASELINE. Preserve the tail separately from active work.|
|X.84|Genesis homebrew file extension|proof ready|#36204|Merged. [run 53091288933] checked Genesis fixture filename, 1,072 bytes and manifest hash, followed by 120 ticks per repetition.|
|X.85|Offline bundle misclassifies diagnostic text|audited|#36218|Diagnostic wording normalized before esbuild, external imports, dynamic imports and closing script tags still rejected. [run 53089154641].|
|X.86|Scheduled checks and rename coverage|proof ready|#36215|[Fleet][proof-10] checked schedule parity and rename fallback. Full-run selection pending.|
|X.87|New unformatted app tables|audited|#36217|All six files at 42e39a52 match the files checked in [run 53084238826]. Job 164392239082 reported a separate archive README only.|
|X.88|Unregistered suites fail workflow lint|audited|#36224, #36303, #36304, #36305|[run 53116404951] main 84e8413a all three jobs passed, 433 suites mapped.|
|X.89|Watchdog shell test counters|audited|#36173|Job 164384818821 on [run 53085380165] reported all pm-tunnel-watchdog shell checks passed. Live ingress unverified.|
|X.90|VM validation branch missing archived x86 evidence|audited|#36133|Job 164378354701 failed on missing reference. 10 JSONs from two ZIPs + README unchanged in 999ebc68. Both [run 53127277452] jobs passed 23 tests.|
|X.91|Cartridge validation masks loader error codes|audited|#36219, #36227|Both startup rejection oracles passed on [run 53084837703]. Two reviews including exact integrated file and log comparison.|
|X.92|Chromium narrow-screen file retry|proof ready|#36231|Merged. [run 53085394010] jobs 164399592523, 164399592526 and 164399592534. Both browsers and servers passed file batches. Firefox persistence tracked in X.140.|
|X.93|Native Bevy UI lacks the render plugin|audited|#36230, #36233|[Native][proof-35] Mesa Xvfb 25/25 rendered, paused, saved, exited. Independently inspected contact sheet.|
|X.94|Duplicated compiler admission rejects supported packed cartridges|proof ready|#36232, #36236, #36237|Shared parser implementation merged. The host inventory and limits documentation are tracked separately. [run 53089154641] verified 158/158 probes.|
|X.95|Meeting Planner browser integration fails in preinstalled image|audited|#36238|Job 164384529621 on [run 53085408579] passed offline Chromium and Firefox layout, paint and click, all seven Meeting Planner cases and Study Cards. Publication and pin remain under 11.5.|
|X.96|PM quota research fixture collides with freshness port|audited|#36240|All four jobs on [run 53085380165] passed. Verified fixture blob e99699a0 and 4,864 aggregator passes.|
|X.97|ARM64 Super-CHIP benchmark records zero ticks|proof ready|#36204|Merged. [run 53091288933] reported three windows of 120 ticks and zero skips for the looping Super-CHIP control on both architectures. EXIT smoke retained.|
|X.98|Planted failure test repeats dependency build|in progress|#36239|[run 53096145095] 164442621807 hit fzgli0iw with no dependency compile and all four planted bugs detected. Current main [run 53124505795] pending.|
|X.99|Shell presentation rustfmt drift|in progress|#36191, #36233, #36243, #36318|[Fleet][proof-29] no presenter hunks remain. Five other paths under X.166.|
|X.100|Android chrome assignment hides lookup failure|audited|#36247|[run 53085704607] passed both actionlint jobs over 190 workflows. Checked workflow blob 64d17358.|
|X.101|Browser checks read empty notices before decompression|audited|#36249|[run 53089154641] compared notices after decompression on each disconnected cabinet and staged download.|
|X.102|Roc module profile rejects valid output|audited|#36185, #36254|[run 53085861082] validated 391 restored and 392 assembled guests. Rehearsal still failed on X.104.|
|X.103|Vircon32 and PSX restore times|audited|#36259|[run 53090105314] x86 artifact 18381493160 PSX 8.445 ms, Vircon32 4.338. ARM 18382151305 PSX 7.941 and Vircon32 3.866. Strict 25 ms cap unchanged.|
|X.104|Offline private release checks|audited|#36260, #36262|[run 53089154641] includes the service-worker-only cold round trip and withdrawal checks among 40 staged tests.|
|X.105|Incomplete integration of validation branches|in progress|—|Full candidates ID [run 53095297270], nightly [run 53096145095], workflow lint [run 53095117751], staging [run 53095078320] and main Roc [run 53096443289]. Remaining gates include full main and two independent audits.|
|X.106|Presenter path coverage|proof ready|#36261|[Fleet][proof-41] checked package inventory, binary ROM suffix and independent source-only fixtures.|
|X.107|Strict VM operator argument parsing|audited|#36267, #36268|Both strict parsers merged. [run 53088560192] includes 7/7 inventory and 16/16 device tests. Empty adapter output tracked separately as X.119.|
|X.108|Roc absent from Go runner|proof ready|#36273|[run 53091816154] job 164405241806 compiler, mock and wire probes passed. Both stress legs and final budget passed. Sole unit skip is subprocess helper.|
|X.109|MCPX sampling coverage|proof ready|#36271|[run 53091816154] artifact 18383156213 contains 6,487 unit passes incl 11 subcases, daemon refusal and conformance wire check. Both stress jobs and budget passed.|
|X.110|Budget documentation and plugin arguments|proof ready|#36273|[run 53091816154] job 164405241806 verified 13 negative inputs. [run 53089725836] job 164413552643 passed budget contract before old compiler failed. See X.174.|
|X.111|Roc example builds replace staged WASM|proof ready|#36269|[run 53090070858] job 164408632859 executed the negative and all six comparisons. Fresh main job pending.|
|X.112|Super launch fidelity in public E2E|audited|#36221, #36270|[Live][proof-3] 32/32 on 10bb09da verified against [run 53121282415]. Android separate.|
|X.113|PSX provenance test drift|audited|#36259, #36274|Provenance assertions match checked source revisions in [run 53090105314]. The separate N64 timing failure remains open.|
|X.114|Godot sketch compiler pin drift|proof ready|#36278|[Fleet][proof-43] smoke script passed, real Nix Godot tools built with locked Roc.|
|X.115|Devbox compiler integrity check|proof ready|#36280|[Fleet][proof-43] five cases including changed archive, missing architecture, malformed and duplicate pin.|
|X.116|Godot artifact mode test drift|proof ready|#36279|[Fleet][proof-43] exact file, private umask, imported SHA and invalid source passed.|
|X.117|Release module declaration uniqueness|proof ready|#36270, #36343|[run 53095078320] job 164415129282 passed inventory checks in 3,890 Node passes. [Updated ZZT pin](https://github.com/dezren39/fleet/actions/runs/53097089941) passed. Verify exact staging.|
|X.118|Deprecated attestation step|proof ready|#36292|[run 53091817666] ran the pinned path and digest subject tests and lock check in job 164404834542. Both definitions and their tests match the PR.|
|X.119|Empty adapter output directory|proof ready|#36204|Merged. [run 53091288933] passed 6/6 adapter harness tests per architecture including empty and whitespace-only output.|
|X.120|Immutable VM data and formatting|proof ready|#36285|[Fleet][proof-29] Biome finished on 749 files after archive checks. Keep verifying each new nested manifest.|
|X.121|Super room refusal label parity|proof ready||Job 164392674164 in [run 53087963149] passed explicit parity and R3 rollback. Current main inputs match. Require main deploy.|
|X.122|Recovery archive argument errors|audited|#36198, #36288|All six invalid invocations and archive byte checks passed [run 53090663515].|
|X.123|Roc matrix and presenter CLI validation|proof ready|#36180, #36195, #36289, #36290|[Fleet 53095923711](https://github.com/dezren39/fleet/actions/runs/53095923711) job 164417793621 passed 4/4 presenter and matrix CLI tests. Separate Bun failure under X.157. [run 53082392814] was green for the earlier stack.|
|X.124|Optional publishing metadata failure|proof ready|#36307|[run 53091817666] job 164404834842 checked exact publisher permissions, four pushes, read-only default and actionlint. Verify publishing on main.|
|X.125|Large vendor lock ignored by formatter|audited|#36299|Main. [run 53091817666] job 164404834542 verified generated bytes, size budget, offline checks and pinned Biome, 2 files, no fixes.|
|X.126|Private mail panel requests in unconfigured browser|proof ready|#36294|Merged. [run 53090943175] job 164402094536 confirmed active and inert grants, opaque private errors and account isolation. Verify production.|
|X.127|Realms multi-owner test throttled|proof ready|#36295|[run 53096333299] job 164419053092 enforced HTTP 429 for ninth challenge before advancing time. Verified 512 distinct users.|
|X.128|Staged test runner argument reporting|audited|#36141, #36293|Staged gate names each invalid argument before checking files, verified in [run 53090663515].|
|X.129|Fuel accounting affects 13 pinned cartridges|in progress|#36216, #36300, #36301|[run 53091288933] artifact 18381744095 recorded 2 starts and 11 updates stopped at exactly 1,000,000 instructions. 92 completed frames. Preserve the cap. These 13 cartridges remain incompatible under 1.5.|
|X.130|Queue integration test fixture failed to load|proof ready|#36282|#36282 on main ba5faf91. [Queue tests](https://github.com/dezren39/fleet/actions/runs/53115556570/job/164478918835) passed 29/29. Hosted proof under 1.8d.|
|X.131|Roc generated client check rejected a dependency warning|proof ready|#36273|[run 53090943204] compiler, wire and mock daemon succeeded. Full suite [run 53091816154].|
|X.132|MCPX matrix needs regeneration|proof ready|#36271|Generated 51acb874 from [run 53090943204] verified with TestMatrix and checked into #36271. [run 53091816154] retests in normal mode.|
|X.133|x86 N64 restore timing|audited|#36302|Merged on main. [run 53091288933] jobs 164403195207 and 164403194962 passed canonical length, alternate alphabet and rollback on both CPUs. Strict budget retained. See X.32 for distinct hosts.|
|X.134|NixOS E2E consumer terminates before completion|proof ready|#36308|[run 53096145095] job 164442621838 rendered both ports in 47.11s. Merged with the empty-output guard and process timeouts.|
|X.135|Runtime-selected CHIP-8 profile in replay|proof ready|#36229, #36309|[run 53097350981] 65/65 units incl custom profile swaps, replay tapes and rejected loads. Two exact blobs.|
|X.136|Missing release cabinet test coverage|proof ready|#36306|[run 53100184397] job 164431232136 explicitly ran the expanded 91-case list, 91 passed, 0 skipped, 0 todo. Merged. Require current main.|
|X.137|Unmetered guest and baseline comparison drift|proof ready|#36281|[Fleet][proof-45] passed 20 tests including both directions of metered/unmetered mismatch.|
|X.138|Public browser sign-in throttling|proof ready|#36310|[Throttling](https://github.com/dezren39/fleet/actions/runs/53115664465/job/164479260543) four 181s-separated windows, each 8 successes then HTTP 429. See #36310 browser evidence.|
|X.139|Realms Lantern interaction not visible|proof ready|#36317|[run 53096333299] exercised the visible Options route, loaded the saved expedition, confirmed the guest passkey flow.|
|X.140|Shared Firefox hosting-persistence deadline|proof ready|#36319|[run 53096145095] job 164442621805 both hosting cases exited 0, 18.3s and 18.0s. Merged with per-attempt IDs.|
|X.141|Baseline sample formatting|proof ready|#36320|[Fleet][proof-29] completed id-prettier-check. Additional x86 metrics tracked in X.164.|
|X.142|Bun dependency failure|proof ready|#36326|[Fleet][proof-41] actual web dependencies exported twice. 87 suites, 1538 tests passed and 11 skipped. Web typecheck passed. Verify cache hit on main.|
|X.143|Cabinet unit and browser rehearsal failures|proof ready|#36225, #36229, #36309, #36324|[run 53097350981] job 164422241255 passed 65 units and 7 Chromium cases with zero skips. Recheck system.mjs integration on main.|
|X.144|Staged runner malformed grep condition|proof ready|#36306, #36323|[run 53100184397] run count and nonzero guard verified with the expanded 91-case list, separate signed-in journey red.|
|X.145|Paired suite retries hidden on success|proof ready|#36321|[run 53096145095] jobs 164442621795 and 164442621805 each recorded both clients. Flaky passes fail. See X.186.|
|X.146|ID test registry venue drift|in progress|#36224, #36328, #36345|[Fleet](https://github.com/dezren39/fleet/actions/runs/53096987453) passed negative checks and 432 suites including #36345. Verify after all code and registry merges.|
|X.147|MCPX release refused by strict upload|audited|#36368, #36374, #36381, #36369|[run 53114066472] 3 jobs passed, job 164474276355 promoted 212d9606 Worker 9c9f56bb-33f8-4f70-9536-a7d914b9a80c.|
|X.148|Full release omits Realms browser journey|proof ready|#36327|[Fleet](https://github.com/dezren39/fleet/actions/runs/53100172105/job/164431275455) 20/20 with exact staged gate sequence. Await full [run 53095078320].|
|X.149|Bridge web host shape|proof ready|#36332|[Fleet](https://github.com/dezren39/fleet/actions/runs/53095876249/job/164417739572) passed five strict web package tests, Roc checks and two example tests. Matching blobs. Full ID rerun pending.|
|X.150|Public profile assertion expects visible hex|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.151|Crane roots built independently by two consumers|proof ready|#36125, #36338|[run 53096145095] jobs 164442621857 and 164442621807 imported fzgli0iw from the local cache. Main v4 pending.|
|X.152|Default-member integration test coverage|in progress|#36335, #36341, #36345|[Partition](https://github.com/developing-today-forks/fleet/actions/runs/53096771918) 8,667 unique targets. [First timing run](https://github.com/developing-today-forks/fleet/actions/runs/53095597010) failed, need logs and actual time.|
|X.153|Nix dependency cache key ignores shared inputs|proof ready|#36336, #36338, #36344, #36114|[Fleet][proof-47] seven contract tests and actionlint. Verify v4 keys and cache use on full main.|
|X.154|ZZT ARM64 p95 regression|proof ready|#36337, #36343|[run 53098490007] three jobs green. ZZT p95 ARM 0.451066 versus 0.503131 ms, x86 0.444869 versus 0.671222. [Cross-core](https://github.com/dezren39/fleet/actions/runs/53098177261) 1200 ticks. Ship with historical module.|
|X.155|Android handoff entry timeout|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.156|Realms registration timeout|proof ready|#36317|[run 53096333299] job 164419053092 passed staged Realms mobile, player isolation and capacity. X.172 still blocks complete release.|
|X.157|Fleet browser and Bun prerequisites|proof ready|—|[Fleet][proof-1] installed 76 packages with Bun 1.5.0, passed 4 CLI negatives, 18 importer, 34 adapter and 5 OpenCode tests. Chromium 156 in [Node 24](https://github.com/dezren39/fleet/actions/runs/53095657582).|
|X.158|Native and TUI execution proof|audited|#36188, #36191, #36373|[Native](https://github.com/developing-today-forks/fleet/actions/runs/53115043116) artifact 18391199067 and [TUI](https://github.com/developing-today-forks/fleet/actions/runs/53115044302) artifact 18391593165. All 25 displays, controls, notice ledger, malformed inputs and independent replay.|
|X.159|Production cabinet inline styles blocked|audited|#35920|[Live][proof-48] d3067da6 32/32 including 25 cabinets, reviewed against deployed version.|
|X.160|Production store resource 404|audited|#36294|[Live][proof-48] d3067da6 32/32 including 25 cabinets, reviewed against deployed version.|
|X.161|id-sync property test format arguments|proof ready|#36348|[Fleet][proof-49] 10/10 full-feature tests passed at 43bcce83. Full cargo-check rerun pending.|
|X.162|ID clippy-lint failed|proof ready|#36348|[Fleet][proof-49] passed both suites that failed on [run 53090070858]. Need clippy on main.|
|X.163|Watchdog logging failure and lint|proof ready|#36338|[Fleet][proof-47] passed seven watchdog and cache tests plus actionlint with ShellCheck. Full repo lint separate.|
|X.164|ZZT x86 baseline has old final digest|proof ready|#36281, #36350|[Verified 8 digests, 19 tests and formatting](https://github.com/dezren39/fleet/actions/runs/53098199524) after exponent reformat. Full comparison [run 53098490007].|
|X.165|Chat actor test assumed an exposed account ID|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.166|Rust formatting after concurrent merges|audited|#36351|[Fleet](https://github.com/dezren39/fleet/actions/runs/53097494785) job 164422730377 passed both Nix checks. Independent source and log check verified 11 formatting-only hunks across five files.|
|X.167|Workflow lint rejects queue syntax|proof ready|#36357|[Fleet][proof-50] checked seven queues, 191 workflows and 12 actions. [run 53098834318] pending.|
|X.168|AMD EPYC 7763 comparison coverage|proof ready|#36364|[Fleet][proof-45] 20/20. Original AMD [run 53094855794] ZIP f218fc27 and all six files independently compared. Combined [run 53098490007] pending.|
|X.169|Shard ownership comments|proof ready|#36349|Comments align with #36117. [run 53090070858] passed four shards and separate test-unit and integration jobs.|
|X.170|Per-workflow actionlint ignores hid all warnings|proof ready|#36357|[Old suppression](https://github.com/developing-today-forks/fleet/actions/runs/53098298115) reproduced. [Fleet][proof-50] restored unrelated key and expression failures on all four files.|
|X.171|Wrangler route setting misplaced in observability table|audited|#36369|[run 53114066472] job 164474276355 verified promotion. See X.147.|
|X.172|Publish journey missing required primaryGenre|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.173|Restored title hides async Saved tab race|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.174|MCPX budget contract only runs on dormant PR path|proof ready|#36378|[Fleet](https://github.com/dezren39/fleet/actions/runs/53100479178/job/164432272795) confirmed 65m Go, 3900s CI, 75m job. Negative filter removal failed. Entire changed workflow linted.|
|X.175|Local chat test chooses Channels instead of Send|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.176|Live versioned runtime route unavailable|audited|#36171|[Live][proof-48] d3067da6 32/32 including 25 cabinets, reviewed against deployed version.|
|X.177|Live diagnostic release identity missing in 25 cabinets|audited|#36174, #36161|[Live][proof-48] d3067da6 32/32 including 25 cabinets, reviewed against deployed version.|
|X.178|Test expects manual retry for queued network outage|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.179|Nine canvas tests always skipped by happy-dom|proof ready|#36385|[Browser](https://github.com/developing-today-forks/fleet/actions/runs/53101671626/job/164435855232) local and staged 9/9, rejected absent bundle. [Nix](https://github.com/developing-today-forks/fleet/actions/runs/53114774079) four cache roots as intended. Full nightly pending.|
|X.180|Two graph tests require native evidence|proof ready|—|[Cursor](https://github.com/developing-today-forks/fleet/actions/runs/53117575237) native 1 + 17 Vitest. [Editor](https://github.com/developing-today-forks/fleet/actions/runs/53116543313) Rust 49 + 2 Vitest + 2 CLI including signed receipt.|
|X.181|Native Nix Mesa discovery|audited|#36373|[Mesa][proof-35] rendered 25. Script blob e78a4f16 identical to #36373.|
|X.182|View replies query also matches Preview replies|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.183|Generated roster drift|audited|#36434|[run 53114876393] cb91e59a job 164476779147 passed 40+26 tests and 393 manifest docs build after #36434.|
|X.184|Standalone discussion hidden|proof ready|#36386|[Fleet](https://github.com/dezren39/fleet/actions/runs/53102015883) job 164436901899 passed four browser journeys and six narrow tests. [Control](https://github.com/dezren39/fleet/actions/runs/53114538147) reproduced all four failures on CSS removal. Production pending.|
|X.185|Shutter Nine same-deal restore|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.186|Offline Chromium coverage|proof ready|#36436|[run 53114694135] jobs 164489670243/301, 56 clean child exits, verified 642 passes. Both origins ran drafts, three worker cases and nine canvas cases.|
|X.187|Bridge opening view parity|proof ready|#36332, #36443|[run 53116319105] main 22/22. Job 164484181363 Bridge view and restore. [Fixture](https://github.com/dezren39/fleet/actions/runs/53115203899/job/164477826425) 52 cards, 108 transitions and four restores.|
|X.188|Hidden shard diagnostics and doctest assignment|proof ready|#36335, #36446|[run 53115241673] 1804/1804.|
|X.189|NES startup evidence in TUI|audited|#36373, #36188|[TUI](https://github.com/developing-today-forks/fleet/actions/runs/53115044302/job/164477324802) 25 ANSI captures replayed. Five additional NES boots each showed 7,826 pixels, six colors and digest 3e67a692.|
|X.190|Restored composer hides New topic|proof ready|#36329|[Signed-in browser][proof-46] 16 checks, merged via #36310. Staged [run 53116085936].|
|X.191|Inconsistent cache key versions on main|proof ready|#36338, #36114|Main [run 53115241673] job 164477915256 passed 7/7 cache tests after #36114. Warmup proof separate.|
|X.192|ID docs tag and search index|audited|#36447, #36476|[run 53122060918] published 72f02cc. [Live](https://github.com/developing-today-forks/fleet/actions/runs/53130384691) all seven sites HTTP 200, exact index ee66a467, 9,775,863 B, 1,740 URLs, 144 chapters and H3 anchors.|
|X.193|Live test container lacks npm|proof ready|—|[Fleet](https://github.com/developing-today-forks/fleet/actions/runs/53114911053) used node:24-bookworm, Chromium and Playwright. 32 passed after two npm startup failures.|
|X.194|Workflow CORS contract|audited|#36450|[run 53116404951] scanned nine files twice, zero violations. [run 53116268248] job 164482385488 promoted f1ae7e8e at 100% after health check, d6798166-63b2-497e-8a44-5c775759d85f.|
|X.195|Four new unmapped suites|audited|#36451|Main [run 53116404951] 433 suites, no uncovered paths or dangling entries. [Negative cases](https://github.com/developing-today-forks/fleet/actions/runs/53115630302).|
|X.196|ID formatting and recipe drift|proof ready|#36454|Merged after eight pinned checks, see merge log. Full main pending.|
|X.197|Rehost API status refused|proof ready|#36453|[run 53116757740] job 164482709272 verified API and 3,328 refs. Replica independently returned 20270101T090939Z-7946d6b1-0221.|
|X.198|Repeated ID fixture formatting drift|in progress|#36464|[run 53119280058] 7 ID READMEs + 2 Rust files, main 3d50351b9def. Check generated values.|
|X.199|Federation relay class assertions|proof ready|#36460|#36460 b4e1fc32. Checked direction before relay grants against decide(), 836/836 plus pinned formatting in merge log. Confirm new main.|
|X.200|DHT implicit vs explicit seeds|proof ready|#36460|Empty seeds and default index accepted, explicit seeds require indexes. Invalid port rejected. X.199 tests.|
|X.201|Workspace-only inventory audit|audited|#36459|Main c397d32e. Independent recheck of both checkout layouts, omissions and recovery in merge log. X.209.|
|X.202|All-features test capability|proof ready|#36460|RegistryProbe is excluded from application authority. X.199 checks exact refusal reasons with all features.|
|X.203|Incomplete cross-suite inventory|proof ready|#36463|#36463 integrated #36469. 134 tests and 21 declarations passed, 36 snapshot rows.|
|X.204|CHIP-8 stdio checks skipped|audited|#36463|[run 53127277452] 164515640383 155 tests no skips. Both stdio cases including 65,024/65,025.|
|X.205|Release asserts provisioned queues absent|proof ready|#36461|[run 53117744304] source job 164485787587 green after #36461 with 3899 passed, 12 staging-only skips. Main [run 53120136206].|
|X.206|Staged prerequisites for 12 source skips|proof ready|#36176, #36270|[run 53117744304] all 12 source skips matched staged results, artifact 18395183662.|
|X.207|Additional 18/20 machine assumptions|in progress|#36475|2027-01-01 · [Tiers](https://github.com/developing-today-forks/fleet/actions/runs/53119236209) retain legacy route checks and cover current registrations.|
|X.208|LIKO-12 disk headers|proof ready|#36458|[run 53120402285] 164494126827 release/debug APK exact assets, 25 loaded, credited, stepped, saved and restored. Browser APK playback, no phone baseline.|
|X.209|Stale source location in inventory|audited|#36459|2027-01-01 · [Failure](https://github.com/dezren39/fleet/actions/runs/53117114865) migrated line 73 to 72. X.201 evidence.|
|X.210|Genesis ROM filtered as Markdown|proof ready|#36463|X.203 retest plus 25 real loads, 30 negative controls in [independent run](https://github.com/dezren39/fleet/actions/runs/53118119847).|
|X.211|Seven declared capabilities absent|audited|#36470|#36470 independent tally 1,143 passed. #36463 integrated 36 grant records, unchanged.|
|X.212|Retro coverage four of nine|proof ready|#36469|#36463 reached main via 0e802eee, combined checks passed.|
|X.213|Incoming Drive README drift|proof ready|#36464|[Preserved values](https://github.com/dezren39/fleet/actions/runs/53123852660/job/164505013717) on 3d50351b after [run 53119280058]. All six JSON documents match, catalog 394 apps/392 Roc.|
|X.214|CHIP-8 E2E linker stack drift|proof ready|#36475|[Rerun](https://github.com/developing-today-forks/fleet/actions/runs/53120087248) restored all three wasm builds without increasing total memory.|
|X.215|Research apps omits conformance command|proof ready|#36475|X.214 rerun passed the docs case. X.216 Chromium failures separate.|
|X.216|Chromium missing Fontconfig|proof ready|#36475, #36483|#36483 verified native glyphs, 1,238 canvas pixels. X.224 separately exposed.|
|X.217|Expanded suite shard 0 fails|in progress|#36335|#36487 D5 and #36498 cache and binding repairs verified independently. [run 53126462043] full integration started.|
|X.218|Expanded suite shard 2 fails|in progress|#36335|2027-01-01 · [run 53114180740] job 164478656102. Isolate failures and retest.|
|X.219|LIKO-12 execution after import|in progress|#36458, #36488, #36509|[Inventory][proof-52] 483/1438 first frames, 94 required passed. Six LIKO disks run 600 frames. Remaining incompatible inputs unresolved.|
|X.220|Disk parser disagrees on CR, BOM and NBSP|audited|#36458|[Retest](https://github.com/dezren39/fleet/actions/runs/53120612495/job/164494901691) two positive and six negative formats agree on four paths.|
|X.221|Expanded suite shard 3 fails|in progress|#36335, #36482|[Replay](https://github.com/developing-today-forks/fleet/actions/runs/53120655798/job/164494947662) 402 targets across 0/2/3. X.233 and X.240–244.|
|X.222|D5 canonical inputs absent from package-only shards|audited|#36487|#36487 [Nix][proof-53] all four generated phases, D5 test fails if expected.json removed, 34/34 restored.|
|X.223|VFS and relay design comparisons can be skipped|audited|#36487|#36487 [Nix][proof-53] missing or changed references each rejected independently, two suites × two mutations.|
|X.224|Static test servers omit public board module|audited|#36475|#36475 exact stage sizes in merge log, private siblings unavailable.|
|X.225|Same-tier cabinet substitution unchecked|audited|#36475|#36475 wrong Game Boy route caught via heading, selected ID and active links.|
|X.226|Native skip and fixture regressions outside VM gate|audited|#36484|[run 53121235322] exact VM test step 155 passed, zero TODO and skipped. Both hosted architectures and inventory passed. X.247.|
|X.227|Property assertion compilation errors|proof ready|#36489|[run 53116810773] job 164506484655 failed at world_ssh_edge_proptest.rs lines 37 and 57 before #36489. Verified corrected source and [three tests](https://github.com/dezren39/fleet/actions/runs/53122420874).|
|X.228|Sandbox test misses short-lived waiter|audited|#36490|#36490 [Library](https://github.com/dezren39/fleet/actions/runs/53123316135) actual waiter count and 250ms bound retained. Initial +12 exact passes. X.249.|
|X.229|Cross-job Crane restore misses|in progress|#36493|[run 53124505795] 164511741122 published 18397542195. Both consumers pending.|
|X.230|Fleet smoke runner exits mid-build|in progress|#36202, #36494|[run 53118239522] 164492888246 3200 rate-limit messages, runner shutdown 143. [run 53122814860] bounded clean build underway.|
|X.231|Staged scorer requests return 404|audited|#36475|[Real handler](https://github.com/developing-today-forks/fleet/actions/runs/53123446900) no scorer errors. Dual-stage rerun #36475.|
|X.232|LIKO-12 dimension return coverage|proof ready|#36488|#36488 [verified](https://github.com/dezren39/fleet/actions/runs/53123750240). Width, height, text cells, fuel and single-value parentheses. X.245 separate.|
|X.233|Further RegistryProbe assumptions|proof ready|#36482|[16 integrated targets](https://github.com/developing-today-forks/fleet/actions/runs/53121414605) 73/73. #36482 b83e5531.|
|X.234|Hosted ARM model 0xd84 lacks reference|audited|#36496|[run 53115515737] 33 earlier rows, [run 53121235322] 33 repeats. 12/12 exact blobs, 119 old rows unchanged. #36496 controls in log.|
|X.235|Websocket load target distorts shard times|in progress|#36335|2027-01-01 · Observed 259.59s serialized. Reweight and remeasure.|
|X.236|Missing public index, local version and disabled mail script|audited|#36475|#36475 disabled panel and header match, exact public assets, local version and malformed stage rejection. Merge log.|
|X.237|Small inventories can strand a shard|in progress|#36335|2027-01-01 · [Planner](https://github.com/developing-today-forks/fleet/actions/runs/53123779789) nine selectors on seven lanes. Correct reservation and validate measured skew.|
|X.238|Stale cache renewal incorrectly expects success|audited|#36498|#36498 stale renewal refused at +5, boundary mutation detected. See merge log.|
|X.239|Bound resume expects missing binding result|audited|#36498|#36498 before, during and after binding and restored strike count. See X.238.|
|X.240|Semantic lowering/catalogue failures|audited|#36505|#36505 [647 tests](https://github.com/developing-today-forks/fleet/actions/runs/53126403108) including 8 catalogue tests. Prior seven failures fixed.|
|X.241|Transport negotiation fixture disagreement|audited|#36500|#36500 all four transport tests passed. See merge log.|
|X.242|Creator announcement schedule bounds|audited|#36500|#36500 three announcement tests passed including blank publication.|
|X.243|GUI preference override|audited|#36500|#36500 13 GUI tests passed including missing and complete preferences.|
|X.244|OIDC clock leeway boundary|audited|#36500|#36500 four OIDC tests passed including at and beyond 300s.|
|X.245|Four LIKO disks start but remain static|proof ready|#36488, #36509|[600 frames][proof-52] five moving, sixth emits 12 audio events. Six restores. Not proof of playability.|
|X.246|Stale full candidate lint results|audited|#36454, #36464, #36506|#36506 all six lint outputs verified. Log below. Await unscoped CI.|
|X.247|Hosted Xeon 8370C needs its own reference|audited|#36508|#36508 [run 53121235322] 28 additions and five repeats. 185 total including prior #36496.|
|X.248|Scheduled README formatter vs embedded JSON|audited|#36507|#36507 ten tests and four idempotent README comparisons including Axiom.|
|X.249|Ignored id-worlds tests need venue checks|proof ready|#36490, #36345|[Venue](https://github.com/developing-today-forks/fleet/actions/runs/53125853918) 20/21 + [parents][proof-54] both pass. Includes 12-process visibility, waiter rates and p95 2430ms. Registry still pending.|
|X.250|Staging cache requests without login|proof ready|#36514|887 HTTP 401s [run 53117744304]. Both controls passed in #36514. [run 53126314311] source green. Verify cold builds.|
|X.251|Staged TLS handshake warnings|in progress|#36515|2027-01-01 · 210 warnings. [Loopback](https://github.com/dezren39/fleet/actions/runs/53126255461) wrong key refused and 20 clean. [run 53126565753].|
|X.252|Duplicate automatic checks|audited|#36517|[run 53128148447] 164518346463 promoted 71ae1216. 164524363986 recorded it. /version c71eac26. One check each on #36534 and #36537 after 120s. Superseded checks 164525206511 and 164526857006 cancelled.|
|X.253|Additional historical CPU references|audited|#36512|#36512 merged. 15 new measurements, five repeats. No device claims.|
|X.254|LIKO save aliases and shared VM pins|audited|#36509|#36509 exact pins [rebuilt](https://github.com/dezren39/fleet/actions/runs/53129143106) all three families. v2 aliases restore, v1 rejected. X.266.|
|X.255|Dual-stage harness prerequisites|audited|#36475|[Dual-stage proof](https://github.com/developing-today-forks/fleet/actions/runs/53125995957) complete with both prerequisites.|
|X.256|Release input caching|proof ready|#36516|#36516 merged after six online and offline digest comparisons. [run 53127946741] pending.|
|X.257|Worker callback can beat the dispatch response|audited|#36517|#36517 181/181 and negative controls after review caught both early completion and lost response races. See merge log.|
|X.258|Hollow icon fails CSP|proof ready|#36519|2027-01-01 · [Fleet](https://github.com/dezren39/fleet/actions/runs/53131235361) 92/92 on c9e07a33. Pending live deploy.|
|X.259|PM tests depend on process environment|audited|#36520|#36520 [Fleet](https://github.com/developing-today-forks/fleet/actions/runs/53128569076) parent failures, two seed orders, full aggregate. See merge log.|
|X.260|Missing scheduled actionlint and PyYAML bootstrap|audited|#36523|[Fleet](https://github.com/dezren39/fleet/actions/runs/53128698058) verified changed-only install and validation on 193 workflows. See merge log. Scheduled PR creation remains unexercised.|
|X.261|Restart probe used in-process parent|audited|#36345|[Real processes][proof-54] 164518674387 two passed, no ignored. Confirmed separate-host and abrupt-restart markers. Same id-worlds and manifests as original.|
|X.262|AMD EPYC 9V45 missing 28 comparisons|audited|#36525|#36525 merged. [run 53127277452] 28 missing EPYC 9V45 references restored from original archive. 228 rows. [Replay](https://github.com/developing-today-forks/fleet/actions/runs/53128998133) 38/38 comparisons. Check next matching main host.|
|X.263|Browser absent from declaration probe|audited|#36475|[Fleet](https://github.com/dezren39/fleet/actions/runs/53128606145) 164519799849 passed 148/148 with zero skipped and 21 declaration tests. [Broken environment](https://github.com/developing-today-forks/fleet/actions/runs/53127692051) 146/148.|
|X.264|Android APK checks use desktop Chromium|in progress|#36526|[Mobile browser](https://github.com/developing-today-forks/fleet/actions/runs/53129909584) exact 4a968ede scripts, 223 allowlisted assets, 25 routes, 625 notice checks, 75 bad samples rejected. [run 53129824950] Android pending.|
|X.265|LowRes NX rejects all 32 programs|in progress|#36537|#36537 [Inventory](https://github.com/developing-today-forks/fleet/actions/runs/53131285977) 1/32 passed. subs-1 values 20, 10 and cursor 6. 31 unsupported. MOD in SUB, array FOR counters, recursion, dynamic indices and globals remain unsupported.|
|X.266|Historical Lua cores and save layout|proof ready|#36509, #36530|[run 53130010691] cancelled before starting. #36530 [replays](https://github.com/dezren39/fleet/actions/runs/53131016285) 5fff6f40 + 10bb09da retained. Check public release. v1 saves incompatible.|
|X.267|Stale Roc arcade reconciliation at 393 apps|audited|#36533|#36533 [controls](https://github.com/dezren39/fleet/actions/runs/53130370281) 164525317041. Failed in [run 53123929149] and [run 53126462043] at older revisions. Confirm next full suite.|
|X.268|Declared CHIP-8 .c8 extension missing|audited|#36534|#36534 [Fleet][proof-26] 164526355978 149/149 + 21/21. .c8 only on base, .ch8 first on all three. Six omission controls.|
|X.269|Whitespace-only announcements|in progress|#36538|2027-01-01 · [run 53116810773] 164506484674 and 164506484722. Require malformed error, preserve valid lifecycle.|
|X.270|Continuation scan confuses keys with rows|in progress|#36539|2027-01-01 · [run 53116810773] 164506484722 page limit 3. Verify distinct tuples sharing keys.|
|X.271|world_dev debounce|in progress|—|2027-01-01 · [run 53116810773] lane 2. Isolate timer behavior.|
|X.272|Turso HTTP fixture|in progress|—|2027-01-01 · [run 53116810773] lane 2. Investigate local HTTP test.|
|X.273|Task delegation expiry|in progress|—|2027-01-01 · [run 53116810773] lane 2. Check expiry behavior.|
|X.274|Unused BASIC definitions and parameters|audited|#36537|[Reproduced](https://github.com/dezren39/fleet/actions/runs/53131171288). [Verified](https://github.com/dezren39/fleet/actions/runs/53131329018) slots, array checks, quotes 4096/4097, tokens 511/513 and depth 32/33.|
|X.275|Developing MCP diagnostics fail ST1005|in progress|#36541|2027-01-01 · [run 53118239552] and [run 53121881790] same three errors. [Fleet](https://github.com/dezren39/fleet/actions/runs/53131784549).|
|X.276|Manual release can roll back newer live Worker|in progress|—|2027-01-01 · Cancelled older pending [run 53120136206] once 10bb09da was live. Require deliberate rollback.|
|X.277|Downstream image release outside lock|in progress|—|2027-01-01 · [run 53121282415] 164529295349 follows separate publisher. Check order under shared lock.|
|X.278|Mutable v1 image can diverge from attestation|in progress|—|2027-01-01 · Deploy consumes a shared tag. Bind verified build digest.|
|X.279|Emulator Gradle version incompatible|in progress|#36526|2027-01-01 · [run 53129824950] 164523946821 8.11.1 < required 8.13. [run 53131926442] uses pinned 8.14.5. Two docs corrected.|
|X.280|Drive gate uses stale Android Gradle|in progress|#36545|2027-01-01 · Child of #36526. Test parity across jobs.|
|X.281|GB p95 exceeds 0.818685 ms|in progress|—|2027-01-01 · [run 53131260433] 164528073237 three attempts 0.828951, 1.152176, 1.017244.|
|X.282|LIKO-12 v2 expectedFinalDigest drift|in progress|—|2027-01-01 · [run 53131260433] same job. Compare v1 saves and v2 replay.|
|X.283|Queue verifier rejects provider script field|proof ready|#36546|2027-01-01 · Both names and conflicts [tested](https://github.com/dezren39/fleet/actions/runs/53132461083) 9/9. Read-only [run 53132878859].|
|X.284|R8 Tier 4 ten failures|in progress|—|2027-01-01 · [Fleet](https://github.com/dezren39/fleet/actions/runs/53132182693/job/164531055352) X.286–295, evaluate draft #36061 against main.|
|X.285|World transcript release drift|in progress|#36549|2027-01-01 · [run 53123929149] 164523097385 first frame after #36470.|
|X.286|44 of 424 listings lack pinned licenseUrl|in progress|—|2027-01-01 · X.284. Store provenance.|
|X.287|Roc missile-command invocation returned -1|in progress|—|2027-01-01 · X.284. Check runner availability and tests separately.|
|X.288|System replay submission toggle absent|in progress|—|2027-01-01 · X.284. UI and consent.|
|X.289|In-place first load notice absent|in progress|—|2027-01-01 · X.284. Re-evaluate on cartridge switch.|
|X.290|bench-vms covers 16/25|in progress|—|2027-01-01 · X.284. Validate nine more fixtures and timings.|
|X.291|Super admission for cartridge-machine|in progress|—|2027-01-01 · X.284. Catalog filter.|
|X.292|Super lacks secondary Elo|in progress|—|2027-01-01 · X.284. Check metrics and splits.|
|X.293|glulx-androidif mirror mismatch|in progress|—|2027-01-01 · X.284. Verify vendor lock against actual mirror.|
|X.294|RAM descriptors 60, expected at least 300|in progress|—|2027-01-01 · X.284. Verify generator and source coverage.|
|X.295|Crosswalk 1214 vs 1413|in progress|—|2027-01-01 · X.284. Recheck #28437, #28451 and generated indexes.|
|X.296|Wrangler legacy scheduling deprecation|in progress|—|2027-01-01 · IdExplorerContainer [dry run](https://github.com/dezren39/fleet/actions/runs/53132630283) 164532431798.|
|X.297|Android browser recovery fixture and skipped publisher|in progress|—|2027-01-01 · [Fleet](https://github.com/dezren39/fleet/actions/runs/53132752978/job/164532791093) 60 Node tests passed, recovery test failed. Verify legitimate workflow states.|

[run 53097350981]: https://github.com/developing-today/code/actions/runs/53097350981
[run 53082421149]: https://github.com/developing-today/code/actions/runs/53082421149
[run 53091288933]: https://github.com/developing-today/code/actions/runs/53091288933
[run 53082392814]: https://github.com/developing-today/code/actions/runs/53082392814
[run 53085861082]: https://github.com/developing-today/code/actions/runs/53085861082
[run 53084238826]: https://github.com/developing-today/code/actions/runs/53084238826
[run 53090070858]: https://github.com/developing-today/code/actions/runs/53090070858
[run 53081421141]: https://github.com/developing-today/code/actions/runs/53081421141
[run 53081439483]: https://github.com/developing-today/code/actions/runs/53081439483
[run 53088240966]: https://github.com/developing-today/code/actions/runs/53088240966
[run 53096145095]: https://github.com/developing-today/code/actions/runs/53096145095
[run 53087644146]: https://github.com/developing-today/code/actions/runs/53087644146
[run 53085394010]: https://github.com/developing-today/code/actions/runs/53085394010
[run 53079099068]: https://github.com/developing-today/code/actions/runs/53079099068
[run 53075927155]: https://github.com/developing-today/code/actions/runs/53075927155
[run 53080249484]: https://github.com/developing-today/code/actions/runs/53080249484
[run 53082434203]: https://github.com/developing-today/code/actions/runs/53082434203
[run 53094702830]: https://github.com/developing-today/code/actions/runs/53094702830
[run 53098490007]: https://github.com/developing-today/code/actions/runs/53098490007
[run 53089154641]: https://github.com/developing-today/code/actions/runs/53089154641
[run 53090663515]: https://github.com/developing-today/code/actions/runs/53090663515
[run 53079705925]: https://github.com/developing-today/code/actions/runs/53079705925
[run 53088560192]: https://github.com/developing-today/code/actions/runs/53088560192
[run 53098834318]: https://github.com/developing-today/code/actions/runs/53098834318
[run 53085380165]: https://github.com/developing-today/code/actions/runs/53085380165
[run 53090105314]: https://github.com/developing-today/code/actions/runs/53090105314
[run 53095078320]: https://github.com/developing-today/code/actions/runs/53095078320
[run 53091816154]: https://github.com/developing-today/code/actions/runs/53091816154
[run 53091817666]: https://github.com/developing-today/code/actions/runs/53091817666
[run 53090943175]: https://github.com/developing-today/code/actions/runs/53090943175
[run 53096333299]: https://github.com/developing-today/code/actions/runs/53096333299
[run 53090943204]: https://github.com/developing-today/code/actions/runs/53090943204

### Merge and review log

[Through #36534](https://github.com/developing-today/code/blob/8e9be23199da9b8ea88a883d575fafa8c41776fa/doc/2026-12-31_session-audit-census-and-unfinished-work.md#merge-and-review-log)

- [#36519](https://github.com/developing-today/code/pull/36519) [b2d08abb](https://github.com/developing-today/code/commit/b2d08abb913219e8f9d8f1f4599115fb585eeabd) · Main. [Fleet](https://github.com/dezren39/fleet/actions/runs/53131235361/job/164528026908) c9e07a33 92/92, no HTTP errors, strict CSP, cached over both routes.
- [#36546](https://github.com/developing-today/code/pull/36546) [82043eb4](https://github.com/developing-today/code/commit/82043eb43008770778f3862d8aaebad4879c17c1) · Main. [Fleet](https://github.com/dezren39/fleet/actions/runs/53132461083/job/164531889262) c4b76ebb parent rejected valid provider payload. 9/9 pass, independent review of alias conflicts, owner and DLQ.

[run 52968387665]: https://github.com/developing-today/code/actions/runs/52968387665
[run 52977668642]: https://github.com/developing-today/code/actions/runs/52977668642
[run 53079725999]: https://github.com/developing-today/code/actions/runs/53079725999
[run 53094513864]: https://github.com/developing-today/code/actions/runs/53094513864
[run 53100184397]: https://github.com/developing-today/code/actions/runs/53100184397
[run 53109357938]: https://github.com/developing-today/code/actions/runs/53109357938
[run 53114066472]: https://github.com/developing-today/code/actions/runs/53114066472
[run 53114180740]: https://github.com/developing-today/code/actions/runs/53114180740
[run 53114225916]: https://github.com/developing-today/code/actions/runs/53114225916
[run 53114694135]: https://github.com/developing-today/code/actions/runs/53114694135
[run 53114715193]: https://github.com/developing-today/code/actions/runs/53114715193
[run 53114876393]: https://github.com/developing-today/code/actions/runs/53114876393
[run 53115241673]: https://github.com/developing-today/code/actions/runs/53115241673
[run 53115450010]: https://github.com/developing-today/code/actions/runs/53115450010
[run 53115456974]: https://github.com/developing-today/code/actions/runs/53115456974
[run 53115515737]: https://github.com/developing-today/code/actions/runs/53115515737
[run 53115517533]: https://github.com/developing-today/code/actions/runs/53115517533
[run 53115654523]: https://github.com/developing-today/code/actions/runs/53115654523
[run 53116085936]: https://github.com/developing-today/code/actions/runs/53116085936
[run 53116268248]: https://github.com/developing-today/code/actions/runs/53116268248
[run 53116319105]: https://github.com/developing-today/code/actions/runs/53116319105
[run 53116404951]: https://github.com/developing-today/code/actions/runs/53116404951
[run 53116666933]: https://github.com/developing-today/code/actions/runs/53116666933
[run 53116757740]: https://github.com/developing-today/code/actions/runs/53116757740
[run 53116810773]: https://github.com/developing-today/code/actions/runs/53116810773
[run 53117744304]: https://github.com/developing-today/code/actions/runs/53117744304
[run 53118239522]: https://github.com/developing-today/code/actions/runs/53118239522
[run 53118239552]: https://github.com/developing-today/code/actions/runs/53118239552
[run 53119280058]: https://github.com/developing-today/code/actions/runs/53119280058
[run 53120136206]: https://github.com/developing-today/code/actions/runs/53120136206
[run 53120402285]: https://github.com/developing-today/code/actions/runs/53120402285
[run 53121235322]: https://github.com/developing-today/code/actions/runs/53121235322
[run 53121282415]: https://github.com/developing-today/code/actions/runs/53121282415
[run 53121881790]: https://github.com/developing-today/code/actions/runs/53121881790
[run 53122060918]: https://github.com/developing-today/code/actions/runs/53122060918
[run 53122814860]: https://github.com/developing-today/code/actions/runs/53122814860
[run 53123929149]: https://github.com/developing-today/code/actions/runs/53123929149
[run 53124505795]: https://github.com/developing-today/code/actions/runs/53124505795
[run 53126314311]: https://github.com/developing-today/code/actions/runs/53126314311
[run 53126462043]: https://github.com/developing-today/code/actions/runs/53126462043
[run 53126565753]: https://github.com/developing-today/code/actions/runs/53126565753
[run 53127277452]: https://github.com/developing-today/code/actions/runs/53127277452
[run 53127946741]: https://github.com/developing-today/code/actions/runs/53127946741
[run 53128148447]: https://github.com/developing-today/code/actions/runs/53128148447
[run 53129824950]: https://github.com/developing-today/code/actions/runs/53129824950
[run 53130010691]: https://github.com/developing-today/code/actions/runs/53130010691
[run 53131260433]: https://github.com/developing-today/code/actions/runs/53131260433
[run 53131715159]: https://github.com/developing-today/code/actions/runs/53131715159
[run 53131761594]: https://github.com/developing-today/code/actions/runs/53131761594
[run 53131926442]: https://github.com/developing-today/code/actions/runs/53131926442
[run 53132357607]: https://github.com/developing-today/code/actions/runs/53132357607
[run 53132878859]: https://github.com/developing-today/code/actions/runs/53132878859
[proof-1]: https://github.com/dezren39/fleet/actions/runs/53096453606
[run 53077854892]: https://github.com/developing-today/code/actions/runs/53077854892
[proof-3]: https://github.com/dezren39/fleet/actions/runs/53131795057
[run 53077020984]: https://github.com/developing-today/code/actions/runs/53077020984
[run 53078275629]: https://github.com/developing-today/code/actions/runs/53078275629
[run 53077913226]: https://github.com/developing-today/code/actions/runs/53077913226
[run 53075446890]: https://github.com/developing-today/code/actions/runs/53075446890
[run 53034634509]: https://github.com/developing-today/code/actions/runs/53034634509
[run 53038680501]: https://github.com/developing-today/code/actions/runs/53038680501
[proof-10]: https://github.com/developing-today-forks/fleet/actions/runs/53099677037
[run 53079758533]: https://github.com/developing-today/code/actions/runs/53079758533
[run 52990963431]: https://github.com/developing-today/code/actions/runs/52990963431
[run 53077876475]: https://github.com/developing-today/code/actions/runs/53077876475
[run 53076400587]: https://github.com/developing-today/code/actions/runs/53076400587
[run 52989506954]: https://github.com/developing-today/code/actions/runs/52989506954
[run 53076995332]: https://github.com/developing-today/code/actions/runs/53076995332
[run 53091228349]: https://github.com/developing-today/code/actions/runs/53091228349
[run 53084607528]: https://github.com/developing-today/code/actions/runs/53084607528
[run 53078579351]: https://github.com/developing-today/code/actions/runs/53078579351
[run 53082117745]: https://github.com/developing-today/code/actions/runs/53082117745
[run 53075781449]: https://github.com/developing-today/code/actions/runs/53075781449
[run 53076969185]: https://github.com/developing-today/code/actions/runs/53076969185
[run 53083199599]: https://github.com/developing-today/code/actions/runs/53083199599
[run 53078231032]: https://github.com/developing-today/code/actions/runs/53078231032
[run 53078217067]: https://github.com/developing-today/code/actions/runs/53078217067
[proof-26]: https://github.com/developing-today-forks/fleet/actions/runs/53130696588
[run 53078544405]: https://github.com/developing-today/code/actions/runs/53078544405
[run 53079745962]: https://github.com/developing-today/code/actions/runs/53079745962
[proof-29]: https://github.com/dezren39/fleet/actions/runs/53096550191
[run 53079163445]: https://github.com/developing-today/code/actions/runs/53079163445
[run 53082105632]: https://github.com/developing-today/code/actions/runs/53082105632
[run 53085478475]: https://github.com/developing-today/code/actions/runs/53085478475
[run 53083185148]: https://github.com/developing-today/code/actions/runs/53083185148
[run 53084837703]: https://github.com/developing-today/code/actions/runs/53084837703
[proof-35]: https://github.com/developing-today-forks/fleet/actions/runs/53115043116/job/164477332304
[run 53085408579]: https://github.com/developing-today/code/actions/runs/53085408579
[run 53085704607]: https://github.com/developing-today/code/actions/runs/53085704607
[run 53095297270]: https://github.com/developing-today/code/actions/runs/53095297270
[run 53095117751]: https://github.com/developing-today/code/actions/runs/53095117751
[run 53096443289]: https://github.com/developing-today/code/actions/runs/53096443289
[proof-41]: https://github.com/developing-today-forks/fleet/actions/runs/53099677037/job/164429717162
[run 53089725836]: https://github.com/developing-today/code/actions/runs/53089725836
[proof-43]: https://github.com/dezren39/fleet/actions/runs/53096971571/job/164421068718
[run 53087963149]: https://github.com/developing-today/code/actions/runs/53087963149
[proof-45]: https://github.com/developing-today-forks/fleet/actions/runs/53098376189
[proof-46]: https://github.com/dezren39/fleet/actions/runs/53115331703/job/164478228207
[proof-47]: https://github.com/developing-today-forks/fleet/actions/runs/53097451900
[proof-48]: https://github.com/developing-today-forks/fleet/actions/runs/53114911053/job/164476911052
[proof-49]: https://github.com/developing-today-forks/fleet/actions/runs/53097363428
[proof-50]: https://github.com/developing-today-forks/fleet/actions/runs/53098873209/job/164427074406
[run 53094855794]: https://github.com/developing-today/code/actions/runs/53094855794
[proof-52]: https://github.com/dezren39/fleet/actions/runs/53128899640
[proof-53]: https://github.com/developing-today-forks/fleet/actions/runs/53121466546
[proof-54]: https://github.com/developing-today-forks/fleet/actions/runs/53128243380

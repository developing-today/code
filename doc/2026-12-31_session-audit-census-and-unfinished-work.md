# Session Audit Census & Unfinished Work (2026-12-25 to 2026-12-31)

> **Current status** — See the [living tracker #36101](https://github.com/developing-today/code/issues/36101) and the dated recheck below. The two original passes are preserved as historical findings. In both passes, the console controls belong to #31684 and the CC0 import to #31678.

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


---

## Performance handoff · 2026-12-31

[Original census](https://github.com/developing-today/code/blob/afef21dbdfa80d1b2f0bd093fde3af1ed7f76de0/doc/2026-12-31_session-audit-census-and-unfinished-work.md) in #36062. Rechecking the 17 requests across five phases at [9271a0fea4](https://github.com/developing-today/code/commit/9271a0fea473044703c145f1b1f484f968915f22). The live record is [#36101](https://github.com/developing-today/code/issues/36101). Prior sign-offs and closed issue states do not establish completion.

**Order of work** — Unblock main CI and benchmark gates, remove redundant work and measure costs, finish machine and presenter support, verify deployments and collect hardware evidence. Keep PRs small. Each row needs the merged revision, complete green runs, production proof where applicable, and independent code and output review. Two consecutive independent all-pass audits are required. Final passes so far **0/2**.

**Inventory** — Expanding the grouped matrix yields 49 distinct leaf IDs against a stated 53. Retain all subrequirements from Pass 1 and Pass 2. The five M3 labels below provisionally split the grouped scope in published order. Requests 3–9 continue Phase I. No unlisted request has been presumed complete.

Queue coverage note — Active direct assignment, umbrella only. No duplicate worker dispatch from this session. The Fleet broker is unavailable from this seat so no pilot receipt is claimed.

|ID|Scope|Status|Finishing PR|Evidence or outstanding check|
|---|---|---|---|---|
|1.1|Shared contract, ABI, deterministic snapshots and minimal profile|in progress|—|Reopened after checking default execution metering. Require bounded execution and host ABI tests on current heads.|
|1.2|CHIP-8 controls, browse and timers|in progress|—|Timer-only control, reset, cart filtering and mismatched direct links need checks. See X.81.|
|1.3|Super-CHIP and XO-CHIP across Roc, Zig and snapshots|in progress|—|#31680|
|1.4|76 CC0 carts, exclusions, provenance, smoke and README|in progress|#36150, #36155, #36164|#31678|
|1.5|All system/game cabinets, fidelity, vendored tests and audio|in progress|#36153, #36160, #36164, #36186, #36203|472 rendered, 18 invalid pins and one oversize rejection on [run 53081039339](https://github.com/developing-today/code/actions/runs/53081039339). Revised inventory [run 53082406298](https://github.com/developing-today/code/actions/runs/53082406298). Full engine fidelity still open.|
|1.6|Notices and attribution, first use and every artifact|in progress|#36154, #36155, #36160|Web, APK, Native, TUI, offline|
|1.7|25 machine IDs and five surfaces|in progress|#36154, #36158, #36167, #36170, #36181, #36188, #36191, #36193, #36198, #36199, #36201|[run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) extracted 219 assets per APK, exercised all 25 routes, notices, redraw and pixel restoration in Chromium. Actual Android, native, TUI and other packages pending.|
|1.8a|Strict VM gate, both architectures and bridge|audited|#36102, #36108|#36108 full [run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) and main [run 53076352901](https://github.com/developing-today/code/actions/runs/53076352901) passed both. Two independent log checks, zero skipped tests. X.32 covers hardware comparability.|
|1.8b|Runtimes, presenters, all profiles, physical targets|in progress|#36133, #36184, #36200, #36204, #36210|Physical Android phones and ARM desktop BLOCKED per #32784. Hosted replay of #36133 passed strict thresholds on [run 53077399897](https://github.com/developing-today/code/actions/runs/53077399897) job 164366512841. Real profile and runtime comparison [run 53082406298](https://github.com/developing-today/code/actions/runs/53082406298). Test-only WebView build and browser validation [run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149).|
|1.8c|Ordinary Roc performance and diagnostics|in progress|#36161, #36195|Rehearsal [run 53081060487](https://github.com/developing-today/code/actions/runs/53081060487). Measuring five compiled apps on Chromium separately in #36195.|
|1.8d|Hosted timing split|in progress|#36172, #36174|20 baseline records still unknown. system/system.mjs 2044 needs actual observations.|
|1.8e|Resource trends|in progress|#36146, #36200|[run 53077854892](https://github.com/developing-today/code/actions/runs/53077854892) both CI archives verified. Two reviewers confirmed CPU samples on both architectures. No battery or thermal sensor on either host. Need physical and native samples.|
|1.9|Deploy and live E2E|in progress|#36126, #36132, #36134, #36136, #36141, #36144, #36149, #36176, #36185|[run 53081060487](https://github.com/developing-today/code/actions/runs/53081060487) caught new host CLI and save-envelope mismatches. Corrected rehearsal [run 53082077490](https://github.com/developing-today/code/actions/runs/53082077490) includes offline and recovery coverage. No publication.|
|1.10|Epic checklist, child links and stale triage|in progress|—|#31813 tracks 21 closed issues. Verified states before marking closure and clearing triage on 21 children and epic. Acceptance remains open.|
|2.1|Declaration and promotion guard|in progress|#36153|#32083, #21467|
|2.2|Names, catalogs, title, docs and compatible routes|in progress|#36170, #36171, #36177|Preserve saved IDs|
|2.3|Measured general Roc compatibility|in progress|#36159, #36180|Old profile validation superseded. Corrected all-four-shard build and real host controls on [run 53082392814](https://github.com/developing-today/code/actions/runs/53082392814).|
|10.1|Remove bare flake check|in progress|—|#34328|
|10.2|Full inventory and drift checks|in progress|#36109|Job 164355471369 verified 47 PR + 8 heavy checks and 14 exclusions including six aggregates.|
|10.3|CI policy, smoke and release contracts|in progress|—|Job 164355471369 covered classifier, snapshot, matrix, inventory and crash checks. Workflow lint [run 53081400880](https://github.com/developing-today/code/actions/runs/53081400880) and smoke [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141) pending.|
|11.1|All checks including nightly|in progress|—|Unfiltered [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483), nightly [run 53081090824](https://github.com/developing-today/code/actions/runs/53081090824) and ten smoke groups [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141). No all-green main result.|
|11.2a|Static batching|in progress|—|#34370|
|11.2b|Roc test parallelism|in progress|—|#34371|
|11.2c|Shared web build|in progress|—|#35279|
|11.2d|Rust shard balance|in progress|#36117|Include bins and docs|
|11.2e|Integration runner reuse|in progress|#36125|Crane and fast linker|
|11.2f|Playwright server parallelism|in progress|#36107|Measure both suites|
|11.3|Cache keys and remaining installs|in progress|#36104, #36114, #36136, #36144|Include web and Roc source inputs|
|11.4|Both warmups|in progress|#36104, #36114|Verify cache consumed downstream|
|11.5|Preinstalled CI image|in progress|#36139, #36187|Offline [run 53077198287](https://github.com/developing-today/code/actions/runs/53077198287). Main [run 53078518746](https://github.com/developing-today/code/actions/runs/53078518746) verified GHCR publish and attestation of ghcr.io/developing-today/id-ci@sha256:c164ca0e9d84b4343c441098f36043ed1512756f9f29cd1eed28b7430ede27cf. Pinned consumer pending.|
|13.1|Duplicate tests and artifact transfers|in progress|#36114, #36140, #36157|MCPX and Rust examples|
|14.1|Shared Crane artifacts|in progress|—|#35296|
|15.1|Remaining main lints|in progress|#36118–#36121|#35296|
|16.1|Artifact-backed file cache|in progress|—|#35781|
|17.1|M1 code and Roc fixes|in progress|#36014|Recheck after nightly upgrade|
|17.2|Crane vendor directory|in progress|—|M2|
|17.3|Trim artifacts, MNC, matrix fanout|in progress|#36114, #36156, #36189, #36192|Check all residual consumers|
|17.4|Fast linker in raw Cargo jobs|in progress|#36114|All five plus Nix|
|17.5|Avoid unneeded web assets and Roc host|in progress|#36125|Preserve real embed coverage|
|17.6|Nightly warmup and cache upload|in progress|#36104, #36189|[run 53075396394](https://github.com/developing-today/code/actions/runs/53075396394) job 164352616757 finished after the former timeout, copied 1,197 paths and published 270,533,416 bytes (artifact 18376883467), digest matched API. Confirm all eight heavy consumers. Cache read proven on job 164366793363, 282 residual throttles. Recheck [run 53081090824](https://github.com/developing-today/code/actions/runs/53081090824).|
|17.7|M3 MCPX split|in progress|#36138, #36140, #36157|[run 53077227034](https://github.com/developing-today/code/actions/runs/53077227034) failed the unit guard. Retrying the same stress seed with all jobs on [run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068).|
|17.8|M3 container build batching and cache|audited|#36135|[run 53077020984](https://github.com/developing-today/code/actions/runs/53077020984) confirmed build. Main [run 53078275629](https://github.com/developing-today/code/actions/runs/53078275629) passed both jobs including GHCR upload and provenance / SBOM attestations.|
|17.9|M3 Nix idle gate|audited|#36143|[run 53077913226](https://github.com/developing-today/code/actions/runs/53077913226) full manual run green. Idle decision tested. Scheduled confirmation pending.|
|17.10|M3 deploy, Fleet and scripts|in progress|#36105 (npm)|Scripts [run 53075446890](https://github.com/developing-today/code/actions/runs/53075446890) green on both Python versions. Deploy [run 53034634509](https://github.com/developing-today/code/actions/runs/53034634509) and Fleet [run 53038680501](https://github.com/developing-today/code/actions/runs/53038680501) remain failed.|
|17.11|M3 PM stack and Roc game|in progress|#36014, #36112, #36148, #36028|Roc [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) passed 21 jobs. PM fixture [run 53077896435](https://github.com/developing-today/code/actions/runs/53077896435) passed all four jobs, including 4,860 aggregator tests. Sibling wiring repair #36028 on [run 53079725999](https://github.com/developing-today/code/actions/runs/53079725999).|
|17.12|Path filter fallback and coverage|in progress|—|Both ID workflows|
|17.13|Formatting, lints and full-suite green|in progress|#36103, #36106, #36109, #36114, #36117–#36121|Superseded runs 53076329409 and 53078544405 failed importer, registry or formatting. Cancelled their remaining jobs and the incomplete intermediate [run 53080268326](https://github.com/developing-today/code/actions/runs/53080268326). Full [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483) passed guard, remaining jobs pending. Require a fresh main pass.|
|X.1|Schedule registry accuracy|proof ready|#36111, #36179|11 rows reviewed by two peers and merged. New schedule changes require a further check.|
|X.2|Original workspace hygiene|in progress|—|Original Antigravity worktrees unavailable in scratch. Remote Desktop Commander returned internal errors.|
|X.3|Census count and ID reconciliation|in progress|—|2026-12-31 · 49 explicit leaf IDs vs 53 stated. #31684 owns controls, #31678 owns import. See issue titles.|
|X.4|dispatch-health-probe.yml|in progress|#36173 (probe)|2026-12-31 · [run 53069802660](https://github.com/developing-today/code/actions/runs/53069802660) exposed a 530/1033 at dispatch.security.cab (#35388).|
|X.5|auto-format.yml|in progress|#36162|2026-12-31 · [run 53048215160](https://github.com/developing-today/code/actions/runs/53048215160) failed at Format changed files with treefmt and commit any fixes|
|X.6|agents.yml|in progress|#36173 (probe)|2026-12-31 · [run 53033389940](https://github.com/developing-today/code/actions/runs/53033389940) also exposed the dispatch endpoint outage (#35388).|
|X.7|sanitizers-nightly.yml|in progress|#36145|2026-12-31 · TSan failure in [run 53002267622](https://github.com/developing-today/code/actions/runs/53002267622). Main [run 53079758533](https://github.com/developing-today/code/actions/runs/53079758533) pending.|
|X.8|id-launchpad-android-tests.yml|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) job 164368057650 green, 91 Gradle tasks.|
|X.9|idp-provider-tests.yml|audited|#36145|2026-12-31 · account fixture failed on [run 52990963431](https://github.com/developing-today/code/actions/runs/52990963431). 905 passed, 0 ignored on [run 53077876475](https://github.com/developing-today/code/actions/runs/53077876475). Sanitizers still tracked separately.|
|X.10|pm-console-android-offline.yml|audited|#36122|[run 53076400587](https://github.com/developing-today/code/actions/runs/53076400587) PM Android passed with the installed Gradle version.|
|X.11|opencode-config-guard.yml|audited|#36137|2026-12-31 · [run 52989506954](https://github.com/developing-today/code/actions/runs/52989506954) checked stale SDK. [run 53076995332](https://github.com/developing-today/code/actions/runs/53076995332) passed lock and CLI tests.|
|X.12|research-workflow.yml|in progress|#36110|2026-12-31 · [run 52989377360](https://github.com/developing-today/code/actions/runs/52989377360) over budget. #36110 restored 7,999 bytes. [run 53075781449](https://github.com/developing-today/code/actions/runs/53075781449) both Python versions green with a Prettier skip.|
|X.13|atlas-search-pr.yml|in progress|#36165|2026-12-31 · Fixture correction on [run 53080301135](https://github.com/developing-today/code/actions/runs/53080301135), see X.67.|
|X.14|daily-codebase-ideation.yml|in progress|—|2026-12-31 · [run 52977668642](https://github.com/developing-today/code/actions/runs/52977668642) failed at Run Codebase Innovation & Review Agent via pm-dispatch|
|X.15|fleet-static-release.yml|in progress|—|All 43 failing tests now pass in [run 53079745962](https://github.com/developing-today/code/actions/runs/53079745962). Need successful main release.|
|X.16|github-backup-hosted-freshness.yml|in progress|—|2026-12-31 · [run 52970510459](https://github.com/developing-today/code/actions/runs/52970510459) failed at Verdict gate|
|X.17|daily-flake-sync.yml|in progress|—|2026-12-31 · [run 52968387665](https://github.com/developing-today/code/actions/runs/52968387665) failed at Run Flake Sync & Config Agent via pm-dispatch|
|X.18|Epic native sub-issues|in progress|—|2026-12-31 · #31813 API reports 0 of 21 attached. Reconcile parent links and roadmap.|
|X.19|Text presenter documentation|in progress|#36113|2026-12-31 · #36014 moves staged outputs. Check html, gopher, gemini, telnet and ssh docs.|
|X.20|Nightly cache throttling|in progress|#36104|2026-12-31 · [run 52954747917](https://github.com/developing-today/code/actions/runs/52954747917) job 163953034286, inspect throttling and verify new transport.|
|X.21|Roc game cache initialization|in progress|#36156|2026-12-31 · [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) spent 557 s in cache cleanup on shard 2. Compare [run 53078579351](https://github.com/developing-today/code/actions/runs/53078579351).|
|X.22|Guildhall Frontier omitted|audited|#36112|2026-12-31 · [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) passed all 21 jobs. Guildhall built. Four world and web/world shards report 391/391, zero missing. Separate standalone web omission is X.45.|
|X.23|Nix stages only roc-world|in progress|#36106|2026-12-31 · #36014 now uses local targets in five sibling text presenters. Test them under Nix.|
|X.24|PR inventory header drift|in progress|#36109|2026-12-31 · id-pr-checks.txt cites seven heavy checks and outdated crash partitions.|
|X.25|Main suite coverage asymmetry|in progress|#36114|2026-12-31 · manual omitted ARM64 snapshot, schedule omitted four manual jobs.|
|X.26|ID warmup and heavy list checks|in progress|#36109, #36114|2026-12-31 · invalid cache can pass, incidental check strings satisfy raw guard.|
|X.27|MCPX macOS stress|in progress|#36138, #36140|2026-12-31 · scheduled [run 52954583871](https://github.com/developing-today/code/actions/runs/52954583871) failed race/shuffle/repeat despite push successes.|
|X.28|Fleet Rust checks|audited|#36175|Full branch [run 53079745962](https://github.com/developing-today/code/actions/runs/53079745962) passed UTC test, main [run 53082117745](https://github.com/developing-today/code/actions/runs/53082117745) pending.|
|X.29|GitHub backup tests and hosted publisher|in progress|#36003, #36190, #36194|Revised mirror and Drive retries passed [run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632). Await a fresh publisher run and independent freshness check.|
|X.30|Missing Prettier in research checks|audited|#36131|2026-12-31 · [run 53075781449](https://github.com/developing-today/code/actions/runs/53075781449) skipped renderer test. [run 53076969185](https://github.com/developing-today/code/actions/runs/53076969185) reran all 154 + 9 on each of 3.12 and 3.14, zero skips.|
|X.31|One x86 CHIP-8 deadline miss|in progress|—|2026-12-31 · [run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) reached 40.37 ms on one frame. Track separately from tick count.|
|X.32|Hosted VM comparability|in progress|#36133, #36210|Stored nine archived result files. 6 incomparable hardware, 6 missing references in strict replay. #36210 matches five named hosted records, keeping unknown CPUs incomparable.|
|X.33|Node tier evidence|in progress|—|2026-12-31 · #32784 labels Node samples as physical WebView. Require the actual presenter and direct hardware records.|
|X.34|Staged browser coverage|in progress|#36141|2026-12-31 · [run 53076102869](https://github.com/developing-today/code/actions/runs/53076102869) skipped 11 tests in candidate. Nine do not run later. Require staged assets and zero skips.|
|X.35|Midway cache invalidation|in progress|#36144|2026-12-31 · deploy cache key omitted build-midway.sh, risking stale browser modules.|
|X.36|OpenCode alternative lock drift|in progress|#36208|Reused three #36021 lockfile and manifest changes together, pending both managers.|
|X.37|Kotlin Gradle minimum|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) passed with Gradle 8.14.5.|
|X.38|Kotlin DSL migration|audited|#36122|2026-12-31 · [run 53078231032](https://github.com/developing-today/code/actions/runs/53078231032) successfully configured both Gradle modules after the JVM 17 migration. See X.48.|
|X.39|Store API genre drift|in progress|#36149|2026-12-31 · client and server disagreed on two games in [run 53077354404](https://github.com/developing-today/code/actions/runs/53077354404).|
|X.40|CHIP-8 profile smoke coverage|audited|#36150|2026-12-31 · [run 53078217067](https://github.com/developing-today/code/actions/runs/53078217067) artifacts 18376877868 and 18376973265 verified by digest. Both report 40/17/19 plus 3 fixtures, no halts.|
|X.41|Machine declaration parity|in progress|#36153|2026-12-31 · guard did not compare parsed TOML against Node.|
|X.42|Deferred adapter checks|audited|#36160|2026-12-31 · eight IDs bypass strict license and metadata parity.|
|X.43|Plugin suite ownership|in progress|#36157|2026-12-31 · [run 53077227034](https://github.com/developing-today/code/actions/runs/53077227034) standalone plugin job repeated Go E2E coverage while skipping five live cases.|
|X.44|CHIP-8 notice reproducibility|audited|#36155|2026-12-31 · [run 53078544405](https://github.com/developing-today/code/actions/runs/53078544405) passed 17 importer tests before X.54. Both native jobs in [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925) verified all 76 entries.|
|X.45|Web catalog selection|in progress|#36159|2026-12-31 · [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) passes a missing atlas-notes web bundle. Select standalone guests by their entry point and require all.|
|X.46|CHIP-8 notice license mismatch|audited|#36160|2026-12-31 · registry references MIT Octo while shipped collection points to CC0 chip8Archive.|
|X.47|Bundled toolchain documentation|in progress|—|2026-12-31 · ci-image.nix header names an obsolete workflow. Update with verified consumer.|
|X.48|Android catalog test drift|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) tested current word game and cached utility entries.|
|X.49|CHIP-8 ecosystem E2E and routing|audited|#36164|2026-12-31 · tiers 1/3/5 hardcoded base counts and crossed cartridge profiles.|
|X.50|Slow player timers|proof ready|#36161|2026-12-31 · independent #36161 review found >40 ms ticks had no FPS sample. Add 20 Hz coverage and disclose measurement endpoints.|
|X.51|Fleet UTC rollover|audited|#36175|[run 53079745962](https://github.com/developing-today/code/actions/runs/53079745962), job 164366412092 passed the UTC test at 03:14 UTC on January 1.|
|X.52|Android APK positive fixture|audited|#36154, #36167|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) verified 33 + 17 Python checks and both packaged inventories.|
|X.53|Remaining formatter failures|in progress|#36103, #36117, #36178|[run 53078544405](https://github.com/developing-today/code/actions/runs/53078544405) also failed Prettier on Paper Comet. Recheck [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483).|
|X.54|Expanded registry contradictions|audited|#36153, #36160|2026-12-31 · [run 53079163445](https://github.com/developing-today/code/actions/runs/53079163445) caught GBA, SNES and NES mismatch. [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925) passed all 40 contract tests including all 25 descriptors and TOML values.|
|X.55|MCPX poll defaults|in progress|#36138|2026-12-31 · unit job 164360481797 caught duplicate default. Rechecking [run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068).|
|X.56|Production queue availability|in progress|#36172 (observer)|2026-12-31 · wrangler.launchpad.jsonc marks SUPER_JOBS and DLQ as pending provisioning under #27686. Instrumented batch timings still need an actual broker.|
|X.57|Public browser regression suite|in progress|#36176|2026-12-31 · public-browser.mjs was absent from staged checks. Verify on [run 53079866936](https://github.com/developing-today/code/actions/runs/53079866936).|
|X.58|Guest profile selection in metering|proof ready|#36161|2026-12-31 · independent review caught profile vs cart_profile. Test profile switch and eject in [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925).|
|X.59|Deployment rejects current Roc ABI|in progress|#36185|2026-12-31 · [run 53077836237](https://github.com/developing-today/code/actions/runs/53077836237) passed all eight compilation shards but refused stack metadata on 392 modules at metering. Require full validation and a safe rewritten export surface.|
|X.60|Offline Midway packaging|in progress|—|2026-12-31 · [run 53077836237](https://github.com/developing-today/code/actions/runs/53077836237) emitted an import.meta warning in offline bundle. Verify portable assets.|
|X.61|Nightly consumer cache proxy|in progress|—|2026-12-31 · [run 53075396394](https://github.com/developing-today/code/actions/runs/53075396394) retained a per-consumer MNC post-job stall after warmup was repaired.|
|X.62|PM watcher dispatch|in progress|#36173 (probe)|2026-12-31 · [run 53009635051](https://github.com/developing-today/code/actions/runs/53009635051) HTTP 530 / 1033 at dispatch.security.cab.|
|X.63|Fleet smoke cache|in progress|#36202|CI [run 53082132875](https://github.com/developing-today/code/actions/runs/53082132875). Confirm rate-limit removal and build success separately.|
|X.64|Backup schedule drift|in progress|#36179|2026-12-31 · registry described R2 and five legs. Workflow uses Drive and four legs.|
|X.65|APK test Java level|audited|#36158|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) passed both APK builds under JDK 17.|
|X.66|Catalog matrix completeness|in progress|#36180|2026-12-31 · reviewer identified count substitution on 1/1 report. Require the original four partition names and indices.|
|X.67|Atlas SQLite fixture type|in progress|#36165|2026-12-31 · [run 53079075510](https://github.com/developing-today/code/actions/runs/53079075510) rejected usize conversion in the new fixture. Retrying [run 53080301135](https://github.com/developing-today/code/actions/runs/53080301135).|
|X.68|PM console stale branch test|in progress|#36028, #36173|[run 53081371167](https://github.com/developing-today/code/actions/runs/53081371167) on updated base. Scripts [run 53081389406](https://github.com/developing-today/code/actions/runs/53081389406), workflow lint [run 53081400880](https://github.com/developing-today/code/actions/runs/53081400880).|
|X.69|Archive branch transfer exceeds single mirror push|audited|#36190|[run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632) passed all 39 files including complete archive sequences. Check live mirror and freshness under X.29 and X.16.|
|X.70|Physical instructions do not run a WebView or use valid validator flags|in progress|#36200|Updated #32784 with a revision-pinned procedure and valid flags. [run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) builds the test-only WebView app and tests Canvas under Chromium. Distinct device identities. Physical results pending.|
|X.71|Paper Comet manifest table formatting|in progress|#36178|2026-12-31 · Prettier rejected on [run 53078544405](https://github.com/developing-today/code/actions/runs/53078544405) after the first lint repair.|
|X.72|ID smoke retained per-path third-party cache|in progress|#36192|2026-12-31 · Review of 10.3 found another MNC use. Testing all ten groups in [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141).|
|X.73|Missing standalone LLD on both VM images|in progress|#36184|Initial failure on both hosts. Rust LLD fallback and compiler probe on [run 53082406298](https://github.com/developing-today/code/actions/runs/53082406298).|
|X.74|Bad first-party fixture URLs and oversize Vircon32 asset|in progress|#36186, #36203|18 source pins corrected, oversize remains rejected. Check [run 53082406298](https://github.com/developing-today/code/actions/runs/53082406298).|
|X.75|Cartridge host CLI and save-envelope drift|in progress|#36181|2026-12-31 · Job 164370657293 rejected new tests. Retrying after fixes to the core and callers.|
|X.76|Atlas shard ranking expectation|in progress|#36165|Tier ranking oracle revised after [run 53080301135](https://github.com/developing-today/code/actions/runs/53080301135), checking on [run 53082434203](https://github.com/developing-today/code/actions/runs/53082434203).|
|X.77|Roc matrix conflated machine and profile IDs|in progress|#36180|2026-12-31 · Reviewer found two CHIP-8 aliases. New check preserves both profile IDs and tests the actual shared core.|
|X.78|Hidden error after Fleet smoke path collection, stale policy|in progress|#36202|2026-12-31 · Bash mapfile did not propagate Nix errors. [run 53082132875](https://github.com/developing-today/code/actions/runs/53082132875) checks a failure fixture as well as the build.|
|X.79|Crash gate Unicode test in C locale|in progress|#36209|2026-12-31 · [run 53077399897](https://github.com/developing-today/code/actions/runs/53077399897) job 164366512883 failed whole-name comparison. Preserve shell quoting in both locales.|
|X.80|Physical and hosted baseline collisions|in progress|#36200, #36210|2026-12-31 · Review found two physical device classes sharing a key and order-dependent host comparison. Distinct profiles and negative fixtures added.|
|X.81|CHIP-8 controls and cartridge profile isolation|in progress|—|2026-12-31 · Independent #31684 and #31680 trace found incompatible cartridges, reset auto-step and missing timer-only controls.|
|X.82|WASM-4 bounded execution|in progress|—|2026-12-31 · Recheck #31691 native default metering and interpreter limits.|

### Merge and review log

- 2026-12-31 · #36014 merged in [86e4be27](https://github.com/developing-today/code/commit/86e4be27a677205791ddd3d904d07df4423a767f) after review of static PIE, host layout and the [21-job Roc run](https://github.com/developing-today/code/actions/runs/53041618658) on c25b006b. One omitted Guildhall program is X.22. This is a compiler repair only. The full ID suite, main runs and live acceptance remain outstanding.
- 2026-12-31 · #36102 merged in [15f2f0d2](https://github.com/developing-today/code/commit/15f2f0d20847fded4448856dd212559733731b05). Independent resolver review and [x86 job](https://github.com/developing-today/code/actions/runs/53075249469/job/164351949169) (26 passed) and [ARM job](https://github.com/developing-today/code/actions/runs/53075249469/job/164351949568) (20 passed) confirmed real adapter execution. One bridge skip per architecture remains.
- Started the [full nightly](https://github.com/developing-today/code/actions/runs/53075396394), [scripts suite](https://github.com/developing-today/code/actions/runs/53075446890) and [formatter evidence collection](https://github.com/developing-today/code/actions/runs/53075499487).
- 2026-12-31 · Merged #36108 at [3bceaabc](https://github.com/developing-today/code/commit/3bceaabc1bd2ddb265d72d9fa11f205c9c99fbcc). [Run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) had 5 bridge tests plus 22 x86 or 16 ARM64 Node tests and 12 Python tests per runner. No bridge skips. Two reviewers verified logs. Downloaded archives 18375757153 and 18376120862 match GitHub’s SHA-256 digests. These are hosted CI data only.
- 2026-12-31 · Merged #36110 at [e3eeac6b](https://github.com/developing-today/code/commit/e3eeac6b5ecb65e7b03fd3cb0e1fe7838b3b90a3) after [run 53075781449](https://github.com/developing-today/code/actions/runs/53075781449). 153 of 154 plus 9 passed on each interpreter. See X.30.
- 2026-12-31 · Merged #36105 at [6475a942](https://github.com/developing-today/code/commit/6475a9427839051ce4be2961db049a09ac8c20b2) after [4/4 jobs](https://github.com/developing-today/code/actions/runs/53075446890). Both Python jobs passed the npm target regression at step 318.
- Main [VM run 53076352901](https://github.com/developing-today/code/actions/runs/53076352901) on a50b4008 passed. Two independent reviews checked jobs 164355529681 and 164355530017, the artifact digests and all 12 result rows. Real adapters and native profiles executed. Relative comparison coverage stays open under X.32.
- 2026-12-31 · Merged #36131 at [8d541dcd](https://github.com/developing-today/code/commit/8d541dcd7d6fd1d3da74e60be7d9c6ea9aa31460) after the [full formatter run](https://github.com/developing-today/code/actions/runs/53076969185). Merged #36137 at [a5317779](https://github.com/developing-today/code/commit/a531777936db680a061037e6deae3c0b65a21669) after [SDK and plugin load](https://github.com/developing-today/code/actions/runs/53076995332/job/164357602066).
- [Three independent Fleet checks](https://github.com/developing-today/code/actions/runs/53077399897) requested on 5cc60b0e, 345dc91b and 7f4f28d3 for the archived measurements, policy contracts and MCPX race checks. These supplement full runs.
- 2026-12-31 · Merged #36111 at [2b6f53d1](https://github.com/developing-today/code/commit/2b6f53d1ae584ba0c4682d69f0cb2fca48dc4d45) after review of all 11 rows and [both research jobs](https://github.com/developing-today/code/actions/runs/53077249209). #36131 covers the older branch’s missing formatter.
- 2026-12-31 · Merged #36135 at [1c09cc01](https://github.com/developing-today/code/commit/1c09cc01bc4221adb53d9b49ba606000d929cfc1) after [run 53077020984](https://github.com/developing-today/code/actions/runs/53077020984). Both reviewer and author checked the build output. Publishing uses the exact verified archives.
- 2026-12-31 · Merged #36139 at [d2bdcc7d](https://github.com/developing-today/code/commit/d2bdcc7d655067b1a94a795e21551115b4fe586a) after [run 53077198287](https://github.com/developing-today/code/actions/runs/53077198287). The independent offline image check used no network. Publication requires explicit dispatch on main.
- 2026-12-31 · Merged #36146 at [9040ca71](https://github.com/developing-today/code/commit/9040ca71142e5ab622ff9bf54cba97a16c288188) after [run 53077854892](https://github.com/developing-today/code/actions/runs/53077854892). Both archives verified, including independent CPU ratio recalculation. No sensor values invented.
- 2026-12-31 · Merged #36150 at [a7100503](https://github.com/developing-today/code/commit/a710050362bd7c9814792fe3d714e9f8055f0178) after [run 53078217067](https://github.com/developing-today/code/actions/runs/53078217067). The native smoke uses the actual profile, digest, full save and replay. Bounded startup does not establish playability.
- 2026-12-31 · Merged #36112 at [7630e2fb](https://github.com/developing-today/code/commit/7630e2fb7b559ffe2a3a762a54bedb4596cb7a87) after [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155). 21 jobs green. Three reviewers checked world and parity coverage.
- 2026-12-31 · Merged #36145 at [655860a8](https://github.com/developing-today/code/commit/655860a888f0eebae0c1e22ced98767d1e4a3c07) after [run 53077876475](https://github.com/developing-today/code/actions/runs/53077876475). The test removes two seeded links, asserts the remaining local identity and checks its refusal audit event. No production account was modified.
- Additional [Fleet checks](https://github.com/developing-today/code/actions/runs/53079132727) cover ID formatter outputs, MCPX suite ownership, YAML parsing and early player diagnostics. [Unit build](https://github.com/developing-today/code/actions/runs/53075900857) on deb14057 succeeded. Only the derivation exit was recorded, so no test count is inferred.
- 2026-12-31 · Merged #36164 at [c926c171](https://github.com/developing-today/code/commit/c926c1716ac9d16331cd39371892eda25482b5e1) after [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925). Both architectures passed the three profile gates. The x86 job exercised 40 catalog and registry tests.
- 2026-12-31 · Merged #36155 at [c5efc47e](https://github.com/developing-today/code/commit/c5efc47e5becbeffd14e3818c151c87bfcc18d62) after [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925). [Importer log](https://github.com/developing-today/code/actions/runs/53078544405/job/164363021559) confirmed reproducibility, including pinned license URL.
- 2026-12-31 · Merged #36153 at [bf775a31](https://github.com/developing-today/code/commit/bf775a315db0f6480e8e86370252701b6d2c1fe3) after [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925). Registry matches the audio claims and public names. The minimal profile keeps its original alias.
- 2026-12-31 · Merged #36160 at [7de87a49](https://github.com/developing-today/code/commit/7de87a496888856a53591093472eba1f7e79afcc) after [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925). All 25 machine descriptors now require deep equality and match checked-in notices. Separate review confirmed combined blobs against the individual branches.
- 2026-12-31 · Merged #36175 at [f4f7a694](https://github.com/developing-today/code/commit/f4f7a6943554f191b10f2233215f2922ac785323) after [run 53079745962](https://github.com/developing-today/code/actions/runs/53079745962). Independent UTC oracle passed after New Year UTC. 1,325 fleet-queue tests passed, 3,858 passes across all harnesses, six ignored.
- 2026-12-31 · Merged #36122 at [555884b9](https://github.com/developing-today/code/commit/555884b97da9a368f04b1b6c5471108eff8b8755) after [run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484). Debug and release unit tests and both APKs passed. PM used the same distribution in both steps on [run 53076400587](https://github.com/developing-today/code/actions/runs/53076400587).
- 2026-12-31 · Merged #36154 at [d3c5c58f](https://github.com/developing-today/code/commit/d3c5c58f04e618f306aa6788c68d24aa77acc3e9) after [run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484). Debug and release APKs each contained all 219 reviewed assets, byte-equal to source.
- 2026-12-31 · Merged #36158 at [1ab32f7c](https://github.com/developing-today/code/commit/1ab32f7c20a1a69380c1cacef90dd07562a181ca) after [run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484). Launchpad opens bundled cabinets. JVM routing and extraction checks passed. Device verification pending.
- 2026-12-31 · Merged #36167 at [0e5a2fa8](https://github.com/developing-today/code/commit/0e5a2fa88e5ca378447170d34aad0b67b910e648) after [run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484). Chromium exercised all 25 systems using only extracted release assets. The check verifies save and restore status and a supported step, not CPU advancement.
- 2026-12-31 · Merged #36170 at [bfb74288](https://github.com/developing-today/code/commit/bfb7428872f768ccd1bfeb5aedd1364b969469f8) after [run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484). Android recognizes the old and versioned preview links. Keep #36171 paired for web rollout.
- 2026-12-31 · Merged #36143 at [1c702e63](https://github.com/developing-today/code/commit/1c702e63ccd5f09531ddab50394954ff97a46672) after [run 53077913226](https://github.com/developing-today/code/actions/runs/53077913226). Five planning tests and all three Nix jobs passed. Tests covered the idle decision, malformed API responses and stale baselines. Observe scheduled behavior after rollout.
- 2026-12-31 · Merged #36133 at [585b120e](https://github.com/developing-today/code/commit/585b120e1ab592e3cfcf13167e632cac03458b7a) after [run 53077266250](https://github.com/developing-today/code/actions/runs/53077266250). Archived source ZIP digests and 12 records checked. Two independent reviewers confirmed [strict replay](https://github.com/developing-today/code/actions/runs/53077399897/job/164366512841) over nine result files. Six incomparable and six absent references remain. No physical pass.
- 2026-12-31 · Retained failed source and lint logs and cancelled obsolete first, second and third ID matrices, plus the preflight before the shared profile correction. Replacements include unfiltered ID, 25 VM profiles and all four catalog partitions. The physical collection procedure is now linked from #32784.
- 2026-12-31 · Merged #36190 at [0978037e](https://github.com/developing-today/code/commit/0978037eff25dcbec13d1486640a6f63b16bf104) after [run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632). Reviewed commit sequences and exact tip verification. Real interrupted archive resumed at 2/5 then 4/5 and 5/5. No force in the new path.
- 2026-12-31 · Merged #36194 at [11749819](https://github.com/developing-today/code/commit/11749819af3184be5731c315ef93de14122d63b7) after [run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632). Combined backup tests passed. Transient Drive throttles have bounded delays of 30 and 90 seconds within the transfer deadline.
- 2026-12-31 · Merged #36199 at [d257a562](https://github.com/developing-today/code/commit/d257a56271796da484ee30b2bd38da6f6f584c04) after [run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149). All 25 cabinets opened from the extracted release APK, painted on step and restored matching pixels after save. This proves redraw, not per-guest CPU advancement or an installed WebView.
